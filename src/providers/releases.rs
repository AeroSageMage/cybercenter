//! Published stable release metadata from public GitHub repositories.
use super::{
    Acquired, FeedError, acquired, finish_response, get, header_number, http_error, retry_after,
    snapshot,
};
use crate::{
    config::{Config, npm_release_name, pypi_release_name, release_repositories},
    model::{ReleaseRadar, ReleaseReading, Snapshot, now, sanitize},
};
use serde::Deserialize;
use sgp4::chrono::DateTime;
use std::sync::Arc;

const URL: &str = "https://api.github.com/repos";
const NPM_URL: &str = "https://registry.npmjs.org";
const PYPI_URL: &str = "https://pypi.org/rss/project";
const BODY_LIMIT: usize = 128 * 1024;
const RETAIN_SECONDS: u64 = 48 * 3600;

pub(super) fn fetch(agent: &ureq::Agent, config: &Config) -> Result<Acquired, FeedError> {
    fetch_from(
        agent,
        URL,
        release_repositories(&config.release_repos),
        now(),
    )
}

fn fetch_from(
    agent: &ureq::Agent,
    base: &str,
    repos: Vec<String>,
    clock: u64,
) -> Result<Acquired, FeedError> {
    let mut releases = Vec::new();
    let mut floor = None;
    let mut first_failure = None;
    for repo in &repos {
        note_release_result(
            &mut releases,
            &mut floor,
            &mut first_failure,
            repo,
            fetch_repo(agent, base, repo, clock),
        );
        if floor.is_some() {
            break;
        }
    }
    assemble_releases(repos, releases, floor, first_failure)
}

fn fetch_repo(
    agent: &ureq::Agent,
    base: &str,
    repo: &str,
    clock: u64,
) -> Result<(ReleaseReading, Option<u64>), FeedError> {
    if let Some(package) = npm_release_name(repo) {
        return npm_latest(agent, NPM_URL, repo, package, clock);
    }
    if let Some(package) = pypi_release_name(repo) {
        return pypi_latest_upload(agent, PYPI_URL, repo, package, clock);
    }
    one(agent, base, repo, clock)
}

fn note_release_result(
    releases: &mut Vec<ReleaseReading>,
    floor: &mut Option<u64>,
    first_failure: &mut Option<String>,
    repo: &str,
    result: Result<(ReleaseReading, Option<u64>), FeedError>,
) {
    match result {
        Ok((item, minimum)) => {
            releases.push(item);
            *floor = minimum;
        }
        Err(error) => record_release_failure(floor, first_failure, repo, error),
    }
}

fn record_release_failure(
    floor: &mut Option<u64>,
    first_failure: &mut Option<String>,
    repo: &str,
    error: FeedError,
) {
    *floor = error.retry_after;
    if first_failure.is_none() {
        let service = release_service(repo);
        let message = error.message;
        *first_failure = Some(format!("{service}: {message}"));
    }
}

fn release_service(repo: &str) -> &'static str {
    if npm_release_name(repo).is_some() {
        return "npm";
    }
    if pypi_release_name(repo).is_some() {
        return "PyPI";
    }
    "GitHub"
}

fn assemble_releases(
    repos: Vec<String>,
    releases: Vec<ReleaseReading>,
    floor: Option<u64>,
    first_failure: Option<String>,
) -> Result<Acquired, FeedError> {
    if releases.is_empty() {
        return Err(FeedError {
            message: first_failure.unwrap_or_else(|| "No public release metadata received".into()),
            retry_after: floor,
        });
    }
    let observed = releases
        .iter()
        .map(|reading| reading.published)
        .max()
        .unwrap_or(0);
    let mut snap = snapshot("releases", release_source_label(&repos), observed);
    snap.lines.push(format!(
        "{}/{} public releases checked",
        releases.len(),
        repos.len()
    ));
    snap.release_radar = Some(Arc::new(ReleaseRadar { repos, releases }));
    Ok(acquired(snap).respecting_retry_after(floor))
}

fn release_source_label(repos: &[String]) -> &'static str {
    if repos.iter().all(|repo| pypi_release_name(repo).is_some()) {
        return "PyPI project release feeds";
    }
    if repos.iter().any(|repo| pypi_release_name(repo).is_some()) {
        return "Public GitHub, npm and PyPI release metadata";
    }
    npm_or_github_label(repos)
}

fn npm_or_github_label(repos: &[String]) -> &'static str {
    if repos.iter().all(|repo| npm_release_name(repo).is_some()) {
        return "npm public registry latest tags";
    }
    if repos.iter().any(|repo| npm_release_name(repo).is_some()) {
        return "Public GitHub and npm release metadata";
    }
    "GitHub public stable release metadata"
}

