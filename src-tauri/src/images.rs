use std::fs;
use std::io::Cursor;
use std::path::Path;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageReader};
use uuid::Uuid;

pub const FULL_MAX: u32 = 1600;
pub const THUMB_MAX: u32 = 400;
pub const FULL_QUALITY: u8 = 85;
pub const THUMB_QUALITY: u8 = 75;

const UNSUPPORTED: &str = "Этот формат не поддерживается, выбери JPEG или PNG";

fn images_dir(root: &Path) -> std::path::PathBuf {
    root.join("images")
}

pub fn thumb_rel(rel: &str) -> String {
    match rel.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}.thumb.{ext}"),
        None => format!("{rel}.thumb"),
    }
}

fn decode(bytes: &[u8]) -> Result<DynamicImage, String> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| UNSUPPORTED.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|_| UNSUPPORTED.to_string())?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| UNSUPPORTED.to_string())?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Ok(image)
}

fn encode_jpeg(image: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = image.to_rgb8();
    let mut buf = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut buf, quality);
    encoder
        .encode(&rgb, rgb.width(), rgb.height(), ExtendedColorType::Rgb8)
        .map_err(|_| UNSUPPORTED.to_string())?;
    Ok(buf)
}

fn fit(image: &DynamicImage, max: u32) -> DynamicImage {
    if image.width() <= max && image.height() <= max {
        return image.clone();
    }
    image.resize(max, max, FilterType::Lanczos3)
}

pub fn save_image(root: &Path, bytes: &[u8]) -> Result<String, String> {
    let image = decode(bytes)?;
    let dir = images_dir(root);
    fs::create_dir_all(&dir).map_err(|e| format!("Не удалось сохранить картинку: {e}"))?;

    let id = Uuid::new_v4().to_string();
    let rel = format!("images/{id}.jpg");
    let thumb = thumb_rel(&rel);

    let full_jpeg = encode_jpeg(&fit(&image, FULL_MAX), FULL_QUALITY)?;
    let thumb_jpeg = encode_jpeg(&fit(&image, THUMB_MAX), THUMB_QUALITY)?;

    fs::write(root.join(&rel), full_jpeg)
        .map_err(|e| format!("Не удалось сохранить картинку: {e}"))?;
    fs::write(root.join(&thumb), thumb_jpeg)
        .map_err(|e| format!("Не удалось сохранить миниатюру: {e}"))?;

    Ok(rel)
}

pub fn delete_image(root: &Path, rel: &str) {
    for path in [rel.to_string(), thumb_rel(rel)] {
        let _ = fs::remove_file(root.join(path));
    }
}

fn safe_rel(rel: &str) -> Result<&str, String> {
    if rel.contains("..") || rel.starts_with('/') {
        return Err("Неверный путь к картинке".to_string());
    }
    Ok(rel)
}

pub fn read_file(root: &Path, rel: &str) -> Result<Vec<u8>, String> {
    let rel = safe_rel(rel)?;
    fs::read(root.join(rel)).map_err(|_| "Картинка не найдена".to_string())
}

