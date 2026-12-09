#![forbid(unsafe_code)]
use mstya_render_api::Rect;
#[derive(Debug, Clone, Copy)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}
impl Viewport {
    pub fn vitals(self) -> Option<[Rect; 3]> {
        if self.width < 320 || self.height < 200 || self.width > 16384 || self.height > 16384 {
            return None;
        }
        let w = self.width as f32;
        let h = self.height as f32;
        let scale = (h / 1080.).min(w / 1920.).clamp(0.2, 3.);
        let bw = 300. * scale;
        let bh = 12. * scale;
        let gap = 8. * scale;
        let x = (w - bw) / 2.;
        let y = h - 48. * scale - 3. * bh - 2. * gap;
        Some(std::array::from_fn(|i| Rect {
            x,
            y: y + i as f32 * (bh + gap),
            w: bw,
            h: bh,
        }))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fits_viewports() {
        for (width, height) in [
            (320, 200),
            (1920, 1080),
            (3440, 1440),
            (1080, 1920),
            (7680, 2160),
        ] {
            let r = Viewport { width, height }.vitals().unwrap();
            for q in r {
                assert!(
                    q.x >= 0.
                        && q.y >= 0.
                        && q.x + q.w <= width as f32
                        && q.y + q.h <= height as f32
                );
            }
        }
        assert!(Viewport {
            width: 0,
            height: 0
        }
        .vitals()
        .is_none());
    }
}
