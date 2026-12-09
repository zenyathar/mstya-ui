#![forbid(unsafe_code)]
use mstya_render_api::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}
impl Anchor {
    fn fractions(self) -> (f32, f32) {
        use Anchor::*;
        match self {
            TopLeft => (0., 0.),
            TopCenter => (0.5, 0.),
            TopRight => (1., 0.),
            CenterLeft => (0., 0.5),
            Center => (0.5, 0.5),
            CenterRight => (1., 0.5),
            BottomLeft => (0., 1.),
            BottomCenter => (0.5, 1.),
            BottomRight => (1., 1.),
        }
    }
}

/// Geometry in 1920x1080 reference pixels. Positive offsets point right/down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VitalsLayout {
    pub anchor: Anchor,
    pub width: f32,
    pub height: f32,
    pub gap: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}
impl Default for VitalsLayout {
    fn default() -> Self {
        Self {
            anchor: Anchor::BottomCenter,
            width: 300.,
            height: 12.,
            gap: 8.,
            offset_x: 0.,
            offset_y: -48.,
        }
    }
}
impl VitalsLayout {
    pub fn valid(self) -> bool {
        (16. ..=1200.).contains(&self.width)
            && (4. ..=80.).contains(&self.height)
            && (0. ..=100.).contains(&self.gap)
            && (-1000. ..=1000.).contains(&self.offset_x)
            && (-1000. ..=1000.).contains(&self.offset_y)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}
impl Viewport {
    pub fn vitals(self) -> Option<[Rect; 3]> {
        self.vitals_with(VitalsLayout::default())
    }
    pub fn vitals_with(self, layout: VitalsLayout) -> Option<[Rect; 3]> {
        if self.width < 320
            || self.height < 200
            || self.width > 16384
            || self.height > 16384
            || !layout.valid()
        {
            return None;
        }
        let w = self.width as f32;
        let h = self.height as f32;
        let scale = (h / 1080.).min(w / 1920.).clamp(0.2, 3.);
        let bw = layout.width * scale;
        let bh = layout.height * scale;
        let gap = layout.gap * scale;
        let total_h = 3. * bh + 2. * gap;
        let (ax, ay) = layout.anchor.fractions();
        // Clamp the whole group, not individual bars: hidden slots never move.
        let x = ((w - bw) * ax + layout.offset_x * scale).clamp(0., w - bw);
        let y = ((h - total_h) * ay + layout.offset_y * scale).clamp(0., h - total_h);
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
    fn default_geometry() {
        let r = Viewport {
            width: 1920,
            height: 1080,
        }
        .vitals()
        .unwrap();
        assert_eq!(
            r[0],
            Rect {
                x: 810.,
                y: 980.,
                w: 300.,
                h: 12.
            }
        );
        assert_eq!(r[2].y, 1020.);
    }
    #[test]
    fn fits_viewports() {
        for (width, height) in [
            (320, 200),
            (1920, 1080),
            (3440, 1440),
            (1080, 1920),
            (7680, 2160),
            (16384, 16384),
        ] {
            for anchor in [
                Anchor::TopLeft,
                Anchor::TopCenter,
                Anchor::TopRight,
                Anchor::CenterLeft,
                Anchor::Center,
                Anchor::CenterRight,
                Anchor::BottomLeft,
                Anchor::BottomCenter,
                Anchor::BottomRight,
            ] {
                for layout in [
                    VitalsLayout {
                        anchor,
                        ..Default::default()
                    },
                    VitalsLayout {
                        anchor,
                        width: 1200.,
                        height: 80.,
                        gap: 100.,
                        offset_x: 1000.,
                        offset_y: -1000.,
                    },
                ] {
                    let r = Viewport { width, height }.vitals_with(layout).unwrap();
                    for q in r {
                        assert!(
                            q.valid()
                                && q.x >= 0.
                                && q.y >= 0.
                                && q.x + q.w <= width as f32 + 0.002
                                && q.y + q.h <= height as f32 + 0.002
                        );
                    }
                }
            }
        }
        assert!(Viewport {
            width: 0,
            height: 0
        }
        .vitals()
        .is_none());
        assert!(!VitalsLayout {
            width: f32::NAN,
            ..Default::default()
        }
        .valid());
    }
}
