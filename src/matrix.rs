//! Multi-mode Matrix digital rain engine with 6 selectable cyber rain styles.
//!
//! Modes: `Classic` (Katakana/hex phosphor cascade), `Binary` (high-speed 0/1 bitstream
//! with packet bursts), `Glitch` (corrupt neon cyan/magenta signal rain with scanline tears),
//! `Reactor` (thermal amber/crimson ember cascade), `BioCode` (ACGT genomic helix streams),
//! and `Ghost` (layered parallax dual-depth veil).

use crate::{
    scenes::SceneState,
    theme::{self, BAR, MUTED, fg, row, write},
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier},
};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum MatrixMode {
    #[default]
    Classic,
    Binary,
    Glitch,
    Reactor,
    BioCode,
    Ghost,
}

impl MatrixMode {
    pub const ALL: [Self; 6] = [
        Self::Classic,
        Self::Binary,
        Self::Glitch,
        Self::Reactor,
        Self::BioCode,
        Self::Ghost,
    ];

    pub const fn step(self, forward: bool) -> Self {
        let n = Self::ALL.len();
        let i = self.index() as usize;
        let next = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        Self::ALL[next]
    }

    pub const fn index(self) -> u8 {
        match self {
            Self::Classic => 0,
            Self::Binary => 1,
            Self::Glitch => 2,
            Self::Reactor => 3,
            Self::BioCode => 4,
            Self::Ghost => 5,
        }
    }

    pub const fn from_index(index: u8) -> Self {
        Self::ALL[(index as usize) % Self::ALL.len()]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Binary => "Binary",
            Self::Glitch => "Glitch",
            Self::Reactor => "Reactor",
            Self::BioCode => "BioCode",
            Self::Ghost => "Ghost",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Classic => "Classic Cascade",
            Self::Binary => "Binary Bitstream",
            Self::Glitch => "Glitch Signal",
            Self::Reactor => "Thermal Reactor",
            Self::BioCode => "BioCode Helix",
            Self::Ghost => "Ghost Parallax",
        }
    }
}

fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn session_entropy(demo: bool) -> u64 {
    if demo {
        return 0;
    }
    static SALT: OnceLock<u64> = OnceLock::new();
    *SALT.get_or_init(|| {
        let ns = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9e37_79b9, |d| d.as_nanos() as u64);
        mix(ns ^ (u64::from(std::process::id()) << 32))
    })
}

fn effective_seed(state: &SceneState, salt: u64) -> u64 {
    mix(state.seed ^ session_entropy(state.demo) ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15))
}

pub fn render(buf: &mut Buffer, rect: Rect, state: &SceneState, mode: MatrixMode, salt: u64) {
    if rect.is_empty() {
        return;
    }
    let show_tabs = rect.height >= 8 && rect.width >= 30;
    let body = if show_tabs {
        draw_tabs(buf, row(rect, 0), mode, state.ascii);
        Rect::new(
            rect.x,
            rect.y + 1,
            rect.width,
            rect.height.saturating_sub(1),
        )
    } else {
        rect
    };
    if body.is_empty() {
        return;
    }
    let seed = effective_seed(state, salt);
    match mode {
        MatrixMode::Classic => render_classic(buf, body, state, seed),
        MatrixMode::Binary => render_binary(buf, body, state, seed),
        MatrixMode::Glitch => render_glitch(buf, body, state, seed),
        MatrixMode::Reactor => render_reactor(buf, body, state, seed),
        MatrixMode::BioCode => render_biocode(buf, body, state, seed),
        MatrixMode::Ghost => render_ghost(buf, body, state, seed),
    }
}

pub fn tab_rects(area: Rect, active: MatrixMode) -> [(Rect, u8); 6] {
    let mut out = [(Rect::default(), 0u8); 6];
    if area.height < 8 || area.width < 30 {
        return out;
    }
    let bar = row(area, 0);
    let start = tab_window_start(bar.width, active.index() as usize);
    let mut x = bar.x + 1;
    let max_x = bar.right();
    for (idx, slot) in out.iter_mut().enumerate().skip(start) {
        let mode = MatrixMode::ALL[idx];
        let w = (mode.label().len() as u16 + 2).min(max_x.saturating_sub(x));
        if w < 3 {
            break;
        }
        *slot = (Rect::new(x, bar.y, w, 1), idx as u8);
        x = x.saturating_add(w + 1);
    }
    out
}

