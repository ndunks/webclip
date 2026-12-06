use gtk::prelude::*;
use std::borrow::Cow;

const MAX_HTML_CLIPBOARD_BYTES: usize = 64 * 1024 * 1024;
const STREAM_CHUNK_SIZE: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedImage {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

pub struct DecodedRgbaImage {
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}

pub async fn read_clipboard_texture(clipboard: &gtk::gdk::Clipboard) -> Option<gtk::gdk::Texture> {
    if let Some(texture) = clipboard.read_texture_future().await.ok().flatten() {
        return Some(texture);
    }

    let html_mime = find_html_mime_type(&clipboard.formats())?;
    let (stream, _) = clipboard
        .read_future(&[html_mime.as_str()], gtk::glib::Priority::DEFAULT)
        .await
        .ok()?;
    let html_bytes = read_stream_bytes(&stream, MAX_HTML_CLIPBOARD_BYTES).await?;

    let (raw_bytes, decoded_rgba) = gtk::gio::spawn_blocking(move || {
        let html = decode_html_bytes(&html_bytes);
        let extracted = extract_base64_image_from_html(&html)?;
        let decoded_rgba = decode_image_rgba(&extracted.bytes);
        Some((extracted.bytes, decoded_rgba))
    })
    .await
    .ok()??;

    if let Some(rgba) = decoded_rgba {
        let bytes = gtk::glib::Bytes::from_owned(rgba.rgba);
        let stride = usize::try_from(rgba.width).ok()?.checked_mul(4)?;
        let texture = gtk::gdk::MemoryTexture::new(
            rgba.width,
            rgba.height,
            gtk::gdk::MemoryFormat::R8g8b8a8,
            &bytes,
            stride,
        );
        return Some(texture.upcast());
    }

    let bytes = gtk::glib::Bytes::from_owned(raw_bytes);
    gtk::gdk::Texture::from_bytes(&bytes).ok()
}

fn find_html_mime_type(formats: &gtk::gdk::ContentFormats) -> Option<String> {
    let mime_types = formats.mime_types();
    if let Some(exact) = mime_types
        .iter()
        .find(|mime| mime.eq_ignore_ascii_case("text/html"))
    {
        return Some(exact.to_string());
    }
    mime_types
        .iter()
        .find(|mime| {
            let lower = mime.to_ascii_lowercase();
            lower.starts_with("text/html;")
        })
        .map(|mime| mime.to_string())
}

async fn read_stream_bytes(stream: &gtk::gio::InputStream, max_bytes: usize) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    loop {
        let chunk = stream
            .read_bytes_future(STREAM_CHUNK_SIZE, gtk::glib::Priority::DEFAULT)
            .await
            .ok()?;
        if chunk.is_empty() {
            break;
        }
        if output.len().saturating_add(chunk.len()) > max_bytes {
            return None;
        }
        output.extend_from_slice(&chunk);
    }
    Some(output)
}

pub fn decode_html_bytes(bytes: &[u8]) -> Cow<'_, str> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        return Cow::Owned(String::from_utf16_lossy(&units));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_be_bytes(*pair))
            .collect();
        return Cow::Owned(String::from_utf16_lossy(&units));
    }
    String::from_utf8_lossy(bytes)
}

pub fn extract_base64_image_from_html(html: &str) -> Option<ExtractedImage> {
    let mut cursor = 0;
    while let Some(tag_start) = find_img_tag_start(html, cursor) {
        let tag_end = find_tag_end(html, tag_start)?;
        let tag = &html[tag_start..tag_end];
        if let Some(src) = extract_src_attribute(tag) {
            if let Some(extracted) = parse_base64_image_data_uri(src) {
                return Some(extracted);
            }
        }
        cursor = tag_end;
    }
    None
}

fn find_img_tag_start(html: &str, from: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut i = from;
    while i + 4 <= bytes.len() {
        if bytes[i] == b'<' && bytes[i + 1..i + 4].eq_ignore_ascii_case(b"img") {
            let next = bytes.get(i + 4).copied();
            if matches!(
                next,
                Some(b' ' | b'\t' | b'\n' | b'\r' | b'/' | b'>') | None
            ) {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn find_tag_end(html: &str, tag_start: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut i = tag_start;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i + 1),
            None => {}
        }
        i += 1;
    }
    Some(bytes.len())
}

fn extract_src_attribute(tag: &str) -> Option<&str> {
    let bytes = tag.as_bytes();
    let mut i = 0;
    let mut quote: Option<u8> = None;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            quote = Some(b);
            i += 1;
            continue;
        }

        if i + 3 <= bytes.len()
            && bytes[i..i + 3].eq_ignore_ascii_case(b"src")
            && i > 0
            && bytes[i - 1].is_ascii_whitespace()
        {
            let mut j = i + 3;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= bytes.len() {
                    return None;
                }
                if bytes[j] == b'"' || bytes[j] == b'\'' {
                    let q = bytes[j];
                    let val_start = j + 1;
                    let mut val_end = val_start;
                    while val_end < bytes.len() && bytes[val_end] != q {
                        val_end += 1;
                    }
                    if val_end < bytes.len() {
                        return Some(tag[val_start..val_end].trim());
                    }
                    return None;
                } else {
                    let val_start = j;
                    let mut val_end = val_start;
                    while val_end < bytes.len()
                        && !bytes[val_end].is_ascii_whitespace()
                        && bytes[val_end] != b'>'
                    {
                        val_end += 1;
                    }
                    return Some(tag[val_start..val_end].trim());
                }
            }
        }
        i += 1;
    }
    None
}

