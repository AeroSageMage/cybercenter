use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::config::Config;
use crate::model::{Snapshot, sanitize};
use serde_json::Value;

#[derive(Clone, Debug)]
struct Quote {
    price: f64,
    change: f64,
    timestamp: u64,
    history: Vec<f64>,
}

pub(super) fn fetch(
    agent: &ureq::Agent,
    config: &Config,
    token: Option<&str>,
) -> Result<Acquired, FeedError> {
    collect(&config.symbols, |symbol| fetch_symbol(agent, symbol, token)).map(acquired)
}

fn collect(
    symbols: &[String],
    mut load: impl FnMut(&str) -> Result<Quote, FeedError>,
) -> Result<Snapshot, FeedError> {
    let mut snap = snapshot("stocks", "Yahoo Finance chart", 0);
    let mut successes = 0usize;
    let mut failure = None;
    for symbol in symbols.iter().take(8) {
        match load(symbol) {
            Ok(quote) => {
                successes += 1;
                add_quote(&mut snap, symbol, quote);
            }
            Err(error) => failure = Some(error),
        }
    }
    if successes == 0 {
        return Err(failure.unwrap_or_else(|| FeedError::new("no stock symbols configured")));
    }
    Ok(snap)
}

fn add_quote(snap: &mut Snapshot, symbol: &str, quote: Quote) {
    snap.observed = snap.observed.max(quote.timestamp);
    snap.lines.push(format!(
        "{:<8} {:>10.2} {:+6.2}%",
        sanitize(symbol),
        quote.price,
        quote.change
    ));
    snap.values.push(quote.price);
    snap.histories.insert(symbol.into(), quote.history);
}

fn fetch_symbol(
    agent: &ureq::Agent,
    symbol: &str,
    token: Option<&str>,
) -> Result<Quote, FeedError> {
    let yahoo = fetch_yahoo(agent, symbol);
    match (yahoo, token) {
        (Ok(mut quote), Some(token)) => {
            if let Ok((price, change, timestamp)) = fetch_finnhub(agent, symbol, token) {
                quote.overlay(price, change, timestamp);
            }
            Ok(quote)
        }
        (Ok(quote), None) => Ok(quote),
        (Err(yahoo_error), Some(token)) => fetch_finnhub(agent, symbol, token)
            .map(|(price, change, timestamp)| Quote {
                price,
                change,
                timestamp,
                history: vec![price],
            })
            .map_err(|finnhub_error| {
                FeedError::new(format!(
                    "Yahoo chart failed: {}; Finnhub quote failed: {}",
                    yahoo_error.message, finnhub_error.message
                ))
            }),
        (Err(error), None) => Err(error),
    }
}

impl Quote {
    fn overlay(&mut self, price: f64, change: f64, timestamp: u64) {
        self.price = price;
        self.change = change;
        if timestamp > 0 {
            self.timestamp = timestamp;
        }
        if self
            .history
            .last()
            .is_none_or(|last| (last - price).abs() > f64::EPSILON)
        {
            self.history.push(price);
        }
        trim_history(&mut self.history);
    }
}

fn fetch_yahoo(agent: &ureq::Agent, symbol: &str) -> Result<Quote, FeedError> {
    let url = format!(
        "https://query1.finance.yahoo.com/v8/finance/chart/{}?range=5d&interval=1h",
        encode(symbol)
    );
    let (raw, _, _) = get(agent, &url, 1024 * 1024)?;
    parse_chart(&raw)
}

fn fetch_finnhub(
    agent: &ureq::Agent,
    symbol: &str,
    token: &str,
) -> Result<(f64, f64, u64), FeedError> {
    let url = format!(
        "https://finnhub.io/api/v1/quote?symbol={}&token={}",
        encode(symbol),
        encode(token)
    );
    let (raw, _, _) = get(agent, &url, 16384)?;
    parse_quote(&raw)
}

fn parse_chart(raw: &str) -> Result<Quote, FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let result = json["chart"]["result"]
        .as_array()
        .and_then(|results| results.first())
        .ok_or_else(|| FeedError::new("Yahoo chart missing result"))?;
    let meta = &result["meta"];
    let timestamp = chart_timestamp(result, meta);
    let mut history = chart_closes(result);
    let last_close = history
        .last()
        .copied()
        .ok_or_else(|| FeedError::new("Yahoo chart missing closes"))?;
    let price = meta["regularMarketPrice"].as_f64().unwrap_or(last_close);
    if price <= 0.0 || !price.is_finite() {
        return Err(FeedError::new("Yahoo chart has no current price"));
    }
    if (last_close - price).abs() > f64::EPSILON {
        history.push(price);
    }
    trim_history(&mut history);
    let previous = chart_previous_close(meta, &history)?;
    Ok(Quote {
        price,
        change: (price - previous) / previous * 100.0,
        timestamp,
        history,
    })
}