fn tab_window_start(width: u16, active: usize) -> usize {
    let total: u16 = MatrixMode::ALL
        .iter()
        .map(|m| m.label().len() as u16 + 3)
        .sum::<u16>()
        + 1;
    if width >= total {
        return 0;
    }
    let mut start = active;
    let mut used = MatrixMode::ALL[active].label().len() as u16 + 3;
    while start > 0 {
        let prev = MatrixMode::ALL[start - 1].label().len() as u16 + 3;
        if used + prev + 2 > width {
            break;
        }
        used += prev;
        start -= 1;
    }
    start
}

fn draw_tabs(buf: &mut Buffer, r: Rect, active: MatrixMode, ascii: bool) {
    theme::fill(buf, r, BAR);
    let mut x = r.x + 1;
    let start = tab_window_start(r.width, active.index() as usize);
    for mode in &MatrixMode::ALL[start..] {
        let text = format!(" {} ", mode.label());
        let w = (text.len() as u16).min(r.right().saturating_sub(x));
        if w < 3 {
            break;
        }
        let style = if *mode == active {
            theme::selected()
        } else {
            fg(MUTED).bg(BAR)
        };
        write(buf, Rect::new(x, r.y, w, 1), &text, style);
        x = x.saturating_add(w + 1);
    }
    draw_tab_hint(buf, r, x, ascii);
}

fn draw_tab_hint(buf: &mut Buffer, r: Rect, used_right: u16, ascii: bool) {
    let hint = if ascii {
        "</> D Type - T Shuffle"
    } else {
        "A/D Type · T Shuffle"
    };
    let short = if ascii { "A/D  T" } else { "A/D · T" };
    let free = r.right().saturating_sub(used_right);
    let label = if free as usize >= hint.chars().count() + 2 {
        hint
    } else if free as usize >= short.chars().count() + 2 {
        short
    } else {
        return;
    };
    let w = label.chars().count() as u16;
    let hx = r.right().saturating_sub(w + 1);
    write(buf, Rect::new(hx, r.y, w, 1), label, fg(MUTED).bg(BAR));
}

#[allow(clippy::too_many_arguments)]
fn put_drop(
    buf: &mut Buffer,
    rect: Rect,
    x: u16,
    y: u16,
    ch: char,
    color: Color,
    bold_head: bool,
    dim_tail: bool,
    reduced: bool,
) {
    let cell = &mut buf[(rect.x + x, rect.y + y)];
    cell.set_char(ch);
    cell.fg = if reduced { Color::White } else { color };
    cell.modifier.remove(Modifier::BOLD | Modifier::DIM);
    if bold_head {
        cell.modifier.insert(Modifier::BOLD);
    } else if dim_tail {
        cell.modifier.insert(Modifier::DIM);
    }
}

