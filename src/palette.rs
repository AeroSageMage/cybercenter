use ratatui::style::Color;

#[derive(
    Clone, Copy, Debug, Default, Eq, PartialEq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    #[default]
    PhosphorMint,
    AmberCrt,
    ArcticRadar,
    CrimsonOps,
    Ultraviolet,
}

impl ThemeId {
    pub const ALL: [ThemeId; 5] = [
        ThemeId::PhosphorMint,
        ThemeId::AmberCrt,
        ThemeId::ArcticRadar,
        ThemeId::CrimsonOps,
        ThemeId::Ultraviolet,
    ];

    pub const fn next(self) -> Self {
        match self {
            Self::PhosphorMint => Self::AmberCrt,
            Self::AmberCrt => Self::ArcticRadar,
            Self::ArcticRadar => Self::CrimsonOps,
            Self::CrimsonOps => Self::Ultraviolet,
            Self::Ultraviolet => Self::PhosphorMint,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::PhosphorMint => Self::Ultraviolet,
            Self::AmberCrt => Self::PhosphorMint,
            Self::ArcticRadar => Self::AmberCrt,
            Self::CrimsonOps => Self::ArcticRadar,
            Self::Ultraviolet => Self::CrimsonOps,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::PhosphorMint => "Phosphor Mint",
            Self::AmberCrt => "Amber CRT",
            Self::ArcticRadar => "Arctic Radar",
            Self::CrimsonOps => "Crimson Ops",
            Self::Ultraviolet => "Ultraviolet",
        }
    }

