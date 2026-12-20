use super::{Acquired, FeedError, acquired, get, post, snapshot};
use crate::model::{Indicators, Point, ReportedSource, Snapshot, ThreatIp, ThreatReport, sanitize};
use serde_json::Value;
use std::{borrow::Cow, collections::BTreeMap};

const NETAPI_CSV_URL: &str =
    "https://netapi.com/api2/?method=compromised&dataset_type=ip&format=csv";
const NETAPI_LIMIT: usize = 12 * 1024 * 1024;
const PER_COUNTRY_CAP: usize = 24;
const TOTAL_RECORD_CAP: usize = 640;

struct Indicator {
    line: String,
    point: Option<Point>,
    family: String,
    country: String,
    online: bool,
}

struct CsvCols {
    ip: usize,
    first_seen: Option<usize>,
    last_seen: Option<usize>,
    category: Option<usize>,
    top_threat: Option<usize>,
    threats: Option<usize>,
    country: Option<usize>,
    asn: Option<usize>,
    as_name: Option<usize>,
    sensors: Option<usize>,
}

struct NetApiBatch {
    total: usize,
    families: BTreeMap<String, usize>,
    countries: BTreeMap<String, usize>,
    categories: BTreeMap<String, usize>,
    records: Vec<ThreatIp>,
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    let sans = get(
        agent,
        "https://isc.sans.edu/api/topips/records/100?json",
        512 * 1024,
    )
    .and_then(|(raw, _, _)| parse_sans(&raw));
    let netapi =
        get(agent, NETAPI_CSV_URL, NETAPI_LIMIT).and_then(|(raw, _, _)| parse_netapi(&raw));
    let feodo = if netapi.is_ok() {
        Err(FeedError::new("skipped"))
    } else {
        get(
            agent,
            "https://feodotracker.abuse.ch/downloads/ipblocklist.json",
            2 * 1024 * 1024,
        )
        .and_then(|(raw, _, _)| parse_feodo(&raw))
    };
    assemble_threats(agent, sans, netapi, feodo)
}