/// 1. Classic iconic phosphor green Katakana/Hex rain with bright white-mint heads.
fn render_classic(buf: &mut Buffer, rect: Rect, state: &SceneState, seed: u64) {
    const UNI: &[char] = &[
        'ｱ', 'ｲ', 'ｳ', 'ｴ', 'ｵ', 'ｶ', 'ｷ', 'ｸ', 'ｹ', 'ｺ', 'ｻ', 'ｼ', 'ｽ', 'ｾ', 'ｿ', 'ﾀ', 'ﾁ', 'ﾂ',
        'ﾃ', 'ﾄ', 'ﾅ', 'ﾆ', 'ﾇ', 'ﾈ', 'ﾉ', 'ﾊ', 'ﾋ', 'ﾌ', 'ﾍ', 'ﾎ', 'ﾏ', 'ﾐ', 'ﾑ', 'ﾒ', 'ﾓ', 'ﾔ',
        'ﾕ', 'ﾖ', 'ﾗ', 'ﾘ', 'ﾙ', 'ﾚ', 'ﾛ', 'ﾜ', 'ﾝ', '0', '1', '3', '5', '7', '9', ':', '*', '+',
        '=',
    ];
    const ASC: &[char] = &[
        '0', '1', '3', '4', '5', '7', '8', '9', 'A', 'B', 'C', 'D', 'E', 'F', '/', '+', ':', '*',
        '=', '#',
    ];
    const RAMP: [Color; 6] = [
        Color::Rgb(236, 255, 244),
        Color::Rgb(102, 255, 166),
        Color::Rgb(42, 224, 128),
        Color::Rgb(28, 164, 96),
        Color::Rgb(18, 108, 66),
        Color::Rgb(12, 66, 42),
    ];
    let glyphs = if state.ascii { ASC } else { UNI };
    render_stream_layer(buf, rect, state, seed, glyphs, &RAMP, 2, 5, 5, 16);
}

/// 2. High-speed cyber `0`/`1` bitstream with highlighted cyan/white sync packet bursts.
fn render_binary(buf: &mut Buffer, rect: Rect, state: &SceneState, seed: u64) {
    const BITS: &[char] = &['0', '1', '0', '1', '1', '0', '1', '0'];
    const RAMP: [Color; 6] = [
        Color::Rgb(240, 252, 255),
        Color::Rgb(64, 240, 255),
        Color::Rgb(28, 192, 224),
        Color::Rgb(22, 136, 178),
        Color::Rgb(18, 86, 124),
        Color::Rgb(12, 52, 82),
    ];
    let h = u64::from(rect.height);
    for x in 0..rect.width {
        let base = mix(seed ^ u64::from(x).wrapping_mul(0x517c_c1b7));
        let len = 6 + (base >> 16) % 14;
        let period = h + len + 2;
        let speed = 1 + (base % 3);
        let head = (base % period + (state.tick / speed) % period) % period;
        let burst = (base >> 28).is_multiple_of(7);
        for tail in 0..len.min(head + 1) {
            let y = head - tail;
            if y >= h {
                continue;
            }
            let n = mix(base ^ y ^ (state.tick / 5));
            let ch = BITS[(n as usize) % BITS.len()];
            let shade = if burst && tail < 4 {
                0
            } else {
                ((tail * 6) / len).min(5) as usize
            };
            put_drop(
                buf,
                rect,
                x,
                y as u16,
                ch,
                RAMP[shade],
                shade <= 1,
                shade >= 4,
                state.reduced_color,
            );
        }
    }
}

/// 3. Corrupt cyberpunk neon cyan/magenta signal rain with periodic horizontal glitch tears.
fn render_glitch(buf: &mut Buffer, rect: Rect, state: &SceneState, seed: u64) {
    const UNI: &[char] = &[
        '▓', '▒', '░', '╬', '╫', '╳', '◈', '◇', '0', '1', 'X', 'F', '/', '#', '%', '!', '?', '@',
    ];
    const ASC: &[char] = &[
        '#', '%', '@', '!', '?', '/', '\\', '=', '+', '*', 'X', '0', '1', 'F', ':', ';',
    ];
    const CYAN_RAMP: [Color; 6] = [
        Color::Rgb(255, 245, 255),
        Color::Rgb(40, 244, 255),
        Color::Rgb(182, 72, 255),
        Color::Rgb(126, 42, 206),
        Color::Rgb(78, 26, 138),
        Color::Rgb(42, 16, 78),
    ];
    const MAG_RAMP: [Color; 6] = [
        Color::Rgb(255, 242, 248),
        Color::Rgb(255, 58, 178),
        Color::Rgb(236, 42, 136),
        Color::Rgb(166, 28, 102),
        Color::Rgb(102, 20, 72),
        Color::Rgb(58, 12, 46),
    ];
    let glyphs = if state.ascii { ASC } else { UNI };
    let h = u64::from(rect.height);
    let glitch_row = (mix(seed ^ (state.tick / 7)) % h.max(1)) as u16;
    let glitch_on = (state.tick % 19) < 4;
    for x in 0..rect.width {
        let base = mix(seed ^ u64::from(x).wrapping_mul(0x9e37_79b9));
        let len = 5 + (base >> 14) % 13;
        let period = h + len + 1;
        let speed = 1 + (base % 4);
        let head = (base % period + (state.tick / speed) % period) % period;
        let ramp = if (base & 1) == 0 {
            &CYAN_RAMP
        } else {
            &MAG_RAMP
        };
        for tail in 0..len.min(head + 1) {
            let y = head - tail;
            if y >= h {
                continue;
            }
            let n = mix(base ^ y ^ (state.tick / 4));
            let ch = glyphs[(n as usize) % glyphs.len()];
            let shade = ((tail * 6) / len).min(5) as usize;
            let gx = if glitch_on && y as u16 == glitch_row {
                (x + 3) % rect.width
            } else {
                x
            };
            put_drop(
                buf,
                rect,
                gx,
                y as u16,
                ch,
                ramp[shade],
                shade == 0,
                shade >= 4,
                state.reduced_color,
            );
        }
    }
}

