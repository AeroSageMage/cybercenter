//! Interactive state, target search modal, breadcrumb trail, and snapshot diff
//! ledger for the `WHODIS DOMAIN INTEL` channel.

use crate::keymap::WidgetOp;
use crate::providers::whodis::{
    self, DEMO_TARGETS, SnapshotDiff, WhodisDossier, compute_diff, demo_dossier,
};
use crossterm::event::KeyCode;
use std::collections::HashMap;
use std::sync::Arc;

pub const PRESET_TARGETS: [(&str, &str); 6] = [
    ("cyberfracture.com", "Hardened Edge + DNSSEC + Astro"),
    ("example.com", "IANA Reference Domain + Cloudflare NS"),
    ("cloudflare.com", "Global Anycast Edge + DNSSEC"),
    ("github.com", "Developer Platform + Fastly/Azure"),
    ("1.1.1.1", "APNIC / Cloudflare IPv4 RDAP"),
    ("AS13335", "Cloudflare Autonomous System RDAP"),
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WhodisView {
    #[default]
    Citadel3D,
    DiagRadar,
    DnsStack,
    PivotGraph,
}

impl WhodisView {
    pub const ALL: [Self; 4] = [
        Self::Citadel3D,
        Self::DiagRadar,
        Self::DnsStack,
        Self::PivotGraph,
    ];

    pub const fn index(self) -> u8 {
        match self {
            Self::Citadel3D => 0,
            Self::DiagRadar => 1,
            Self::DnsStack => 2,
            Self::PivotGraph => 3,
        }
    }

    pub const fn from_index(i: usize) -> Self {
        match i % 4 {
            0 => Self::Citadel3D,
            1 => Self::DiagRadar,
            2 => Self::DnsStack,
            _ => Self::PivotGraph,
        }
    }

    pub const fn step(self, delta: i8) -> Self {
        let idx = self.index() as i8;
        let next = (idx + if delta >= 0 { 1 } else { 3 }) % 4;
        Self::from_index(next as usize)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Citadel3D => " 3D CITADEL ",
            Self::DiagRadar => " DIAG RADAR ",
            Self::DnsStack => " DNS & STACK ",
            Self::PivotGraph => " PIVOT GRAPH ",
        }
    }

    pub const fn is_3d(self) -> bool {
        matches!(self, Self::Citadel3D | Self::DnsStack)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WhodisCtrl {
    pub view: WhodisView,
    pub item: usize,
    pub pinned: bool,
    pub zoom: i8,
    pub demo_idx: usize,
}

impl WhodisCtrl {
    pub fn zoom_factor(self) -> f32 {
        match self.zoom {
            ..=-2 => 0.74,
            -1 => 0.86,
            0 => 1.0,
            1 => 1.22,
            2 => 1.48,
            _ => 1.76,
        }
    }

    pub fn resolved_item(self, len: usize, tick: u64) -> usize {
        if len == 0 {
            return 0;
        }
        if self.pinned {
            return self.item % len;
        }
        ((tick / 110) as usize) % len
    }

    pub fn action(&mut self, op: WidgetOp, len: usize, tick: u64) {
        match op {
            WidgetOp::Tab(d) => {
                self.view = self.view.step(d);
                self.item = 0;
            }
            WidgetOp::Item(d) if len > 0 => {
                let cur = self.resolved_item(len, tick);
                let step = if d >= 0 { 1 } else { len - 1 };
                self.item = (cur + step) % len;
                self.pinned = true;
            }
            WidgetOp::Tour => {
                if self.pinned {
                    self.pinned = false;
                } else {
                    self.item = self.resolved_item(len, tick);
                    self.pinned = true;
                }
            }
            WidgetOp::Zoom(d) => self.zoom = (self.zoom + d).clamp(-2, 3),
            WidgetOp::View => {
                self.demo_idx = (self.demo_idx + 1) % DEMO_TARGETS.len();
                self.item = 0;
            }
            _ => {}
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhodisSearchAction {
    None,
    Investigate(String),
}

/// Inline target input modal (domain, URL, IPv4/IPv6, CIDR, or ASN).
#[derive(Clone, Debug, Default)]
pub struct WhodisSearch {
    pub active: bool,
    pub query: String,
    pub cursor: usize,
    pub status: String,
}

impl WhodisSearch {
    pub fn open(&mut self, current_target: &str) {
        self.active = true;
        self.query.clear();
        self.cursor = 0;
        self.status = if current_target.is_empty() {
            "Enter domain, IP, CIDR, or ASN".into()
        } else {
            format!("ACTIVE: {current_target}  |  Type target + Enter")
        };
    }

    pub fn append(&mut self, text: &str) {
        let rem = 128usize.saturating_sub(self.query.chars().count());
        self.query.extend(
            text.chars()
                .filter(|c| !c.is_control() && !c.is_whitespace())
                .take(rem),
        );
        self.cursor = 0;
    }

    pub fn suggestions(&self, history: &[String]) -> Vec<(String, String)> {
        let q = self.query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for h in history.iter().rev().take(6) {
            if q.is_empty() || h.to_ascii_lowercase().contains(&q) {
                out.push((h.clone(), "RECENT".into()));
            }
        }
        for (target, desc) in PRESET_TARGETS {
            if out.iter().any(|(t, _)| t.eq_ignore_ascii_case(target)) {
                continue;
            }
            if q.is_empty()
                || target.to_ascii_lowercase().contains(&q)
                || desc.to_ascii_lowercase().contains(&q)
            {
                out.push((target.into(), desc.into()));
            }
        }
        out
    }

    pub fn handle_key(&mut self, code: KeyCode, history: &[String]) -> WhodisSearchAction {
        let list = self.suggestions(history);
        match code {
            KeyCode::Esc => {
                self.active = false;
                WhodisSearchAction::None
            }
            KeyCode::Backspace => {
                self.query.pop();
                self.cursor = 0;
                WhodisSearchAction::None
            }
            KeyCode::Up => {
                self.cursor = self.cursor.saturating_sub(1);
                WhodisSearchAction::None
            }
            KeyCode::Down => {
                if !list.is_empty() {
                    self.cursor = (self.cursor + 1).min(list.len() - 1);
                }
                WhodisSearchAction::None
            }
            KeyCode::Enter => self.submit(&list),
            KeyCode::Char(c) if !c.is_control() && !c.is_whitespace() => {
                if self.query.chars().count() < 128 {
                    self.query.push(c);
                    self.cursor = 0;
                }
                WhodisSearchAction::None
            }
            _ => WhodisSearchAction::None,
        }
    }

    fn submit(&mut self, list: &[(String, String)]) -> WhodisSearchAction {
        let raw = if !self.query.trim().is_empty() {
            self.query.trim().to_string()
        } else if let Some((pick, _)) = list.get(self.cursor) {
            pick.clone()
        } else {
            return WhodisSearchAction::None;
        };
        if let Some((canon, _)) = whodis::normalize_target(&raw) {
            self.active = false;
            self.status = format!("INVESTIGATING {canon}...");
            WhodisSearchAction::Investigate(canon)
        } else {
            self.status = format!("INVALID TARGET: {raw} (use domain, IP, CIDR, or AS#)");
            WhodisSearchAction::None
        }
    }
}

/// Session-wide live investigation cache, breadcrumb trail, and semantic diff ring.
#[derive(Clone, Debug, Default)]
pub struct WhodisSession {
    pub active: Option<Arc<WhodisDossier>>,
    pub scanning_target: Option<String>,
    pub scanning_since: u64,
    pub breadcrumbs: Vec<String>,
    pub history: Vec<String>,
    pub cache: HashMap<String, Arc<WhodisDossier>>,
    pub last_diff: Option<SnapshotDiff>,
    pub last_status: String,
}

impl WhodisSession {
    pub fn begin_scan(&mut self, target: &str, tick: u64) {
        self.scanning_target = Some(target.to_string());
        self.scanning_since = tick;
        self.last_status = format!("PROBING {target}...");
    }

    pub fn complete(&mut self, dossier: WhodisDossier) {
        let key = dossier.target.to_ascii_lowercase();
        self.last_diff = self
            .cache
            .get(&key)
            .map(|prev| compute_diff(prev, &dossier));
        let arc = Arc::new(dossier);
        if self.breadcrumbs.last().map(String::as_str) != Some(arc.target.as_str()) {
            self.breadcrumbs.push(arc.target.clone());
            if self.breadcrumbs.len() > 8 {
                self.breadcrumbs.remove(0);
            }
        }
        if !self
            .history
            .iter()
            .any(|h| h.eq_ignore_ascii_case(&arc.target))
        {
            self.history.push(arc.target.clone());
            if self.history.len() > 16 {
                self.history.remove(0);
            }
        }
        self.last_status = format!(
            "{} {} ({}ms)",
            arc.origin.badge(),
            arc.target,
            arc.elapsed_ms
        );
        self.cache.insert(key, Arc::clone(&arc));
        self.active = Some(arc);
        self.scanning_target = None;
    }

    pub fn step_back(&mut self) -> Option<String> {
        if self.breadcrumbs.len() < 2 {
            return None;
        }
        self.breadcrumbs.pop();
        let prev = self.breadcrumbs.last()?.clone();
        if let Some(cached) = self.cache.get(&prev.to_ascii_lowercase()) {
            self.active = Some(Arc::clone(cached));
            self.last_status = format!("RETURNED TO {prev}");
            return None;
        }
        Some(prev)
    }

    pub fn current_or_demo(&self, demo_idx: usize) -> Arc<WhodisDossier> {
        if let Some(d) = &self.active {
            return Arc::clone(d);
        }
        Arc::new(demo_dossier(demo_idx))
    }
}

std::thread_local! {
    static ACTIVE_SESSION: std::cell::RefCell<Option<WhodisSession>> = const { std::cell::RefCell::new(None) };
}

/// Runs `f` with `session` active on the current thread (mirroring `focus::with_focus`).
pub fn with_session<R>(session: Option<&WhodisSession>, f: impl FnOnce() -> R) -> R {
    struct Guard(Option<WhodisSession>);
    impl Drop for Guard {
        fn drop(&mut self) {
            ACTIVE_SESSION.with(|c| *c.borrow_mut() = self.0.take());
        }
    }
    let prev = ACTIVE_SESSION.with(|c| std::mem::replace(&mut *c.borrow_mut(), session.cloned()));
    let _guard = Guard(prev);
    f()
}

pub fn with_active_session<R>(f: impl FnOnce(Option<&WhodisSession>) -> R) -> R {
    ACTIVE_SESSION.with(|c| f(c.borrow().as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_validates_and_submits_targets() {
        let mut s = WhodisSearch::default();
        s.open("cyberfracture.com");
        s.append("example.com");
        assert_eq!(
            s.handle_key(KeyCode::Enter, &[]),
            WhodisSearchAction::Investigate("example.com".into())
        );
        assert!(!s.active);
    }

    #[test]
    fn session_tracks_breadcrumbs_and_diffs() {
        let mut sess = WhodisSession::default();
        let d0 = demo_dossier(0);
        sess.complete(d0.clone());
        assert_eq!(sess.breadcrumbs, vec!["cyberfracture.com"]);
        assert!(sess.last_diff.is_none());
        let mut d1 = d0;
        d1.tls.days_left = Some(40);
        sess.complete(d1);
        assert!(sess.last_diff.is_some());
    }
}
