#![forbid(unsafe_code)]
use mstya_core::StateStore;
use mstya_layout::Viewport;
use mstya_render_api::{Color, DrawError, DrawList, Quad, Rect};
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub outline: Color,
    pub background: Color,
    pub fill: [Color; 3],
}
impl Default for Theme {
    fn default() -> Self {
        Self {
            outline: Color(188, 190, 185, 225),
            background: Color(14, 17, 19, 220),
            fill: [
                Color(61, 97, 140, 245),
                Color(147, 67, 61, 245),
                Color(84, 119, 73, 245),
            ],
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    InvalidViewport,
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
    out.clear();
    let result = build_inner(store, width, height, theme, out);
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
    out: &mut DrawList,
) -> Result<(), FrameError> {
    let slots = Viewport { width, height }
        .vitals()
        .ok_or(FrameError::InvalidViewport)?;
    let Some(s) = store.visible_snapshot() else {
        return Ok(());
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
        out.push(Quad {
            rect: r,
            color: theme.outline,
        })?;
        let inset = (r.h * 0.15).max(0.25);
        let inner = Rect {
            x: r.x + inset,
            y: r.y + inset,
            w: r.w - 2. * inset,
            h: r.h - 2. * inset,
        };
        out.push(Quad {
            rect: inner,
            color: theme.background,
        })?;
        if f > 0. {
            let w = inner.w * f;
            if w > 0. {
                out.push(Quad {
                    rect: Rect { w, ..inner },
                    color: theme.fill[i],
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
    fn full_outside_combat_hidden() {
        let mut s = StateStore::new();
        scene(&mut s, false, 100.);
        let mut d = DrawList::new();
        build_frame(&s, 1920, 1080, &Theme::default(), &mut d).unwrap();
        assert!(d.quads().is_empty());
    }
}
