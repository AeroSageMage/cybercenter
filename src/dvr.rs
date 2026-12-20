//! BLACK BOX — Chrono-DVR time-machine ring buffer behind `SnapshotLookup`.
//! Records changed `Arc<Snapshot>` generations in RAM under a strict byte ceiling,
//! captures `World Pulse` alarm bookmarks, and exports opt-in compressed `.ccr` reels.

use crate::model::{Snapshot, SnapshotLookup};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, Read, Write},
    sync::Arc,
};

pub const DEFAULT_BYTE_CAP: usize = 32 * 1024 * 1024;
const MAX_BOOKMARKS: usize = 256;
const CCR_MAGIC: &[u8; 4] = b"CCR1";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DvrMode {
    #[default]
    Live,
    Scrub {
        cursor: u64,
    },
    Play {
        cursor: u64,
        speed: u8,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DvrBookmark {
    pub ts: u64,
    pub severity: u8,
    pub label: String,
}

#[derive(Clone)]
struct DvrEntry {
    ts: u64,
    fetched: u64,
    bytes: usize,
    snap: Arc<Snapshot>,
}

pub struct DvrStore {
    tracks: BTreeMap<String, VecDeque<DvrEntry>>,
    bookmarks: VecDeque<DvrBookmark>,
    bytes_used: usize,
    byte_cap: usize,
    mode: DvrMode,
    play_accum_ms: u32,
    materialized_cursor: Option<u64>,
    cursor_map: BTreeMap<String, Snapshot>,
}

impl Default for DvrStore {
    fn default() -> Self {
        Self::new(DEFAULT_BYTE_CAP)
    }
}

impl DvrStore {
    pub fn new(byte_cap: usize) -> Self {
        Self {
            tracks: BTreeMap::new(),
            bookmarks: VecDeque::new(),
            bytes_used: 0,
            byte_cap: byte_cap.max(64 * 1024),
            mode: DvrMode::Live,
            play_accum_ms: 0,
            materialized_cursor: None,
            cursor_map: BTreeMap::new(),
        }
    }

    pub fn mode(&self) -> DvrMode {
        self.mode
    }

    pub fn is_replaying(&self) -> bool {
        !matches!(self.mode, DvrMode::Live)
    }

    pub fn cursor(&self) -> Option<u64> {
        match self.mode {
            DvrMode::Live => None,
            DvrMode::Scrub { cursor } | DvrMode::Play { cursor, .. } => Some(cursor),
        }
    }

    pub fn bytes_used(&self) -> usize {
        self.bytes_used
    }

    pub fn byte_cap(&self) -> usize {
        self.byte_cap
    }

    pub fn bookmarks(&self) -> &VecDeque<DvrBookmark> {
        &self.bookmarks
    }

    pub fn total_frames(&self) -> usize {
        self.tracks.values().map(VecDeque::len).sum()
    }

    pub fn range(&self) -> Option<(u64, u64)> {
        let mut lo = u64::MAX;
        let mut hi = 0u64;
        for q in self.tracks.values() {
            if let Some(first) = q.front() {
                lo = lo.min(first.ts);
            }
            if let Some(last) = q.back() {
                hi = hi.max(last.ts);
            }
        }
        (lo <= hi && lo != u64::MAX).then_some((lo, hi))
    }

    /// Records a snapshot if it represents a new generation for its source key.
    pub fn record(&mut self, ts: u64, snap: &Snapshot) {
        if snap.id.is_empty() {
            return;
        }
        if let Some(q) = self.tracks.get(&snap.id)
            && let Some(last) = q.back()
            && is_duplicate(last, ts, snap)
        {
            return;
        }
        let bytes = estimate_snapshot_bytes(snap);
        let entry = DvrEntry {
            ts,
            fetched: snap.fetched,
            bytes,
            snap: Arc::new(snap.clone()),
        };
        self.tracks
            .entry(snap.id.clone())
            .or_default()
            .push_back(entry);
        self.bytes_used = self.bytes_used.saturating_add(bytes);
        self.evict_over_cap();
    }

    pub fn record_bookmark(&mut self, ts: u64, severity: u8, label: impl Into<String>) {
        if severity == 0 {
            return;
        }
        let label = label.into();
        if self
            .bookmarks
            .back()
            .is_some_and(|b| b.label == label && ts.saturating_sub(b.ts) < 15)
        {
            return;
        }
        self.bookmarks.push_back(DvrBookmark {
            ts,
            severity,
            label,
        });
        while self.bookmarks.len() > MAX_BOOKMARKS {
            self.bookmarks.pop_front();
        }
    }

    pub fn enter_scrub(&mut self, fallback_ts: u64) {
        let cursor = self.range().map_or(fallback_ts, |(_, hi)| hi);
        self.mode = DvrMode::Scrub { cursor };
        self.play_accum_ms = 0;
        self.materialize(cursor);
    }

    pub fn return_live(&mut self) {
        self.mode = DvrMode::Live;
        self.play_accum_ms = 0;
        self.cursor_map.clear();
        self.materialized_cursor = None;
    }

    pub fn step(&mut self, delta_secs: i64, fallback_ts: u64) {
        let (lo, hi) = self.range().unwrap_or((fallback_ts, fallback_ts));
        let base = self.cursor().unwrap_or(hi);
        let next = if delta_secs < 0 {
            base.saturating_sub(delta_secs.unsigned_abs()).max(lo)
        } else {
            base.saturating_add(delta_secs as u64).min(hi)
        };
        if next >= hi && delta_secs > 0 {
            self.return_live();
            return;
        }
        self.mode = DvrMode::Scrub { cursor: next };
        self.materialize(next);
    }

    pub fn toggle_play(&mut self, fallback_ts: u64) {
        match self.mode {
            DvrMode::Live => self.enter_scrub(fallback_ts),
            DvrMode::Scrub { cursor } => {
                self.mode = DvrMode::Play { cursor, speed: 4 };
                self.play_accum_ms = 0;
            }
            DvrMode::Play { cursor, .. } => {
                self.mode = DvrMode::Scrub { cursor };
            }
        }
    }

    pub fn cycle_speed(&mut self) {
        if let DvrMode::Play { cursor, speed } = self.mode {
            let next = match speed {
                1 => 2,
                2 => 4,
                4 => 8,
                _ => 1,
            };
            self.mode = DvrMode::Play {
                cursor,
                speed: next,
            };
        }
    }

    pub fn advance_play(&mut self, dt_ms: u32) -> bool {
        let DvrMode::Play { cursor, speed } = self.mode else {
            return false;
        };
        self.play_accum_ms = self
            .play_accum_ms
            .saturating_add(dt_ms.saturating_mul(u32::from(speed)));
        let step_secs = u64::from(self.play_accum_ms / 1000);
        if step_secs == 0 {
            return false;
        }
        self.play_accum_ms %= 1000;
        let hi = self.range().map_or(cursor, |(_, h)| h);
        let next = cursor.saturating_add(step_secs);
        if next >= hi {
            self.return_live();
        } else {
            self.mode = DvrMode::Play {
                cursor: next,
                speed,
            };
            self.materialize(next);
        }
        true
    }

    pub fn active_sources(&self) -> Option<&BTreeMap<String, Snapshot>> {
        self.is_replaying().then_some(&self.cursor_map)
    }

    pub fn clear(&mut self) {
        self.tracks.clear();
        self.bookmarks.clear();
        self.bytes_used = 0;
        self.return_live();
    }

    fn materialize(&mut self, cursor: u64) {
        if self.materialized_cursor == Some(cursor) {
            return;
        }
        self.cursor_map.clear();
        for (key, q) in &self.tracks {
            if let Some(entry) = lookup_at(q, cursor) {
                self.cursor_map.insert(key.clone(), (*entry.snap).clone());
            }
        }
        self.materialized_cursor = Some(cursor);
    }

    fn evict_over_cap(&mut self) {
        while self.bytes_used > self.byte_cap {
            let Some(oldest_key) = self.oldest_evictable_key() else {
                break;
            };
            if let Some(q) = self.tracks.get_mut(&oldest_key)
                && let Some(dropped) = q.pop_front()
            {
                self.bytes_used = self.bytes_used.saturating_sub(dropped.bytes);
            }
        }
    }

    fn oldest_evictable_key(&self) -> Option<String> {
        let mut best: Option<(u64, &str)> = None;
        for (key, q) in &self.tracks {
            if q.len() <= 1 {
                continue;
            }
            if let Some(front) = q.front()
                && best.is_none_or(|(ts, _)| front.ts < ts)
            {
                best = Some((front.ts, key.as_str()));
            }
        }
        best.map(|(_, k)| k.to_string())
    }

    /// Exports serializable feed snapshots and bookmarks to a compressed `CCR1` reel.
    /// Intentionally excludes live host/socket secrets unless the caller opted in.
    pub fn export_ccr(&self) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        out.extend_from_slice(CCR_MAGIC);
        let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
        let bundle = CcrBundle {
            bookmarks: self.bookmarks.iter().cloned().collect(),
            frames: self
                .tracks
                .iter()
                .filter(|(k, _)| k.as_str() != "system" && k.as_str() != "sockets")
                .flat_map(|(_, q)| {
                    q.iter().map(|e| CcrFrame {
                        ts: e.ts,
                        snap: (*e.snap).clone(),
                    })
                })
                .collect(),
        };
        serde_json::to_writer(&mut enc, &bundle).map_err(io::Error::other)?;
        let body = enc.finish()?;
        out.write_all(&body)?;
        Ok(out)
    }

    pub fn import_ccr(raw: &[u8]) -> io::Result<Self> {
        if raw.len() < 4 || &raw[..4] != CCR_MAGIC {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid CCR1 header",
            ));
        }
        let mut dec = GzDecoder::new(&raw[4..]);
        let mut json = Vec::new();
        dec.read_to_end(&mut json)?;
        let bundle: CcrBundle = serde_json::from_slice(&json).map_err(io::Error::other)?;
        let mut store = Self::default();
        for f in bundle.frames {
            store.record(f.ts, &f.snap);
        }
        for b in bundle.bookmarks {
            store.record_bookmark(b.ts, b.severity, b.label);
        }
        Ok(store)
    }
}

