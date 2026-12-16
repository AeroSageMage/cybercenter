//! RGBA row operations. Each packed product fits in a 16-bit lane:
//! 255 * (256 - a) + 255 * a <= 65280.
const RB: u32 = 0x00FF_00FF;
const G: u32 = 0x0000_FF00;

#[inline(always)]
fn packed(rgb: [u8; 3]) -> u32 {
    u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0])
}

#[inline(always)]
fn over(dst: u32, src: u32, a: u32) -> u32 {
    let inv = 256 - a;
    let rb = (dst & RB) * inv + (src & RB) * a;
    let g = (dst & G) * inv + (src & G) * a;
    0xff00_0000 | ((rb >> 8) & RB) | ((g >> 8) & G)
}

#[inline(always)]
pub(super) fn blend<const ADD: bool>(px: &mut [u8; 4], rgb: [u8; 3], a: u32) {
    if a == 0 {
        return;
    }
    let src = packed(rgb);
    let src = if ADD && a > 225 {
        // Blending toward white gives c + floor((255 - c) * hot / 256).
        over(src, 0x00ff_ffff, ((a - 225) * 313) >> 7)
    } else {
        src
    };
    let new = over(u32::from_le_bytes(*px), src, a).to_le_bytes();
    if ADD {
        *px = [px[0].max(new[0]), px[1].max(new[1]), px[2].max(new[2]), 255];
    } else {
        *px = new;
    }
}

#[inline]
fn span_scalar(row: &mut [u8], rgb: [u8; 3], a: u32) {
    let src = packed(rgb);
    for px in row.as_chunks_mut::<4>().0 {
        *px = over(u32::from_le_bytes(*px), src, a).to_le_bytes();
    }
}

