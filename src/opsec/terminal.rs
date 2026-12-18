//! Scrolling, deterministic kernel traces. A line keeps its identity as it
//! moves, including the breach record and the repair that replaces it.
use super::{BattlePhase, BattleSnap, OpsecColors, lerp_rgb, sim};
use crate::scenes::SceneState;
use ratatui::{
    buffer::{Buffer, Cell},
    layout::Rect,
    style::{Color, Modifier},
};
use std::io::Write;

const SYSTEMS: &[&str] = &[
    "BPF", "RING0", "KMEM", "TLS13", "IPTABLES", "SECCOMP", "ASLR", "SYSCALL", "HYPERV",
];
const VERBS: &[&str] = &[
    "audit", "verify", "trace", "sample", "watch", "inspect", "attest", "probe",
];
const TARGETS: &[&str] = &[
    "netfilter.ko",
    "sock[443]",
    "vfs_cache",
    "audit_ring",
    "kvm.ko",
    "tcp6[8443]",
    "page_table",
    "tls_ctx",
    "inode_cache",
    "virtio.ko",
    "sys_guard",
    "loopback",
];
const REGISTERS: &[&str] = &["RAX", "RBX", "RIP", "RSP", "RDI", "RSI", "R12", "R15"];
const FLAGS: &[&str] = &["ZF", "CF", "OF", "SF", "PF", "IF"];
const SIGNATURES: &[&str] = &[
    "CVE-2099-9001",
    "WORM.HYDRA",
    "HEAP.VIPER",
    "CVE-2084-7301",
    "ROP.CHIMERA",
    "SHADOW.BGP",
    "ZERO.GHOST",
    "SYN.LEVIATHAN",
];
const CIPHERS: &[&str] = &[
    "AES_256_GCM",
    "CHACHA20_POLY1305",
    "AES_128_GCM",
    "AES_128_CCM",
];
const ALERTS: &[&str] = &[
    "!! [BREACH]",
    "!! [FIREWALL BYPASS]",
    "!! [ROOTKIT]",
    "!! [HEAP INJECT]",
];
const REPAIRS: &[&str] = &[
    "isolate",
    "restore",
    "reseal",
    "revalidate",
    "quarantine",
    "reset",
    "remap",
    "harden",
];