impl SnapshotLookup for DvrStore {
    fn get(&self, key: &str) -> Option<&Snapshot> {
        self.cursor_map.get(key)
    }

    fn visit(&self, visitor: &mut dyn FnMut(&str, &Snapshot)) {
        self.cursor_map.visit(visitor);
    }
}

std::thread_local! {
    static IN_REPLAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with the frame replay flag set so side-input panes never read live OS state on rewind.
pub fn with_replay<R>(replay: bool, f: impl FnOnce() -> R) -> R {
    struct Guard(bool);
    impl Drop for Guard {
        fn drop(&mut self) {
            IN_REPLAY.with(|c| c.set(self.0));
        }
    }
    let prev = IN_REPLAY.with(|c| {
        let old = c.get();
        c.set(replay);
        old
    });
    let _guard = Guard(prev);
    f()
}

pub fn in_replay() -> bool {
    IN_REPLAY.with(std::cell::Cell::get)
}

#[derive(Serialize, Deserialize)]
struct CcrBundle {
    bookmarks: Vec<DvrBookmark>,
    frames: Vec<CcrFrame>,
}

#[derive(Serialize, Deserialize)]
struct CcrFrame {
    ts: u64,
    snap: Snapshot,
}

fn is_duplicate(last: &DvrEntry, ts: u64, snap: &Snapshot) -> bool {
    if snap.id == "system" {
        return ts == last.ts;
    }
    last.fetched == snap.fetched
        && last.snap.error == snap.error
        && last.snap.lines.len() == snap.lines.len()
        && last.snap.points.len() == snap.points.len()
}

fn lookup_at(q: &VecDeque<DvrEntry>, cursor: u64) -> Option<&DvrEntry> {
    let idx = q.partition_point(|e| e.ts <= cursor);
    if idx == 0 { q.front() } else { q.get(idx - 1) }
}

pub fn estimate_snapshot_bytes(snap: &Snapshot) -> usize {
    let base = std::mem::size_of::<Snapshot>()
        + snap.id.len()
        + snap.source.len()
        + snap.lines.len() * 48
        + snap.points.len() * 96
        + snap.values.len() * 8
        + snap.histories.len() * 512;
    let heavy = heavy_report_bytes(snap);
    base.saturating_add(heavy).max(256)
}

fn heavy_report_bytes(snap: &Snapshot) -> usize {
    let mut extra = 0usize;
    if let Some(epic) = &snap.earth_epic {
        extra += epic.frames.iter().map(|f| f.rgb.len()).sum::<usize>();
    }
    if snap.aurora.is_some() {
        extra += 65_536;
    }
    if snap.drap.is_some() {
        extra += 48_000;
    }
    if snap.host.is_some() {
        extra += 4_096;
    }
    if snap.ext.is_some() {
        extra += 16_384;
    }
    extra
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_snap(id: &str, fetched: u64, line: &str) -> Snapshot {
        Snapshot {
            id: id.into(),
            source: id.into(),
            fetched,
            lines: vec![line.into()],
            ..Snapshot::default()
        }
    }

    #[test]
    fn records_dedups_and_rewinds_through_snapshot_lookup() {
        let mut dvr = DvrStore::new(512 * 1024);
        dvr.record(100, &mk_snap("solar", 100, "Kp 3"));
        dvr.record(105, &mk_snap("solar", 100, "Kp 3")); // duplicate fetched
        dvr.record(200, &mk_snap("solar", 200, "Kp 7"));
        assert_eq!(dvr.total_frames(), 2);

        dvr.enter_scrub(200);
        assert_eq!(dvr.get("solar").unwrap().lines[0], "Kp 7");
        dvr.step(-60, 200);
        assert_eq!(dvr.cursor(), Some(140));
        assert_eq!(dvr.get("solar").unwrap().lines[0], "Kp 3");
        dvr.return_live();
        assert!(!dvr.is_replaying());
        assert!(dvr.get("solar").is_none());
        assert_eq!(dvr.materialized_cursor, None);
    }

    #[test]
    fn evicts_oldest_under_byte_cap_preserving_latest_per_key() {
        let mut dvr = DvrStore::new(64 * 1024);
        for i in 0..400u64 {
            let mut s = mk_snap("threats", i * 10, "row");
            s.lines = vec!["198.51.100.1".into(); 32];
            dvr.record(i * 10, &s);
        }
        assert!(dvr.bytes_used() <= dvr.byte_cap());
        assert!(dvr.total_frames() >= 1);
    }

    #[test]
    fn ccr_roundtrip_preserves_frames_and_bookmarks() {
        let mut dvr = DvrStore::default();
        dvr.record(1000, &mk_snap("solar", 1000, "X2.1"));
        dvr.record(1060, &mk_snap("system", 1060, "secret-host"));
        dvr.record_bookmark(1000, 2, "X2.1 FLARE");
        let blob = dvr.export_ccr().unwrap();
        let loaded = DvrStore::import_ccr(&blob).unwrap();
        assert_eq!(loaded.bookmarks().len(), 1);
        assert_eq!(loaded.total_frames(), 1); // system intentionally omitted
    }
}