pub fn decode_base64(data: &str) -> Result<Vec<u8>, String> {
    let payload = match data.split_once(',') {
        Some((prefix, rest)) if prefix.starts_with("data:") => rest,
        _ => data,
    };
    BASE64
        .decode(payload.trim())
        .map_err(|_| "Не удалось прочитать картинку".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GenericImageView, ImageFormat, Rgb, RgbImage};
    use tempfile::TempDir;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let img = RgbImage::from_fn(width, height, |x, y| {
            Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        let mut buf = Vec::new();
        DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .unwrap();
        buf
    }

    fn dims(bytes: &[u8]) -> (u32, u32) {
        image::load_from_memory(bytes).unwrap().dimensions()
    }

    #[test]
    fn saves_full_and_thumb_under_limits() {
        let dir = TempDir::new().unwrap();
        let rel = save_image(dir.path(), &png(3000, 2000)).unwrap();

        assert!(rel.starts_with("images/") && rel.ends_with(".jpg"), "{rel}");

        let full = fs::read(dir.path().join(&rel)).unwrap();
        let thumb = fs::read(dir.path().join(thumb_rel(&rel))).unwrap();

        let (fw, fh) = dims(&full);
        let (tw, th) = dims(&thumb);
        assert_eq!((fw.max(fh)), FULL_MAX);
        assert_eq!((tw.max(th)), THUMB_MAX);
        assert_eq!(image::guess_format(&full).unwrap(), ImageFormat::Jpeg);
        assert_eq!(image::guess_format(&thumb).unwrap(), ImageFormat::Jpeg);
    }

    #[test]
    fn keeps_aspect_ratio() {
        let dir = TempDir::new().unwrap();
        let rel = save_image(dir.path(), &png(3000, 1000)).unwrap();
        let bytes = fs::read(dir.path().join(&rel)).unwrap();
        let (w, h) = dims(&bytes);
        assert_eq!(w, FULL_MAX);
        assert_eq!(h, 533);
    }

    #[test]
    fn applies_exif_orientation() {
        // JPEG 100x50, помеченный EXIF-ориентацией 6 (поворот на 90 против часовой).
        let img = RgbImage::from_fn(100, 50, |_, _| Rgb([20, 40, 200]));
        let mut jpeg = Vec::new();
        DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut jpeg), ImageFormat::Jpeg)
            .unwrap();

        // Минимальный APP1/EXIF: одна запись IFD0 — Orientation = 6.
        let mut tiff: Vec<u8> = Vec::new();
        tiff.extend_from_slice(b"II*\0");
        tiff.extend_from_slice(&8u32.to_le_bytes());
        tiff.extend_from_slice(&1u16.to_le_bytes()); // количество записей
        tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation
        tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        tiff.extend_from_slice(&1u32.to_le_bytes()); // count
        tiff.extend_from_slice(&[6, 0, 0, 0]);
        tiff.extend_from_slice(&0u32.to_le_bytes()); // next IFD

        let mut app1_payload = b"Exif\0\0".to_vec();
        app1_payload.extend_from_slice(&tiff);
        let app1_len = (app1_payload.len() + 2) as u16;

        let mut with_exif = Vec::new();
        with_exif.extend_from_slice(&jpeg[..2]); // SOI
        with_exif.extend_from_slice(&[0xFF, 0xE1]);
        with_exif.extend_from_slice(&app1_len.to_be_bytes());
        with_exif.extend_from_slice(&app1_payload);
        with_exif.extend_from_slice(&jpeg[2..]);

        let dir = TempDir::new().unwrap();
        let rel = save_image(dir.path(), &with_exif).unwrap();
        let bytes = fs::read(dir.path().join(&rel)).unwrap();
        let (w, h) = dims(&bytes);
        assert_eq!((w, h), (50, 100));
    }

    #[test]
    fn rejects_non_image() {
        let dir = TempDir::new().unwrap();
        let err = save_image(dir.path(), b"not an image").unwrap_err();
        assert_eq!(err, UNSUPPORTED);
        assert!(!dir.path().join("images").exists());
    }

    #[test]
    fn thumb_naming() {
        assert_eq!(thumb_rel("images/x.jpg"), "images/x.thumb.jpg");
        assert_eq!(thumb_rel("images/x"), "images/x.thumb");
    }

    #[test]
    fn delete_removes_both_files() {
        let dir = TempDir::new().unwrap();
        let rel = save_image(dir.path(), &png(800, 600)).unwrap();
        assert!(dir.path().join(&rel).exists());
        assert!(dir.path().join(thumb_rel(&rel)).exists());

        delete_image(dir.path(), &rel);
        assert!(!dir.path().join(&rel).exists());
        assert!(!dir.path().join(thumb_rel(&rel)).exists());
        delete_image(dir.path(), &rel); // повтор не падает
    }

    #[test]
    fn read_missing_file_is_error() {
        let dir = TempDir::new().unwrap();
        assert_eq!(
            read_file(dir.path(), "images/none.jpg").unwrap_err(),
            "Картинка не найдена"
        );
        assert!(read_file(dir.path(), "../secret").is_err());
    }

    #[test]
    fn decode_base64_rejects_garbage() {
        assert!(decode_base64("!!!not base64!!!").is_err());
    }

    #[test]
    fn decode_base64_strips_data_url_prefix() {
        let bytes = decode_base64("data:image/png;base64,aGVsbG8=").unwrap();
        assert_eq!(bytes, b"hello");
    }
}