fn assemble_threats(
    agent: &ureq::Agent,
    sans: Result<Vec<ReportedSource>, FeedError>,
    netapi: Result<NetApiBatch, FeedError>,
    feodo: Result<Vec<Indicator>, FeedError>,
) -> Result<Acquired, FeedError> {
    let (sources, netapi, feodo) = match (sans, netapi, feodo) {
        (Err(error), Err(_), Err(_)) => return Err(error),
        (sans, netapi, feodo) => (sans.ok(), netapi.ok(), feodo.ok()),
    };
    let label = source_label(sources.is_some(), netapi.is_some(), feodo.is_some());
    let mut snap = snapshot("threats", label, crate::model::now());
    let mut summary = Indicators::default();
    let mut have_indicators = false;
    if let Some(batch) = netapi {
        add_netapi(&mut summary, &mut snap, batch);
        have_indicators = true;
    }
    if let Some(sources) = &sources {
        add_sans_lines(&mut snap, sources);
        if !have_indicators && let Some(counts) = geoip_countries(agent, sources) {
            merge_country_counts(&mut summary, &mut snap, &counts);
            have_indicators = true;
        }
    }
    if let Some(items) = feodo {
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

fn source_label(has_sans: bool, has_netapi: bool, has_feodo: bool) -> &'static str {
    match (has_sans, has_netapi, has_feodo) {
        (true, true, _) => "SANS ISC / NetAPI (CC BY 4.0)",
        (false, true, _) => "NetAPI Compromised IPs (CC BY 4.0)",
        (true, false, true) => "SANS ISC / Feodo Tracker",
        (false, false, true) => "Feodo Tracker",
        _ => "SANS ISC",
    }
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

fn add_netapi(summary: &mut Indicators, snap: &mut Snapshot, batch: NetApiBatch) {
    summary.total = batch.total;
    summary.online = batch.total;
    summary.families = batch.families;
    summary.countries = batch.countries;
    summary.categories = batch.categories;
    snap.lines.push(format!(
        "NETAPI COMPROMISED {:>6} IPS / {} COUNTRIES",
        batch.total,
        summary.countries.len()
    ));
    for rec in batch.records.iter().take(6) {
        snap.lines.push(format!(
            "{} {} {} AS{}",
            rec.ip, rec.top_threat, rec.country, rec.asn
        ));
    }
    add_country_points(snap, &summary.countries);
    summary.records = batch.records;
}

fn add_country_points(snap: &mut Snapshot, countries: &BTreeMap<String, usize>) {
    let mut ranked: Vec<_> = countries.iter().collect();
    ranked.sort_by_key(|(code, count)| (std::cmp::Reverse(**count), *code));
    for (country, count) in ranked.into_iter().take(100) {
        if let Some((lat, lon)) = crate::maps::country_position(country) {
            snap.points.push(Point {
                lat,
                lon,
                label: format!("NETAPI {country} {count} ATTACKING IPS"),
                value: *count as f64,
                ..Point::default()
            });
        }
    }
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

fn parse_netapi(raw: &str) -> Result<NetApiBatch, FeedError> {
    let mut lines = raw.lines().filter(|line| !line.trim().is_empty());
    let header = lines
        .next()
        .ok_or_else(|| FeedError::new("NetAPI CSV missing header"))?;
    let cols = parse_csv_header(header)?;
    let mut batch = NetApiBatch {
        total: 0,
        families: BTreeMap::new(),
        countries: BTreeMap::new(),
        categories: BTreeMap::new(),
        records: Vec::new(),
    };
    let mut buckets = Buckets::new();
    let mut fields = Vec::with_capacity(12);
    for (row_idx, line) in lines.enumerate() {
        split_csv_row(line, &mut fields);
        let Some(rec) = scan_row(&fields, &cols) else {
            continue;
        };
        accumulate_netapi_row(&mut batch, &mut buckets, &rec, row_idx as u64, line);
    }
    if batch.total == 0 {
        return Err(FeedError::new("NetAPI CSV contained no valid IP rows"));
    }
    batch.records = select_stratified_records(&batch.countries, buckets, &cols);
    Ok(batch)
}

fn parse_csv_header(header: &str) -> Result<CsvCols, FeedError> {
    let mut cols = Vec::with_capacity(12);
    split_csv_row(header.trim_start_matches('\u{feff}'), &mut cols);
    let find = |name: &str| {
        cols.iter()
            .position(|c| c.trim().eq_ignore_ascii_case(name))
    };
    let ip = find("ip").ok_or_else(|| FeedError::new("NetAPI CSV missing ip column"))?;
    Ok(CsvCols {
        ip,
        first_seen: find("first_seen"),
        last_seen: find("last_seen"),
        category: find("category"),
        top_threat: find("top_threat"),
        threats: find("threats"),
        country: find("country"),
        asn: find("asn"),
        as_name: find("as_name"),
        sensors: find("sensors"),
    })
}

fn split_csv_row<'a>(line: &'a str, out: &mut Vec<Cow<'a, str>>) {
    out.clear();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i <= bytes.len() {
        if i == bytes.len() {
            out.push(Cow::Borrowed(""));
            break;
        }
        let (field, next) = if bytes[i] == b'"' {
            read_quoted_field(line, i + 1)
        } else {
            read_plain_field(line, i)
        };
        out.push(field);
        if next >= bytes.len() {
            break;
        }
        i = next + 1;
    }
}

fn read_plain_field(line: &str, start: usize) -> (Cow<'_, str>, usize) {
    let end = line[start..]
        .find(',')
        .map_or(line.len(), |pos| start + pos);
    (Cow::Borrowed(&line[start..end]), end)
}

fn read_quoted_field(line: &str, start: usize) -> (Cow<'_, str>, usize) {
    let mut cursor = start;
    let mut end = line.len();
    while let Some(pos) = line[cursor..].find('"') {
        let quote = cursor + pos;
        if line.as_bytes().get(quote + 1) != Some(&b'"') {
            end = quote;
            break;
        }
        cursor = quote + 2;
    }
    let raw = &line[start..end];
    let field = if cursor == start {
        Cow::Borrowed(raw)
    } else {
        Cow::Owned(raw.replace("\"\"", "\""))
    };
    let next = line[end..].find(',').map_or(line.len(), |rel| end + rel);
    (field, next)
}

// Keep the same control filtering and length cap as model::sanitize.
fn clean(raw: &str) -> Cow<'_, str> {
    if raw.len() <= 240 && !raw.chars().any(char::is_control) {
        Cow::Borrowed(raw)
    } else {
        Cow::Owned(sanitize(raw))
    }
}

struct NetRow<'a> {
    ip: Cow<'a, str>,
    country: [u8; 2],
    category: Cow<'a, str>,
    top_threat: Cow<'a, str>,
    threats: &'a str,
    asn: u64,
    sensors: u32,
    as_name: &'a str,
    first_seen: &'a str,
    last_seen: &'a str,
}

