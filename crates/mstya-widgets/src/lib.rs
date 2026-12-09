#![forbid(unsafe_code)]
use mstya_core::StateStore;
use mstya_layout::Viewport;
use mstya_render_api::{AtlasImage, AtlasRegion, DrawError, DrawList, Quad, Rect, UvRect};
mod theme;
mod artisan;
pub use artisan::{Artisan, Sprite};
pub use theme::{Theme, ThemeError, MAX_THEME_BYTES};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    InvalidViewport,
    InvalidTheme,
    Draw(DrawError),
}
impl From<DrawError> for FrameError {
    fn from(e: DrawError) -> Self {
        Self::Draw(e)
    }
}
/// All three slots have stable geometry, independent visibility; no engine calls.
/// No interpolation yet: deterministic output from a single snapshot.
pub fn build_frame(
    store: &StateStore,
    width: u32,
    height: u32,
    theme: &Theme,
    out: &mut DrawList,
) -> Result<(), FrameError> {
    build_frame_with_atlas(store, width, height, theme, None, out)
}

pub fn build_frame_with_atlas(
    store: &StateStore, width: u32, height: u32, theme: &Theme,
    image: Option<&AtlasImage>, out: &mut DrawList,
) -> Result<(), FrameError> {
    out.clear();
    let result = build_inner(store, width, height, theme, image, out);
    if result.is_err() {
        out.clear();
    }
    result
}
fn build_inner(
    store: &StateStore,
    width: u32,
    height: u32,
    theme: &Theme,
    image: Option<&AtlasImage>,
    out: &mut DrawList,
) -> Result<(), FrameError> {
    if !theme.valid() || (theme.artisan && !image.is_some_and(|a| theme.sprites.fits(a))) {
        return Err(FrameError::InvalidTheme);
    }
    let slots = Viewport { width, height }
        .vitals_with(theme.layout)
        .ok_or(FrameError::InvalidViewport)?;
    let Some(s) = store.visible_snapshot() else {
        return Ok(());
    };
    let uv = |region: AtlasRegion| {
        if theme.textured { region.uv() } else { UvRect::default() }
    };
    let v = s.vitals;
    for (i, (v, r)) in [v.magicka, v.health, v.stamina]
        .into_iter()
        .zip(slots)
        .enumerate()
    {
        let Some(f) = v.fraction() else {
            continue;
        };
        if !s.in_combat && f >= 0.999 {
            continue;
        }
        if theme.artisan {
            theme.sprites.draw(image.ok_or(FrameError::InvalidTheme)?, r, f, theme.outline, theme.background, theme.fill[i], out)?;
            continue;
        }
        out.push(Quad {
            rect: r,
            color: theme.outline,
            uv: uv(AtlasRegion::Metal),
        })?;
        let inset = (r.h * theme.inset_ratio).max(0.25).min(r.w.min(r.h) * 0.45);
        let inner = Rect {
            x: r.x + inset,
            y: r.y + inset,
            w: r.w - 2. * inset,
            h: r.h - 2. * inset,
        };
        out.push(Quad {
            rect: inner,
            color: theme.background,
            uv: uv(AtlasRegion::Track),
        })?;
        if f > 0. {
            let w = inner.w * f;
            if w > 0. {
                out.push(Quad {
                    rect: Rect { w, ..inner },
                    color: theme.fill[i],
                    uv: uv(AtlasRegion::Fill).crop_x(f),
                })?;
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use mstya_core::{Snapshot, Transition, Vital, Vitals};
    fn scene(store: &mut StateStore, combat: bool, stamina: f32) {
        let g = store.transition(Transition::NewGame).unwrap();
        let full = Vital {
            current: 100.,
            maximum: 100.,
        };
        store
            .publish(Snapshot {
                generation: g,
                sequence: 1,
                vitals: Vitals {
                    health: full,
                    magicka: full,
                    stamina: Vital {
                        current: stamina,
                        maximum: 100.,
                    },
                },
                in_combat: combat,
                sneaking: false,
                alive: true,
            })
            .unwrap();
    }
    #[test]
    fn fixed_slots_and_hide() {
        let mut s = StateStore::new();
        let mut d = DrawList::new();
        let t = Theme::default();
        scene(&mut s, false, 50.);
        build_frame(&s, 1920, 1080, &t, &mut d).unwrap();
        assert_eq!(d.quads().len(), 3);
        let stamina = d.quads()[0].rect;
        scene(&mut s, true, 50.);
        build_frame(&s, 1920, 1080, &t, &mut d).unwrap();
        assert_eq!(d.quads().len(), 9);
        assert_eq!(d.quads()[6].rect, stamina);
        s.transition(Transition::BeginLoad).unwrap();
        build_frame(&s, 1920, 1080, &t, &mut d).unwrap();
        assert!(d.quads().is_empty());
    }
    #[test]
    fn custom_layout_stays_fixed_and_rejects_bad_geometry() {
        let mut s = StateStore::new();
        let mut d = DrawList::new();
        let mut t = Theme::parse(b"version=1\nanchor=top-right\noffset_x=-30\noffset_y=24\nwidth=400\nheight=20\ngap=5\n").unwrap();
        scene(&mut s, false, 50.);
        build_frame(&s, 1920, 1080, &t, &mut d).unwrap();
        assert_eq!(
            d.quads()[0].rect,
            Rect {
                x: 1490.,
                y: 74.,
                w: 400.,
                h: 20.
            }
        );
        let stamina = d.quads()[0];
        scene(&mut s, true, 50.);
        build_frame(&s, 1920, 1080, &t, &mut d).unwrap();
        assert_eq!(d.quads()[6], stamina);
        t.inset_ratio = f32::NAN;
        assert_eq!(
            build_frame(&s, 1920, 1080, &t, &mut d),
            Err(FrameError::InvalidTheme)
        );
        assert!(d.quads().is_empty());
    }
    #[test]
    fn texture_crop_and_fixed_geometry() {
        let mut s = StateStore::new();
        let mut d = DrawList::new();
        let mut t = Theme::default();
        scene(&mut s, false, 50.);
        build_frame(&s, 1920, 1080, &t, &mut d).unwrap();
        let solid = d.quads().to_vec();
        t.textured = true;
        build_frame(&s, 1920, 1080, &t, &mut d).unwrap();
        assert_eq!(d.quads().len(), solid.len());
        for (a, b) in d.quads().iter().zip(&solid) {
            assert_eq!(a.rect, b.rect);
            assert_eq!(a.color, b.color);
            assert_eq!(b.uv, UvRect::default());
        }
        assert_eq!(d.quads()[0].uv, AtlasRegion::Metal.uv());
        assert_eq!(d.quads()[1].uv, AtlasRegion::Track.uv());
        assert_eq!(d.quads()[2].uv, AtlasRegion::Fill.uv().crop_x(0.5));
        scene(&mut s, false, 25.);
        build_frame(&s, 1920, 1080, &t, &mut d).unwrap();
        assert_eq!(d.quads()[2].uv, AtlasRegion::Fill.uv().crop_x(0.25));
        assert_eq!(d.quads()[2].rect.w, solid[2].rect.w * 0.5);
        s.transition(Transition::BeginLoad).unwrap();
        build_frame(&s, 1920, 1080, &t, &mut d).unwrap();
        assert!(d.quads().is_empty());
    }
    #[test]
    fn full_outside_combat_hidden() {
        let mut s = StateStore::new();
        scene(&mut s, false, 100.);
        let mut d = DrawList::new();
        build_frame(&s, 1920, 1080, &Theme::default(), &mut d).unwrap();
        assert!(d.quads().is_empty());
    }
}
