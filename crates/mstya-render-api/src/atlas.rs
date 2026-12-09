//! Immutable, dependency-free RGBA8 atlas. Each strip is 64 x 16 texels.
//! UV endpoints are texel centers; bilinear filtering cannot bleed between strips.
pub const ATLAS_WIDTH: usize = 64;
pub const ATLAS_HEIGHT: usize = 64;
pub const ATLAS_BYTES: usize = ATLAS_WIDTH * ATLAS_HEIGHT * 4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UvRect {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
}
impl Default for UvRect {
    fn default() -> Self {
        AtlasRegion::Solid.uv()
    }
}
impl UvRect {
    pub fn valid(self) -> bool {
        [self.u0, self.v0, self.u1, self.v1]
            .iter()
            .all(|v| (0.0..=1.0).contains(v))
            && self.u0 <= self.u1
            && self.v0 <= self.v1
    }
    pub fn at(self, x: f32, y: f32) -> [f32; 2] {
        [self.u0 + (self.u1 - self.u0) * x, self.v0 + (self.v1 - self.v0) * y]
    }
    /// Keep the texture stationary as a left-to-right fill shrinks.
    pub fn crop_x(self, fraction: f32) -> Self {
        Self { u1: self.at(fraction.clamp(0., 1.), 0.)[0], ..self }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtlasRegion {
    Solid,
    Metal,
    Track,
    Fill,
}
impl AtlasRegion {
    pub fn uv(self) -> UvRect {
        let row = match self {
            Self::Solid => 0,
            Self::Metal => 16,
            Self::Track => 32,
            Self::Fill => 48,
        };
        let u0 = 0.5 / ATLAS_WIDTH as f32;
        let v0 = (row as f32 + 0.5) / ATLAS_HEIGHT as f32;
        if self == Self::Solid {
            return UvRect { u0, v0, u1: u0, v1: v0 };
        }
        UvRect {
            u0,
            v0,
            u1: (ATLAS_WIDTH as f32 - 0.5) / ATLAS_WIDTH as f32,
            v1: (row as f32 + 15.5) / ATLAS_HEIGHT as f32,
        }
    }
}

// Neutral grayscale modulation: theme RGB is the maximum highlight, not replaced.
// Deterministic small grain plus a vertical bevel; alpha is always 255.
const fn pixels() -> [u8; ATLAS_BYTES] {
    let mut out = [255; ATLAS_BYTES];
    let mut y = 16;
    while y < ATLAS_HEIGHT {
        let row = y % 16;
        let mut x = 0;
        while x < ATLAS_WIDTH {
            let grain = ((x * 17 + y * 31 + x * y * 3) % 13) as u8;
            let value = match y / 16 {
                1 => match row {
                    0 => 255,
                    1 => 240,
                    14 => 145,
                    15 => 105,
                    _ => 225 - row as u8 * 4 + grain,
                },
                2 => match row {
                    0 => 145,
                    15 => 215,
                    _ => 180 + grain,
                },
                _ => match row {
                    0 => 255,
                    1 => 250,
                    15 => 150,
                    _ => 240 - row as u8 * 5 + grain,
                },
            };
            let i = (y * ATLAS_WIDTH + x) * 4;
            out[i] = value;
            out[i + 1] = value;
            out[i + 2] = value;
            x += 1;
        }
        y += 1;
    }
    out
}
pub static ATLAS_RGBA: [u8; ATLAS_BYTES] = pixels();

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regions_are_disjoint_and_solid_is_white() {
        assert_eq!(&ATLAS_RGBA[..4], &[255; 4]);
        assert_eq!(ATLAS_RGBA.len(), 16384);
        assert!(ATLAS_RGBA.chunks_exact(4).all(|p| p[0] == p[1] && p[1] == p[2] && p[3] == 255));
        let regions = [AtlasRegion::Solid, AtlasRegion::Metal, AtlasRegion::Track, AtlasRegion::Fill];
        for (i, region) in regions.iter().enumerate() {
            let uv = region.uv();
            assert!(uv.valid());
            assert_eq!(uv.v0 * 64., (i * 16) as f32 + 0.5);
            if i != 0 { assert_eq!(uv.v1 * 64., (i * 16) as f32 + 15.5); }
        }
        let uv = AtlasRegion::Fill.uv();
        assert_eq!(uv.crop_x(0.5).u1, uv.at(0.5, 0.)[0]);
        assert_eq!(uv.crop_x(1.), uv);
        assert!(!UvRect { u0: f32::NAN, ..uv }.valid());
    }
}
