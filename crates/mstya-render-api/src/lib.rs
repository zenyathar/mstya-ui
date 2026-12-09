#![forbid(unsafe_code)]
//! Backend-independent, bounded draw commands in viewport pixels.
pub mod atlas;
pub mod image;
pub use image::{AtlasImage, MAX_PNG_BYTES};
pub use atlas::{AtlasRegion, UvRect};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub fn valid(self) -> bool {
        [self.x, self.y, self.w, self.h]
            .iter()
            .all(|v| v.is_finite())
            && self.w > 0.
            && self.h > 0.
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8, pub u8);
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quad {
    pub rect: Rect,
    pub color: Color,
    pub uv: UvRect,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawError {
    InvalidGeometry,
    Capacity,
}
#[derive(Debug)]
pub struct DrawList {
    quads: Vec<Quad>,
}
impl Default for DrawList {
    fn default() -> Self {
        Self::new()
    }
}
impl DrawList {
    pub const LIMIT: usize = 256;
    pub fn new() -> Self {
        Self {
            quads: Vec::with_capacity(Self::LIMIT),
        }
    }
    pub fn clear(&mut self) {
        self.quads.clear();
    }
    pub fn quads(&self) -> &[Quad] {
        &self.quads
    }
    pub fn push(&mut self, q: Quad) -> Result<(), DrawError> {
        if !q.rect.valid() || !q.uv.valid() {
            return Err(DrawError::InvalidGeometry);
        }
        if self.quads.len() >= Self::LIMIT {
            return Err(DrawError::Capacity);
        }
        self.quads.push(q);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded() {
        let mut d = DrawList::new();
        let q = Quad {
            rect: Rect {
                x: 0.,
                y: 0.,
                w: 1.,
                h: 1.,
            },
            color: Color(0, 0, 0, 255),
            uv: UvRect::default(),
        };
        assert_eq!(d.push(Quad { uv: UvRect { u0: f32::NAN, ..q.uv }, ..q }), Err(DrawError::InvalidGeometry));
        assert!(d.quads().is_empty());
        for _ in 0..DrawList::LIMIT {
            d.push(q).unwrap();
        }
        assert_eq!(d.push(q), Err(DrawError::Capacity));
        d.clear();
        assert!(d.quads().is_empty());
    }
}
