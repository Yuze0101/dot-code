use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Cursor;

pub const MAX_INPUT_BYTES: usize = 20_000_000;
pub const MAX_IMAGES: usize = 8;
pub const MAX_OUTPUT_BYTES: usize = 4_000_000;
pub const MIN_OUTPUT_BYTES: usize = 1_024;
pub const MAX_PIXELS: u64 = 40_000_000;
pub const MAX_DIMENSION: u32 = 4_096;
pub const IMAGE_TOKENS_ESTIMATE: u64 = 1_500;

const SUPPORTED_MIME_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageSummary {
    pub name: String,
    pub mime: String,
    pub bytes: u64,
    #[serde(default)]
    pub original_bytes: u64,
    #[serde(default)]
    pub resized: bool,
}

#[derive(Clone, Debug)]
pub struct PreparedImage {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub original_bytes: usize,
    pub width: u32,
    pub height: u32,
    pub resized: bool,
}

impl PreparedImage {
    pub fn data_url(&self) -> String {
        data_url(self.mime, &self.bytes)
    }

    pub fn summary(&self, name: &str) -> ImageSummary {
        ImageSummary {
            name: name.to_string(),
            mime: self.mime.to_string(),
            bytes: self.bytes.len() as u64,
            original_bytes: self.original_bytes as u64,
            resized: self.resized,
        }
    }
}

pub fn data_url(mime: &str, data: &[u8]) -> String {
    format!("data:{mime};base64,{}", STANDARD.encode(data))
}

pub fn mime_from_bytes(data: &[u8]) -> Option<&'static str> {
    if data.len() >= 8 && data[..8] == [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] {
        return Some("image/png");
    }
    if data.len() >= 3 && data[..3] == [0xff, 0xd8, 0xff] {
        return Some("image/jpeg");
    }
    if data.len() >= 6 && (data[..6] == *b"GIF87a" || data[..6] == *b"GIF89a") {
        return Some("image/gif");
    }
    if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

pub fn image_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    match mime_from_bytes(data)? {
        "image/png" if data.len() >= 24 => Some((
            u32::from_be_bytes(data[16..20].try_into().ok()?),
            u32::from_be_bytes(data[20..24].try_into().ok()?),
        )),
        "image/gif" if data.len() >= 10 => Some((
            u16::from_le_bytes(data[6..8].try_into().ok()?) as u32,
            u16::from_le_bytes(data[8..10].try_into().ok()?) as u32,
        )),
        "image/jpeg" => jpeg_dimensions(data),
        "image/webp" => webp_dimensions(data),
        _ => None,
    }
}

fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    let mut index = 2usize;
    while index + 4 <= data.len() {
        if data[index] != 0xff {
            index += 1;
            continue;
        }
        while index < data.len() && data[index] == 0xff {
            index += 1;
        }
        if index >= data.len() {
            return None;
        }
        let marker = data[index];
        index += 1;
        if marker == 0xd8 || marker == 0xd9 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        if index + 2 > data.len() {
            return None;
        }
        let length = u16::from_be_bytes([data[index], data[index + 1]]) as usize;
        if length < 2 || index + length > data.len() {
            return None;
        }
        if (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            if length < 7 {
                return None;
            }
            let height = u16::from_be_bytes([data[index + 3], data[index + 4]]) as u32;
            let width = u16::from_be_bytes([data[index + 5], data[index + 6]]) as u32;
            return Some((width, height));
        }
        index += length;
    }
    None
}

fn webp_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 30 {
        return None;
    }
    let chunk = &data[12..16];
    if chunk == b"VP8X" {
        let width = 1 + (data[24] as u32 | (data[25] as u32) << 8 | (data[26] as u32) << 16);
        let height = 1 + (data[27] as u32 | (data[28] as u32) << 8 | (data[29] as u32) << 16);
        return Some((width, height));
    }
    if chunk == b"VP8 " {
        if data[23..26] != [0x9d, 0x01, 0x2a] {
            return None;
        }
        let width = u16::from_le_bytes([data[26], data[27]]) as u32 & 0x3fff;
        let height = u16::from_le_bytes([data[28], data[29]]) as u32 & 0x3fff;
        return Some((width, height));
    }
    if chunk == b"VP8L" && data.len() >= 25 {
        if data[20] != 0x2f {
            return None;
        }
        let bits = u32::from_le_bytes(data[21..25].try_into().ok()?);
        let width = (bits & 0x3fff) + 1;
        let height = ((bits >> 14) & 0x3fff) + 1;
        return Some((width, height));
    }
    None
}

