//! Sprite geometry and nine-slice frame. Source rectangles use PNG pixels.
use mstya_render_api::{AtlasImage, Color, DrawError, DrawList, Quad, Rect, UvRect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sprite {
    pub x: u32, pub y: u32, pub w: u32, pub h: u32,
}
impl Sprite {
    pub fn parse(s: &str) -> Option<Self> {
        let mut parts = s.split(',').map(|p| p.trim().parse::<u32>().ok());
        let out = Self { x: parts.next()??, y: parts.next()??, w: parts.next()??, h: parts.next()?? };
        (parts.next().is_none() && out.w > 0 && out.h > 0 && out.fits(512, 512)).then_some(out)
    }
    fn fits(self, w: u32, h: u32) -> bool {
        self.w > 0 && self.h > 0 && self.x.checked_add(self.w).is_some_and(|x| x <= w)
            && self.y.checked_add(self.h).is_some_and(|y| y <= h)
    }
    fn uv(self, image: &AtlasImage) -> UvRect {
        let (w, h) = (image.width() as f32, image.height() as f32);
        UvRect { u0: (self.x as f32 + 0.5)/w, v0: (self.y as f32 + 0.5)/h,
            u1: ((self.x+self.w) as f32 - 0.5)/w, v1: ((self.y+self.h) as f32 - 0.5)/h }
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Artisan {
    pub frame: Sprite,
    pub track: Sprite,
    pub fill: Sprite,
    pub cap: Option<Sprite>,
    pub slice: u32,
    pub border: f32,
    pub cap_width: f32,
}
impl Default for Artisan {
    fn default() -> Self {
        Self {
            frame: Sprite { x: 2, y: 2, w: 64, h: 24 },
            track: Sprite { x: 2, y: 30, w: 64, h: 12 },
            fill: Sprite { x: 2, y: 46, w: 64, h: 12 },
            cap: Some(Sprite { x: 72, y: 2, w: 12, h: 24 }),
            slice: 6, border: 3., cap_width: 6.,
        }
    }
}
impl Artisan {
    pub fn valid(self) -> bool {
        self.slice > 0 && self.slice <= 128 && self.frame.w > 2*self.slice && self.frame.h > 2*self.slice
            && (0.5..=32.).contains(&self.border) && (0.5..=64.).contains(&self.cap_width)
            && [self.frame, self.track, self.fill].iter().all(|s| s.fits(512,512))
            && self.cap.map_or(true, |s| s.fits(512,512))
    }
    pub fn fits(self, image: &AtlasImage) -> bool {
        self.valid() && [self.frame, self.track, self.fill].iter().all(|s| s.fits(image.width(), image.height()))
            && self.cap.map_or(true, |s| s.fits(image.width(), image.height()))
    }
    /// Border and track share exactly the same destination boundaries. Center
    /// of the frame is intentionally omitted; transparent ornaments are allowed.
    pub(crate) fn draw(self, image: &AtlasImage, r: Rect, fraction: f32,
        outline: Color, background: Color, fill: Color, out: &mut DrawList) -> Result<(), DrawError> {
        let b = self.border.min(r.w.min(r.h)*0.45);
        let inner = Rect { x: r.x+b, y: r.y+b, w: r.w-2.*b, h: r.h-2.*b };
        out.push(Quad { rect: inner, color: background, uv: self.track.uv(image) })?;
        let w = inner.w*fraction;
        if w > 0. {
            out.push(Quad { rect: Rect { w, ..inner }, color: fill, uv: self.fill.uv(image).crop_x(fraction) })?;
            if let Some(cap) = self.cap {
                let cw = self.cap_width.min(w);
                let mut uv = cap.uv(image);
                // Reveal the right part of the cap when the fill is very short.
                uv.u0 = uv.at(1.-cw/self.cap_width, 0.)[0];
                out.push(Quad { rect: Rect { x: inner.x+w-cw, w: cw, ..inner }, color: fill, uv })?;
            }
        }
        let f = self.frame;
        let s = self.slice;
        let xs = [f.x, f.x+s, f.x+f.w-s, f.x+f.w];
        let ys = [f.y, f.y+s, f.y+f.h-s, f.y+f.h];
        let dx = [r.x, inner.x, inner.x+inner.w, r.x+r.w];
        let dy = [r.y, inner.y, inner.y+inner.h, r.y+r.h];
        for y in 0..3 {
            for x in 0..3 {
                if x == 1 && y == 1 { continue; }
                let sprite = Sprite { x: xs[x], y: ys[y], w: xs[x+1]-xs[x], h: ys[y+1]-ys[y] };
                out.push(Quad { rect: Rect { x: dx[x], y: dy[y], w: dx[x+1]-dx[x], h: dy[y+1]-dy[y] },
                    color: outline, uv: sprite.uv(image) })?;
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corners_keep_size_and_cap_is_clipped() {
        let image = AtlasImage::from_rgba(128,64,vec![255;128*64*4]).unwrap();
        let a = Artisan::default();
        assert!(a.fits(&image));
        assert!(!a.fits(&AtlasImage::from_rgba(1,1,vec![255;4]).unwrap()));
        let mut d = DrawList::new();
        let c = Color(255,255,255,255);
        let r = Rect { x: 0., y: 0., w: 340., h: 16. };
        a.draw(&image,r,0.01,c,c,c,&mut d).unwrap();
        assert_eq!(d.quads().len(),11);
        assert_eq!(d.quads()[2].rect.w,d.quads()[1].rect.w);
        assert_eq!(d.quads()[3].rect.w,3.);
        let corner = d.quads()[3];
        d.clear();
        a.draw(&image,Rect { w: 700., ..r },1.,c,c,c,&mut d).unwrap();
        assert_eq!(d.quads()[3],corner);
        d.clear();
        a.draw(&image,r,0.,c,c,c,&mut d).unwrap();
        assert_eq!(d.quads().len(),9);
        assert!(Sprite::parse("4294967295,0,1,1").is_none());
    }
}
