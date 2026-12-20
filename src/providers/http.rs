use super::{FeedError, http_error, response_error};
use serde::de::DeserializeOwned;
use std::{io::BufReader, sync::OnceLock, time::Duration};

pub(crate) fn shared_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .user_agent("cybercenter/1.3 (personal terminal dashboard)")
            .build()
            .into()
    })
}

fn request(
    agent: &ureq::Agent,
    url: &str,
    seconds: u64,
    headers: &[(&str, &str)],
) -> Result<ureq::http::Response<ureq::Body>, FeedError> {
    let mut req = agent.get(url);
    for &(name, value) in headers {
        req = req.header(name, value);
    }
    let resp = req
        .config()
        .timeout_global(Some(Duration::from_secs(seconds)))
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|e| http_error(e, None))?;
    if resp.status().is_client_error() || resp.status().is_server_error() {
        return Err(response_error(&resp));
    }
    Ok(resp)
}

pub(super) fn get_text_bounded(
    agent: &ureq::Agent,
    url: &str,
    max_bytes: u64,
) -> Result<String, FeedError> {
    get_text_bounded_with_timeout(agent, url, max_bytes, 6)
}

pub(super) fn get_text_bounded_with_timeout(
    agent: &ureq::Agent,
    url: &str,
    max_bytes: u64,
    seconds: u64,
) -> Result<String, FeedError> {
    bounded_text(request(agent, url, seconds, &[])?, max_bytes)
}

fn bounded_text(
    mut resp: ureq::http::Response<ureq::Body>,
    max_bytes: u64,
) -> Result<String, FeedError> {
    resp.body_mut()
        .with_config()
        .limit(max_bytes)
        .read_to_string()
        .map_err(|e| FeedError::new(e.to_string()))
}

pub(super) fn get_json_bounded<T: DeserializeOwned>(
    agent: &ureq::Agent,
    url: &str,
    max_bytes: u64,
) -> Result<T, FeedError> {
    get_json_bounded_with_timeout(agent, url, max_bytes, 6)
}

pub(super) fn get_json_bounded_with_timeout<T: DeserializeOwned>(
    agent: &ureq::Agent,
    url: &str,
    max_bytes: u64,
    seconds: u64,
) -> Result<T, FeedError> {
    bounded_json(request(agent, url, seconds, &[])?, max_bytes)
}

pub(super) fn get_json_bounded_with_headers<T: DeserializeOwned>(
    agent: &ureq::Agent,
    url: &str,
    max_bytes: u64,
    headers: &[(&str, &str)],
) -> Result<T, FeedError> {
    bounded_json(request(agent, url, 8, headers)?, max_bytes)
}

pub(super) fn bounded_json<T: DeserializeOwned>(
    mut resp: ureq::http::Response<ureq::Body>,
    max_bytes: u64,
) -> Result<T, FeedError> {
    let reader = resp.body_mut().with_config().limit(max_bytes).reader();
    serde_json::from_reader(BufReader::new(reader)).map_err(|e| FeedError::new(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, Write};
    use std::net::TcpListener;

    #[test]
    fn custom_headers_reach_server_and_http_errors_keep_retry_after() {
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .build()
            .new_agent();
        for (status, message) in [(429, "rate limit reached"), (503, "HTTP status 503")] {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/", server.local_addr().unwrap());
            let worker = std::thread::spawn(move || {
                let mut stream = crate::providers::tests::accept_deadline(server).unwrap();
                let received = BufReader::new(&stream)
                    .lines()
                    .map(Result::unwrap)
                    .take_while(|line| !line.is_empty())
                    .collect::<Vec<_>>();
                write!(
                    stream,
                    "HTTP/1.1 {status} Error\r\nRetry-After: 17\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
                assert!(
                    received
                        .iter()
                        .any(|s| s.eq_ignore_ascii_case("X-Client: dashboard"))
                );
            });
            let headers = [("X-Client", "dashboard")];
            let err = get_json_bounded_with_headers::<u8>(&agent, &url, 32, &headers).unwrap_err();
            worker.join().unwrap();
            assert_eq!(err.message, message);
            assert_eq!(err.retry_after, Some(17));
        }
    }

    #[test]
    fn body_caps_reject_long_text_and_trailing_json_whitespace() {
        let response = || ureq::http::Response::new(ureq::Body::builder().data("[1]     "));
        assert!(bounded_json::<Vec<u8>>(response(), 4).is_err());
        assert!(bounded_text(response(), 4).is_err());
        assert_eq!(bounded_json::<Vec<u8>>(response(), 32).unwrap(), [1]);
        assert_eq!(bounded_text(response(), 32).unwrap(), "[1]     ");
    }
}
