//! Display-space values reproduced from the official topographically shifted browse PNG.
use std::{io::Read, sync::OnceLock};

pub(crate) const W: usize = 384;
pub(crate) const H: usize = 240;
const DATA: &[u8] = include_bytes!("providers/fixtures/rimfax/sol-00909.rf09");
const HEADER: [u8; 8] = [b'R', b'F', b'0', b'9', 0x80, 0x01, 0xf0, 0x00];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    Tone,
    Texture,
}

pub(crate) fn raster() -> &'static [u8] {
    static IMG: OnceLock<Vec<u8>> = OnceLock::new();
    IMG.get_or_init(|| {
        assert_eq!(DATA.get(..8), Some(&HEADER[..]));
        let mut out = Vec::with_capacity(W * H);
        flate2::read::ZlibDecoder::new(&DATA[8..])
            .take((W * H + 1) as u64)
            .read_to_end(&mut out)
            .expect("pinned radar browse fixture");
        assert_eq!(out.len(), W * H);
        out
    })
}

pub(crate) fn level(x: usize, y: usize, mode: Mode) -> u8 {
    let p = raster()[y.min(H - 1) * W + x.min(W - 1)];
    match mode {
        Mode::Tone => p >> 4,
        Mode::Texture => p & 15,
    }
}

pub(crate) fn at(x: usize, y: usize) -> (f32, f32) {
    (
        150. * (x.min(W - 1) as f32 + 0.5) / W as f32,
        10. + 280. * (y.min(H - 1) as f32 + 0.5) / H as f32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_is_bounded_and_retains_independent_display_layers() {
        assert_eq!(raster().len(), W * H);
        assert_ne!(level(120, 46, Mode::Tone), level(120, 46, Mode::Texture));
        assert!(raster().windows(2).any(|p| p[0] != p[1]));
        let (x0, y0) = at(0, 0);
        let (x1, y1) = at(W - 1, H - 1);
        assert!(x0 > 0. && x1 < 150. && y0 > 10. && y1 < 290.);
    }
}