fn parse_base64_image_data_uri(uri: &str) -> Option<ExtractedImage> {
    let trimmed = uri.trim();
    let prefix = trimmed.get(..5)?;
    if !prefix.eq_ignore_ascii_case("data:") {
        return None;
    }
    let after_scheme = &trimmed[5..];
    let (meta, payload) = after_scheme.split_once(',')?;
    let mut parts = meta.split(';').map(str::trim);
    let mime_type = parts.next()?.to_ascii_lowercase();
    if !mime_type.starts_with("image/") || mime_type.len() <= "image/".len() {
        return None;
    }
    if !parts.any(|param| param.eq_ignore_ascii_case("base64")) {
        return None;
    }
    let bytes = decode_base64(payload)?;
    if bytes.is_empty() {
        return None;
    }
    Some(ExtractedImage { mime_type, bytes })
}

pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut vals = Vec::with_capacity(input.len());
    let mut padding = 0usize;
    let mut seen_padding = false;

    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            seen_padding = true;
            padding += 1;
            if padding > 2 {
                return None;
            }
            vals.push(0);
            continue;
        }
        if seen_padding {
            return None;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        vals.push(val);
    }

    if vals.is_empty() {
        return Some(Vec::new());
    }

    let rem = vals.len() % 4;
    if rem == 1 {
        return None;
    }
    if rem > 0 {
        if padding > 0 {
            return None;
        }
        let missing = 4 - rem;
        padding = missing;
        vals.resize(vals.len() + missing, 0);
    }

    let mut out = Vec::with_capacity((vals.len() / 4) * 3);
    let (chunks, _) = vals.as_chunks::<4>();
    let total_chunks = chunks.len();
    for (idx, chunk) in chunks.iter().enumerate() {
        let n = ((chunk[0] as u32) << 18)
            | ((chunk[1] as u32) << 12)
            | ((chunk[2] as u32) << 6)
            | (chunk[3] as u32);
        out.push((n >> 16) as u8);
        let is_last = idx + 1 == total_chunks;
        if !is_last || padding < 2 {
            out.push((n >> 8) as u8);
        }
        if !is_last || padding == 0 {
            out.push(n as u8);
        }
    }
    Some(out)
}

pub fn decode_image_rgba(bytes: &[u8]) -> Option<DecodedRgbaImage> {
    let image = image::load_from_memory(bytes).ok()?;
    let rgba = image.to_rgba8();
    let width = i32::try_from(rgba.width()).ok()?;
    let height = i32::try_from(rgba.height()).ok()?;
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(DecodedRgbaImage {
        width,
        height,
        rgba: rgba.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, ImageEncoder, Rgba};

    #[test]
    fn extracts_google_docs_style_html_base64_png() {
        let png_bytes = sample_png_bytes();
        let encoded = encode_base64(&png_bytes);
        let html = format!(
            r#"<meta charset="utf-8"><b style="font-weight:normal;" id="docs-internal-guid-c499c3cc-7fff-1047-55f4-677c4c31df1d"><ul style="margin-top:0;margin-bottom:0;"><li dir="ltr"><p dir="ltr"><span><br></span><span><img src="data:image/png;base64,{encoded}" width="2" height="2"></span></p></li></ul></b>"#
        );

        let extracted = extract_base64_image_from_html(&html).expect("should extract png");
        assert_eq!(extracted.mime_type, "image/png");
        assert_eq!(extracted.bytes, png_bytes);

        let decoded = decode_image_rgba(&extracted.bytes).expect("should decode png");
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 2);
    }

    #[test]
    fn skips_non_data_img_and_extracts_subsequent_base64_image() {
        let png_bytes = sample_png_bytes();
        let encoded = encode_base64(&png_bytes);
        let html = format!(
            r#"<div><img data-src="ignored" src="https://example.com/a.png"><img alt="x > y" SRC='data:image/webp;charset=utf-8;base64, {encoded} '></div>"#
        );

        let extracted = extract_base64_image_from_html(&html).expect("should extract second img");
        assert_eq!(extracted.mime_type, "image/webp");
        assert_eq!(extracted.bytes, png_bytes);
    }

    #[test]
    fn returns_none_when_html_has_no_base64_image() {
        let html = r#"<p>Hello <b>world</b> <img src="https://example.com/pic.png"></p>"#;
        assert!(extract_base64_image_from_html(html).is_none());
    }

    #[test]
    fn decodes_base64_with_whitespace_and_rejects_invalid_input() {
        assert_eq!(
            decode_base64("SGVs\nbG8s\r\n IHdvcmxkIQ=="),
            Some(b"Hello, world!".to_vec())
        );
        assert_eq!(decode_base64("SGVsbG8"), Some(b"Hello".to_vec()));
        assert!(decode_base64("not!valid").is_none());
        assert!(decode_base64("A").is_none());
    }

    #[test]
    fn decodes_utf16le_html_with_bom() {
        let html = r#"<img src="data:image/png;base64,SGVsbG8=">"#;
        let mut utf16le = vec![0xFF, 0xFE];
        for unit in html.encode_utf16() {
            utf16le.extend_from_slice(&unit.to_le_bytes());
        }
        let decoded = decode_html_bytes(&utf16le);
        let extracted =
            extract_base64_image_from_html(&decoded).expect("should extract from utf16");
        assert_eq!(extracted.bytes, b"Hello");
    }

    fn sample_png_bytes() -> Vec<u8> {
        let img = ImageBuffer::from_pixel(2, 2, Rgba([255u8, 0, 0, 255]));
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(img.as_raw(), 2, 2, image::ExtendedColorType::Rgba8)
            .unwrap();
        out
    }

    fn encode_base64(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in input.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
            let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
            if chunk.len() > 1 {
                out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(TABLE[(n & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }
}