fn pick(table: &[&'static str], bits: u64) -> &'static str {
    table[bits as usize % table.len()]
}

#[derive(Clone, Copy)]
enum Record {
    Trace,
    Breach,
    Patched,
}

// All fragments are ASCII. Padding lets a shorter repair erase the old tail.
fn record(id: u64, hash: u64, kind: Record) -> [u8; 160] {
    let mut line = [b' '; 160];
    let mut out = &mut line[..];
    let system = pick(SYSTEMS, hash);
    let target = pick(TARGETS, hash >> 8);
    let addr = 0x7fff_0000_0000 | (sim::mix64(hash) & 0xffff_fff0);
    let reg = pick(REGISTERS, hash >> 16);
    let flag = pick(FLAGS, hash >> 20);
    let cipher = pick(CIPHERS, hash >> 24);
    match kind {
        Record::Trace => {
            let verb = pick(VERBS, hash >> 28);
            let min = id / 600 % 60;
            let sec = id / 10 % 60;
            let ds = id % 10;
            let _ = write!(out, "{min:02}:{sec:02}.{ds} [{system:<8}] ");
            let _ = match (hash >> 32) & 3 {
                0 => write!(out, "{verb}({target}, 0x{addr:X}) -> OK"),
                1 => write!(out, "{reg} = {verb}(&{target})  // {flag}=0"),
                2 => write!(out, "{target}::{verb}() => {cipher}"),
                _ => write!(
                    out,
                    "{verb} {target}+0x{:04X} | {reg}=0x{addr:X}",
                    hash as u16
                ),
            };
        }
        Record::Breach => {
            let tag = pick(ALERTS, hash >> 36);
            let sig = pick(SIGNATURES, hash >> 40);
            let _ = write!(out, "{tag} {sig} -> {system}/{target} @ 0x{addr:X}");
        }
        Record::Patched => {
            let fix = pick(REPAIRS, hash >> 44);
            let _ = write!(
                out,
                "[PATCHED] {system}::{fix}({target}) -> OK @ 0x{addr:X}"
            );
        }
    }
    let cpu = (hash >> 48) & 31;
    let _ = write!(
        out,
        "  | cpu{cpu:02} {reg}:{flag}  tls={cipher}  digest={hash:016X}"
    );
    line
}

struct Ink {
    bg: Color,
    clock: Color,
    text: Color,
    accent: Color,
    danger: Color,
    dim: Color,
    hot: Color,
    patch: Color,
    white: Color,
}

fn rgb([r, g, b]: [u8; 3]) -> Color {
    Color::Rgb(r, g, b)
}

impl Ink {
    fn new(cols: &OpsecColors, reduced: bool) -> Self {
        if reduced {
            let danger = if cols.red_theme {
                Color::LightCyan
            } else {
                Color::LightRed
            };
            return Self {
                bg: Color::Black,
                clock: Color::Gray,
                text: Color::Green,
                accent: Color::Cyan,
                danger,
                dim: Color::DarkGray,
                hot: Color::White,
                patch: Color::LightGreen,
                white: Color::White,
            };
        }
        Self {
            bg: rgb(cols.bg),
            clock: rgb(lerp_rgb(cols.grid, cols.primary, 0.52)),
            text: rgb(cols.primary),
            accent: rgb(cols.secondary),
            danger: cols.danger_color(),
            dim: rgb(cols.danger_dim),
            hot: rgb(cols.danger_hot),
            patch: cols.patch_color(),
            white: rgb(cols.white),
        }
    }

    fn syntax(&self, x: usize, ch: u8) -> Color {
        match x {
            0..=6 => self.clock,
            8..=17 => self.accent,
            _ if ch.is_ascii_digit() => self.accent,
            _ if ch.is_ascii_punctuation() => self.clock,
            _ => self.text,
        }
    }
}

fn paint(cell: &mut Cell, ch: char, fg: Color, bg: Color, bold: bool) {
    cell.set_char(ch).set_fg(fg).set_bg(bg);
    cell.modifier = if bold {
        Modifier::BOLD
    } else {
        Modifier::empty()
    };
}

fn trace(row: &mut [Cell], line: &[u8], breach: bool, ink: &Ink) {
    for (x, cell) in row.iter_mut().enumerate() {
        let ch = line.get(x).copied().unwrap_or(b' ');
        let (fg, bg) = if breach {
            (ink.danger, ink.dim)
        } else {
            (ink.syntax(x, ch), ink.bg)
        };
        paint(cell, char::from(ch), fg, bg, breach || (8..18).contains(&x));
    }
}

fn repair(row: &mut [Cell], line: &[u8], progress: f32, ink: &Ink, ascii: bool) {
    let width = row.len().min(line.len());
    let cursor = (width as f32 * progress) as usize;
    for (cell, &ch) in row.iter_mut().zip(line).take(cursor) {
        paint(cell, char::from(ch), ink.patch, ink.bg, true);
    }
    if cursor < width {
        let block = if ascii { '#' } else { '█' };
        paint(&mut row[cursor], block, ink.white, ink.white, true);
        if cursor > 0 {
            row[cursor - 1].fg = ink.white;
        }
    } else {
        for cell in &mut row[width..] {
            paint(cell, ' ', ink.patch, ink.bg, false);
        }
    }
}

// The automatic strike envelope rises and falls during CounterSurge. Use
// phase time for that sweep and the falling manual pulse for an early strike.
fn sweep(snap: &BattleSnap, id: u64, (end, manual, synthetic): (u64, f32, bool)) -> Option<f32> {
    let front = if id < end { manual } else { 0.0 };
    match snap.phase {
        BattlePhase::Recon | BattlePhase::FirewallDrill => None,
        BattlePhase::BreachSpike | BattlePhase::GlitchAlert => {
            if synthetic && snap.strike_pulse > 0.15 {
                Some((1.0 - snap.strike_pulse) / 0.8)
            } else {
                Some(front)
            }
        }
        BattlePhase::CounterSurge => Some(snap.phase_t.max(front)),
        BattlePhase::Patched => Some(1.0),
    }
}

// Keep the lines hit by [F] repaired after the pulse fades, including when
// the automatic surge starts mid-strike. Later arrivals can still be infected.
fn struck_lines(state: &SceneState, snap: &BattleSnap, height: u16) -> (u64, f32, bool) {
    let ctrl = state.opsec_ctrl;
    let tick = ctrl.last_strike_tick;
    if tick == 0 {
        return (0, 0.0, true);
    }
    let end = tick / 3 + u64::from(height);
    if tick > snap.tick || snap.tick / 3 >= end {
        return (0, 0.0, false);
    }
    let strike = sim::sample(state.seed, tick, state.demo, ctrl);
    if strike.wave != snap.wave || !strike.phase.is_danger() {
        return (0, 0.0, false);
    }
    (end, (snap.tick - tick) as f32 / 20.0, false)
}

fn corrupt(row: &mut [Cell], bits: u64, ink: &Ink, ascii: bool) {
    const NOISE: &[char] = &['▓', '▒', '░', '╳', '≠', '§'];
    const ASCII: &[char] = &['#', '%', '*', '!'];
    let glyphs = if ascii { ASCII } else { NOISE };
    let start = (bits >> 16) as usize % row.len();
    let span = (3 + (bits >> 32) as usize % 12).min(row.len() - start);
    for (i, cell) in row[start..start + span].iter_mut().enumerate() {
        let noise = sim::mix64(bits ^ i as u64) as usize;
        if i % 3 != 1 {
            cell.set_char(glyphs[noise % glyphs.len()]);
        }
        cell.fg = if i % 2 == 0 { ink.hot } else { ink.white };
        cell.bg = if i % 3 == 0 { ink.danger } else { ink.dim };
    }
}

fn glitch(row: &mut [Cell], y: u64, snap: &BattleSnap, ink: &Ink, ascii: bool) {
    let stride = 7 - (snap.glitch.clamp(0.0, 1.0) * 4.0) as u64;
    let bits = sim::mix64(snap.seed ^ (snap.tick << 16) ^ (y / stride));
    if y % stride != bits % stride {
        return;
    }
    let shift = (1 + (bits >> 8) as usize % 9).min(row.len() / 3);
    if bits & 0x80 == 0 {
        row.rotate_right(shift);
    } else {
        row.rotate_left(shift);
    }
    corrupt(row, bits, ink, ascii);
}

fn warning(width: usize, ascii: bool) -> &'static str {
    match width {
        0..=16 => "BREACH!!",
        17..=42 => " BREACH DETECTED ",
        _ if ascii => " BREACH DETECTED | COUNTERMEASURES ENGAGED ",
        _ => " BREACH DETECTED · COUNTERMEASURES ENGAGED ",
    }
}

fn hazard(row: &mut [Cell], tick: u64, ink: &Ink, ascii: bool, bright: bool) {
    let (fg, bg) = if bright {
        (ink.bg, ink.danger)
    } else {
        (ink.hot, ink.dim)
    };
    let stripe = if ascii { '/' } else { '╱' };
    for (x, cell) in row.iter_mut().enumerate() {
        let ch = if (x + (tick / 2) as usize) % 4 < 2 {
            stripe
        } else {
            ' '
        };
        paint(cell, ch, fg, bg, true);
    }
    let label = warning(row.len(), ascii);
    let left = row.len().saturating_sub(label.chars().count()) / 2;
    for (cell, ch) in row[left..].iter_mut().zip(label.chars()) {
        cell.set_char(ch);
    }
}

fn interior<'a>(
    row: &'a mut [Cell],
    ink: &Ink,
    ascii: bool,
    alarm: bool,
    left: bool,
) -> &'a mut [Cell] {
    if row.len() < 3 {
        return row;
    }
    let glyph = if ascii { '!' } else { '▓' };
    let last = row.len() - 1;
    for (x, active) in [(0, left), (last, !left)] {
        let bg = if active { ink.danger } else { ink.dim };
        if alarm {
            paint(&mut row[x], glyph, ink.danger, bg, true);
        } else {
            paint(&mut row[x], ' ', ink.text, ink.bg, false);
        }
    }
    &mut row[1..last]
}

