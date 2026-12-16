//! Each RGBA pixel becomes exactly four bytes in either transport. Keep the
//! scanline operation in the same register as the copy or RGB24 encoder.
use super::B64_TABLE;

#[derive(Clone, Copy)]
pub(super) struct Scanline {
    pub bg: [u8; 4],
    pub mul: u16,
}

static PAIRS: [[u8; 2]; 4096] = {
    let mut table = [[0; 2]; 4096];
    let mut i = 0;
    while i < table.len() {
        table[i] = [B64_TABLE[i >> 6], B64_TABLE[i & 63]];
        i += 1;
    }
    table
};

fn scalar<const DIRECT: bool>(src: &[u8], dst: &mut [u8], line: Option<Scanline>) {
    let pixels = src.as_chunks::<4>().0;
    for (&px, out) in pixels.iter().zip(dst.as_chunks_mut::<4>().0) {
        let mut rgba = px;
        if let Some(filter) = line
            && px != filter.bg
        {
            for c in &mut rgba[..3] {
                *c = ((u16::from(*c) * filter.mul) >> 8) as u8;
            }
        }
        if DIRECT {
            let [r, g, b, _] = rgba;
            let [a, b1] = PAIRS[(usize::from(r) << 4) | usize::from(g >> 4)];
            let [c, d] = PAIRS[(usize::from(g & 15) << 8) | usize::from(b)];
            *out = [a, b1, c, d];
        } else {
            *out = rgba;
        }
    }
}

#[inline]
pub(super) fn transform<const DIRECT: bool>(src: &[u8], dst: &mut [u8], line: Option<Scanline>) {
    assert_eq!(src.len(), dst.len());
    debug_assert!(src.len().is_multiple_of(4));
    if !DIRECT && line.is_none() {
        dst.copy_from_slice(src);
        return;
    }
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 support was checked at runtime.
        return unsafe { avx2::<DIRECT>(src, dst, line) };
    }
    #[cfg(target_arch = "aarch64")]
    if std::arch::is_aarch64_feature_detected!("neon") {
        // SAFETY: NEON support was checked at runtime.
        return unsafe { neon::<DIRECT>(src, dst, line) };
    }
    scalar::<DIRECT>(src, dst, line);
}

/// # Safety
/// The current CPU must support AVX2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn avx2<const DIRECT: bool>(src: &[u8], dst: &mut [u8], line: Option<Scanline>) {
    use std::arch::x86_64::*;
    let (blocks, tail) = src.as_chunks::<32>();
    let (outputs, rest) = dst.as_chunks_mut::<32>();
    for (block, out) in blocks.iter().zip(outputs) {
        // SAFETY: each unaligned load/store is confined to a full 32-byte block.
        let mut px = unsafe { _mm256_loadu_si256(block.as_ptr().cast()) };
        if let Some(filter) = line {
            let bg = _mm256_set1_epi32(i32::from_ne_bytes(filter.bg));
            let keep = _mm256_or_si256(_mm256_cmpeq_epi32(px, bg), _mm256_set1_epi32(-16777216));
            let mul = _mm256_set1_epi16(filter.mul as i16);
            let low = _mm256_set1_epi16(255);
            let rb = _mm256_mullo_epi16(_mm256_and_si256(px, low), mul);
            let ga = _mm256_mullo_epi16(_mm256_srli_epi16::<8>(px), mul);
            let dim = _mm256_or_si256(_mm256_srli_epi16::<8>(rb), _mm256_andnot_si256(low, ga));
            px = _mm256_blendv_epi8(dim, px, keep);
        }
        if DIRECT {
            px = encode_avx2(px);
        }
        unsafe { _mm256_storeu_si256(out.as_mut_ptr().cast(), px) };
    }
    scalar::<DIRECT>(tail, rest, line);
}

/// Muła–Lemire reshuffle. Dropping alpha here gives two overlapping
/// big-endian words (RG, GB) per pixel without an intermediate RGB buffer.
#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
fn encode_avx2(px: std::arch::x86_64::__m256i) -> std::arch::x86_64::__m256i {
    use std::arch::x86_64::*;
    let order = _mm256_broadcastsi128_si256(_mm_setr_epi8(
        1, 0, 2, 1, 5, 4, 6, 5, 9, 8, 10, 9, 13, 12, 14, 13,
    ));
    let words = _mm256_shuffle_epi8(px, order);
    let ac = _mm256_mulhi_epu16(
        _mm256_and_si256(words, _mm256_set1_epi32(0x0fc0_fc00)),
        _mm256_set1_epi32(0x0400_0040),
    );
    let bd = _mm256_mullo_epi16(
        _mm256_and_si256(words, _mm256_set1_epi32(0x003f_03f0)),
        _mm256_set1_epi32(0x0100_0010),
    );
    let indices = _mm256_or_si256(ac, bd);
    // Classes 0, 1, 2..11, 12 and 13 select A-Z, a-z, 0-9, '+' and '/'.
    let classes = _mm256_sub_epi8(
        _mm256_subs_epu8(indices, _mm256_set1_epi8(51)),
        _mm256_cmpgt_epi8(indices, _mm256_set1_epi8(25)),
    );
    let offsets = _mm256_broadcastsi128_si256(_mm_setr_epi8(
        65, 71, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -19, -16, 0, 0,
    ));
    _mm256_add_epi8(indices, _mm256_shuffle_epi8(offsets, classes))
}

