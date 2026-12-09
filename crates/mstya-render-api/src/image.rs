//! Bounded, immutable straight-alpha RGBA8 image. No GPU or engine access.
use std::io::{Cursor, Read};
use std::path::Path;

pub const MAX_PNG_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_ATLAS_SIDE: u32 = 512;

#[derive(Debug)]
pub struct AtlasImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}
impl AtlasImage {
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, &'static str> {
        if width == 0 || height == 0 || width > MAX_ATLAS_SIDE || height > MAX_ATLAS_SIDE {
            return Err("atlas dimensions outside 1..=512");
        }
        if rgba.len() != width as usize * height as usize * 4 {
            return Err("incorrect RGBA byte count");
        }
        Ok(Self { width, height, rgba })
    }
    pub fn width(&self) -> u32 { self.width }
    pub fn height(&self) -> u32 { self.height }
    pub fn rgba(&self) -> &[u8] { &self.rgba }
    pub fn decode_png(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.is_empty() || bytes.len() > MAX_PNG_BYTES { return Err("PNG size out of range"); }
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_limits(png::Limits { bytes: 8 * 1024 * 1024 });
        decoder.set_ignore_text_chunk(true);
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        {
            let info = decoder.read_header_info().map_err(|_| "invalid PNG header")?;
            if info.width == 0 || info.height == 0 || info.width > MAX_ATLAS_SIDE || info.height > MAX_ATLAS_SIDE {
                return Err("atlas dimensions outside 1..=512");
            }
        }
        let mut reader = decoder.read_info().map_err(|_| "invalid PNG header")?;
        let info = reader.info();
        let (w, h) = (info.width, info.height);
        if w == 0 || h == 0 || w > MAX_ATLAS_SIDE || h > MAX_ATLAS_SIDE || info.animation_control.is_some() {
            return Err("unsupported atlas dimensions or animation");
        }
        let size = reader.output_buffer_size();
        if size > w as usize * h as usize * 4 { return Err("PNG output exceeds bound"); }
        let mut data = vec![0; size];
        let frame = reader.next_frame(&mut data).map_err(|_| "invalid PNG image data")?;
        if frame.width != w || frame.height != h || frame.bit_depth != png::BitDepth::Eight {
            return Err("unsupported PNG frame");
        }
        let data = &data[..frame.buffer_size()];
        let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
        match frame.color_type {
            png::ColorType::Rgba => rgba.extend_from_slice(data),
            png::ColorType::Rgb => for p in data.chunks_exact(3) { rgba.extend_from_slice(&[p[0], p[1], p[2], 255]); },
            png::ColorType::Grayscale => for &p in data { rgba.extend_from_slice(&[p, p, p, 255]); },
            png::ColorType::GrayscaleAlpha => for p in data.chunks_exact(2) { rgba.extend_from_slice(&[p[0], p[0], p[0], p[1]]); },
            _ => return Err("unsupported PNG color type"),
        }
        // Consume remaining chunks, including IEND; don't accept a truncated save.
        reader.finish().map_err(|_| "incomplete PNG")?;
        Self::from_rgba(w, h, rgba)
    }
    pub fn load_png(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let mut data = Vec::new();
        std::fs::File::open(path)?.take((MAX_PNG_BYTES + 1) as u64).read_to_end(&mut data)?;
        Ok(Self::decode_png(&data)?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decode_and_reject_invalid() {
        let bytes = include_bytes!("../../../assets/themes/artisan.png");
        let image = AtlasImage::decode_png(bytes).unwrap();
        assert_eq!((image.width(), image.height()), (128, 64));
        assert_eq!(&image.rgba()[0..4], &[0, 0, 0, 0]);
        assert!(AtlasImage::decode_png(&bytes[..bytes.len()/2]).is_err());
        assert!(AtlasImage::decode_png(b"not png").is_err());
        assert!(AtlasImage::from_rgba(513, 1, vec![]).is_err());
        assert!(AtlasImage::from_rgba(1, 1, vec![0; 3]).is_err());
    }
}