fn chart_timestamp(result: &Value, meta: &Value) -> u64 {
    result["timestamp"]
        .as_array()
        .and_then(|times| times.last())
        .and_then(Value::as_u64)
        .or_else(|| meta["regularMarketTime"].as_u64())
        .unwrap_or(0)
}

fn chart_closes(result: &Value) -> Vec<f64> {
    result["indicators"]["quote"][0]["close"]
        .as_array()
        .map(|closes| {
            closes
                .iter()
                .filter_map(Value::as_f64)
                .filter(|price| price.is_finite() && *price > 0.0)
                .collect()
        })
        .unwrap_or_default()
}

fn chart_previous_close(meta: &Value, history: &[f64]) -> Result<f64, FeedError> {
    meta["chartPreviousClose"]
        .as_f64()
        .or_else(|| meta["previousClose"].as_f64())
        .or_else(|| history.first().copied())
        .filter(|value| *value > 0.0)
        .ok_or_else(|| FeedError::new("Yahoo chart missing previous close"))
}

fn trim_history(history: &mut Vec<f64>) {
    if history.len() > 96 {
        history.drain(..history.len() - 96);
    }
}

fn parse_quote(raw: &str) -> Result<(f64, f64, u64), FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let price = json["c"]
        .as_f64()
        .ok_or_else(|| FeedError::new("quote missing price"))?;
    if price <= 0.0 {
        return Err(FeedError::new("quote has no current price"));
    }
    Ok((
        price,
        json["dp"]
            .as_f64()
            .ok_or_else(|| FeedError::new("quote missing change"))?,
        json["t"].as_u64().unwrap_or(0),
    ))
}

fn encode(value: &str) -> String {
    value
        .bytes()
        .flat_map(|b| {
            if b.is_ascii_alphanumeric() || b".-_".contains(&b) {
                format!("{}", b as char)
            } else {
                format!("%{b:02X}")
            }
            .chars()
            .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quote(price: f64) -> Quote {
        Quote {
            price,
            change: 1.0,
            timestamp: 100,
            history: vec![price],
        }
    }

    #[test]
    fn quote_fixture() {
        assert_eq!(
            parse_quote(r#"{"c":42.5,"dp":-1.2,"t":1700000000}"#).unwrap(),
            (42.5, -1.2, 1700000000)
        );
        assert!(parse_quote("{}").is_err());
        assert!(parse_quote(r#"{"c":42.5}"#).is_err());
    }

    #[test]
    fn yahoo_chart_fixture_extracts_history_change_and_observation() {
        let raw = r#"{"chart":{"result":[{"meta":{"regularMarketPrice":110.0,"chartPreviousClose":100.0},"timestamp":[1000,2000,3000,4000],"indicators":{"quote":[{"close":[98.0,null,100.0,102.0]}]}}],"error":null}}"#;
        let quote = parse_chart(raw).unwrap();
        assert_eq!(quote.price, 110.0);
        assert_eq!(quote.change, 10.0);
        assert_eq!(quote.timestamp, 4000);
        assert_eq!(quote.history, vec![98.0, 100.0, 102.0, 110.0]);
        assert!(parse_chart(r#"{"chart":{"result":[],"error":null}}"#).is_err());
    }

    #[test]
    fn yahoo_chart_caps_intraday_history_at_96_points() {
        let closes: Vec<String> = (0..120).map(|n| (100 + n).to_string()).collect();
        let raw = format!(
            r#"{{"chart":{{"result":[{{"meta":{{"regularMarketPrice":119.0,"chartPreviousClose":100.0}},"timestamp":[1],"indicators":{{"quote":[{{"close":[{}]}}]}}}}]}}}}"#,
            closes.join(",")
        );
        let quote = parse_chart(&raw).unwrap();
        assert_eq!(quote.history.len(), 96);
        assert_eq!(quote.history[0], 125.0);
    }

    #[test]
    fn finnhub_overlays_realtime_price_without_discarding_yahoo_history() {
        let mut quote = Quote {
            price: 102.0,
            change: 2.0,
            timestamp: 4000,
            history: vec![98.0, 100.0, 102.0],
        };
        quote.overlay(105.0, 5.0, 5000);
        assert_eq!(quote.price, 105.0);
        assert_eq!(quote.change, 5.0);
        assert_eq!(quote.timestamp, 5000);
        assert_eq!(quote.history, vec![98.0, 100.0, 102.0, 105.0]);
    }

    #[test]
    fn watchlist_keeps_partial_successes_and_errors_only_when_empty() {
        let symbols = vec!["GOOD".to_string(), "BAD".to_string()];
        let snap = collect(&symbols, |symbol| {
            if symbol == "GOOD" {
                Ok(quote(42.0))
            } else {
                Err(FeedError::new("symbol failed"))
            }
        })
        .unwrap();
        assert_eq!(snap.lines.len(), 1);
        assert_eq!(snap.histories["GOOD"], vec![42.0]);
        let failure = collect(&symbols, |_| Err(FeedError::new("offline"))).unwrap_err();
        assert!(failure.message.contains("offline"));
    }
}
