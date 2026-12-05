// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::io::Cursor;

use image::{DynamicImage, GrayImage, ImageReader, Luma};
use url::Url;

const LONG_SIDE: u32 = 1600;
const THUMBNAIL_PIXELS: u64 = 100_000_000;
const SCAN_PIXELS: u64 = 40_000_000;

pub const TOO_LARGE: &str = "The picture is too large to show.";

pub fn decode(bytes: &[u8]) -> Result<DynamicImage, String> {
    decode_within(bytes, THUMBNAIL_PIXELS)
}

pub fn links(bytes: &[u8]) -> Vec<String> {
    decode_within(bytes, SCAN_PIXELS).map_or_else(|_| Vec::new(), |image| links_in(&image))
}

pub fn links_in(image: &DynamicImage) -> Vec<String> {
    if !within(image.width(), image.height(), SCAN_PIXELS) {
        return Vec::new();
    }
    let small = if image.width().max(image.height()) > LONG_SIDE {
        image.thumbnail(LONG_SIDE, LONG_SIDE)
    } else {
        image.clone()
    };
    let shaded = small.to_luma_alpha8();
    let grey = GrayImage::from_fn(shaded.width(), shaded.height(), |x, y| {
        let [shade, alpha] = shaded.get_pixel(x, y).0;
        let covered = u16::from(255 - shade) * u16::from(alpha) / 255;
        Luma([255 - covered as u8])
    });
    let mut prepared = rqrr::PreparedImage::prepare(grey);
    let mut grids = prepared.detect_grids();
    grids.sort_by_key(|grid| {
        let top_left = grid.bounds[0];
        (top_left.y, top_left.x)
    });
    let mut found: Vec<String> = Vec::new();
    for grid in grids {
        if let Ok((_, payload)) = grid.decode()
            && let Some(link) = web_address(&payload)
            && !found.contains(&link)
        {
            found.push(link);
        }
    }
    found
}

fn web_address(payload: &str) -> Option<String> {
    let payload = payload.trim();
    let url = Url::parse(payload).ok()?;
    (matches!(url.scheme(), "https" | "http")
        && url.host_str().is_some_and(|host| !host.is_empty()))
    .then(|| payload.to_string())
}

fn decode_within(bytes: &[u8], cap: u64) -> Result<DynamicImage, String> {
    let format = image::guess_format(bytes).map_err(|error| error.to_string())?;
    let reader = || ImageReader::with_format(Cursor::new(bytes), format);
    let (width, height) = reader()
        .into_dimensions()
        .map_err(|error| error.to_string())?;
    if !within(width, height, cap) {
        return Err(TOO_LARGE.to_string());
    }
    reader().decode().map_err(|error| error.to_string())
}

fn within(width: u32, height: u32, cap: u64) -> bool {
    u64::from(width) * u64::from(height) <= cap
}

#[cfg(test)]
pub(crate) mod tests {
    use super::links;
    use crate::demo::DEMO_QR_PNG;
    use image::{DynamicImage, GrayImage, ImageFormat, Luma};
    use std::io::Cursor;

    pub(crate) fn code_image(texts: &[&str], size: u32) -> DynamicImage {
        let mut canvas = GrayImage::from_pixel(size, size, Luma([255]));
        let slot = size / texts.len() as u32;
        for (place, text) in texts.iter().enumerate() {
            let code = qrcode::QrCode::new(text.as_bytes()).expect("a code");
            let width = code.width() as u32;
            let module = (slot / (width + 8)).max(1);
            let left = place as u32 * slot + 4 * module;
            for (index, color) in code.to_colors().into_iter().enumerate() {
                if color == qrcode::Color::Dark {
                    let (x, y) = (index as u32 % width, index as u32 / width);
                    for dy in 0..module {
                        for dx in 0..module {
                            canvas.put_pixel(
                                left + x * module + dx,
                                4 * module + y * module + dy,
                                Luma([0]),
                            );
                        }
                    }
                }
            }
        }
        DynamicImage::ImageLuma8(canvas)
    }

