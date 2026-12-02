use anyhow::{anyhow, bail, Context, Result};
use gdk_pixbuf::{Colorspace, Pixbuf};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::{ExtendedColorType, Frame, ImageBuffer, ImageEncoder, Rgba};
use std::fs;
use std::io::Cursor;
use std::io::Write;
use std::path::Path;
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageFormat {
    pub fn from_path(path: &Path) -> Self {
        match path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("jpg" | "jpeg") => Self::Jpeg,
            Some("gif") => Self::Gif,
            Some("webp") => Self::Webp,
            _ => Self::Png,
        }
    }

    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }
}

pub fn encode(image: &Pixbuf, format: ImageFormat) -> Result<Vec<u8>> {
    let (width, height, rgba) = pixbuf_rgba(image)?;
    encode_rgba(width, height, &rgba, format)
}

fn pixbuf_rgba(image: &Pixbuf) -> Result<(u32, u32, Vec<u8>)> {
    if image.colorspace() != Colorspace::Rgb || image.bits_per_sample() != 8 {
        bail!("Encoding requires an 8-bit RGB image");
    }
    let channels = image.n_channels() as usize;
    if channels != 3 && channels != 4 {
        bail!("Encoding does not support this pixel layout");
    }

    let pixels = image.read_pixel_bytes();
    let data = pixels.as_ref();
    let rowstride = image.rowstride() as usize;
    let mut rgba = Vec::with_capacity(image.width() as usize * image.height() as usize * 4);
    for y in 0..image.height() as usize {
        for x in 0..image.width() as usize {
            let source = y * rowstride + x * channels;
            let alpha = if channels == 4 { data[source + 3] } else { 255 };
            rgba.extend_from_slice(&[data[source], data[source + 1], data[source + 2], alpha]);
        }
    }
    Ok((image.width() as u32, image.height() as u32, rgba))
}

pub fn encode_rgba(width: u32, height: u32, rgba: &[u8], format: ImageFormat) -> Result<Vec<u8>> {
    let expected_len = width as usize * height as usize * 4;
    if rgba.len() != expected_len {
        bail!("Invalid RGBA buffer size");
    }
    let mut output = Cursor::new(Vec::new());
    match format {
        ImageFormat::Png => {
            PngEncoder::new(&mut output).write_image(rgba, width, height, ExtendedColorType::Rgba8)
        }
        ImageFormat::Jpeg => {
            let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
            for pixel in rgba.as_chunks::<4>().0 {
                let alpha = pixel[3] as u16;
                for channel in &pixel[..3] {
                    rgb.push(((*channel as u16 * alpha + 255 * (255 - alpha) + 127) / 255) as u8);
                }
            }
            JpegEncoder::new_with_quality(&mut output, 95).write_image(
                &rgb,
                width,
                height,
                ExtendedColorType::Rgb8,
            )
        }
        ImageFormat::Gif => {
            let image = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(width, height, rgba.to_vec())
                .context("Invalid RGBA buffer for GIF encoding")?;
            image::codecs::gif::GifEncoder::new(&mut output).encode_frame(Frame::new(image))
        }
        ImageFormat::Webp => WebPEncoder::new_lossless(&mut output).write_image(
            rgba,
            width,
            height,
            ExtendedColorType::Rgba8,
        ),
    }
    .with_context(|| format!("Could not encode {} image", format.mime_type()))?;
    Ok(output.into_inner())
}

pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = NamedTempFile::new_in(parent)
        .with_context(|| format!("Could not create temporary file in {}", parent.display()))?;

    if let Ok(metadata) = fs::metadata(path) {
        temporary
            .as_file()
            .set_permissions(metadata.permissions())
            .with_context(|| format!("Could not preserve permissions for {}", path.display()))?;
    }

    temporary
        .write_all(contents)
        .with_context(|| format!("Could not write temporary image for {}", path.display()))?;
    temporary
        .as_file()
        .sync_all()
        .with_context(|| format!("Could not flush temporary image for {}", path.display()))?;
    temporary
        .persist(path)
        .map_err(|error| error.error)
        .with_context(|| format!("Could not replace {}", path.display()))?;
    Ok(())
}

pub fn save_image(image: &Pixbuf, path: &Path) -> Result<()> {
    if path.file_name().is_none() {
        return Err(anyhow!("A file name is required"));
    }
    let format = ImageFormat::from_path(path);
    let bytes = encode(image, format)?;
    atomic_write(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gdk_pixbuf::{Colorspace, Pixbuf};
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn png_encoding_emits_png_signature() {
        let image = Pixbuf::new(Colorspace::Rgb, true, 8, 2, 2).unwrap();
        let bytes = encode(&image, ImageFormat::Png).unwrap();

        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn webp_encoding_emits_webp_container() {
        let image = Pixbuf::new(Colorspace::Rgb, true, 8, 2, 2).unwrap();
        let bytes = encode(&image, ImageFormat::Webp).unwrap();

        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WEBP");
    }

    #[test]
    fn jpeg_encoding_emits_jpeg_signature() {
        let image = Pixbuf::new(Colorspace::Rgb, true, 8, 2, 2).unwrap();
        let bytes = encode(&image, ImageFormat::Jpeg).unwrap();

        assert_eq!(&bytes[..2], b"\xff\xd8");
    }

    #[test]
    fn gif_encoding_emits_gif_signature() {
        let image = Pixbuf::new(Colorspace::Rgb, true, 8, 2, 2).unwrap();
        let bytes = encode(&image, ImageFormat::Gif).unwrap();

        assert!(bytes.starts_with(b"GIF8"));
    }

    #[test]
    fn atomic_write_replaces_existing_file_contents() {
        let directory = tempfile::tempdir().unwrap();
        let path: PathBuf = directory.path().join("output.png");
        fs::write(&path, b"old content").unwrap();

        atomic_write(&path, b"new image data").unwrap();

        assert_eq!(fs::read(path).unwrap(), b"new image data");
    }

    #[test]
    fn format_is_selected_from_extension() {
        assert_eq!(
            ImageFormat::from_path(Path::new("clip.webp")),
            ImageFormat::Webp
        );
        assert_eq!(
            ImageFormat::from_path(Path::new("clip.jpg")),
            ImageFormat::Jpeg
        );
        assert_eq!(
            ImageFormat::from_path(Path::new("clip.gif")),
            ImageFormat::Gif
        );
        assert_eq!(
            ImageFormat::from_path(Path::new("clip.png")),
            ImageFormat::Png
        );
    }
}