fn scan_row<'a>(fields: &'a [Cow<'_, str>], cols: &CsvCols) -> Option<NetRow<'a>> {
    let field = |idx: Option<usize>| idx.and_then(|i| fields.get(i)).map_or("", |s| s.trim());
    let ip = clean(field(Some(cols.ip)));
    if !ip.contains('.') {
        return None;
    }
    let mut category = clean(field(cols.category));
    if category.is_empty() {
        category = Cow::Borrowed("B");
    } else if category.bytes().any(|b| b.is_ascii_lowercase()) {
        category.to_mut().make_ascii_uppercase();
    }
    let mut top_threat = clean(field(cols.top_threat));
    if top_threat.is_empty() {
        top_threat = Cow::Borrowed("probe");
    }
    Some(NetRow {
        ip,
        country: country_code(field(cols.country)),
        category,
        top_threat,
        threats: field(cols.threats),
        asn: field(cols.asn).parse().unwrap_or(0),
        sensors: field(cols.sensors).parse::<u32>().unwrap_or(1).max(1),
        as_name: field(cols.as_name),
        first_seen: field(cols.first_seen),
        last_seen: field(cols.last_seen),
    })
}

fn country_code(raw: &str) -> [u8; 2] {
    match raw.as_bytes() {
        [a, b] if a.is_ascii_alphabetic() && b.is_ascii_alphabetic() => {
            [a.to_ascii_uppercase(), b.to_ascii_uppercase()]
        }
        _ => *b"??",
    }
}

impl NetRow<'_> {
    fn country(&self) -> &str {
        std::str::from_utf8(&self.country).expect("ASCII country code")
    }

    fn into_record(self) -> ThreatIp {
        ThreatIp {
            country: self.country().into(),
            ip: self.ip.into_owned(),
            category: self.category.into_owned(),
            threats: parse_threat_list(self.threats, &self.top_threat),
            top_threat: self.top_threat.into_owned(),
            asn: self.asn,
            sensors: self.sensors,
            as_name: sanitize(self.as_name),
            first_seen: sanitize(self.first_seen),
            last_seen: sanitize(self.last_seen),
        }
    }
}

fn parse_threat_list(raw: &str, fallback: &str) -> Vec<String> {
    let mut list: Vec<String> = raw
        .split('|')
        .map(|part| sanitize(part.trim()))
        .filter(|part| !part.is_empty())
        .take(6)
        .collect();
    if list.is_empty() {
        list.push(fallback.to_string());
    }
    list
}

// Store only the score and a slice of the source CSV until both caps apply.
type Buckets<'a> = BTreeMap<[u8; 2], Vec<(u64, &'a str)>>;

fn tally(counts: &mut BTreeMap<String, usize>, key: &str) {
    if let Some(count) = counts.get_mut(key) {
        *count += 1;
    } else {
        counts.insert(key.into(), 1);
    }
}

fn accumulate_netapi_row<'a>(
    batch: &mut NetApiBatch,
    buckets: &mut Buckets<'a>,
    rec: &NetRow<'_>,
    row_idx: u64,
    line: &'a str,
) {
    batch.total += 1;
    tally(&mut batch.families, &rec.top_threat);
    tally(&mut batch.categories, &rec.category);
    if rec.country == *b"??" {
        return;
    }
    tally(&mut batch.countries, rec.country());
    let slot = buckets.entry(rec.country).or_default();
    insert_top_record(slot, record_priority(rec, row_idx), line);
}

fn record_priority(rec: &NetRow<'_>, row_idx: u64) -> u64 {
    let cat_w: u64 = match rec.category.as_ref() {
        "A" => 5,
        "C" => 4,
        "B" => 2,
        _ => 1,
    };
    let count = rec
        .threats
        .split('|')
        .filter(|part| part.trim().chars().any(|c| !c.is_control()))
        .take(6)
        .count();
    let multi = count.max(1) as u64 * 3;
    let sensor_w = u64::from(rec.sensors.min(64)) * 2;
    let mix = crate::opsec::sim::mix64(row_idx ^ rec.asn.wrapping_mul(0x9e37_79b9));
    ((cat_w + multi + sensor_w) << 40) | (mix & 0x00ff_ffff_ffff)
}