fn one(
    agent: &ureq::Agent,
    base: &str,
    repo: &str,
    clock: u64,
) -> Result<(ReleaseReading, Option<u64>), FeedError> {
    let response = agent
        .get(format!("{base}/{repo}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|error| http_error(error, None))?;
    let status = response.status().as_u16();
    let floor = refresh_floor(
        status,
        header_number(&response, "x-ratelimit-remaining"),
        header_number(&response, "x-ratelimit-reset"),
        retry_after(&response),
        now(),
    );
    if status != 200 {
        return Err(FeedError {
            message: format!("GitHub HTTP {status}"),
            retry_after: floor,
        });
    }
    let (body, _, _) = finish_response(response, BODY_LIMIT).map_err(|mut err| {
        err.retry_after = err.retry_after.max(floor);
        err
    })?;
    let result = normalize(repo, &body, clock).ok_or_else(|| FeedError {
        message: "Invalid GitHub release metadata".into(),
        retry_after: floor,
    })?;
    Ok((result, floor))
}

fn npm_latest(
    agent: &ureq::Agent,
    base: &str,
    target: &str,
    name: &str,
    clock: u64,
) -> Result<(ReleaseReading, Option<u64>), FeedError> {
    let encoded_name = name.replace('/', "%2F");
    let (body, _, retry) = get(agent, &format!("{base}/{encoded_name}/latest"), BODY_LIMIT)?;
    let item = normalize_npm(target, name, &body, clock)
        .ok_or_else(|| FeedError::new("Invalid npm latest-tag metadata"))?;
    Ok((item, retry))
}

fn normalize_npm(target: &str, name: &str, body: &str, clock: u64) -> Option<ReleaseReading> {
    #[derive(Deserialize)]
    struct Package {
        name: String,
        version: String,
    }
    let package: Package = serde_json::from_str(body).ok()?;
    if package.name != name
        || package.version.is_empty()
        || package.version.len() > 80
        || !package
            .version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
    {
        return None;
    }
    Some(ReleaseReading {
        repo: target.into(),
        tag: package.version,
        link: format!("https://www.npmjs.com/package/{name}"),
        // The small /latest endpoint supplies no authoritative publication date.
        published: 0,
        checked: clock,
        cached: false,
    })
}

fn pypi_latest_upload(
    agent: &ureq::Agent,
    base: &str,
    target: &str,
    name: &str,
    clock: u64,
) -> Result<(ReleaseReading, Option<u64>), FeedError> {
    let (body, _, retry) = get(agent, &format!("{base}/{name}/releases.xml"), BODY_LIMIT)?;
    let item = normalize_pypi(target, name, &body, clock)
        .ok_or_else(|| FeedError::new("No valid PyPI release items"))?;
    Ok((item, retry))
}

fn normalize_pypi(target: &str, name: &str, body: &str, clock: u64) -> Option<ReleaseReading> {
    let xml = roxmltree::Document::parse_with_options(
        body,
        roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 8_000,
            ..Default::default()
        },
    )
    .ok()?;
    let rss = xml.root_element();
    if !rss.has_tag_name("rss") {
        return None;
    }
    let channel = rss.children().find(|node| node.has_tag_name("channel"))?;
    let mut latest: Option<ReleaseReading> = None;
    for item in channel
        .children()
        .filter(|node| node.has_tag_name("item"))
        .take(80)
    {
        let Some(reading) = pypi_item(target, name, item, clock) else {
            continue;
        };
        if latest
            .as_ref()
            .is_none_or(|prior| reading.published > prior.published)
        {
            latest = Some(reading);
        }
    }
    latest
}

fn pypi_item(
    target: &str,
    name: &str,
    item: roxmltree::Node<'_, '_>,
    clock: u64,
) -> Option<ReleaseReading> {
    let version = pypi_version(item)?;
    let link = format!("https://pypi.org/project/{name}/{version}/");
    if pypi_text(item, "link") != Some(link.as_str()) {
        return None;
    }
    Some(ReleaseReading {
        repo: target.into(),
        tag: version,
        link,
        published: pypi_published(item, clock)?,
        checked: clock,
        cached: false,
    })
}

fn pypi_text<'a>(item: roxmltree::Node<'a, '_>, key: &str) -> Option<&'a str> {
    item.children()
        .find(|node| node.has_tag_name(key))
        .and_then(|node| node.text())
        .map(str::trim)
}

fn pypi_version(item: roxmltree::Node<'_, '_>) -> Option<String> {
    let version = pypi_text(item, "title")?;
    valid_pypi_version(version).then(|| version.into())
}

fn valid_pypi_version(version: &str) -> bool {
    !version.is_empty() && version.len() <= 80 && pypi_version_chars(version)
}

fn pypi_version_chars(version: &str) -> bool {
    version.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'!' | b'+' | b'-' | b'_')
    })
}