/// 4. Thermal amber/gold/crimson reactor ember cascade with rising spark columns.
fn render_reactor(buf: &mut Buffer, rect: Rect, state: &SceneState, seed: u64) {
    const UNI: &[char] = &[
        '▲', '▼', '◆', '◈', '•', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'A', 'F', '+',
        '*',
    ];
    const ASC: &[char] = &[
        '^', 'v', '*', '+', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'A', 'F', ':', '.',
    ];
    const RAMP: [Color; 6] = [
        Color::Rgb(255, 250, 212),
        Color::Rgb(255, 212, 64),
        Color::Rgb(255, 134, 34),
        Color::Rgb(226, 62, 36),
        Color::Rgb(152, 30, 28),
        Color::Rgb(86, 18, 22),
    ];
    let glyphs = if state.ascii { ASC } else { UNI };
    let h = u64::from(rect.height);
    for x in 0..rect.width {
        let base = mix(seed ^ u64::from(x).wrapping_mul(0xbf58_476d));
        let len = 5 + (base >> 16) % 12;
        let period = h + len + 1;
        let speed = 2 + (base % 4);
        let rising = (base & 3) == 0;
        let step = (base % period + (state.tick / speed) % period) % period;
        for tail in 0..len.min(step + 1) {
            let pos = step - tail;
            if pos >= h {
                continue;
            }
            let y = if rising { h - 1 - pos } else { pos };
            let n = mix(base ^ y ^ (state.tick / 7));
            let ch = glyphs[(n as usize) % glyphs.len()];
            let shade = ((tail * 6) / len).min(5) as usize;
            put_drop(
                buf,
                rect,
                x,
                y as u16,
                ch,
                RAMP[shade],
                shade == 0,
                shade >= 4,
                state.reduced_color,
            );
        }
    }
}

