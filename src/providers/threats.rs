use super::{Acquired, FeedError, acquired, get, post, snapshot};
use crate::model::{Indicators, Point, ReportedSource, Snapshot, ThreatReport, sanitize};
use serde_json::Value;
use std::collections::BTreeMap;

struct Indicator {
    line: String,
    point: Option<Point>,
    family: String,
    country: String,
    online: bool,
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    let sans = get(
        agent,
        "https://isc.sans.edu/api/topips/records/100?json",
        512 * 1024,
    )
    .and_then(|(raw, _, _)| parse_sans(&raw));
    let feodo = get(
        agent,
        "https://feodotracker.abuse.ch/downloads/ipblocklist.json",
        2 * 1024 * 1024,
    )
    .and_then(|(raw, _, _)| parse_feodo(&raw));
    let (sources, items) = match (sans, feodo) {
        (Err(error), Err(_)) => return Err(error),
        (sans, feodo) => (sans.ok(), feodo.ok()),
    };
    let mut snap = snapshot("threats", "SANS ISC / Feodo Tracker", crate::model::now());
    let mut summary = Indicators::default();
    let mut have_indicators = false;
    if let Some(sources) = &sources {
        add_sans_lines(&mut snap, sources);
        if let Some(counts) = geoip_countries(agent, sources) {
            merge_country_counts(&mut summary, &mut snap, &counts);
            have_indicators = true;
        }
    }
    if let Some(items) = items {
        add_feodo(&mut summary, &mut snap, items);
        have_indicators = true;
    }
    let report = ThreatReport {
        sources,
        indicators: have_indicators.then_some(summary),
    };
    snap.threats = Some(report.into());
    Ok(acquired(snap))
}

fn add_sans_lines(snap: &mut Snapshot, sources: &[ReportedSource]) {
    snap.lines
        .push(format!("SANS TOP SOURCES {:>4}", sources.len()));
    snap.lines.extend(
        sources
            .iter()
            .take(8)
            .map(|s| format!("{} {:>6} HITS", s.address, s.reports)),
    );
}

fn add_feodo(summary: &mut Indicators, snap: &mut Snapshot, items: Vec<Indicator>) {
    summary.total = items.len();
    for item in &items {
        *summary.families.entry(item.family.clone()).or_default() += 1;
        *summary.countries.entry(item.country.clone()).or_default() += 1;
        summary.online += usize::from(item.online);
    }
    snap.lines
        .push(format!("FEODO INDICATORS {:>4}", items.len()));
    snap.lines
        .extend(items.iter().take(5).map(|item| item.line.clone()));
    snap.points
        .extend(items.into_iter().filter_map(|item| item.point).take(100));
}

fn geoip_countries(
    agent: &ureq::Agent,
    sources: &[ReportedSource],
) -> Option<BTreeMap<String, usize>> {
    let queries: Vec<Value> = sources
        .iter()
        .take(100)
        .map(|source| serde_json::json!({ "query": source.address.as_str() }))
        .collect();
    if queries.is_empty() {
        return None;
    }
    let body = serde_json::to_string(&queries).ok()?;
    let (raw, _, _) = post(
        agent,
        "http://ip-api.com/batch?fields=query,countryCode,status",
        "application/json",
        body,
        64 * 1024,
    )
    .ok()?;
    Some(count_geoip(parse_geoip(&raw).ok()?))
}

fn parse_geoip(raw: &str) -> Result<Vec<(String, String)>, FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let rows = json
        .as_array()
        .ok_or_else(|| FeedError::new("GeoIP batch missing rows"))?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            if row["status"].as_str() != Some("success") {
                return None;
            }
            let query = row["query"].as_str()?;
            let country = row["countryCode"].as_str()?;
            (country.len() == 2).then(|| (sanitize(query), country.to_ascii_uppercase()))
        })
        .collect())
}

fn count_geoip(entries: Vec<(String, String)>) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for (_, country) in entries {
        *counts.entry(country).or_default() += 1;
    }
    counts
}

