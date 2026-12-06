use std::borrow::Cow;
use std::io::Cursor;

use arboard::{Clipboard, ImageData};
use image::{ImageFormat, RgbaImage};

use crate::traits::{ClipboardProvider, ClipboardSnapshot, PlatformError, PlatformResult};

/// Cross-platform clipboard provider backed by `arboard`.
#[derive(Debug, Default)]
pub struct ArboardClipboardProvider;

impl ArboardClipboardProvider {
    pub fn new() -> Self {
        Self
    }

    fn encode_rgba_to_png(width: usize, height: usize, bytes: &[u8]) -> PlatformResult<Vec<u8>> {
        let w = u32::try_from(width)
            .map_err(|_| PlatformError::Image("image width overflow".to_string()))?;
        let h = u32::try_from(height)
            .map_err(|_| PlatformError::Image("image height overflow".to_string()))?;

        let img = RgbaImage::from_raw(w, h, bytes.to_vec())
            .ok_or_else(|| PlatformError::Image("invalid RGBA buffer dimensions".to_string()))?;

        let mut cursor = Cursor::new(Vec::new());
        img.write_to(&mut cursor, ImageFormat::Png)
            .map_err(|e| PlatformError::Image(e.to_string()))?;
        Ok(cursor.into_inner())
    }
}

impl ClipboardProvider for ArboardClipboardProvider {
    fn read_snapshot(&self) -> PlatformResult<ClipboardSnapshot> {
        let mut cb = Clipboard::new().map_err(|e| PlatformError::Clipboard(e.to_string()))?;

        if let Ok(text) = cb.get_text() {
            if !text.is_empty() {
                return Ok(ClipboardSnapshot::Text(text));
            }
        }

        if let Ok(img) = cb.get_image() {
            let png_bytes = Self::encode_rgba_to_png(img.width, img.height, &img.bytes)?;
            let width = u32::try_from(img.width).unwrap_or(0);
            let height = u32::try_from(img.height).unwrap_or(0);
            return Ok(ClipboardSnapshot::Image {
                png_bytes,
                width,
                height,
            });
        }

        Ok(ClipboardSnapshot::Empty)
    }

    fn write_text(&self, text: &str) -> PlatformResult<()> {
        let mut cb = Clipboard::new().map_err(|e| PlatformError::Clipboard(e.to_string()))?;
        cb.set_text(text.to_string())
            .map_err(|e| PlatformError::Clipboard(e.to_string()))
    }

    fn write_png(&self, png_bytes: &[u8]) -> PlatformResult<()> {
        let decoded = image::load_from_memory_with_format(png_bytes, ImageFormat::Png)
            .map_err(|e| PlatformError::Image(e.to_string()))?
            .to_rgba8();

        let width = decoded.width() as usize;
        let height = decoded.height() as usize;
        let raw = decoded.into_raw();

        let mut cb = Clipboard::new().map_err(|e| PlatformError::Clipboard(e.to_string()))?;
        cb.set_image(ImageData {
            width,
            height,
            bytes: Cow::Owned(raw),
        })
        .map_err(|e| PlatformError::Clipboard(e.to_string()))
    }
}
