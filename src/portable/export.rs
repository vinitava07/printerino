#![forbid(unsafe_code)]

use crate::storage;
use std::borrow::Cow;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn encode_image(extension: &str, width: usize, height: usize, pixels: &[u8]) -> Result<Vec<u8>> {
    use image::{codecs::jpeg::JpegEncoder, ExtendedColorType, ImageFormat};
    storage::validate(width, height, pixels)?;
    let (w, h) = (u32::try_from(width)?, u32::try_from(height)?);
    let mut out = std::io::Cursor::new(Vec::new());
    match extension.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => {
            let mut rgb = storage::buffer(pixels.len() / 4 * 3)?;
            for (dest, src) in rgb.chunks_exact_mut(3).zip(pixels.chunks_exact(4)) {
                dest.copy_from_slice(&src[..3]);
            }
            JpegEncoder::new_with_quality(&mut out, 98).encode(
                &rgb,
                w,
                h,
                ExtendedColorType::Rgb8,
            )?;
        }
        ext => {
            let format = match ext {
                "png" => ImageFormat::Png,
                "bmp" => ImageFormat::Bmp,
                "tif" | "tiff" => ImageFormat::Tiff,
                _ => return Err("Choose a PNG, JPEG, BMP or TIFF file extension.".into()),
            };
            image::write_buffer_with_format(
                &mut out,
                pixels,
                w,
                h,
                ExtendedColorType::Rgba8,
                format,
            )?;
        }
    }
    Ok(out.into_inner())
}

pub fn export(copy: bool, width: usize, height: usize, pixels: Vec<u8>) -> Result<bool> {
    storage::validate(width, height, &pixels)?;
    if copy {
        arboard::Clipboard::new()?.set_image(arboard::ImageData {
            width,
            height,
            bytes: Cow::Owned(pixels),
        })?;
    } else {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Save screenshot")
            .add_filter("PNG — Lossless", &["png"])
            .add_filter("JPEG — High quality", &["jpg", "jpeg"])
            .add_filter("BMP — Bitmap", &["bmp"])
            .add_filter("TIFF — Lossless", &["tiff", "tif"])
            .set_file_name("screenshot")
            .save_file()
        else {
            return Ok(false);
        };
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("png");
        let buffer = encode_image(extension, width, height, &pixels)?;
        storage::save(&path, &buffer)?;
    }
    Ok(true)
}