    pub(crate) fn png(image: &DynamicImage) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, ImageFormat::Png).expect("a PNG");
        bytes.into_inner()
    }

    #[test]
    fn a_qr_code_of_a_web_address_becomes_a_link() {
        assert_eq!(links(DEMO_QR_PNG), ["https://pay-portal.example/q"]);
    }

    #[test]
    fn an_image_without_a_code_gives_nothing() {
        let blank = DynamicImage::ImageLuma8(GrayImage::from_pixel(300, 300, Luma([255])));
        assert!(links(&png(&blank)).is_empty());
        assert!(links(b"not an image at all").is_empty());
    }

    #[test]
    fn a_code_holding_text_or_a_phone_number_gives_nothing() {
        for text in [
            "Hello from the allotment",
            "tel:+15551234567",
            "+1 555 123 4567",
            "mailto:orders@lindenmoor.example",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://",
        ] {
            assert!(links(&png(&code_image(&[text], 400))).is_empty(), "{text}");
        }
    }

    #[test]
    fn every_web_address_in_an_image_is_found_once_in_order() {
        let image = code_image(
            &[
                "https://first.example/a",
                "WIFI:S:garden;T:WPA;P:secret;;",
                "https://second.example/b",
                "https://first.example/a",
            ],
            1600,
        );
        assert_eq!(
            links(&png(&image)),
            ["https://first.example/a", "https://second.example/b"]
        );
    }

    #[test]
    fn a_large_image_is_scaled_down_before_its_codes_are_read() {
        let image = code_image(&["https://big.example/scan"], 4000);
        assert_eq!(links(&png(&image)), ["https://big.example/scan"]);
    }

    fn chunk(kind: &[u8], data: &[u8]) -> Vec<u8> {
        let mut crc = !0u32;
        for byte in kind.iter().chain(data) {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        let mut bytes = (data.len() as u32).to_be_bytes().to_vec();
        bytes.extend(kind);
        bytes.extend(data);
        bytes.extend((!crc).to_be_bytes());
        bytes
    }

    pub(crate) fn claiming(width: u32, height: u32) -> Vec<u8> {
        let mut header = width.to_be_bytes().to_vec();
        header.extend(height.to_be_bytes());
        header.extend([8, 0, 0, 0, 0]);
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend(chunk(b"IHDR", &header));
        bytes.extend(chunk(b"IDAT", &[]));
        bytes.extend(chunk(b"IEND", &[]));
        bytes
    }

    #[test]
    fn an_image_claiming_more_than_the_cap_is_never_decoded() {
        assert_eq!(
            super::decode(&claiming(10001, 10000)).err().as_deref(),
            Some(super::TOO_LARGE)
        );
        assert_ne!(
            super::decode(&claiming(8001, 5000)).err().as_deref(),
            Some(super::TOO_LARGE)
        );
        assert_ne!(
            super::decode(&claiming(80, 50)).err().as_deref(),
            Some(super::TOO_LARGE)
        );
    }

    #[test]
    fn an_image_past_the_scan_cap_is_not_scanned() {
        use super::{SCAN_PIXELS, THUMBNAIL_PIXELS, within};
        assert!(within(8000, 5000, SCAN_PIXELS));
        assert!(!within(8001, 5000, SCAN_PIXELS));
        assert!(within(10000, 10000, THUMBNAIL_PIXELS));
        assert!(!within(10001, 10000, THUMBNAIL_PIXELS));
        assert!(!within(u32::MAX, u32::MAX, THUMBNAIL_PIXELS));
        assert_eq!(
            super::decode_within(&claiming(8001, 5000), SCAN_PIXELS)
                .err()
                .as_deref(),
            Some(super::TOO_LARGE)
        );
    }
}
