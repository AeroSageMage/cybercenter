//! Lazy decoders for build-time-compressed embedded fixture assets.
use flate2::read::ZlibDecoder;
use std::io::Read;

pub(crate) fn inflate_zlib(data: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::new();
    ZlibDecoder::new(data)
        .read_to_end(&mut decoded)
        .expect("valid embedded zlib asset");
    decoded
}

pub(crate) fn inflate_zlib_str(data: &[u8]) -> String {
    String::from_utf8(inflate_zlib(data)).expect("valid embedded UTF-8 asset")
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    #[test]
    fn inflate_zlib_and_str_round_trip() {
        let payload = b"CYBERCENTER_ZLIB_ROUNDTRIP_0123456789\n";
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
        enc.write_all(payload).unwrap();
        let compressed = enc.finish().unwrap();
        assert_eq!(inflate_zlib(&compressed), payload);
        assert_eq!(
            inflate_zlib_str(&compressed),
            std::str::from_utf8(payload).unwrap()
        );
    }
}