fn draw_line(
    row: &mut [Cell],
    y: u64,
    snap: &BattleSnap,
    ink: &Ink,
    ascii: bool,
    strike: (u64, f32, bool),
) {
    let id = snap.tick / 3 + y;
    let hash = sim::mix64(snap.seed ^ id.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let progress = sweep(snap, id, strike)
        .filter(|_| (hash >> 56) < 112)
        .map(|t| {
            let delay = sim::unit_f32(hash) * 0.18;
            ((t - delay) / 0.8).clamp(0.0, 1.0)
        });
    let kind = if progress.is_some() {
        Record::Breach
    } else {
        Record::Trace
    };
    trace(row, &record(id, hash, kind), progress.is_some(), ink);
    if snap.glitch > 0.14 {
        glitch(row, y, snap, ink, ascii);
    }
    // Composite the repaired prefix last so interference never hides the cursor.
    if let Some(t) = progress.filter(|t| *t > 0.0) {
        repair(row, &record(id, hash, Record::Patched), t, ink, ascii);
    }
}

pub fn render(
    buf: &mut Buffer,
    body: Rect,
    state: &SceneState,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    let area = body.intersection(buf.area);
    if area.is_empty() {
        return;
    }
    let ink = Ink::new(cols, state.reduced_color);
    let alarm = snap.emergency > 0.14;
    let flash = (snap.tick / 5) & 1 == 0;
    let width = usize::from(area.width);
    let pitch = usize::from(buf.area.width);
    let strike = struck_lines(state, snap, body.height);
    for y in area.y..area.bottom() {
        let start = usize::from(y - buf.area.y) * pitch + usize::from(area.x - buf.area.x);
        let row = &mut buf.content[start..start + width];
        let border = y == area.y || y == area.bottom() - 1;
        if alarm && border && area.height >= 3 {
            hazard(row, snap.tick, &ink, state.ascii, flash);
            continue;
        }
        let cells = interior(row, &ink, state.ascii, alarm, flash);
        draw_line(
            cells,
            u64::from(y - body.y),
            snap,
            &ink,
            state.ascii,
            strike,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{opsec::OpsecMode, palette::ThemeId};
    use std::collections::{BTreeMap, HashSet};

    fn state(tick: u64) -> SceneState<'static> {
        static EMPTY: BTreeMap<String, crate::model::Snapshot> = BTreeMap::new();
        SceneState {
            tick,
            clock: 0,
            seed: 42,
            rotation: 0,
            mesh: Default::default(),
            camera: Default::default(),
            scope_mode: Default::default(),
            plasma_mode: Default::default(),
            plasma_salt: 0,
            starfield_mode: Default::default(),
            starfield_salt: 0,
            matrix_mode: Default::default(),
            matrix_salt: 0,
            air_projection: Default::default(),
            opsec_ctrl: sim::OpsecCtrl {
                mode: OpsecMode::Terminal,
                ..Default::default()
            },
            global_threat_ctrl: Default::default(),
            seismic_ctrl: Default::default(),
            radar_ctrl: Default::default(),
            aurora_ctrl: Default::default(),
            accent: Color::Green,
            ascii: false,
            reduced_color: false,
            reactive: false,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            tracking: None,
            audio: None,
            signals: None,
            probe: None,
            observer: ("", 0.0, 0.0),
            demo: true,
            snapshots: &EMPTY,
        }
    }

    fn frame(area: Rect, state: &SceneState, snap: &BattleSnap, theme: ThemeId) -> Buffer {
        let mut buf = Buffer::empty(area);
        let cols = OpsecColors::from_palette(theme.palette());
        render(&mut buf, area, state, snap, &cols);
        buf
    }

    fn text(row: &[Cell]) -> String {
        row.iter().map(Cell::symbol).collect()
    }

    #[test]
    fn viewports_and_fallback_modes() {
        let mut state = state(120);
        let snap = sim::sample(42, 120, true, state.opsec_ctrl);
        for (w, h) in [(1, 1), (8, 3), (80, 24), (160, 50)] {
            let area = Rect::new(4, 7, w, h);
            for (ascii, reduced) in [(false, false), (true, false), (false, true), (true, true)] {
                state.ascii = ascii;
                state.reduced_color = reduced;
                let buf = frame(area, &state, &snap, ThemeId::PhosphorMint);
                assert!(!text(&buf.content).trim().is_empty());
                if ascii {
                    assert!(text(&buf.content).is_ascii());
                }
                if reduced {
                    for cell in buf.content {
                        assert!(!matches!(cell.fg, Color::Rgb(..)));
                        assert!(!matches!(cell.bg, Color::Rgb(..)));
                    }
                }
            }
        }
    }

    #[test]
    fn fixed_frames_repeat_and_traces_scroll_one_row_every_three_ticks() {
        let area = Rect::new(0, 0, 80, 24);
        let draw = |tick| {
            let state = state(tick);
            let snap = sim::sample(state.seed, tick, true, state.opsec_ctrl);
            frame(area, &state, &snap, ThemeId::PhosphorMint)
        };
        assert_eq!(draw(120), draw(120));
        assert_eq!(draw(0), draw(2));
        assert_eq!(draw(0).content[80..], draw(3).content[..80 * 23]);
    }

    #[test]
    fn trace_fragments_are_varied_without_timestamp_or_digest() {
        let state = state(0);
        let snap = sim::sample(42, 0, true, state.opsec_ctrl);
        let buf = frame(
            Rect::new(0, 0, 80, 64),
            &state,
            &snap,
            ThemeId::PhosphorMint,
        );
        let distinct: HashSet<_> = buf
            .content
            .chunks(80)
            .map(|row| text(&row[9..48]))
            .collect();
        assert!(distinct.len() >= 60);
    }

    #[test]
    fn klaxon_and_glitch_use_contrary_cyan_on_crimson() {
        let state = state(120);
        let area = Rect::new(0, 0, 80, 24);
        let mut snap = sim::sample(42, 120, true, state.opsec_ctrl);
        let buf = frame(area, &state, &snap, ThemeId::CrimsonOps);
        let cyan = Color::Rgb(0, 245, 255);
        for y in [0, 23] {
            assert!(
                text(&buf.content[y * 80..(y + 1) * 80])
                    .contains("BREACH DETECTED · COUNTERMEASURES ENGAGED")
            );
        }
        assert!(
            buf.content
                .chunks(80)
                .any(|row| text(row).contains("!! [") && row[1].fg == cyan)
        );
        assert!(
            buf.content
                .chunks(80)
                .any(|row| text(&row[1..79]).contains(['▓', '▒', '░', '╳', '≠', '§']))
        );
        assert_eq!(buf[(0, 1)].bg, cyan);
        snap.tick += 5;
        let next = frame(area, &state, &snap, ThemeId::CrimsonOps);
        assert_eq!(next[(79, 1)].bg, cyan);
        assert_ne!(buf[(0, 0)].bg, next[(0, 0)].bg);
    }

    #[test]
    fn reduced_color_crimson_uses_light_cyan_for_breaches() {
        let mut state = state(120);
        state.reduced_color = true;
        let snap = sim::sample(state.seed, state.tick, state.demo, state.opsec_ctrl);
        let area = Rect::new(0, 0, 80, 24);
        let buf = frame(area, &state, &snap, ThemeId::CrimsonOps);
        assert_eq!(buf[(0, 1)].bg, Color::LightCyan);
        assert!(
            buf.content
                .chunks(80)
                .any(|row| text(row).contains("!! [") && row[1].fg == Color::LightCyan)
        );
    }

    #[test]
    fn cursor_leaves_a_patched_prefix_and_advances_across_the_same_breach() {
        let state = state(120);
        let mut snap = sim::sample(42, 120, true, state.opsec_ctrl);
        snap.emergency = 0.0;
        snap.glitch = 0.0;
        let draw =
            |snap: &BattleSnap| frame(Rect::new(0, 0, 80, 24), &state, snap, ThemeId::PhosphorMint);
        let red = draw(&snap);
        let y = red
            .content
            .chunks(80)
            .position(|row| text(row).contains("!! ["))
            .unwrap();
        let row = y * 80..(y + 1) * 80;
        let cols = OpsecColors::from_palette(ThemeId::PhosphorMint.palette());
        assert_eq!(red.content[row.start + 1].fg, cols.danger_color());
        snap.phase = BattlePhase::CounterSurge;
        snap.phase_t = 0.4;
        let mid = draw(&snap);
        let cursor = |buf: &Buffer| {
            buf.content[row.clone()]
                .iter()
                .position(|c| c.bg == rgb(cols.white))
                .unwrap()
        };
        let x = cursor(&mid);
        assert!(text(&mid.content[row.clone()]).contains("[PATCHED]"));
        assert_eq!(mid.content[row.start + 1].fg, cols.patch_color());
        assert_eq!(mid.content[row.start + x + 1].fg, cols.danger_color());
        snap.phase_t = 0.7;
        assert!(cursor(&draw(&snap)) > x);
        snap.phase = BattlePhase::Patched;
        let clean = draw(&snap);
        assert!(
            clean.content[row]
                .iter()
                .all(|c| c.fg != cols.danger_color())
        );
    }

    #[test]
    fn manual_strike_never_creates_breaches_in_recon_or_firewall_drill() {
        let area = Rect::new(0, 0, 80, 24);
        let theme = ThemeId::PhosphorMint;
        let red = OpsecColors::from_palette(theme.palette()).danger_color();
        for (start, phase) in [(1, BattlePhase::Recon), (32, BattlePhase::FirewallDrill)] {
            let mut state = state(start);
            state.opsec_ctrl.trigger_strike(start);
            for tick in start..start + 26 {
                state.tick = tick;
                let snap = sim::sample(state.seed, tick, state.demo, state.opsec_ctrl);
                assert_eq!(snap.phase, phase);
                assert!(snap.strike_pulse > 0.0);
                let buf = frame(area, &state, &snap, theme);
                assert!(!text(&buf.content).contains("!! ["));
                assert!(buf.content.iter().all(|cell| cell.fg != red));
            }
        }
    }

    #[test]
    fn manual_strike_holds_repaired_lines_after_pulse_expires() {
        let mut state = state(90);
        state.opsec_ctrl.trigger_strike(90);
        let draw = |tick| {
            let snap = sim::sample(42, tick, true, state.opsec_ctrl);
            frame(
                Rect::new(0, 0, 80, 24),
                &state,
                &snap,
                ThemeId::PhosphorMint,
            )
        };
        let mid = draw(100);
        let y = mid
            .content
            .chunks(80)
            .skip(8)
            .position(|row| text(row).contains('█'))
            .unwrap()
            + 8;
        // 18 ticks later this same record has scrolled six rows upward.
        let later = draw(118);
        assert!(text(&later.content[(y - 6) * 80..(y - 5) * 80]).contains("[PATCHED]"));
    }
}
