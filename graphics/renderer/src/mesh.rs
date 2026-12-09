#![forbid(unsafe_code)]
//! Pixel-space ABI quads -> clipped triangle list in normalized device coordinates.
use mstya_ffi::{AbiFrame, UvRect, MAX_QUADS};

pub const MAX_VERTICES: usize = MAX_QUADS * 6;
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub rgba: [u8; 4],
    pub uv: [f32; 2],
}
const _: () = assert!(std::mem::size_of::<Vertex>() == 20);
#[derive(Debug, PartialEq, Eq)]
pub enum MeshError {
    InvalidViewport,
    InvalidFrame,
    InvalidGeometry,
}

pub struct Mesh {
    vertices: [Vertex; MAX_VERTICES],
    len: usize,
}
impl Default for Mesh {
    fn default() -> Self {
        Self {
            vertices: [Vertex::default(); MAX_VERTICES],
            len: 0,
        }
    }
}
impl Mesh {
    pub fn vertices(&self) -> &[Vertex] {
        &self.vertices[..self.len]
    }
    #[cfg(windows)]
    pub(crate) fn storage(&self) -> &[Vertex; MAX_VERTICES] {
        &self.vertices
    }
    pub fn build(&mut self, frame: &AbiFrame, width: u32, height: u32) -> Result<(), MeshError> {
        self.build_with_uv(frame, width, height, None)
    }
    pub fn build_with_uv(
        &mut self, frame: &AbiFrame, width: u32, height: u32, uvs: Option<&[UvRect]>,
    ) -> Result<(), MeshError> {
        self.len = 0;
        if width == 0 || height == 0 || width > 16384 || height > 16384 {
            return Err(MeshError::InvalidViewport);
        }
        if frame.count as usize > MAX_QUADS || frame.reserved != 0 {
            return Err(MeshError::InvalidFrame);
        }
        let w = width as f32;
        let h = height as f32;
        // Validate the entire input before producing any vertices.
        let quads = &frame.quads[..frame.count as usize];
        if quads.iter().any(|q| {
            ![q.x, q.y, q.width, q.height, q.x + q.width, q.y + q.height]
                .iter()
                .all(|v| v.is_finite())
                || q.width <= 0.0
                || q.height <= 0.0
        }) {
            return Err(MeshError::InvalidGeometry);
        }
        if let Some(uvs) = uvs {
            if uvs.len() != quads.len() || uvs.iter().any(|uv| !uv.valid()) {
                return Err(MeshError::InvalidGeometry);
            }
        }
        for (i, q) in quads.iter().enumerate() {
            let uv = uvs.map_or_else(UvRect::default, |uvs| uvs[i]);
            let x0 = q.x.clamp(0.0, w);
            let x1 = (q.x + q.width).clamp(0.0, w);
            let y0 = q.y.clamp(0.0, h);
            let y1 = (q.y + q.height).clamp(0.0, h);
            if x1 <= x0 || y1 <= y0 || q.rgba[3] == 0 {
                continue;
            }
            let v = |x: f32, y: f32| Vertex {
                pos: [2.0 * x / w - 1.0, 1.0 - 2.0 * y / h],
                rgba: q.rgba,
                // Clipping must crop the texture in the same proportion as geometry.
                uv: uv.at(((x - q.x) / q.width).clamp(0., 1.), ((y - q.y) / q.height).clamp(0., 1.)),
            };
            let (a, b, c, d) = (v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1));
            self.vertices[self.len..self.len + 6].copy_from_slice(&[a, b, c, a, c, d]);
            self.len += 6;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use mstya_ffi::AbiQuad;
    fn frame() -> AbiFrame {
        let mut f = AbiFrame::default();
        f.count = 1;
        f.quads[0] = AbiQuad {
            x: 0.,
            y: 0.,
            width: 100.,
            height: 50.,
            rgba: [10, 20, 30, 128],
        };
        f
    }
    #[test]
    fn corners_and_alpha() {
        let mut m = Mesh::default();
        m.build(&frame(), 100, 50).unwrap();
        assert_eq!(m.vertices().len(), 6);
        assert_eq!(m.vertices()[0].pos, [-1., 1.]);
        assert_eq!(m.vertices()[2].pos, [1., -1.]);
        assert_eq!(m.vertices()[0].rgba, [10, 20, 30, 128]);
        assert!(m.vertices().iter().all(|v| v.uv == UvRect::default().at(0., 0.)));
    }
    #[test]
    fn clipped_and_outside() {
        let mut f = frame();
        f.quads[0].x = -50.;
        f.quads[0].y = 25.;
        let mut m = Mesh::default();
        m.build(&f, 100, 50).unwrap();
        assert_eq!(m.vertices()[0].pos, [-1., 0.]);
        assert_eq!(m.vertices()[2].pos, [0., -1.]);
        f.quads[0].x = 110.;
        m.build(&f, 100, 50).unwrap();
        assert!(m.vertices().is_empty());
    }
    #[test]
    fn clipped_texture_and_invalid_uv() {
        let mut f = frame();
        f.quads[0].x = -50.;
        f.quads[0].y = 25.;
        let uv = mstya_ffi::atlas::AtlasRegion::Fill.uv().crop_x(0.5);
        let mut m = Mesh::default();
        m.build_with_uv(&f, 100, 50, Some(&[uv])).unwrap();
        assert_eq!(m.vertices()[0].uv, uv.at(0.5, 0.));
        assert_eq!(m.vertices()[2].uv, uv.at(1., 0.5));
        assert_eq!(m.build_with_uv(&f, 100, 50, Some(&[])), Err(MeshError::InvalidGeometry));
        assert!(m.vertices().is_empty());
        assert_eq!(m.build_with_uv(&f, 100, 50, Some(&[UvRect { v1: f32::NAN, ..uv }])), Err(MeshError::InvalidGeometry));
        assert!(m.vertices().is_empty());
    }
    #[test]
    fn invalid_clears_previous_mesh() {
        let mut f = frame();
        let mut m = Mesh::default();
        m.build(&f, 100, 50).unwrap();
        f.count = 257;
        assert_eq!(m.build(&f, 100, 50), Err(MeshError::InvalidFrame));
        assert!(m.vertices().is_empty());
        f.count = 1;
        f.quads[0].x = f32::NAN;
        assert_eq!(m.build(&f, 100, 50), Err(MeshError::InvalidGeometry));
        assert_eq!(m.build(&f, 0, 50), Err(MeshError::InvalidViewport));
    }
    #[test]
    fn capacity_and_order() {
        let mut f = frame();
        f.count = MAX_QUADS as u32;
        let q = f.quads[0];
        f.quads.fill(q);
        f.quads[MAX_QUADS - 1].rgba = [255, 0, 0, 255];
        let mut m = Mesh::default();
        m.build(&f, 100, 50).unwrap();
        assert_eq!(m.vertices().len(), MAX_VERTICES);
        assert_eq!(m.vertices()[MAX_VERTICES - 1].rgba, [255, 0, 0, 255]);
    }
}