fn scan_scalar(row: &mut [u8], bg: u32, mul: u16) {
    for px in row.as_chunks_mut::<4>().0 {
        if u32::from_ne_bytes(*px) != bg {
            for c in &mut px[..3] {
                *c = ((u16::from(*c) * mul) >> 8) as u8;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Halo {
    cx: f32,
    dy2: f32,
    core: f32,
    inv_gr: f32,
    scale: f32,
    rgb: [u8; 3],
}

#[inline]
fn halo_scalar<const ADD: bool>(row: &mut [u8], x0: usize, h: Halo) {
    for (i, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let dx = (x0 + i) as f32 + 0.5 - h.cx;
        let d = (dx * dx + h.dy2).sqrt();
        let a = (super::stroke_weight_fast(d, h.core, h.inv_gr) * h.scale) as u32;
        blend::<ADD>(px, h.rgb, a);
    }
}

#[inline]
pub(super) fn blend_span_over(row: &mut [u8], rgb: [u8; 3], a: u32) {
    if a == 0 {
        return;
    }
    // The public span and block APIs historically scaled (and truncated)
    // the source even for out-of-range alpha, with zero destination weight.
    if a > 256 {
        let src = rgb.map(|c| (u32::from(c).wrapping_mul(a) >> 8) as u8);
        return span_scalar(row, src, 256);
    }
    #[cfg(target_arch = "x86_64")]
    if row.len() >= 32 && is_x86_feature_detected!("avx2") {
        // SAFETY: the CPU supports AVX2.
        return unsafe { avx::span(row, rgb, a) };
    }
    #[cfg(all(target_arch = "aarch64", target_endian = "little"))]
    if row.len() >= 16 && std::arch::is_aarch64_feature_detected!("neon") {
        // SAFETY: the CPU supports NEON.
        return unsafe { neon::span(row, rgb, a) };
    }
    span_scalar(row, rgb, a);
}

#[inline]
pub(super) fn apply_micro_scanlines_row(row: &mut [u8], bg: u32, mul: u16) {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: the CPU supports AVX2.
        return unsafe { avx::scan(row, bg, mul) };
    }
    #[cfg(all(target_arch = "aarch64", target_endian = "little"))]
    if std::arch::is_aarch64_feature_detected!("neon") {
        // SAFETY: the CPU supports NEON.
        return unsafe { neon::scan(row, bg, mul) };
    }
    scan_scalar(row, bg, mul);
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn dot_glow_halo_row(
    row: &mut [u8],
    x0: usize,
    cx: f32,
    dy2: f32,
    inv_gr: f32,
    a_scale: f32,
    rgb: [u8; 3],
    additive: bool,
) {
    if additive {
        offset_halo_row::<true>(row, x0, cx, dy2, 0.0, inv_gr, a_scale, rgb);
    } else {
        offset_halo_row::<false>(row, x0, cx, dy2, 0.0, inv_gr, a_scale, rgb);
    }
}

// Preserve the offset in (d - core) * inv_gr for negative radii as well.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn offset_halo_row<const ADD: bool>(
    row: &mut [u8],
    x0: usize,
    cx: f32,
    dy2: f32,
    core: f32,
    inv_gr: f32,
    a_scale: f32,
    rgb: [u8; 3],
) {
    let h = Halo {
        core,
        cx,
        dy2,
        inv_gr,
        scale: a_scale,
        rgb,
    };
    // Even a zero-radius dot has an AA edge and a full-strength sample
    // at d == 0. Keep those one or two rows on the full coverage formula.
    if dy2 < 0.81 {
        return halo_scalar::<ADD>(row, x0, h);
    }
    #[cfg(target_arch = "x86_64")]
    if row.len() >= 32 && is_x86_feature_detected!("avx2") {
        // SAFETY: the CPU supports AVX2.
        return unsafe { avx::halo::<ADD>(row, x0, h) };
    }
    #[cfg(all(target_arch = "aarch64", target_endian = "little"))]
    if row.len() >= 16 && std::arch::is_aarch64_feature_detected!("neon") {
        // SAFETY: the CPU supports NEON.
        return unsafe { neon::halo::<ADD>(row, x0, h) };
    }
    halo_scalar::<ADD>(row, x0, h);
}

#[cfg(target_arch = "x86_64")]
mod avx {
    use super::*;
    use std::arch::x86_64::*;

    #[target_feature(enable = "avx2")]
    fn load(block: &[u8; 32]) -> __m256i {
        // SAFETY: the array contains exactly one unaligned vector.
        unsafe { _mm256_loadu_si256(block.as_ptr().cast()) }
    }

    #[target_feature(enable = "avx2")]
    fn store(block: &mut [u8; 32], v: __m256i) {
        // SAFETY: the array contains exactly one writable vector.
        unsafe { _mm256_storeu_si256(block.as_mut_ptr().cast(), v) }
    }

    // Low and high bytes are separate lanes. Arithmetic wraps modulo
    // 2^16, so dst*256 + (src-dst)*a is exact even for negative deltas.
    #[target_feature(enable = "avx2")]
    fn mix(dst: __m256i, src: __m256i, a: __m256i) -> __m256i {
        let delta = _mm256_sub_epi16(src, dst);
        _mm256_add_epi16(_mm256_slli_epi16::<8>(dst), _mm256_mullo_epi16(delta, a))
    }

    #[target_feature(enable = "avx2")]
    fn composite(dst: __m256i, src: __m256i, a: __m256i) -> __m256i {
        let mask = _mm256_set1_epi32(RB as i32);
        let rb = mix(_mm256_and_si256(dst, mask), _mm256_and_si256(src, mask), a);
        let ga = mix(_mm256_srli_epi16::<8>(dst), _mm256_srli_epi16::<8>(src), a);
        let rgb = _mm256_or_si256(_mm256_srli_epi16::<8>(rb), _mm256_andnot_si256(mask, ga));
        _mm256_or_si256(rgb, _mm256_set1_epi32(-0x0100_0000))
    }

    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn span(row: &mut [u8], rgb: [u8; 3], a: u32) {
        let src = _mm256_set1_epi32(packed(rgb) as i32);
        let weight = _mm256_set1_epi16(a as i16);
        let (blocks, tail) = row.as_chunks_mut::<32>();
        for block in blocks {
            store(block, composite(load(block), src, weight));
        }
        span_scalar(tail, rgb, a);
    }

    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn scan(row: &mut [u8], bg: u32, mul: u16) {
        let mask = _mm256_set1_epi32(RB as i32);
        let factor = _mm256_set1_epi16(mul as i16);
        let (blocks, tail) = row.as_chunks_mut::<32>();
        for block in blocks {
            let dst = load(block);
            let keep = _mm256_or_si256(
                _mm256_cmpeq_epi32(dst, _mm256_set1_epi32(bg as i32)),
                _mm256_set1_epi32(-0x0100_0000),
            );
            let rb = _mm256_mullo_epi16(_mm256_and_si256(dst, mask), factor);
            let ga = _mm256_mullo_epi16(_mm256_srli_epi16::<8>(dst), factor);
            let dim = _mm256_or_si256(_mm256_srli_epi16::<8>(rb), _mm256_andnot_si256(mask, ga));
            store(block, _mm256_blendv_epi8(dim, dst, keep));
        }
        scan_scalar(tail, bg, mul);
    }

    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn halo<const ADD: bool>(row: &mut [u8], x0: usize, h: Halo) {
        let (blocks, tail) = row.as_chunks_mut::<32>();
        let src = _mm256_set1_epi32(packed(h.rgb) as i32);
        let mut x = _mm256_add_ps(
            _mm256_set1_ps(x0 as f32),
            _mm256_setr_ps(0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5),
        );
        for block in &mut *blocks {
            let dx = _mm256_sub_ps(x, _mm256_set1_ps(h.cx));
            let d = _mm256_sqrt_ps(_mm256_add_ps(_mm256_mul_ps(dx, dx), _mm256_set1_ps(h.dy2)));
            let d = _mm256_sub_ps(d, _mm256_set1_ps(h.core));
            let t = _mm256_max_ps(
                _mm256_setzero_ps(),
                _mm256_sub_ps(
                    _mm256_set1_ps(1.0),
                    _mm256_mul_ps(d, _mm256_set1_ps(h.inv_gr)),
                ),
            );
            let glow = _mm256_mul_ps(_mm256_mul_ps(t, t), _mm256_set1_ps(0.22));
            let a = _mm256_cvttps_epi32(_mm256_mul_ps(glow, _mm256_set1_ps(h.scale)));
            let weights = _mm256_or_si256(a, _mm256_slli_epi32::<16>(a));
            let dst = load(block);
            let new = composite(dst, src, weights);
            let out = if ADD { _mm256_max_epu8(dst, new) } else { new };
            let zero = _mm256_cmpeq_epi32(a, _mm256_setzero_si256());
            store(block, _mm256_blendv_epi8(out, dst, zero));
            x = _mm256_add_ps(x, _mm256_set1_ps(8.0));
        }
        halo_scalar::<ADD>(tail, x0 + blocks.len() * 8, h);
    }
}

#[cfg(all(target_arch = "aarch64", target_endian = "little"))]
mod neon {
    use super::*;
    use std::arch::aarch64::*;

    #[target_feature(enable = "neon")]
    fn load(block: &[u8; 16]) -> uint8x16_t {
        // SAFETY: the array contains exactly one unaligned vector.
        unsafe { vld1q_u8(block.as_ptr()) }
    }

    #[target_feature(enable = "neon")]
    fn store(block: &mut [u8; 16], v: uint8x16_t) {
        // SAFETY: the array contains exactly one writable vector.
        unsafe { vst1q_u8(block.as_mut_ptr(), v) }
    }

    #[target_feature(enable = "neon")]
    fn mix(dst: uint16x8_t, src: uint16x8_t, a: uint16x8_t) -> uint16x8_t {
        vmlaq_u16(vshlq_n_u16::<8>(dst), vsubq_u16(src, dst), a)
    }

    #[target_feature(enable = "neon")]
    fn composite(dst: uint8x16_t, src: uint16x8_t, a: uint16x8_t) -> uint8x16_t {
        let dst = vreinterpretq_u16_u8(dst);
        let mask = vdupq_n_u16(255);
        let rb = mix(vandq_u16(dst, mask), vandq_u16(src, mask), a);
        let ga = mix(vshrq_n_u16::<8>(dst), vshrq_n_u16::<8>(src), a);
        let rgb = vbslq_u16(mask, vshrq_n_u16::<8>(rb), ga);
        vreinterpretq_u8_u32(vorrq_u32(
            vreinterpretq_u32_u16(rgb),
            vdupq_n_u32(0xff00_0000),
        ))
    }

    #[target_feature(enable = "neon")]
    pub(super) unsafe fn span(row: &mut [u8], rgb: [u8; 3], a: u32) {
        let src = vreinterpretq_u16_u32(vdupq_n_u32(packed(rgb)));
        let weight = vdupq_n_u16(a as u16);
        let (blocks, tail) = row.as_chunks_mut::<16>();
        for block in blocks {
            store(block, composite(load(block), src, weight));
        }
        span_scalar(tail, rgb, a);
    }

    #[target_feature(enable = "neon")]
    pub(super) unsafe fn scan(row: &mut [u8], bg: u32, mul: u16) {
        let mask = vdupq_n_u16(255);
        let (blocks, tail) = row.as_chunks_mut::<16>();
        for block in blocks {
            let dst = load(block);
            let keep = vorrq_u32(
                vceqq_u32(vreinterpretq_u32_u8(dst), vdupq_n_u32(bg)),
                vdupq_n_u32(0xff00_0000),
            );
            let lanes = vreinterpretq_u16_u8(dst);
            let rb = vmulq_n_u16(vandq_u16(lanes, mask), mul);
            let ga = vmulq_n_u16(vshrq_n_u16::<8>(lanes), mul);
            let dim = vbslq_u16(mask, vshrq_n_u16::<8>(rb), ga);
            store(
                block,
                vbslq_u8(vreinterpretq_u8_u32(keep), dst, vreinterpretq_u8_u16(dim)),
            );
        }
        scan_scalar(tail, bg, mul);
    }

    #[target_feature(enable = "neon")]
    pub(super) unsafe fn halo<const ADD: bool>(row: &mut [u8], x0: usize, h: Halo) {
        let (blocks, tail) = row.as_chunks_mut::<16>();
        let src = vreinterpretq_u16_u32(vdupq_n_u32(packed(h.rgb)));
        let offsets = [0.5, 1.5, 2.5, 3.5];
        // SAFETY: offsets holds exactly four f32 values.
        let mut x = vaddq_f32(vdupq_n_f32(x0 as f32), unsafe {
            vld1q_f32(offsets.as_ptr())
        });
        for block in &mut *blocks {
            let dx = vsubq_f32(x, vdupq_n_f32(h.cx));
            let d = vsqrtq_f32(vaddq_f32(vmulq_f32(dx, dx), vdupq_n_f32(h.dy2)));
            let d = vsubq_f32(d, vdupq_n_f32(h.core));
            let t = vmaxq_f32(
                vdupq_n_f32(0.0),
                vsubq_f32(vdupq_n_f32(1.0), vmulq_n_f32(d, h.inv_gr)),
            );
            let glow = vmulq_n_f32(vmulq_f32(t, t), 0.22);
            let a = vcvtq_u32_f32(vmulq_n_f32(glow, h.scale));
            let weights = vreinterpretq_u16_u32(vorrq_u32(a, vshlq_n_u32::<16>(a)));
            let dst = load(block);
            let new = composite(dst, src, weights);
            let out = if ADD { vmaxq_u8(dst, new) } else { new };
            let zero = vreinterpretq_u8_u32(vceqzq_u32(a));
            store(block, vbslq_u8(zero, dst, out));
            x = vaddq_f32(x, vdupq_n_f32(4.0));
        }
        halo_scalar::<ADD>(tail, x0 + blocks.len() * 4, h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> Vec<u8> {
        (0..4 * 69).map(|i| (i * 173 + 27) as u8).collect()
    }

    #[test]
    fn packed_over_and_laser_match_channel_arithmetic() {
        for a in 0u32..=256 {
            for add in [false, true] {
                for px in row().as_chunks_mut::<4>().0 {
                    let rgb = [255, 3, 136];
                    let mut expected = *px;
                    if a != 0 {
                        for (dst, src) in expected.iter_mut().zip(rgb) {
                            let hot = (a.saturating_sub(225) * 313) >> 7;
                            let mut c = u32::from(src);
                            if add {
                                c += ((255 - c) * hot) >> 8;
                            }
                            let new = ((u32::from(*dst) * (256 - a) + c * a) >> 8) as u8;
                            *dst = if add { (*dst).max(new) } else { new };
                        }
                        expected[3] = 255;
                    }
                    if add {
                        blend::<true>(px, rgb, a);
                    } else {
                        blend::<false>(px, rgb, a);
                    }
                    assert_eq!(*px, expected);
                }
            }
        }
    }

    #[test]
    fn span_matches_scalar_for_every_weight_and_tail() {
        for a in (0u32..=256).chain([300]) {
            let mut got = row();
            let mut expected = got.clone();
            let end = 1 + 4 * (16 + a as usize % 8);
            let rgb = [37, 254, 119];
            if a != 0 {
                let inv = 256 - a.min(256);
                for px in expected[1..end].as_chunks_mut::<4>().0 {
                    for (dst, src) in px.iter_mut().zip(rgb) {
                        *dst = ((u32::from(*dst) * inv + u32::from(src) * a) >> 8) as u8;
                    }
                    px[3] = 255;
                }
            }
            blend_span_over(&mut got[1..end], rgb, a);
            assert_eq!(got, expected);
        }
    }

    #[test]
    fn scanline_matches_scalar_including_background_and_alpha() {
        let bg = [36, 81, 151, 255];
        for mul in [204, 232] {
            let mut got = row();
            for px in got.as_chunks_mut::<4>().0.iter_mut().step_by(3) {
                *px = bg;
            }
            got[15] = 0;
            let mut expected = got.clone();
            scan_scalar(&mut expected, u32::from_ne_bytes(bg), mul);
            apply_micro_scanlines_row(&mut got, u32::from_ne_bytes(bg), mul);
            assert_eq!(got, expected);
        }
    }
}