fn merge_country_counts(
    summary: &mut Indicators,
    snap: &mut Snapshot,
    counts: &BTreeMap<String, usize>,
) {
    for (country, count) in counts {
        *summary.countries.entry(country.clone()).or_default() += count;
        if let Some((lat, lon)) = crate::maps::country_position(country) {
            snap.points.push(Point {
                lat,
                lon,
                label: format!("SANS {country} {count} ATTACKING IPS"),
                value: *count as f64,
                ..Point::default()
            });
        }
    }
}

fn parse_sans(raw: &str) -> Result<Vec<ReportedSource>, FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let rows = json["sources"]
        .as_array()
        .or_else(|| json.as_array())
        .ok_or_else(|| FeedError::new("SANS sources missing"))?;
    let mut sources: Vec<_> = rows.iter().filter_map(reported_source).collect();
    sources.sort_by_key(|s| std::cmp::Reverse(s.reports));
    Ok(sources)
}

fn reported_source(row: &Value) -> Option<ReportedSource> {
    let ip = row["ip"].as_str().or_else(|| row["source"].as_str())?;
    let value = row.get("reports").or_else(|| row.get("attacks"))?;
    let reports = value.as_u64().or_else(|| value.as_str()?.parse().ok())?;
    Some(ReportedSource {
        address: sanitize(ip),
        reports,
    })
}

fn parse_feodo(raw: &str) -> Result<Vec<Indicator>, FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let rows = json
        .as_array()
        .ok_or_else(|| FeedError::new("Feodo indicators missing"))?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let ip = row["ip_address"].as_str()?;
            let family = row["malware"].as_str().unwrap_or("C2");
            let country = row["country"].as_str().unwrap_or("??");
            let asn = row["as_number"].as_u64().unwrap_or(0);
            let line = format!(
                "{} {} {} AS{}",
                sanitize(ip),
                sanitize(family),
                sanitize(country),
                asn
            );
            let point = crate::maps::country_position(country).map(|(lat, lon)| Point {
                lat,
                lon,
                label: line.clone(),
                value: asn as f64,
                ..Point::default()
            });
            Some(Indicator {
                line,
                point,
                family: sanitize(family),
                country: sanitize(country),
                online: row["status"].as_str() == Some("online"),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indicator_fixtures() {
        assert_eq!(
            parse_sans(r#"[{"rank":1,"source":"13.94.254.200","reports":319739,"targets":1}]"#)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            parse_feodo(
                r#"[{"ip_address":"1.2.3.4","malware":"Emotet","country":"US","as_number":14061}]"#
            )
            .unwrap()
            .len(),
            1
        );
        assert!(
            parse_feodo(r#"[{"ip_address":"1.2.3.4","country":"US"}]"#).unwrap()[0]
                .point
                .is_some()
        );
    }

    #[test]
    fn batch_geoip_merges_country_counts_and_centroid_points() {
        let rows = parse_geoip(
            r#"[
                {"query":"1.1.1.1","countryCode":"us","status":"success"},
                {"query":"2.2.2.2","countryCode":"US","status":"success"},
                {"query":"3.3.3.3","countryCode":"NL","status":"success"},
                {"query":"4.4.4.4","status":"fail"}
            ]"#,
        )
        .unwrap();
        assert_eq!(rows.len(), 3);
        let counts = count_geoip(rows);
        assert_eq!(counts["US"], 2);
        assert_eq!(counts["NL"], 1);
        let mut summary = Indicators::default();
        let mut snap = Snapshot::default();
        merge_country_counts(&mut summary, &mut snap, &counts);
        assert_eq!(summary.countries["US"], 2);
        assert_eq!(summary.countries["NL"], 1);
        assert_eq!(snap.points.len(), 2);
        assert!(
            snap.points
                .iter()
                .any(|point| point.label.contains("SANS US"))
        );
    }
}