pub fn prepare(data: &[u8], output_limit: usize) -> Result<PreparedImage, String> {
    if data.len() > MAX_INPUT_BYTES {
        return Err(format!(
            "image is too large; limit {} MB",
            MAX_INPUT_BYTES / 1_000_000
        ));
    }
    let mime = mime_from_bytes(data)
        .ok_or_else(|| "not a supported PNG, JPEG, GIF, or WEBP image".to_string())?;
    if output_limit < MIN_OUTPUT_BYTES {
        return Err("image output budget is too small".to_string());
    }
    let (width, height) = image_dimensions(data).unwrap_or((0, 0));
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(format!(
            "image has too many pixels; limit {} MP",
            MAX_PIXELS / 1_000_000
        ));
    }
    if data.len() <= output_limit {
        return Ok(PreparedImage {
            bytes: data.to_vec(),
            mime,
            original_bytes: data.len(),
            width,
            height,
            resized: false,
        });
    }
    let decoded = decode(data, mime)?;
    let mut image = if mime == "image/jpeg" {
        DynamicImage::ImageRgb8(decoded.to_rgb8())
    } else {
        DynamicImage::ImageRgba8(decoded.to_rgba8())
    };
    if u64::from(image.width()) * u64::from(image.height()) > MAX_PIXELS {
        return Err(format!(
            "image has too many pixels; limit {} MP",
            MAX_PIXELS / 1_000_000
        ));
    }
    if image.width() > MAX_DIMENSION || image.height() > MAX_DIMENSION {
        image = image.resize(MAX_DIMENSION, MAX_DIMENSION, FilterType::Lanczos3);
    }
    let jpeg = mime == "image/jpeg";
    let output_mime = if jpeg { "image/jpeg" } else { "image/png" };
    for _ in 0..8 {
        let encoded = encode(&image, jpeg)?;
        if encoded.len() <= output_limit {
            return Ok(PreparedImage {
                bytes: encoded,
                mime: output_mime,
                original_bytes: data.len(),
                width: image.width(),
                height: image.height(),
                resized: true,
            });
        }
        let scale = ((output_limit as f64 / encoded.len() as f64).sqrt() * 0.96).min(0.9);
        let width = ((image.width() as f64 * scale).round() as u32).max(1);
        let height = ((image.height() as f64 * scale).round() as u32).max(1);
        if width == image.width() && height == image.height() {
            break;
        }
        image = image.resize_exact(width, height, FilterType::Lanczos3);
    }
    Err("image is too large after resizing".to_string())
}

fn decode(data: &[u8], mime: &str) -> Result<DynamicImage, String> {
    let format = match mime {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/gif" => ImageFormat::Gif,
        "image/webp" => ImageFormat::WebP,
        _ => return Err("not a supported image".to_string()),
    };
    let reader = ImageReader::with_format(Cursor::new(data), format);
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| "could not read this image".to_string())?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image =
        DynamicImage::from_decoder(decoder).map_err(|_| "could not read this image".to_string())?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn encode(image: &DynamicImage, jpeg: bool) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    if jpeg {
        let mut encoder = JpegEncoder::new_with_quality(&mut out, 90);
        encoder
            .encode_image(image)
            .map_err(|_| "could not encode this image".to_string())?;
    } else {
        image
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .map_err(|_| "could not encode this image".to_string())?;
    }
    Ok(out)
}

pub enum ImageUrl<'a> {
    Data {
        mime: &'static str,
        payload: &'a str,
        decoded_len: usize,
    },
    Remote(&'a str),
}

pub fn parse_image_url(url: &str) -> Result<ImageUrl<'_>, String> {
    if let Some(rest) = url.strip_prefix("data:") {
        let (header, payload) = rest
            .split_once(',')
            .ok_or_else(|| "image data URL has no payload".to_string())?;
        let mut pieces = header.split(';');
        let mime = pieces.next().unwrap_or("").to_ascii_lowercase();
        let mime = SUPPORTED_MIME_TYPES
            .iter()
            .copied()
            .find(|candidate| *candidate == mime)
            .ok_or_else(|| format!("unsupported image MIME type {mime}"))?;
        if !pieces.any(|piece| piece.eq_ignore_ascii_case("base64")) {
            return Err("image data URL must be base64-encoded".to_string());
        }
        let decoded_len = base64_decoded_len(payload)?;
        if decoded_len > MAX_INPUT_BYTES {
            return Err(format!(
                "image exceeds the {} MB limit ({decoded_len} bytes)",
                MAX_INPUT_BYTES / 1_000_000
            ));
        }
        check_signature(payload, mime)?;
        Ok(ImageUrl::Data {
            mime,
            payload,
            decoded_len,
        })
    } else if let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    {
        if rest.is_empty() || rest.starts_with('/') {
            return Err("image URL has no host".to_string());
        }
        Ok(ImageUrl::Remote(url))
    } else {
        Err("image URL must be a base64 data URL or an http(s) URL".to_string())
    }
}