/// # Safety
/// The current CPU must support NEON.
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn neon<const DIRECT: bool>(src: &[u8], dst: &mut [u8], line: Option<Scanline>) {
    use std::arch::aarch64::*;
    let (blocks, tail) = src.as_chunks::<64>();
    let (outputs, rest) = dst.as_chunks_mut::<64>();
    // SAFETY: the complete alphabet occupies four 16-byte vectors.
    let table = unsafe { vld1q_u8_x4(B64_TABLE.as_ptr()) };
    for (block, out) in blocks.iter().zip(outputs) {
        // SAFETY: each block holds 16 complete interleaved RGBA pixels.
        let mut px = unsafe { vld4q_u8(block.as_ptr()) };
        if let Some(filter) = line {
            let [r, g, b, a] = [
                vdupq_n_u8(filter.bg[0]),
                vdupq_n_u8(filter.bg[1]),
                vdupq_n_u8(filter.bg[2]),
                vdupq_n_u8(filter.bg[3]),
            ];
            let rg = vandq_u8(vceqq_u8(px.0, r), vceqq_u8(px.1, g));
            let ba = vandq_u8(vceqq_u8(px.2, b), vceqq_u8(px.3, a));
            let keep = vandq_u8(rg, ba);
            let mul = vdup_n_u8(filter.mul as u8);
            for c in [&mut px.0, &mut px.1, &mut px.2] {
                let lo = vshrn_n_u16::<8>(vmull_u8(vget_low_u8(*c), mul));
                let hi = vshrn_n_u16::<8>(vmull_u8(vget_high_u8(*c), mul));
                *c = vbslq_u8(keep, *c, vcombine_u8(lo, hi));
            }
        }
        if DIRECT {
            let uint8x16x4_t(r, g, b, _) = px;
            let mask = vdupq_n_u8(63);
            let ab = vorrq_u8(vshlq_n_u8::<4>(r), vshrq_n_u8::<4>(g));
            let bc = vorrq_u8(vshlq_n_u8::<2>(g), vshrq_n_u8::<6>(b));
            px = uint8x16x4_t(
                vqtbl4q_u8(table, vshrq_n_u8::<2>(r)),
                vqtbl4q_u8(table, vandq_u8(ab, mask)),
                vqtbl4q_u8(table, vandq_u8(bc, mask)),
                vqtbl4q_u8(table, vandq_u8(b, mask)),
            );
        }
        // SAFETY: out contains exactly 64 writable bytes.
        unsafe { vst4q_u8(out.as_mut_ptr(), px) };
    }
    scalar::<DIRECT>(tail, rest, line);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_scanline<const DIRECT: bool>(src: &[u8], filter: Scanline) {
        let mut portable = vec![0; src.len()];
        let mut native = vec![0; src.len()];
        scalar::<DIRECT>(src, &mut portable, Some(filter));
        transform::<DIRECT>(src, &mut native, Some(filter));
        assert_eq!(
            native,
            portable,
            "direct={DIRECT}, {} pixels",
            src.len() / 4
        );
    }

    #[test]
    fn filtered_simd_blocks_and_tails_match_scalar() {
        let bg = [33, 44, 55, 255];
        let rgba: Vec<_> = (0..40u8)
            .flat_map(|i| match i % 7 {
                0 => bg,
                1 => [33, 44, 55, 254],
                _ => [i * 6, 255 - i, i.wrapping_mul(167), 255],
            })
            .collect();
        for mul in [204, 232] {
            let filter = Scanline { bg, mul };
            for n in 0..=40 {
                check_scanline::<true>(&rgba[..4 * n], filter);
                check_scanline::<false>(&rgba[..4 * n], filter);
            }
        }
    }

    #[test]
    fn pair_lut_and_native_simd_match_rgb24_base64() {
        let rgba: Vec<u8> = (0..2048u32)
            .flat_map(|i| i.wrapping_mul(0x9e37_79b9).to_le_bytes())
            .collect();
        for n in (0..=40).chain([1023, 1024, 1025, 2048]) {
            let src = &rgba[..4 * n];
            let rgb: Vec<_> = src
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            let mut reference = String::new();
            super::super::encode_base64(&rgb, &mut reference);
            let mut portable = vec![0; src.len()];
            scalar::<true>(src, &mut portable, None);
            assert_eq!(portable, reference.as_bytes(), "scalar, {n} pixels");
            let mut native = vec![0; src.len()];
            // Dispatch exercises AVX2 on supported x86-64 and NEON on AArch64.
            transform::<true>(src, &mut native, None);
            assert_eq!(native, portable, "native, {n} pixels");
        }
    }
}
