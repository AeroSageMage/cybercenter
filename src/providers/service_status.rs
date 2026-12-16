//! Fixed, public service declarations. No active uptime probes.
use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::model::{DeclaredStatus, ServiceId, ServiceReading, Snapshot, now, sanitize};
use serde::Deserialize;
use std::sync::Arc;

const LIMIT: usize = 16 * 1024;
const RETAIN_LIMIT: u64 = 3600;

pub(super) fn fetch(
    agent: &ureq::Agent,
    config: &crate::config::Config,
) -> Result<Acquired, FeedError> {
    let ids = crate::config::status_targets(&config.status_services);
    let results = std::thread::scope(|scope| {
        let workers: Vec<_> = ids
            .iter()
            .map(|&id| scope.spawn(move || query(agent, id)))
            .collect();
        workers
            .into_iter()
            .map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|_| Err(FeedError::new("Provider status unavailable")))
            })
            .collect::<Vec<_>>()
    });
    collect(&ids, results)
}

fn query(agent: &ureq::Agent, id: ServiceId) -> Result<ServiceReading, FeedError> {
    let url = format!("{}/api/v2/status.json", id.homepage());
    let (body, _, _) = get(agent, &url, LIMIT)?;
    normalize(id, &body, now()).map_err(|_| FeedError::new("Invalid provider status report"))
}

fn collect(
    ids: &[ServiceId],
    results: impl IntoIterator<Item = Result<ServiceReading, FeedError>>,
) -> Result<Acquired, FeedError> {
    let results: Vec<_> = results.into_iter().collect();
    let retry_after = results
        .iter()
        .filter_map(|r| r.as_ref().err()?.retry_after)
        .max();
    let rows: Vec<_> = results.into_iter().filter_map(Result::ok).collect();
    let Some(observed) = rows.iter().map(|r| r.checked).max() else {
        return Err(FeedError {
            message: "Provider status reports unavailable".into(),
            retry_after,
        });
    };
    let mut snap = snapshot("service-status", "Official provider status pages", observed);
    snap.lines
        .push(format!("{}/{} status pages checked", rows.len(), ids.len()));
    snap.service_status = Some(Arc::new(rows));
    snap.service_status_targets = Some(Arc::new(ids.to_vec()));
    Ok(acquired(snap).respecting_retry_after(retry_after))
}

pub(super) fn retain_partial(previous: &Snapshot, fresh: &mut Snapshot) {
    let (Some(old), Some(current)) = (
        previous.service_status.as_deref(),
        fresh.service_status.as_mut(),
    ) else {
        return;
    };
    let rows = Arc::make_mut(current);
    for service in old {
        if fresh
            .service_status_targets
            .as_deref()
            .is_none_or(|ids| ids.contains(&service.id))
            && fresh.fetched.saturating_sub(service.checked) <= RETAIN_LIMIT
            && !rows.iter().any(|new| new.id == service.id)
        {
            rows.push(ServiceReading {
                cached: true,
                ..service.clone()
            });
        }
    }
}

#[derive(Deserialize)]
struct RawPage {
    status: RawStatus,
}

#[derive(Deserialize)]
struct RawStatus {
    indicator: Option<String>,
    description: Option<String>,
}

fn normalize(id: ServiceId, body: &str, clock: u64) -> Result<ServiceReading, serde_json::Error> {
    let page: RawPage = serde_json::from_str(body)?;
    let state = match page.status.indicator.as_deref() {
        Some("none") => DeclaredStatus::Operational,
        Some("minor") => DeclaredStatus::Degraded,
        Some("major" | "critical") => DeclaredStatus::MajorImpact,
        Some("maintenance") => DeclaredStatus::Maintenance,
        _ => DeclaredStatus::Unknown,
    };
    let description = sanitize(&page.status.description.unwrap_or_default())
        .chars()
        .take(88)
        .collect();
    Ok(ServiceReading {
        id,
        state,
        description,
        checked: clock,
        cached: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfamiliar_indicators_are_not_marked_operational() {
        let row = normalize(
            ServiceId::Npm,
            r#"{"status":{"indicator":"mystery","description":"ok\nnot checked"}}"#,
            53,
        )
        .unwrap();
        assert_eq!(row.state, DeclaredStatus::Unknown);
        assert_eq!(row.checked, 53);
        assert_eq!(row.description, "oknot checked");
        assert!(normalize(ServiceId::Npm, r#"{}"#, 0).is_err());
    }

    #[test]
    fn selected_services_only_keep_their_own_cached_readings() {
        let now = 300;
        let healthy = r#"{"status":{"indicator":"none"}}"#;
        let docker = normalize(ServiceId::Docker, healthy, now).unwrap();
        let earlier = Snapshot {
            service_status: Some(Arc::new(vec![
                normalize(ServiceId::OpenAi, healthy, 250).unwrap(),
                normalize(ServiceId::GitHub, healthy, 250).unwrap(),
            ])),
            ..Snapshot::default()
        };
        let mut fresh = collect(
            &[ServiceId::Docker, ServiceId::OpenAi],
            [Ok(docker), Err(FeedError::new("unavailable"))],
        )
        .unwrap()
        .snapshot;
        fresh.fetched = now;
        retain_partial(&earlier, &mut fresh);
        let rows = fresh.service_status.unwrap();
        assert_eq!(
            rows.iter().map(|r| r.id).collect::<Vec<_>>(),
            [ServiceId::Docker, ServiceId::OpenAi]
        );
        assert!(rows[1].cached);
        assert_eq!(rows[1].checked, 250);
    }

    #[test]
    fn partial_refresh_keeps_service_identity_clock_and_retry_floor() {
        let old = normalize(
            ServiceId::GitHub,
            r#"{"status":{"indicator":"minor"}}"#,
            100,
        )
        .unwrap();
        let old = Snapshot {
            service_status: Some(Arc::new(vec![old])),
            ..Snapshot::default()
        };
        let fresh = normalize(
            ServiceId::Cloudflare,
            r#"{"status":{"indicator":"none"}}"#,
            200,
        )
        .unwrap();
        let mut result = collect(
            &[ServiceId::GitHub, ServiceId::Cloudflare, ServiceId::Npm],
            [
                Err(FeedError {
                    message: "rate limited".into(),
                    retry_after: Some(810),
                }),
                Ok(fresh),
                Err(FeedError {
                    message: "rate limited".into(),
                    retry_after: Some(950),
                }),
            ],
        )
        .unwrap();
        assert_eq!(result.retry_after, Some(950));
        result.snapshot.fetched = 200;
        retain_partial(&old, &mut result.snapshot);
        let rows = result.snapshot.service_status.unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, ServiceId::Cloudflare);
        assert!(!rows[0].cached);
        assert_eq!(rows[1].id, ServiceId::GitHub);
        assert!(rows[1].cached);
        assert_eq!(rows[1].checked, 100);
    }
}