fn base64_decoded_len(payload: &str) -> Result<usize, String> {
    let bytes = payload.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return Err("image data URL is not valid base64".to_string());
    }
    let mut padding = 0usize;
    for (index, byte) in bytes.iter().copied().enumerate() {
        if byte == b'=' {
            if index < bytes.len() - 2 {
                return Err("image data URL is not valid base64".to_string());
            }
            padding += 1;
        } else if !(byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/') {
            return Err("image data URL is not valid base64".to_string());
        }
    }
    Ok(bytes.len() / 4 * 3 - padding)
}

fn check_signature(payload: &str, mime: &str) -> Result<(), String> {
    let prefix_chars = payload.len().min(16);
    let prefix = STANDARD
        .decode(&payload[..prefix_chars])
        .map_err(|_| "image data URL is not valid base64".to_string())?;
    match mime_from_bytes(&prefix) {
        Some(detected) if detected == mime => Ok(()),
        Some(_) => Err("image data does not match its declared MIME type".to_string()),
        None => Err("image data is not a supported image".to_string()),
    }
}

pub fn image_count(items: &[Value]) -> usize {
    items
        .iter()
        .filter_map(|item| item.get("content").and_then(Value::as_array))
        .flatten()
        .filter(|part| part.get("type").and_then(Value::as_str) == Some("input_image"))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgb, RgbImage};

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let image: RgbImage = ImageBuffer::from_fn(width, height, |x, y| {
            Rgb([(x % 256) as u8, (y % 256) as u8, 90])
        });
        let mut out = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn fitting_images_are_not_reencoded() {
        let data = png_bytes(16, 12);
        let prepared = prepare(&data, MAX_OUTPUT_BYTES).unwrap();
        assert!(!prepared.resized);
        assert_eq!(prepared.bytes, data);
        assert_eq!(prepared.mime, "image/png");
        assert_eq!((prepared.width, prepared.height), (16, 12));
    }

    #[test]
    fn oversized_images_are_resized_and_reencoded_within_budget() {
        let image: RgbImage = ImageBuffer::from_fn(1200, 900, |x, y| {
            Rgb([(x * 7 % 256) as u8, (y * 13 % 256) as u8, 200])
        });
        let mut data = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut data, 95);
        encoder.encode_image(&image).unwrap();
        let limit = 40_000;
        assert!(data.len() > limit);
        let prepared = prepare(&data, limit).unwrap();
        assert!(prepared.resized);
        assert!(prepared.bytes.len() <= limit);
        assert_eq!(prepared.mime, "image/jpeg");
        assert_eq!(prepared.original_bytes, data.len());
        assert!(prepared.width < 1200);
        assert!(prepared.height < 900);
    }

    #[test]
    fn invalid_and_oversized_inputs_are_rejected() {
        assert!(prepare(b"not an image", MAX_OUTPUT_BYTES).is_err());
        let mut huge = png_bytes(4, 4);
        huge.resize(MAX_INPUT_BYTES + 1, 0);
        assert!(prepare(&huge, MAX_OUTPUT_BYTES)
            .unwrap_err()
            .contains("20 MB"));
    }

    #[test]
    fn data_urls_are_checked_for_mime_size_and_payload() {
        let data = png_bytes(2, 2);
        let url = data_url("image/png", &data);
        match parse_image_url(&url).unwrap() {
            ImageUrl::Data {
                mime, decoded_len, ..
            } => {
                assert_eq!(mime, "image/png");
                assert_eq!(decoded_len, data.len());
            }
            ImageUrl::Remote(_) => panic!("expected data url"),
        }
        assert!(parse_image_url("data:image/jpeg;base64,AAAA").is_err());
        assert!(parse_image_url("file:///tmp/a.png").is_err());
        assert!(parse_image_url("https://example.test/a.png").is_ok());
        let oversized = format!(
            "data:image/png;base64,{}",
            "A".repeat((MAX_INPUT_BYTES / 3 + 4) * 4)
        );
        assert!(parse_image_url(&oversized).is_err());
    }

    #[test]
    fn image_count_walks_message_content() {
        let items = vec![serde_json::json!({
            "type": "message",
            "role": "user",
            "content": [
                {"type": "input_text", "text": "see"},
                {"type": "input_image", "image_url": "https://example.test/a.png"},
                {"type": "input_image", "image_url": "https://example.test/b.png"}
            ]
        })];
        assert_eq!(image_count(&items), 2);
    }
}
