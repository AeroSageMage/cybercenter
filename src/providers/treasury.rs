//! U.S. Treasury daily par yield curve reference observations.
use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::model::{TreasuryCurve, TreasuryYield, now};
use roxmltree::{Document, ParsingOptions};
use sgp4::chrono::{DateTime, Datelike, NaiveDate};

const URL: &str =
    "https://home.treasury.gov/resource-center/data-chart-center/interest-rates/pages/xml";
const ATOM: &str = "http://www.w3.org/2005/Atom";
const META: &str = "http://schemas.microsoft.com/ado/2007/08/dataservices/metadata";
const DATA: &str = "http://schemas.microsoft.com/ado/2007/08/dataservices";
const COLUMNS: [&str; 7] = [
    "BC_3MONTH",
    "BC_6MONTH",
    "BC_1YEAR",
    "BC_2YEAR",
    "BC_5YEAR",
    "BC_10YEAR",
    "BC_30YEAR",
];

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    let today = DateTime::from_timestamp(now() as i64, 0)
        .ok_or_else(|| FeedError::new("Invalid clock"))?
        .date_naive();
    fetch_from(agent, URL, today)
}

fn fetch_from(agent: &ureq::Agent, base: &str, today: NaiveDate) -> Result<Acquired, FeedError> {
    let for_month = |month: NaiveDate| {
        let month = month.format("%Y%m");
        let url =
            format!("{base}?data=daily_treasury_yield_curve&field_tdr_date_value_month={month}");
        let (body, _, _) = get(agent, &url, 128 * 1024)?;
        parse(&body, today)
    };
    let mut rows = for_month(today)?;
    let mut retry = None;
    if rows.len() < 2
        && let Some(prior) =
            NaiveDate::from_ymd_opt(today.year(), today.month(), 1).and_then(|d| d.pred_opt())
    {
        match for_month(prior) {
            Ok(more) => rows.extend(more),
            Err(err) if rows.is_empty() => return Err(err),
            Err(err) => retry = err.retry_after,
        }
    }
    rows.sort_by(|a, b| b.date.cmp(&a.date));
    rows.dedup_by(|a, b| a.date == b.date);
    let mut rows = rows.into_iter();
    let latest = rows
        .next()
        .ok_or_else(|| FeedError::new("No recent Treasury curve observations"))?;
    let mut snap = snapshot("treasury", "U.S. Treasury daily par yield curve", 0);
    snap.lines.push(format!("Reference date {}", latest.date));
    snap.treasury = Some(std::sync::Arc::new(TreasuryCurve {
        latest,
        prior: rows.next(),
    }));
    Ok(acquired(snap).respecting_retry_after(retry))
}

fn parse(xml: &str, today: NaiveDate) -> Result<Vec<TreasuryYield>, FeedError> {
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: 15_000,
        ..Default::default()
    };
    let doc = Document::parse_with_options(xml, options)
        .map_err(|_| FeedError::new("Invalid Treasury XML response"))?;
    let feed = doc.root_element();
    if !feed.has_tag_name((ATOM, "feed")) {
        return Err(FeedError::new("Unexpected Treasury XML feed"));
    }
    let mut result = Vec::new();
    for entry in feed
        .children()
        .filter(|n| n.has_tag_name((ATOM, "entry")))
        .take(60)
    {
        let Some(p) = entry
            .children()
            .find(|n| n.has_tag_name((ATOM, "content")))
            .and_then(|content| {
                content
                    .children()
                    .find(|n| n.has_tag_name((META, "properties")))
            })
        else {
            continue;
        };
        let value = |key: &str| {
            p.children()
                .find(|n| n.has_tag_name((DATA, key)))
                .filter(|n| n.attribute((META, "null")) != Some("true"))
                .and_then(|n| n.text())
        };
        let date = value("NEW_DATE")
            .and_then(|s| s.split('T').next())
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
        let Some(date) = date.filter(|d| *d <= today) else {
            continue;
        };
        let basis_points = COLUMNS.map(|key| {
            value(key)
                .and_then(|s| s.trim().parse::<f64>().ok())
                .filter(|x| (-5.0..=50.0).contains(x))
                .map(|v| (v * 100.0).round() as i16)
        });
        if basis_points.iter().any(Option::is_some) {
            result.push(TreasuryYield {
                date: date.to_string(),
                basis_points,
            });
        }
    }
    result.sort_by(|a, b| b.date.cmp(&a.date));
    result.dedup_by(|a, b| a.date == b.date);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_matching_maturities_and_preserves_unknown_values() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom" xmlns:m="http://schemas.microsoft.com/ado/2007/08/dataservices/metadata" xmlns:d="http://schemas.microsoft.com/ado/2007/08/dataservices">
        <entry><content><m:properties><d:NEW_DATE>2026-12-15T00:00:00</d:NEW_DATE><d:BC_3MONTH>4.32</d:BC_3MONTH><d:BC_2YEAR>4.55</d:BC_2YEAR><d:BC_10YEAR m:null="true">9.99</d:BC_10YEAR><d:BC_30YEARDISPLAY>6.00</d:BC_30YEARDISPLAY></m:properties></content></entry></feed>"#;
        let rows = parse(xml, NaiveDate::from_ymd_opt(2026, 12, 16).unwrap()).unwrap();
        assert_eq!(
            rows[0].basis_points,
            [Some(432), None, None, Some(455), None, None, None]
        );
        assert!(
            parse(
                "<!DOCTYPE feed><feed/>",
                NaiveDate::from_ymd_opt(2026, 12, 16).unwrap()
            )
            .is_err()
        );
    }
    #[test]
    fn month_boundary_looks_back_for_previous_report_not_calendar_yesterday() {
        use crate::providers::tests::accept_deadline;
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            time::Duration,
        };

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for (month, date, yield_pct) in [
                ("202701", "2027-01-04", "4.41"),
                ("202612", "2026-12-31", "4.38"),
            ] {
                let mut stream =
                    accept_deadline(listener.try_clone().unwrap()).expect("month request");
                let mut first_line = String::new();
                BufReader::new(&mut stream)
                    .read_line(&mut first_line)
                    .unwrap();
                assert!(first_line.contains(&format!("field_tdr_date_value_month={month}")));
                let body = format!(
                    r#"<feed xmlns="http://www.w3.org/2005/Atom" xmlns:m="http://schemas.microsoft.com/ado/2007/08/dataservices/metadata" xmlns:d="http://schemas.microsoft.com/ado/2007/08/dataservices">
                <entry><content><m:properties><d:NEW_DATE>{date}T00:00:00</d:NEW_DATE><d:BC_10YEAR>{yield_pct}</d:BC_10YEAR></m:properties></content></entry></feed>"#
                );
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        let result =
            fetch_from(&agent, &base, NaiveDate::from_ymd_opt(2027, 1, 4).unwrap()).unwrap();
        let report = result.snapshot.treasury.unwrap();
        assert_eq!(report.latest.date, "2027-01-04");
        assert_eq!(report.latest.basis_points[5], Some(441));
        assert_eq!(report.prior.as_ref().unwrap().date, "2026-12-31");
        assert_eq!(report.prior.as_ref().unwrap().basis_points[5], Some(438));
        server.join().unwrap();
    }
}
