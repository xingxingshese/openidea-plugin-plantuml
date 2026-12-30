use std::io::Write;

use flate2::write::DeflateEncoder;
use flate2::Compression;

use crate::config::RenderFormat;

/// PlantUML custom 6-bit Base64 alphabet: `0-9`, `A-Z`, `a-z`, `-`, `_`.
const PLANTUML_ALPHABET: &[u8; 64] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";

const STD_BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodingError {
    CompressionFailed(String),
    InvalidServerUrl(String),
}

impl std::fmt::Display for EncodingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CompressionFailed(msg) => write!(f, "PlantUML Deflate compression failed: {msg}"),
            Self::InvalidServerUrl(url) => write!(
                f,
                "Invalid PlantUML server URL '{url}': expected http:// or https:// prefix"
            ),
        }
    }
}

impl std::error::Error for EncodingError {}

/// Encodes PlantUML diagram text using raw Deflate (RFC 1951) + PlantUML custom Base64.
///
/// Reference specification: https://plantuml.com/text-encoding
pub fn encode_plantuml(source: &str) -> Result<String, EncodingError> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(source.as_bytes())
        .map_err(|e| EncodingError::CompressionFailed(e.to_string()))?;
    let compressed = encoder
        .finish()
        .map_err(|e| EncodingError::CompressionFailed(e.to_string()))?;

    Ok(encode_plantuml_base64(&compressed))
}

/// Encodes raw bytes using PlantUML's custom 64-character alphabet (without `=` padding).
pub fn encode_plantuml_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(((bytes.len() + 2) / 3) * 4);
    let mut idx = 0;
    while idx < bytes.len() {
        let b1 = bytes[idx];
        let b2 = if idx + 1 < bytes.len() { bytes[idx + 1] } else { 0 };
        let b3 = if idx + 2 < bytes.len() { bytes[idx + 2] } else { 0 };
        append_three_bytes(&mut out, b1, b2, b3);
        idx += 3;
    }
    out
}

fn append_three_bytes(out: &mut String, b1: u8, b2: u8, b3: u8) {
    let c1 = b1 >> 2;
    let c2 = ((b1 & 0x03) << 4) | (b2 >> 4);
    let c3 = ((b2 & 0x0F) << 2) | (b3 >> 6);
    let c4 = b3 & 0x3F;

    out.push(encode_six_bit(c1));
    out.push(encode_six_bit(c2));
    out.push(encode_six_bit(c3));
    out.push(encode_six_bit(c4));
}

#[inline]
fn encode_six_bit(value: u8) -> char {
    PLANTUML_ALPHABET[(value & 0x3F) as usize] as char
}

/// Builds the PlantUML Server render URL: `<serverUrl>/<svg|png>/<encoded>`.
pub fn build_server_url(
    base_url: &str,
    format: RenderFormat,
    source: &str,
) -> Result<String, EncodingError> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err(EncodingError::InvalidServerUrl(base_url.to_string()));
    }
    let encoded = encode_plantuml(source)?;
    Ok(format!("{}/{}/{}", trimmed, format.as_str(), encoded))
}

/// Standard RFC 4648 Base64 encoder used to pass PNG bytes safely to `web/preview.html`.
pub fn encode_standard_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(((bytes.len() + 2) / 3) * 4);
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        let has_b1 = i + 1 < bytes.len();
        let has_b2 = i + 2 < bytes.len();
        let b1 = if has_b1 { bytes[i + 1] } else { 0 };
        let b2 = if has_b2 { bytes[i + 2] } else { 0 };

        let n = ((b0 as u32) << 16) | ((b1 as u32) << 8) | (b2 as u32);
        out.push(STD_BASE64_ALPHABET[((n >> 18) & 0x3F) as usize] as char);
        out.push(STD_BASE64_ALPHABET[((n >> 12) & 0x3F) as usize] as char);
        out.push(if has_b1 {
            STD_BASE64_ALPHABET[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if has_b2 {
            STD_BASE64_ALPHABET[(n & 0x3F) as usize] as char
        } else {
            '='
        });
        i += 3;
    }
    out
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use flate2::read::DeflateDecoder;
    use super::*;

    fn decode_six_bit(ch: u8) -> Option<u8> {
        PLANTUML_ALPHABET.iter().position(|&b| b == ch).map(|i| i as u8)
    }

    fn decode_plantuml_base64(encoded: &str) -> Vec<u8> {
        let bytes = encoded.as_bytes();
        let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
        for chunk in bytes.chunks_exact(4) {
            let c1 = decode_six_bit(chunk[0]).expect("valid plantuml base64 char");
            let c2 = decode_six_bit(chunk[1]).expect("valid plantuml base64 char");
            let c3 = decode_six_bit(chunk[2]).expect("valid plantuml base64 char");
            let c4 = decode_six_bit(chunk[3]).expect("valid plantuml base64 char");
            out.push((c1 << 2) | (c2 >> 4));
            out.push(((c2 & 0x0F) << 4) | (c3 >> 2));
            out.push(((c3 & 0x03) << 6) | c4);
        }
        out
    }

    #[test]
    fn encodes_and_roundtrips_plantuml_deflate_custom_base64() {
        let source = "@startuml\nBob -> Alice : hello\n@enduml";
        let encoded = encode_plantuml(source).expect("encoding should succeed");
        assert!(!encoded.is_empty());
        assert_eq!(encoded.len() % 4, 0);
        assert!(encoded.bytes().all(|b| PLANTUML_ALPHABET.contains(&b)));

        let compressed = decode_plantuml_base64(&encoded);
        let mut decoder = DeflateDecoder::new(&compressed[..]);
        let mut inflated = String::new();
        decoder
            .read_to_string(&mut inflated)
            .expect("raw deflate stream should inflate cleanly");
        assert_eq!(inflated, source);
    }

    #[test]
    fn encodes_known_three_byte_block_into_plantuml_alphabet() {
        // [0x00, 0x00, 0x00] -> "0000"; [0xFF, 0xFF, 0xFF] -> "____"
        assert_eq!(encode_plantuml_base64(&[0x00, 0x00, 0x00]), "0000");
        assert_eq!(encode_plantuml_base64(&[0xFF, 0xFF, 0xFF]), "____");
    }

    #[test]
    fn builds_server_urls_without_duplicate_slashes() {
        let url = build_server_url(
            "https://www.plantuml.com/plantuml/",
            RenderFormat::Svg,
            "Bob -> Alice : hello",
        )
        .expect("url should build");
        assert!(url.starts_with("https://www.plantuml.com/plantuml/svg/"));
        assert!(!url.contains("//svg/"));
    }

    #[test]
    fn rejects_non_http_server_url() {
        let err = build_server_url("file:///etc/passwd", RenderFormat::Svg, "@startuml\n@enduml")
            .unwrap_err();
        assert!(matches!(err, EncodingError::InvalidServerUrl(_)));
    }

    #[test]
    fn encodes_standard_base64_correctly() {
        assert_eq!(encode_standard_base64(b""), "");
        assert_eq!(encode_standard_base64(b"f"), "Zg==");
        assert_eq!(encode_standard_base64(b"fo"), "Zm8=");
        assert_eq!(encode_standard_base64(b"foo"), "Zm9v");
        assert_eq!(encode_standard_base64(b"PNG"), "UE5H");
    }
}