/// 5. Genomic ACGT nucleotide cascade woven with pulsing sinusoidal DNA double-helix strands.
fn render_biocode(buf: &mut Buffer, rect: Rect, state: &SceneState, seed: u64) {
    const BASES: &[char] = &['A', 'C', 'G', 'T'];
    const RAMP: [Color; 6] = [
        Color::Rgb(236, 255, 248),
        Color::Rgb(42, 242, 198),
        Color::Rgb(28, 186, 176),
        Color::Rgb(34, 132, 148),
        Color::Rgb(24, 88, 108),
        Color::Rgb(16, 54, 72),
    ];
    render_stream_layer(buf, rect, state, seed, BASES, &RAMP, 2, 5, 5, 13);
    if rect.width < 12 {
        return;
    }
    let phase = state.tick as f64 * 0.14;
    let mid = f64::from(rect.width) * 0.5;
    let amp = (f64::from(rect.width) * 0.18).clamp(3.0, 14.0);
    let rung = if state.ascii { '-' } else { '─' };
    for y in 0..rect.height {
        let a = f64::from(y) * 0.42 - phase;
        let x1 = (mid + a.sin() * amp)
            .round()
            .clamp(0.0, f64::from(rect.width - 1)) as u16;
        let x2 = (mid - a.sin() * amp)
            .round()
            .clamp(0.0, f64::from(rect.width - 1)) as u16;
        let (lo, hi) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
        if y.is_multiple_of(2) && hi > lo + 1 {
            for rx in (lo + 1)..hi {
                put_drop(
                    buf,
                    rect,
                    rx,
                    y,
                    rung,
                    Color::Rgb(54, 142, 136),
                    false,
                    true,
                    state.reduced_color,
                );
            }
        }
        let b1 = BASES[(usize::from(y) + (state.tick as usize / 6)) & 3];
        let b2 = match b1 {
            'A' => 'T',
            'T' => 'A',
            'C' => 'G',
            _ => 'C',
        };
        put_drop(
            buf,
            rect,
            x1,
            y,
            b1,
            Color::Rgb(110, 255, 195),
            true,
            false,
            state.reduced_color,
        );
        put_drop(
            buf,
            rect,
            x2,
            y,
            b2,
            Color::Rgb(255, 198, 72),
            true,
            false,
            state.reduced_color,
        );
    }
}