fn pypi_published(item: roxmltree::Node<'_, '_>, clock: u64) -> Option<u64> {
    let published = pypi_text(item, "pubDate")
        .and_then(|date| DateTime::parse_from_rfc2822(date).ok())
        .and_then(|date| u64::try_from(date.timestamp()).ok())?;
    (published > 0 && published <= clock.saturating_add(300)).then_some(published)
}

fn refresh_floor(
    status: u16,
    remaining: Option<u64>,
    reset: Option<u64>,
    retry: Option<u64>,
    clock: u64,
) -> Option<u64> {
    match (remaining, status, retry) {
        (Some(0), _, _) => Some(
            reset
                .map(|time| time.saturating_sub(clock).max(60))
                .unwrap_or(3600)
                .max(retry.unwrap_or(0)),
        ),
        (_, 403 | 429, None) => Some(3600),
        (_, _, value) => value.map(|delay| delay.max(60)),
    }
}

#[derive(Deserialize)]
struct Raw {
    tag_name: String,
    published_at: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
}

fn normalize(repo: &str, body: &str, clock: u64) -> Option<ReleaseReading> {
    let raw: Raw = serde_json::from_str(body).ok()?;
    if raw.draft || raw.prerelease {
        return None;
    }
    if !valid_release_url(repo, &raw.html_url) {
        return None;
    }
    let published = release_published(&raw.published_at, clock)?;
    let tag = sanitize(&raw.tag_name).chars().take(80).collect::<String>();
    if tag.trim().is_empty() {
        return None;
    }
    Some(ReleaseReading {
        repo: repo.into(),
        tag,
        link: raw.html_url,
        published,
        checked: clock,
        cached: false,
    })
}

fn valid_release_url(repo: &str, html_url: &str) -> bool {
    let prefix = format!("https://github.com/{repo}/releases/tag/");
    html_url.len() <= 240
        && release_prefix_matches(&prefix, html_url)
        && html_url.len() != prefix.len()
        && !release_url_has_bad_bytes(html_url)
}

fn release_prefix_matches(prefix: &str, html_url: &str) -> bool {
    html_url
        .get(..prefix.len())
        .is_some_and(|value| value.eq_ignore_ascii_case(prefix))
}

fn release_url_has_bad_bytes(html_url: &str) -> bool {
    html_url
        .bytes()
        .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
}

fn release_published(published_at: &str, clock: u64) -> Option<u64> {
    let published =
        u64::try_from(DateTime::parse_from_rfc3339(published_at).ok()?.timestamp()).ok()?;
    if published == 0 || published > clock.saturating_add(300) {
        return None;
    }
    Some(published)
}

