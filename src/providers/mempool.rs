//! MEMPOOL QUARRY — Live keyless `mempool.space/api/v1` fee-strata projected blocks
//! & recommended fee estimator, with rich deterministic multi-block demo cassette.

use std::time::Duration;

#[derive(Clone, Debug)]
pub struct ProjectedBlock {
    pub index: usize,
    pub tx_count: u32,
    pub vbytes: u32,
    pub median_fee: f32,
    pub min_fee: f32,
    pub max_fee: f32,
    /// 6 strata fractions `[low..high]` summing roughly to 1.0 for hydraulic press slicing.
    pub strata: [f32; 6],
}

#[derive(Clone, Debug)]
pub struct MempoolSnapshot {
    pub live: bool,
    pub tip_height: u64,
    pub fastest_sat: u32,
    pub half_hour_sat: u32,
    pub hour_sat: u32,
    pub blocks: Vec<ProjectedBlock>,
}

pub fn fetch_live(agent: &ureq::Agent) -> MempoolSnapshot {
    let mut base = demo_mempool();
    let Ok(mut r_blocks) = agent
        .get("https://mempool.space/api/v1/fees/mempool-blocks")
        .config()
        .timeout_global(Some(Duration::from_secs(7)))
        .build()
        .call()
    else {
        return base;
    };
    let Ok(val) = r_blocks.body_mut().read_json::<serde_json::Value>() else {
        return base;
    };
    if let Some(blocks) = parse_mempool_blocks(&val) {
        base.live = true;
        base.blocks = blocks;
    }
    if let Ok(mut r_rec) = agent
        .get("https://mempool.space/api/v1/fees/recommended")
        .config()
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .call()
        && let Ok(rec) = r_rec.body_mut().read_json::<serde_json::Value>()
    {
        base.fastest_sat = rec["fastestFee"]
            .as_u64()
            .unwrap_or(base.fastest_sat as u64) as u32;
        base.half_hour_sat = rec["halfHourFee"]
            .as_u64()
            .unwrap_or(base.half_hour_sat as u64) as u32;
        base.hour_sat = rec["hourFee"].as_u64().unwrap_or(base.hour_sat as u64) as u32;
    }
    if let Ok(mut r_tip) = agent
        .get("https://mempool.space/api/blocks/tip/height")
        .config()
        .timeout_global(Some(Duration::from_secs(4)))
        .build()
        .call()
        && let Ok(txt) = r_tip.body_mut().read_to_string()
        && let Ok(h) = txt.trim().parse::<u64>()
    {
        base.tip_height = h;
    }
    base
}

pub fn parse_mempool_blocks(val: &serde_json::Value) -> Option<Vec<ProjectedBlock>> {
    let arr = val.as_array()?;
    let mut out = Vec::new();
    for (idx, b) in arr.iter().take(7).enumerate() {
        let fees: Vec<f32> = b["feeRange"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_f64().map(|f| f as f32))
                    .collect()
            })
            .unwrap_or_default();
        let min_fee = fees.first().copied().unwrap_or(1.0);
        let max_fee = fees.last().copied().unwrap_or(min_fee + 2.0);
        let median_fee = b["medianFee"].as_f64().unwrap_or(f64::from(min_fee)) as f32;
        out.push(ProjectedBlock {
            index: idx,
            tx_count: b["nTx"].as_u64().unwrap_or(0) as u32,
            vbytes: b["blockVSize"].as_f64().unwrap_or(0.0) as u32,
            median_fee,
            min_fee,
            max_fee,
            strata: synthesize_strata(min_fee, median_fee, max_fee),
        });
    }
    (!out.is_empty()).then_some(out)
}

fn synthesize_strata(min_f: f32, med_f: f32, max_f: f32) -> [f32; 6] {
    let span = (max_f - min_f).max(1.0);
    let mid = ((med_f - min_f) / span).clamp(0.15, 0.85);
    [
        0.10 + (1.0 - mid) * 0.14,
        0.16 + (1.0 - mid) * 0.10,
        0.22,
        0.20,
        0.14 + mid * 0.10,
        0.08 + mid * 0.12,
    ]
}

pub fn demo_mempool() -> MempoolSnapshot {
    let rows = [
        (0, 3420, 998_400, 48.5, 34.0, 142.0),
        (1, 2980, 996_100, 29.2, 22.0, 34.0),
        (2, 2610, 992_000, 19.4, 15.0, 22.0),
        (3, 2410, 989_500, 13.8, 10.5, 15.0),
        (4, 2190, 974_200, 9.6, 7.2, 10.5),
        (5, 1940, 891_000, 6.4, 4.8, 7.2),
        (6, 1510, 612_000, 3.1, 1.5, 4.8),
    ];
    let blocks = rows
        .into_iter()
        .map(
            |(index, tx_count, vbytes, median_fee, min_fee, max_fee)| ProjectedBlock {
                index,
                tx_count,
                vbytes,
                median_fee,
                min_fee,
                max_fee,
                strata: synthesize_strata(min_fee, median_fee, max_fee),
            },
        )
        .collect();
    MempoolSnapshot {
        live: false,
        tip_height: 894_218,
        fastest_sat: 48,
        half_hour_sat: 29,
        hour_sat: 19,
        blocks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mempool_blocks_array() {
        let j = serde_json::json!([
            {"nTx": 3100, "blockVSize": 995000.0, "medianFee": 31.4, "feeRange": [20.0, 31.4, 88.0]}
        ]);
        let blocks = parse_mempool_blocks(&j).unwrap();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].tx_count, 3100);
        assert!((blocks[0].median_fee - 31.4).abs() < 0.01);
    }
}