fn insert_top_record<'a>(slot: &mut Vec<(u64, &'a str)>, score: u64, rec: &'a str) {
    if slot.len() < PER_COUNTRY_CAP {
        slot.push((score, rec));
        return;
    }
    let Some((min_i, &(min_s, _))) = slot.iter().enumerate().min_by_key(|(_, (s, _))| *s) else {
        return;
    };
    if score > min_s {
        slot[min_i] = (score, rec);
    }
}

fn select_stratified_records(
    countries: &BTreeMap<String, usize>,
    mut buckets: Buckets<'_>,
    cols: &CsvCols,
) -> Vec<ThreatIp> {
    let mut ranked: Vec<_> = countries.iter().collect();
    ranked.sort_by_key(|(code, count)| (std::cmp::Reverse(**count), *code));
    let mut out = Vec::with_capacity(TOTAL_RECORD_CAP);
    let mut fields = Vec::with_capacity(12);
    for (code, _) in ranked {
        let Some(mut entries) = buckets.remove(code.as_bytes()) else {
            continue;
        };
        entries.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        for (_, line) in entries {
            if out.len() >= TOTAL_RECORD_CAP {
                return out;
            }
            split_csv_row(line, &mut fields);
            if let Some(row) = scan_row(&fields, cols) {
                out.push(row.into_record());
            }
        }
    }
    out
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
    fn parse_netapi_csv_handles_quotes_pipes_and_counts() {
        let csv = concat!(
            "ip,first_seen,last_seen,category,top_threat,threats,country,asn,as_name,sensors\n",
            "1.0.194.20,2026-11-04T19:39:50Z,2026-12-13T16:17:27Z,C,ms17-010-exploit,ms17-010-exploit,TH,23969,\"TOT-NET, Public Co.\",2\n",
            "1.117.24.10,2026-12-02T07:42:10Z,2026-12-14T10:08:33Z,B,shell-recon,ssh-bruteforce|shell-recon,cn,45090,\"TENCENT \"\"CLOUD\"\" AP\",4\n",
            "badrow\n",
            "45.142.120.19,2026-12-10T01:00:00Z,2026-12-15T06:00:00Z,A,router-rce,router-rce|vpn-bruteforce,US,14061,DigitalOcean,7\n"
        );
        let batch = parse_netapi(csv).unwrap();
        assert_eq!(batch.total, 3);
        assert_eq!(batch.countries["TH"], 1);
        assert_eq!(batch.countries["CN"], 1);
        assert_eq!(batch.countries["US"], 1);
        assert_eq!(batch.categories["A"], 1);
        assert_eq!(batch.categories["B"], 1);
        assert_eq!(batch.categories["C"], 1);
        assert_eq!(batch.families["router-rce"], 1);
        assert_eq!(batch.records.len(), 3);
        let th = batch.records.iter().find(|r| r.ip == "1.0.194.20").unwrap();
        assert_eq!(th.as_name, "TOT-NET, Public Co.");
        let cn = batch
            .records
            .iter()
            .find(|r| r.ip == "1.117.24.10")
            .unwrap();
        assert_eq!(cn.country, "CN");
        assert_eq!(cn.as_name, "TENCENT \"CLOUD\" AP");
        assert_eq!(cn.threats, vec!["ssh-bruteforce", "shell-recon"]);
    }

    #[test]
    fn counts_all_rows_and_materializes_only_highest_scores() {
        let mut csv = String::from("ip,country,category,sensors,threats\n");
        csv.push_str(&"1.1.1.1,us,b,1,\n".repeat(PER_COUNTRY_CAP));
        csv.push_str("2.2.2.2,US,A,64,a|b|c\n3.3.3.3,?,,,\n");
        let batch = parse_netapi(&csv).unwrap();
        assert_eq!(batch.total, PER_COUNTRY_CAP + 2);
        assert_eq!(batch.categories["B"], PER_COUNTRY_CAP + 1);
        assert_eq!(batch.countries["US"], PER_COUNTRY_CAP + 1);
        assert_eq!(batch.records.len(), PER_COUNTRY_CAP);
        assert_eq!(batch.records[0].ip, "2.2.2.2");
        assert_eq!(batch.records[1].threats, ["probe"]);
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