    pub const fn config_key(self) -> &'static str {
        match self {
            Self::PhosphorMint => "phosphor_mint",
            Self::AmberCrt => "amber_crt",
            Self::ArcticRadar => "arctic_radar",
            Self::CrimsonOps => "crimson_ops",
            Self::Ultraviolet => "ultraviolet",
        }
    }

    pub const fn short(self) -> &'static str {
        match self {
            Self::PhosphorMint => "MINT",
            Self::AmberCrt => "AMBER",
            Self::ArcticRadar => "ARCTIC",
            Self::CrimsonOps => "CRIMSON",
            Self::Ultraviolet => "UV",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        let norm = key.trim().to_ascii_lowercase().replace('-', "_");
        Self::ALL
            .into_iter()
            .find(|t| t.config_key() == norm || t.short().eq_ignore_ascii_case(&norm))
    }

    pub const fn palette(self) -> Palette {
        match self {
            Self::PhosphorMint => PHOSPHOR_MINT,
            Self::AmberCrt => AMBER_CRT,
            Self::ArcticRadar => ARCTIC_RADAR,
            Self::CrimsonOps => CRIMSON_OPS,
            Self::Ultraviolet => ULTRAVIOLET,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub base: Color,
    pub panel: Color,
    pub bar: Color,
    pub night_bg: Color,
    pub grid: Color,
    pub edge: Color,
    pub muted: Color,
    pub text: Color,
    pub primary: Color,
    pub secondary: Color,
    pub warn: Color,
    pub alert: Color,
    pub reticle: Color,
    pub kernel: Color,
    pub fill_a: Color,
    pub fill_b: Color,
    pub heat: [Color; 7],
}

impl Palette {
    pub fn ink(self, color: Color) -> Color {
        match color {
            Color::Green | Color::LightGreen => self.primary,
            Color::Cyan | Color::LightCyan => self.secondary,
            Color::Yellow | Color::LightYellow => self.warn,
            Color::Red | Color::LightRed => self.alert,
            Color::Magenta | Color::LightMagenta => self.reticle,
            Color::Blue | Color::LightBlue => self.kernel,
            Color::White | Color::Gray => self.text,
            Color::DarkGray => self.muted,
            color => color,
        }
    }

    #[inline(always)]
    pub fn remap_color(self, color: Color) -> Color {
        let Color::Rgb(r, g, b) = color else {
            return color;
        };
        let (packed_gb, slot) = MINT_R_LUT[usize::from(r)];
        if slot == 0xFF || packed_gb != pack_gb(g, b) || self == PHOSPHOR_MINT {
            return color;
        }
        remap_table(self)[usize::from(slot)]
    }
}

const fn pack_gb(g: u8, b: u8) -> u16 {
    ((g as u16) << 8) | b as u16
}

const fn build_mint_r_lut() -> [(u16, u8); 256] {
    let mut lut = [(0u16, 0xFFu8); 256];
    lut[7] = (pack_gb(15, 17), 0);
    lut[11] = (pack_gb(23, 25), 1);
    lut[18] = (pack_gb(37, 37), 2);
    lut[5] = (pack_gb(11, 14), 3);
    lut[33] = (pack_gb(60, 56), 4);
    lut[54] = (pack_gb(86, 77), 5);
    lut[132] = (pack_gb(165, 153), 6);
    lut[221] = (pack_gb(236, 222), 7);
    lut[164] = (pack_gb(248, 177), 8);
    lut[87] = (pack_gb(210, 181), 9);
    lut[253] = (pack_gb(193, 113), 10);
    lut[247] = (pack_gb(146, 130), 11);
    lut[235] = (pack_gb(161, 255), 12);
    lut[209] = (pack_gb(159, 204), 12);
    lut[119] = (pack_gb(165, 194), 13);
    lut[128] = (pack_gb(180, 224), 13);
    lut[31] = (pack_gb(91, 70), 14);
    lut[38] = (pack_gb(91, 73), 14);
    lut[74] = (pack_gb(159, 116), 15);
    lut[95] = (pack_gb(72, 47), 15);
    lut
}

const MINT_R_LUT: [(u16, u8); 256] = build_mint_r_lut();
const SKIP_SPAN_CAP: usize = 32;

#[inline(always)]
fn remap_table(target: Palette) -> [Color; 16] {
    [
        target.base,
        target.panel,
        target.bar,
        target.night_bg,
        target.grid,
        target.edge,
        target.muted,
        target.text,
        target.primary,
        target.secondary,
        target.warn,
        target.alert,
        target.reticle,
        target.kernel,
        target.fill_a,
        target.fill_b,
    ]
}

#[inline(always)]
fn remap_color_fast(table: &[Color; 16], color: Color) -> Color {
    let Color::Rgb(r, g, b) = color else {
        return color;
    };
    let (packed_gb, slot) = MINT_R_LUT[usize::from(r)];
    if slot != 0xFF && packed_gb == pack_gb(g, b) {
        return table[usize::from(slot)];
    }
    color
}

#[inline(always)]
fn remap_cell_fast(cell: &mut ratatui::buffer::Cell, table: &[Color; 16]) {
    cell.fg = remap_color_fast(table, cell.fg);
    cell.bg = remap_color_fast(table, cell.bg);
}

#[inline(always)]
fn remap_slice_fast(slice: &mut [ratatui::buffer::Cell], table: &[Color; 16]) {
    for cell in slice {
        remap_cell_fast(cell, table);
    }
}

pub fn remap_buffer(
    buf: &mut ratatui::buffer::Buffer,
    area: ratatui::layout::Rect,
    target: Palette,
) {
    remap_buffer_skip(buf, area, target, &[]);
}

fn collect_skip_spans(
    skip: &[ratatui::layout::Rect],
    y: u16,
    left: u16,
    right: u16,
    out: &mut [(u16, u16); SKIP_SPAN_CAP],
) -> Option<usize> {
    let mut n = 0;
    for r in skip {
        if y < r.top() || y >= r.bottom() {
            continue;
        }
        let l = r.left().max(left);
        let rr = r.right().min(right);
        if l < rr {
            if n == out.len() {
                return None;
            }
            out[n] = (l, rr);
            n += 1;
        }
    }
    Some(n)
}

fn merge_skip_spans(spans: &mut [(u16, u16)], n: usize) -> usize {
    spans[..n].sort_unstable_by_key(|span| span.0);
    let mut out = 0;
    for i in 0..n {
        let (l, r) = spans[i];
        if out > 0 && l <= spans[out - 1].1 {
            spans[out - 1].1 = spans[out - 1].1.max(r);
        } else {
            spans[out] = (l, r);
            out += 1;
        }
    }
    out
}

fn remap_row_spans(
    slice: &mut [ratatui::buffer::Cell],
    left: u16,
    spans: &[(u16, u16)],
    table: &[Color; 16],
) {
    let mut cur = 0usize;
    for &(l, r) in spans {
        let start = usize::from(l.saturating_sub(left)).min(slice.len());
        let stop = usize::from(r.saturating_sub(left)).min(slice.len());
        if cur < start {
            remap_slice_fast(&mut slice[cur..start], table);
        }
        cur = cur.max(stop);
    }
    if cur < slice.len() {
        remap_slice_fast(&mut slice[cur..], table);
    }
}

fn remap_row_scan(
    slice: &mut [ratatui::buffer::Cell],
    left: u16,
    y: u16,
    skip: &[ratatui::layout::Rect],
    table: &[Color; 16],
) {
    for (off, cell) in slice.iter_mut().enumerate() {
        let x = left.saturating_add(off as u16);
        let skipped = skip
            .iter()
            .any(|r| y >= r.top() && y < r.bottom() && x >= r.left() && x < r.right());
        if !skipped {
            remap_cell_fast(cell, table);
        }
    }
}

pub fn remap_buffer_skip(
    buf: &mut ratatui::buffer::Buffer,
    area: ratatui::layout::Rect,
    target: Palette,
    skip: &[ratatui::layout::Rect],
) {
    if target == PHOSPHOR_MINT {
        return;
    }
    let clipped = area.intersection(buf.area);
    if clipped.is_empty() {
        return;
    }
    let table = remap_table(target);
    let buf_w = usize::from(buf.area.width);
    let x0 = usize::from(clipped.left() - buf.area.x);
    let x1 = x0 + usize::from(clipped.width);
    let mut spans = [(0u16, 0u16); SKIP_SPAN_CAP];
    for y in clipped.top()..clipped.bottom() {
        let row = usize::from(y - buf.area.y) * buf_w;
        let slice = &mut buf.content[row + x0..row + x1];
        match collect_skip_spans(skip, y, clipped.left(), clipped.right(), &mut spans) {
            Some(n) => {
                let merged = merge_skip_spans(&mut spans, n);
                remap_row_spans(slice, clipped.left(), &spans[..merged], &table);
            }
            None => remap_row_scan(slice, clipped.left(), y, skip, &table),
        }
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb(r, g, b)
}

const PHOSPHOR_MINT: Palette = Palette {
    base: rgb(7, 15, 17),
    panel: rgb(11, 23, 25),
    bar: rgb(18, 37, 37),
    night_bg: rgb(5, 11, 14),
    grid: rgb(33, 60, 56),
    edge: rgb(54, 86, 77),
    muted: rgb(132, 165, 153),
    text: rgb(221, 236, 222),
    primary: rgb(164, 248, 177),
    secondary: rgb(87, 210, 181),
    warn: rgb(253, 193, 113),
    alert: rgb(247, 146, 130),
    reticle: rgb(235, 161, 255),
    kernel: rgb(119, 165, 194),
    fill_a: rgb(31, 91, 70),
    fill_b: rgb(74, 159, 116),
    heat: [
        rgb(21, 48, 42),
        rgb(32, 82, 63),
        rgb(54, 130, 80),
        rgb(98, 183, 99),
        rgb(164, 248, 177),
        rgb(253, 193, 113),
        rgb(255, 238, 180),
    ],
};

const AMBER_CRT: Palette = Palette {
    base: rgb(16, 10, 4),
    panel: rgb(27, 17, 7),
    bar: rgb(43, 28, 10),
    night_bg: rgb(10, 6, 3),
    grid: rgb(67, 45, 18),
    edge: rgb(96, 66, 26),
    muted: rgb(174, 132, 78),
    text: rgb(247, 232, 198),
    primary: rgb(255, 190, 80),
    secondary: rgb(255, 134, 64),
    warn: rgb(255, 220, 120),
    alert: rgb(255, 91, 74),
    reticle: rgb(255, 117, 164),
    kernel: rgb(199, 146, 86),
    fill_a: rgb(105, 63, 18),
    fill_b: rgb(183, 105, 28),
    heat: [
        rgb(48, 25, 7),
        rgb(82, 42, 9),
        rgb(126, 64, 13),
        rgb(178, 94, 22),
        rgb(224, 134, 36),
        rgb(255, 190, 80),
        rgb(255, 232, 157),
    ],
};

const ARCTIC_RADAR: Palette = Palette {
    base: rgb(4, 13, 22),
    panel: rgb(7, 22, 34),
    bar: rgb(11, 32, 47),
    night_bg: rgb(2, 8, 15),
    grid: rgb(24, 58, 75),
    edge: rgb(38, 88, 105),
    muted: rgb(112, 158, 171),
    text: rgb(225, 244, 250),
    primary: rgb(105, 240, 220),
    secondary: rgb(99, 180, 255),
    warn: rgb(255, 209, 102),
    alert: rgb(255, 99, 118),
    reticle: rgb(188, 145, 255),
    kernel: rgb(113, 207, 255),
    fill_a: rgb(20, 82, 101),
    fill_b: rgb(41, 139, 154),
    heat: [
        rgb(8, 39, 56),
        rgb(13, 67, 86),
        rgb(22, 101, 113),
        rgb(43, 143, 132),
        rgb(105, 240, 220),
        rgb(154, 231, 255),
        rgb(229, 250, 255),
    ],
};

const CRIMSON_OPS: Palette = Palette {
    base: rgb(20, 5, 8),
    panel: rgb(32, 9, 13),
    bar: rgb(48, 15, 18),
    night_bg: rgb(12, 3, 5),
    grid: rgb(78, 28, 29),
    edge: rgb(112, 45, 40),
    muted: rgb(181, 125, 116),
    text: rgb(248, 228, 219),
    primary: rgb(255, 93, 89),
    secondary: rgb(255, 151, 92),
    warn: rgb(255, 196, 99),
    alert: rgb(255, 64, 112),
    reticle: rgb(255, 105, 180),
    kernel: rgb(198, 126, 164),
    fill_a: rgb(106, 28, 31),
    fill_b: rgb(174, 47, 48),
    heat: [
        rgb(55, 12, 18),
        rgb(91, 20, 27),
        rgb(136, 31, 38),
        rgb(190, 48, 51),
        rgb(255, 93, 89),
        rgb(255, 151, 92),
        rgb(255, 213, 154),
    ],
};

const ULTRAVIOLET: Palette = Palette {
    base: rgb(11, 7, 24),
    panel: rgb(18, 12, 37),
    bar: rgb(29, 19, 54),
    night_bg: rgb(6, 4, 15),
    grid: rgb(49, 36, 82),
    edge: rgb(76, 56, 117),
    muted: rgb(157, 140, 190),
    text: rgb(233, 226, 252),
    primary: rgb(185, 132, 255),
    secondary: rgb(109, 213, 255),
    warn: rgb(255, 196, 107),
    alert: rgb(255, 100, 139),
    reticle: rgb(240, 112, 255),
    kernel: rgb(141, 156, 255),
    fill_a: rgb(70, 45, 126),
    fill_b: rgb(113, 72, 183),
    heat: [
        rgb(32, 20, 68),
        rgb(54, 31, 105),
        rgb(84, 45, 148),
        rgb(123, 68, 194),
        rgb(185, 132, 255),
        rgb(240, 112, 255),
        rgb(250, 190, 255),
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{buffer::Buffer, layout::Rect};

    const REFERENCE_MAP: [((u8, u8, u8), usize); 20] = [
        ((7, 15, 17), 0),
        ((11, 23, 25), 1),
        ((18, 37, 37), 2),
        ((5, 11, 14), 3),
        ((33, 60, 56), 4),
        ((54, 86, 77), 5),
        ((132, 165, 153), 6),
        ((221, 236, 222), 7),
        ((164, 248, 177), 8),
        ((87, 210, 181), 9),
        ((253, 193, 113), 10),
        ((247, 146, 130), 11),
        ((235, 161, 255), 12),
        ((209, 159, 204), 12),
        ((119, 165, 194), 13),
        ((128, 180, 224), 13),
        ((31, 91, 70), 14),
        ((38, 91, 73), 14),
        ((74, 159, 116), 15),
        ((95, 72, 47), 15),
    ];

    fn reference_table(target: Palette) -> [Color; 16] {
        [
            target.base,
            target.panel,
            target.bar,
            target.night_bg,
            target.grid,
            target.edge,
            target.muted,
            target.text,
            target.primary,
            target.secondary,
            target.warn,
            target.alert,
            target.reticle,
            target.kernel,
            target.fill_a,
            target.fill_b,
        ]
    }

    fn reference_remap_color(target: Palette, color: Color) -> Color {
        if target == PHOSPHOR_MINT {
            return color;
        }
        let Color::Rgb(r, g, b) = color else {
            return color;
        };
        let table = reference_table(target);
        for (key, slot) in REFERENCE_MAP {
            if key == (r, g, b) {
                return table[slot];
            }
        }
        color
    }

    fn reference_remap_skip(buf: &mut Buffer, area: Rect, target: Palette, skip: &[Rect]) {
        if target == PHOSPHOR_MINT {
            return;
        }
        let clipped = area.intersection(buf.area);
        if clipped.is_empty() {
            return;
        }
        for y in clipped.top()..clipped.bottom() {
            for x in clipped.left()..clipped.right() {
                let skipped = skip
                    .iter()
                    .any(|r| y >= r.top() && y < r.bottom() && x >= r.left() && x < r.right());
                if !skipped {
                    let cell = &mut buf[(x, y)];
                    cell.fg = reference_remap_color(target, cell.fg);
                    cell.bg = reference_remap_color(target, cell.bg);
                }
            }
        }
    }

    fn seeded_buffer(area: Rect) -> Buffer {
        let mut buf = Buffer::empty(area);
        for (i, cell) in buf.content.iter_mut().enumerate() {
            let ((r, g, b), _) = REFERENCE_MAP[i % REFERENCE_MAP.len()];
            cell.fg = rgb(r, g, b);
            cell.bg = if i % 3 == 0 {
                rgb(1, 2, 3)
            } else {
                rgb(b, r, g)
            };
        }
        buf
    }

    fn luminance(color: Color) -> f32 {
        let Color::Rgb(r, g, b) = color else {
            panic!("theme colors must be RGB");
        };
        0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let high = luminance(a).max(luminance(b)) + 12.92;
        let low = luminance(a).min(luminance(b)) + 12.92;
        high / low
    }

    #[test]
    fn all_themes_are_unique_and_cycle_in_order() {
        assert_eq!(ThemeId::ALL.len(), 5);
        for (index, theme) in ThemeId::ALL.into_iter().enumerate() {
            let next = ThemeId::ALL[(index + 1) % ThemeId::ALL.len()];
            let prev = ThemeId::ALL[(index + ThemeId::ALL.len() - 1) % ThemeId::ALL.len()];
            assert_eq!(theme.next(), next);
            assert_eq!(theme.prev(), prev);
            assert_eq!(theme.next().prev(), theme);
            assert!(!theme.name().is_empty());
            assert!(!theme.config_key().is_empty());
        }
    }

    #[test]
    fn serde_keys_are_snake_case() {
        for theme in ThemeId::ALL {
            let json = serde_json::to_string(&theme).unwrap();
            assert_eq!(json, format!("\"{}\"", theme.config_key()));
            assert_eq!(serde_json::from_str::<ThemeId>(&json).unwrap(), theme);
        }
    }

    #[test]
    fn phosphor_mint_matches_legacy_theme_constants() {
        let palette = ThemeId::PhosphorMint.palette();
        assert_eq!(palette.base, rgb(7, 15, 17));
        assert_eq!(palette.panel, rgb(11, 23, 25));
        assert_eq!(palette.bar, rgb(18, 37, 37));
        assert_eq!(palette.night_bg, rgb(5, 11, 14));
        assert_eq!(palette.grid, rgb(33, 60, 56));
        assert_eq!(palette.edge, rgb(54, 86, 77));
        assert_eq!(palette.muted, rgb(132, 165, 153));
        assert_eq!(palette.text, rgb(221, 236, 222));
        assert_eq!(palette.primary, rgb(164, 248, 177));
        assert_eq!(palette.secondary, rgb(87, 210, 181));
        assert_eq!(palette.warn, rgb(253, 193, 113));
        assert_eq!(palette.alert, rgb(247, 146, 130));
        assert_eq!(palette.reticle, rgb(235, 161, 255));
        assert_eq!(palette.kernel, rgb(119, 165, 194));
    }

    #[test]
    fn every_theme_has_readable_core_contrast() {
        for theme in ThemeId::ALL {
            let palette = theme.palette();
            assert!(
                contrast(palette.text, palette.base) > 7.0,
                "{}",
                theme.name()
            );
            assert!(
                contrast(palette.primary, palette.base) > 5.0,
                "{}",
                theme.name()
            );
            assert!(
                contrast(palette.secondary, palette.base) > 4.0,
                "{}",
                theme.name()
            );
            assert!(
                contrast(palette.alert, palette.base) > 3.5,
                "{}",
                theme.name()
            );
        }
    }

    #[test]
    fn heat_maps_have_seven_distinct_rgb_steps() {
        for theme in ThemeId::ALL {
            let heat = theme.palette().heat;
            assert_eq!(heat.len(), 7);
            for pair in heat.windows(2) {
                assert_ne!(pair[0], pair[1]);
                assert!(matches!(pair[0], Color::Rgb(..)));
                assert!(matches!(pair[1], Color::Rgb(..)));
            }
        }
    }

    #[test]
    fn ink_maps_semantic_colors_to_active_palette() {
        let palette = ThemeId::Ultraviolet.palette();
        assert_eq!(palette.ink(Color::Green), palette.primary);
        assert_eq!(palette.ink(Color::LightCyan), palette.secondary);
        assert_eq!(palette.ink(Color::Yellow), palette.warn);
        assert_eq!(palette.ink(Color::LightRed), palette.alert);
        assert_eq!(palette.ink(Color::Magenta), palette.reticle);
        assert_eq!(palette.ink(Color::Blue), palette.kernel);
        assert_eq!(palette.ink(Color::White), palette.text);
        assert_eq!(palette.ink(Color::DarkGray), palette.muted);
        assert_eq!(palette.ink(Color::Indexed(42)), Color::Indexed(42));
    }
    #[test]
    fn all_mint_rgb_triples_match_reference_across_themes() {
        for theme in ThemeId::ALL {
            let palette = theme.palette();
            for ((r, g, b), _) in REFERENCE_MAP {
                let color = rgb(r, g, b);
                assert_eq!(
                    palette.remap_color(color),
                    reference_remap_color(palette, color),
                    "{} {:?}",
                    theme.name(),
                    color
                );
            }
        }
    }

    #[test]
    fn non_matching_and_non_rgb_colors_stay_untouched() {
        let unchanged = [
            Color::Reset,
            Color::Green,
            Color::Indexed(42),
            rgb(1, 2, 3),
            rgb(7, 15, 18),
            rgb(8, 15, 17),
            rgb(255, 238, 180),
        ];
        for theme in ThemeId::ALL {
            let palette = theme.palette();
            for color in unchanged {
                assert_eq!(palette.remap_color(color), color);
            }
        }
    }

    #[test]
    fn overlapping_unsorted_skip_rects_are_bit_exact() {
        let area = Rect::new(0, 0, 40, 12);
        let target = ThemeId::AmberCrt.palette();
        let mut skip = Vec::new();
        for i in 0..24u16 {
            let x = (71u16 - i * 3) % 37;
            skip.push(Rect::new(x, 0, 4, 12));
        }
        let mut actual = seeded_buffer(area);
        let mut reference = actual.clone();
        remap_buffer_skip(&mut actual, area, target, &skip);
        reference_remap_skip(&mut reference, area, target, &skip);
        assert_eq!(actual, reference);
    }

    #[test]
    fn more_than_32_skip_rects_fall_back_without_dropping_any() {
        let area = Rect::new(0, 0, 40, 12);
        let target = ThemeId::Ultraviolet.palette();
        let mut skip = Vec::new();
        for i in 0..40u16 {
            skip.push(Rect::new((i * 7) % 38, 0, 3, 12));
        }
        let mut actual = seeded_buffer(area);
        let mut reference = actual.clone();
        remap_buffer_skip(&mut actual, area, target, &skip);
        reference_remap_skip(&mut reference, area, target, &skip);
        assert_eq!(actual, reference);
    }

    #[test]
    fn touching_skip_spans_merge_and_stay_bit_exact() {
        let area = Rect::new(0, 0, 32, 8);
        let target = ThemeId::ArcticRadar.palette();
        let skip = [
            Rect::new(12, 0, 8, 8),
            Rect::new(6, 0, 6, 8),
            Rect::new(0, 0, 6, 8),
            Rect::new(20, 0, 2, 8),
        ];
        let mut actual = seeded_buffer(area);
        let mut reference = actual.clone();
        remap_buffer_skip(&mut actual, area, target, &skip);
        reference_remap_skip(&mut reference, area, target, &skip);
        assert_eq!(actual, reference);
    }

    #[test]
    fn non_zero_buffer_origin_is_bit_exact() {
        let buf_area = Rect::new(7, 5, 30, 9);
        let draw_area = Rect::new(3, 2, 36, 12);
        let target = ThemeId::CrimsonOps.palette();
        let skip = [Rect::new(10, 5, 5, 4), Rect::new(24, 8, 6, 4)];
        let mut actual = seeded_buffer(buf_area);
        let mut reference = actual.clone();
        remap_buffer_skip(&mut actual, draw_area, target, &skip);
        reference_remap_skip(&mut reference, draw_area, target, &skip);
        assert_eq!(actual, reference);
    }
}
