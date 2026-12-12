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
        if self == PHOSPHOR_MINT {
            return color;
        }
        let Color::Rgb(r, g, b) = color else {
            return color;
        };
        match (r, g, b) {
            (7, 15, 17) => self.base,
            (11, 23, 25) => self.panel,
            (18, 37, 37) => self.bar,
            (5, 11, 14) => self.night_bg,
            (33, 60, 56) => self.grid,
            (54, 86, 77) => self.edge,
            (132, 165, 153) => self.muted,
            (221, 236, 222) => self.text,
            (164, 248, 177) => self.primary,
            (87, 210, 181) => self.secondary,
            (253, 193, 113) => self.warn,
            (247, 146, 130) => self.alert,
            (235, 161, 255) | (209, 159, 204) => self.reticle,
            (119, 165, 194) | (128, 180, 224) => self.kernel,
            (31, 91, 70) | (38, 91, 73) => self.fill_a,
            (74, 159, 116) | (95, 72, 47) => self.fill_b,
            _ => color,
        }
    }
}

pub fn remap_buffer(
    buf: &mut ratatui::buffer::Buffer,
    area: ratatui::layout::Rect,
    target: Palette,
) {
    remap_buffer_skip(buf, area, target, &[]);
}

fn collect_skip_spans(skip: &[ratatui::layout::Rect], y: u16, out: &mut [(u16, u16); 16]) -> usize {
    let mut n = 0;
    for r in skip {
        if y >= r.top() && y < r.bottom() && n < out.len() {
            out[n] = (r.left(), r.right());
            n += 1;
        }
    }
    n
}

fn remap_row(
    slice: &mut [ratatui::buffer::Cell],
    left: u16,
    spans: &[(u16, u16)],
    target: Palette,
) {
    if spans.is_empty() {
        for cell in slice {
            cell.fg = target.remap_color(cell.fg);
            cell.bg = target.remap_color(cell.bg);
        }
        return;
    }
    for (off, cell) in slice.iter_mut().enumerate() {
        let x = left + off as u16;
        if !spans.iter().any(|&(l, r)| x >= l && x < r) {
            cell.fg = target.remap_color(cell.fg);
            cell.bg = target.remap_color(cell.bg);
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
    let buf_w = usize::from(buf.area.width);
    let x0 = usize::from(clipped.left() - buf.area.x);
    let x1 = x0 + usize::from(clipped.width);
    let mut spans = [(0u16, 0u16); 16];
    for y in clipped.top()..clipped.bottom() {
        let n = collect_skip_spans(skip, y, &mut spans);
        let row = usize::from(y - buf.area.y) * buf_w;
        remap_row(
            &mut buf.content[row + x0..row + x1],
            clipped.left(),
            &spans[..n],
            target,
        );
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
}