/// 6. Dual-depth parallax rain: dim slow indigo veil behind crisp silver-cyan foreground drops.
fn render_ghost(buf: &mut Buffer, rect: Rect, state: &SceneState, seed: u64) {
    const BACK_UNI: &[char] = &['·', ':', '┆', '┊', '0', '1'];
    const BACK_ASC: &[char] = &['.', ':', '|', '0', '1'];
    const FORE_UNI: &[char] = &[
        '◈', '◇', '0', '1', '2', '3', '7', '9', 'A', 'E', 'F', 'X', '+',
    ];
    const FORE_ASC: &[char] = &['*', '+', '0', '1', '2', '3', '7', '9', 'A', 'E', 'F', 'X'];
    const BACK_RAMP: [Color; 6] = [
        Color::Rgb(84, 108, 166),
        Color::Rgb(62, 82, 134),
        Color::Rgb(46, 62, 106),
        Color::Rgb(34, 46, 82),
        Color::Rgb(24, 34, 62),
        Color::Rgb(18, 24, 46),
    ];
    const FORE_RAMP: [Color; 6] = [
        Color::Rgb(246, 252, 255),
        Color::Rgb(178, 232, 255),
        Color::Rgb(112, 192, 238),
        Color::Rgb(76, 138, 192),
        Color::Rgb(48, 92, 142),
        Color::Rgb(30, 58, 96),
    ];
    let bg_g = if state.ascii { BACK_ASC } else { BACK_UNI };
    let fg_g = if state.ascii { FORE_ASC } else { FORE_UNI };
    render_stream_layer(
        buf,
        rect,
        state,
        seed ^ 0x1357,
        bg_g,
        &BACK_RAMP,
        4,
        8,
        8,
        22,
    );
    // Sparse high-contrast foreground streams layered cleanly over the veil.
    let h = u64::from(rect.height);
    for x in (0..rect.width).step_by(2) {
        let base = mix(seed ^ 0x2468 ^ u64::from(x).wrapping_mul(0x9e37_79b9));
        let len = 5 + (base >> 16) % 12;
        let period = h + len + 4;
        let speed = 1 + (base % 2);
        let head = (base % period + (state.tick / speed) % period) % period;
        for tail in 0..len.min(head + 1) {
            let y = head - tail;
            if y >= h {
                continue;
            }
            let n = mix(base ^ y ^ (state.tick / 9));
            let ch = fg_g[(n as usize) % fg_g.len()];
            let shade = ((tail * 6) / len).min(5) as usize;
            put_drop(
                buf,
                rect,
                x,
                y as u16,
                ch,
                FORE_RAMP[shade],
                shade == 0,
                shade >= 4,
                state.reduced_color,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_stream_layer(
    buf: &mut Buffer,
    rect: Rect,
    state: &SceneState,
    seed: u64,
    glyphs: &[char],
    ramp: &[Color; 6],
    min_speed: u64,
    speed_span: u64,
    min_len: u64,
    len_span: u64,
) {
    let h = u64::from(rect.height);
    for x in 0..rect.width {
        let base = mix(seed ^ u64::from(x));
        let length = min_len + (base >> 16) % len_span;
        let period = h + length + 1;
        let speed = min_speed + base % speed_span;
        let head = (base % period + (state.tick / speed) % period) % period;
        for tail in 0..length.min(head + 1) {
            let y = head - tail;
            if y >= h {
                continue;
            }
            let n = mix(base ^ y ^ (state.tick / 11));
            let ch = glyphs[(n as usize) % glyphs.len()];
            let shade = ((tail * 6) / length).min(5) as usize;
            put_drop(
                buf,
                rect,
                x,
                y as u16,
                ch,
                ramp[shade],
                shade == 0,
                shade >= 4,
                state.reduced_color,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn test_state(tick: u64, ascii: bool, reduced: bool) -> SceneState<'static> {
        static EMPTY: OnceLock<BTreeMap<String, crate::model::Snapshot>> = OnceLock::new();
        SceneState {
            tick,
            clock: 1_791_072_000,
            seed: 42,
            rotation: 0,
            mesh: crate::mesh::Mesh::Torus,
            camera: Default::default(),
            scope_mode: Default::default(),
            plasma_mode: Default::default(),
            plasma_salt: 0,
            starfield_mode: Default::default(),
            starfield_salt: 0,
            matrix_mode: Default::default(),
            matrix_salt: 0,
            air_projection: Default::default(),
            opsec_ctrl: Default::default(),
            global_threat_ctrl: Default::default(),
            seismic_ctrl: Default::default(),
            radar_ctrl: Default::default(),
            aurora_ctrl: Default::default(),
            accent: Color::Green,
            ascii,
            reduced_color: reduced,
            reactive: false,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            tracking: None,
            audio: None,
            signals: None,
            probe: None,
            observer: ("San Francisco", 37.77, -122.42),
            demo: true,
            snapshots: EMPTY.get_or_init(BTreeMap::new),
        }
    }

    #[test]
    fn all_six_matrix_modes_produce_distinct_animated_frames() {
        let rect = Rect::new(0, 0, 64, 20);
        let mut hashes = Vec::new();
        for mode in MatrixMode::ALL {
            let mut b1 = Buffer::empty(rect);
            render(&mut b1, rect, &test_state(24, false, false), mode, 0);
            let mut b2 = Buffer::empty(rect);
            render(&mut b2, rect, &test_state(40, false, false), mode, 0);
            assert_ne!(b1.content, b2.content, "mode {:?} did not animate", mode);
            let h = b1
                .content
                .iter()
                .fold(0xcbf2_9ce4_8422_2325u64, |mut acc, c| {
                    for byte in format!("{}|{:?};", c.symbol(), c.fg).bytes() {
                        acc = (acc ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
                    }
                    acc
                });
            assert!(!hashes.contains(&h), "duplicate frame for {:?}", mode);
            hashes.push(h);
        }
    }

    #[test]
    fn matrix_modes_are_tiny_and_ascii_safe() {
        for mode in MatrixMode::ALL {
            for (w, h) in [(1, 1), (12, 4), (40, 14), (100, 30)] {
                let rect = Rect::new(0, 0, w, h);
                let mut buf = Buffer::empty(rect);
                render(&mut buf, rect, &test_state(30, true, true), mode, 0);
                assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
            }
        }
    }

    #[test]
    fn stepping_and_tabs_round_trip() {
        let mut m = MatrixMode::Classic;
        for _ in 0..MatrixMode::ALL.len() {
            m = m.step(true);
        }
        assert_eq!(m, MatrixMode::Classic);
        assert_eq!(MatrixMode::Classic.step(false), MatrixMode::Ghost);
        let rects = tab_rects(Rect::new(0, 0, 120, 20), MatrixMode::Glitch);
        assert!(rects.iter().all(|(r, _)| !r.is_empty()));
    }
}