pub(super) fn retain_partial(previous: &Snapshot, fresh: &mut Snapshot) {
    let (Some(old), Some(new)) = (
        previous.release_radar.as_deref(),
        fresh.release_radar.as_mut(),
    ) else {
        return;
    };
    let radar = Arc::make_mut(new);
    for row in &old.releases {
        if fresh.fetched.saturating_sub(row.checked) <= RETAIN_SECONDS
            && radar.repos.contains(&row.repo)
            && !radar.releases.iter().any(|r| r.repo == row.repo)
        {
            radar.releases.push(ReleaseReading {
                cached: true,
                ..row.clone()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_normalization_rejects_drafts_wrong_repo_and_future_dates() {
        let raw = r#"{"tag_name":"v1.2.3","published_at":"2026-12-15T11:44:04Z","html_url":"https://github.com/Owner/Tool/releases/tag/v1.2.3","draft":false,"prerelease":false,"body":"Unused release prose","assets":[{"name":"unused"}]}"#;
        let clock = DateTime::parse_from_rfc3339("2026-12-16T13:00:00Z")
            .unwrap()
            .timestamp() as u64;
        let release = normalize("owner/tool", raw, clock).unwrap();
        assert_eq!(release.tag, "v1.2.3");
        assert!(normalize("other/tool", raw, clock).is_none());
        assert!(normalize("owner/tool", raw, 0).is_none());
        assert!(
            normalize(
                "owner/tool",
                &raw.replace("\"prerelease\":false", "\"prerelease\":true"),
                clock
            )
            .is_none()
        );
    }

    #[test]
    fn rate_floor_uses_reset_and_retry_after_without_retrying_generic_forbidden_immediately() {
        assert_eq!(
            refresh_floor(403, Some(0), Some(250), Some(170), 100),
            Some(170)
        );
        assert_eq!(refresh_floor(200, Some(0), Some(250), None, 100), Some(150));
        assert_eq!(refresh_floor(429, None, None, None, 100), Some(3600));
        assert_eq!(refresh_floor(404, None, None, None, 100), None);
    }
    #[test]
    fn throttled_batch_keeps_earlier_metadata_and_skips_remaining_repositories() {
        use crate::providers::tests::accept_deadline;
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            time::Duration,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for (repo, throttle) in [("owner/first", false), ("owner/second", true)] {
                let mut stream = accept_deadline(listener.try_clone().unwrap()).expect("request");
                let mut line = String::new();
                BufReader::new(&mut stream).read_line(&mut line).unwrap();
                assert!(line.starts_with(&format!("GET /{repo}/releases/latest ")));
                if throttle {
                    write!(stream,"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 471\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                } else {
                    let body = r#"{"tag_name":"v1.0","published_at":"2026-12-15T11:00:00Z","html_url":"https://github.com/owner/first/releases/tag/v1.0","draft":false,"prerelease":false}"#;
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                }
            }
        });
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        let clock = DateTime::parse_from_rfc3339("2026-12-16T13:00:00Z")
            .unwrap()
            .timestamp() as u64;
        let report = fetch_from(
            &agent,
            &base,
            ["owner/first", "owner/second", "owner/third"]
                .map(str::to_owned)
                .to_vec(),
            clock,
        )
        .unwrap();
        assert_eq!(report.retry_after, Some(471));
        let radar = report.snapshot.release_radar.unwrap();
        assert_eq!(radar.repos.len(), 3);
        assert_eq!(radar.releases.len(), 1);
        assert_eq!(radar.releases[0].repo, "owner/first");
        server.join().unwrap();
    }
}

#[cfg(test)]
mod npm_latest_tests {
    use super::*;

    #[test]
    fn npm_request_fetches_only_the_latest_version_metadata() {
        use crate::providers::tests::accept_deadline;
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let mut stream = accept_deadline(server).unwrap();
            let mut line = String::new();
            BufReader::new(&mut stream).read_line(&mut line).unwrap();
            assert!(line.starts_with("GET /@types%2Fnode/latest "), "{line}");
            let body = r#"{"name":"@types/node","version":"26.0.0"}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        let (result, retry) =
            npm_latest(&agent, &base, "npm:@types/node", "@types/node", 42).unwrap();
        worker.join().unwrap();
        assert_eq!(result.tag, "26.0.0");
        assert!(retry.is_none());
    }

    #[test]
    fn npm_normalization_accepts_latest_tag_without_faking_a_publication_date() {
        let raw = r#"{"name":"@types/node","version":"26.0.0-rc.1","dist":{"tarball":"https://unused.example"}}"#;
        let result = normalize_npm("npm:@types/node", "@types/node", raw, 42).unwrap();
        assert_eq!(result.tag, "26.0.0-rc.1");
        assert_eq!(result.published, 0);
        assert_eq!(result.checked, 42);
        assert_eq!(result.link, "https://www.npmjs.com/package/@types/node");
        assert!(normalize_npm("npm:other", "other", raw, 42).is_none());
        assert!(normalize_npm("npm:bad", "bad", r#"{"name":"bad","version":"a/b"}"#, 42).is_none());
    }
}

#[cfg(test)]
mod pypi_upload_tests {
    use super::*;

    #[test]
    fn pypi_upload_uses_the_newest_valid_item_not_the_first_or_largest_version() {
        let data = r#"<rss version="2.0"><channel>
         <item><title>19.0</title><link>https://pypi.org/project/other/19.0/</link><pubDate>Mon, 14 Dec 2026 14:00:00 GMT</pubDate></item>
         <item><title>8.0</title><link>https://pypi.org/project/rich/8.0/</link><pubDate>Sat, 12 Dec 2026 10:00:00 GMT</pubDate></item>
         <item><title>7.11.0rc1</title><link>https://pypi.org/project/rich/7.11.0rc1/</link><pubDate>Sun, 13 Dec 2026 08:00:00 GMT</pubDate></item>
        </channel></rss>"#;
        let clock = DateTime::parse_from_rfc3339("2026-12-16T00:00:00Z")
            .unwrap()
            .timestamp() as u64;
        let x = normalize_pypi("pypi:rich", "rich", data, clock).unwrap();
        assert_eq!(x.tag, "7.11.0rc1");
        assert_eq!(x.link, "https://pypi.org/project/rich/7.11.0rc1/");
        assert!(x.published < x.checked);
        assert!(normalize_pypi("pypi:other", "other", data, 1).is_none());
        assert!(normalize_pypi("pypi:rich", "rich", "<!DOCTYPE rss><rss/>", clock).is_none());
    }
}
