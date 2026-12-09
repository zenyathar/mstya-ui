#![deny(unsafe_op_in_unsafe_fn)]
//! Process-lifetime C ABI. Foreign pointers are borrowed for one call only.
use mstya_core::{Reject, Snapshot, StateStore, Transition, TransitionError, Vital, Vitals};
use mstya_render_api::{DrawList, Quad};
pub use mstya_render_api::{atlas, AtlasImage, UvRect, MAX_PNG_BYTES};
pub use mstya_widgets::MAX_THEME_BYTES;
use mstya_widgets::{build_frame_with_atlas, FrameError, Theme};
use std::mem::{align_of, size_of};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, OnceLock, TryLockError};

pub const ABI_VERSION: u32 = 1;
pub const MAX_QUADS: usize = 256;
pub const OK: u32 = 0;
pub const BAD_ABI: u32 = 1;
pub const BAD_POINTER: u32 = 2;
pub const BAD_SIZE: u32 = 3;
pub const BAD_VALUE: u32 = 4;
pub const WRONG_PHASE: u32 = 5;
pub const WRONG_GENERATION: u32 = 6;
pub const OUT_OF_ORDER: u32 = 7;
pub const INVALID_VITALS: u32 = 8;
pub const BUSY: u32 = 9;
pub const INTERNAL: u32 = 10;
pub const STALE: u32 = 11;
pub const EXHAUSTED: u32 = 12;

pub const ALIVE: u32 = 1;
pub const IN_COMBAT: u32 = 2;
pub const SNEAKING: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct AbiSnapshot {
    pub generation: u64,
    pub sequence: u64,
    pub health: f32,
    pub health_max: f32,
    pub magicka: f32,
    pub magicka_max: f32,
    pub stamina: f32,
    pub stamina_max: f32,
    pub flags: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AbiQuad {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub rgba: [u8; 4],
}

#[repr(C)]
pub struct AbiFrame {
    pub generation: u64,
    pub revision: u64,
    pub count: u32,
    pub reserved: u32,
    pub quads: [AbiQuad; MAX_QUADS],
}

impl Default for AbiFrame {
    fn default() -> Self {
        Self {
            generation: 0,
            revision: 0,
            count: 0,
            reserved: 0,
            quads: [AbiQuad::default(); MAX_QUADS],
        }
    }
}

/// Rust-only packet. Geometry, UVs and freshness token share one bridge lock.
/// The C ABI remains v1: its diagnostic frame intentionally has no UVs.
pub struct RenderFrame {
    frame: AbiFrame,
    uvs: [UvRect; MAX_QUADS],
    image: Option<Arc<AtlasImage>>,
}
impl RenderFrame {
    pub fn frame(&self) -> &AbiFrame { &self.frame }
    pub fn uvs(&self) -> &[UvRect] { &self.uvs[..self.frame.count as usize] }
    pub fn image(&self) -> Option<&Arc<AtlasImage>> { self.image.as_ref() }
}

/// Nonblocking acquisition for the in-process Rust renderer.
pub fn get_render_frame(width: u32, height: u32) -> Result<RenderFrame, u32> {
    let mut b = match bridge().try_lock() {
        Ok(b) => b,
        Err(TryLockError::WouldBlock) => return Err(BUSY),
        Err(TryLockError::Poisoned(_)) => return Err(INTERNAL),
    };
    b.render_frame(width, height)
}

// Freeze the ABI on supported 64-bit targets. No Rust bool/enum/Vec crosses it.
const _: () = assert!(size_of::<AbiSnapshot>() == 48);
const _: () = assert!(size_of::<AbiQuad>() == 20);
const _: () = assert!(size_of::<AbiFrame>() == 5144);
const _: () = assert!(DrawList::LIMIT == MAX_QUADS);

impl From<Quad> for AbiQuad {
    fn from(q: Quad) -> Self {
        let c = q.color;
        Self {
            x: q.rect.x,
            y: q.rect.y,
            width: q.rect.w,
            height: q.rect.h,
            rgba: [c.0, c.1, c.2, c.3],
        }
    }
}

impl TryFrom<AbiSnapshot> for Snapshot {
    type Error = u32;
    fn try_from(s: AbiSnapshot) -> Result<Self, Self::Error> {
        if s.reserved != 0 || s.flags & !(ALIVE | IN_COMBAT | SNEAKING) != 0 {
            return Err(BAD_VALUE);
        }
        Ok(Self {
            generation: s.generation,
            sequence: s.sequence,
            vitals: Vitals {
                health: Vital {
                    current: s.health,
                    maximum: s.health_max,
                },
                magicka: Vital {
                    current: s.magicka,
                    maximum: s.magicka_max,
                },
                stamina: Vital {
                    current: s.stamina,
                    maximum: s.stamina_max,
                },
            },
            alive: s.flags & ALIVE != 0,
            in_combat: s.flags & IN_COMBAT != 0,
            sneaking: s.flags & SNEAKING != 0,
        })
    }
}

struct Bridge {
    store: StateStore,
    revision: u64,
    draw: DrawList,
    theme: Theme,
    image: Option<Arc<AtlasImage>>,
}

impl Bridge {
    fn new() -> Self {
        Self {
            store: StateStore::new(),
            revision: 0,
            draw: DrawList::new(),
            theme: Theme::default(),
            image: None,
        }
    }
    fn transition(&mut self, event: Transition) -> Result<u64, u32> {
        let next = self.revision.checked_add(1).ok_or(EXHAUSTED)?;
        let generation = self.store.transition(event).map_err(|e| match e {
            TransitionError::InvalidTransition => WRONG_PHASE,
            TransitionError::GenerationExhausted => EXHAUSTED,
        })?;
        self.revision = next;
        self.draw.clear();
        Ok(generation)
    }
    fn publish(&mut self, snapshot: Snapshot) -> Result<(), u32> {
        let next = self.revision.checked_add(1).ok_or(EXHAUSTED)?;
        self.store.publish(snapshot).map_err(|e| match e {
            Reject::WrongPhase => WRONG_PHASE,
            Reject::WrongGeneration => WRONG_GENERATION,
            Reject::OutOfOrder => OUT_OF_ORDER,
            Reject::InvalidVitals => INVALID_VITALS,
        })?;
        self.revision = next;
        Ok(())
    }
    #[cfg(test)]
    fn set_theme(&mut self, theme: Theme) -> Result<(), u32> { self.set_bundle(theme, None) }
    fn set_bundle(&mut self, theme: Theme, image: Option<Arc<AtlasImage>>) -> Result<(), u32> {
        if !theme.valid() || theme.artisan != image.is_some()
            || image.as_ref().is_some_and(|a| !theme.sprites.fits(a)) {
            return Err(BAD_VALUE);
        }
        let next = self.revision.checked_add(1).ok_or(EXHAUSTED)?;
        self.theme = theme;
        self.image = image;
        self.revision = next;
        self.draw.clear();
        Ok(())
    }
    fn render_frame(&mut self, width: u32, height: u32) -> Result<RenderFrame, u32> {
        let frame = self.frame(width, height)?;
        let mut uvs = [UvRect::default(); MAX_QUADS];
        for (uv, q) in uvs.iter_mut().zip(self.draw.quads()) {
            *uv = q.uv;
        }
        Ok(RenderFrame { frame, uvs, image: self.image.clone() })
    }
    fn frame(&mut self, width: u32, height: u32) -> Result<AbiFrame, u32> {
        build_frame_with_atlas(&self.store, width, height, &self.theme, self.image.as_deref(), &mut self.draw).map_err(
            |e| match e {
                FrameError::InvalidViewport | FrameError::InvalidTheme => BAD_VALUE,
                FrameError::Draw(_) => INTERNAL,
            },
        )?;
        let mut frame = AbiFrame {
            generation: self.store.generation(),
            revision: self.revision,
            count: self.draw.quads().len() as u32,
            ..AbiFrame::default()
        };
        for (out, q) in frame.quads.iter_mut().zip(self.draw.quads()) {
            *out = (*q).into();
        }
        Ok(frame)
    }
}

static BRIDGE: OnceLock<Mutex<Bridge>> = OnceLock::new();
fn bridge() -> &'static Mutex<Bridge> {
    BRIDGE.get_or_init(|| Mutex::new(Bridge::new()))
}
fn boundary(f: impl FnOnce() -> u32) -> u32 {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(INTERNAL)
}
fn pointer_ok<T>(p: *const T) -> bool {
    !p.is_null() && (p as usize) % align_of::<T>() == 0
}
fn status<T>(result: Result<T, u32>) -> u32 {
    result.map_or_else(|e| e, |_| OK)
}
fn event_from_raw(event: u32) -> Result<Transition, u32> {
    match event {
        1 => Ok(Transition::BeginLoad),
        2 => Ok(Transition::LoadSucceeded),
        3 => Ok(Transition::LoadFailed),
        4 => Ok(Transition::NewGame),
        5 => Ok(Transition::MainMenu),
        6 => Ok(Transition::Suspend),
        _ => Err(BAD_VALUE),
    }
}

#[no_mangle]
pub extern "C" fn mstya_abi_version() -> u32 {
    ABI_VERSION
}

/// Parse and decode outside the bridge lock. Commit both or neither.
/// Error line 0 denotes an image or file-wide error.
pub fn apply_theme_bundle(data: &[u8], png: &[u8]) -> Result<(), (u32, u32)> {
    if data.is_empty() || data.len() > MAX_THEME_BYTES || png.len() > MAX_PNG_BYTES {
        return Err((BAD_SIZE, 0));
    }
    let theme = Theme::parse(data).map_err(|e| (BAD_VALUE, e.line))?;
    let image = if theme.artisan {
        let image = AtlasImage::decode_png(png).map_err(|_| (BAD_VALUE, 0))?;
        if !theme.sprites.fits(&image) { return Err((BAD_VALUE, 0)); }
        Some(Arc::new(image))
    } else { None };
    let mut b = bridge().lock().map_err(|_| (INTERNAL, 0))?;
    // Theme-only changes can reuse the same immutable texture, even if PNG
    // bytes were re-encoded. The old Arc stays live for in-flight packets.
    let image = match (image, b.image.as_ref()) {
        (Some(new), Some(old)) if new.width() == old.width() && new.height() == old.height()
            && new.rgba() == old.rgba() => Some(Arc::clone(old)),
        (image, _) => image,
    };
    b.set_bundle(theme, image).map_err(|e| (e, 0))
}

/// Legacy theme-only ABI. Artisan requires mstya_set_theme_bundle.
/// # Safety
/// `data` references `bytes` readable stable bytes; `error_line` references
/// writable aligned u32 storage disjoint from data. No pointer is retained.
#[no_mangle]
pub unsafe extern "C" fn mstya_set_theme(
    abi: u32, data: *const u8, bytes: u32, error_line: *mut u32,
) -> u32 {
    unsafe { mstya_set_theme_bundle(abi, data, bytes, std::ptr::null(), 0, error_line) }
}

/// Additive ABI v1 extension. A null PNG pointer is allowed only at length 0.
/// # Safety
/// Both input buffers must be readable, stable for the call, and disjoint from
/// the aligned writable error_line. No foreign pointer is retained.
#[no_mangle]
pub unsafe extern "C" fn mstya_set_theme_bundle(
    abi: u32, data: *const u8, bytes: u32, png: *const u8, png_bytes: u32, error_line: *mut u32,
) -> u32 {
    if abi != ABI_VERSION { return BAD_ABI; }
    if !pointer_ok(error_line) { return BAD_POINTER; }
    unsafe { error_line.write(0); }
    if bytes == 0 || bytes as usize > MAX_THEME_BYTES || png_bytes as usize > MAX_PNG_BYTES { return BAD_SIZE; }
    if data.is_null() || (png_bytes != 0 && png.is_null()) { return BAD_POINTER; }
    boundary(|| {
        let input = unsafe { std::slice::from_raw_parts(data, bytes as usize) };
        let png = if png_bytes == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(png, png_bytes as usize) } };
        match apply_theme_bundle(input, png) {
            Ok(()) => OK,
            Err((code, line)) => { unsafe { error_line.write(line); } code }
        }
    })
}

/// # Safety
/// `generation` must point to a writable aligned u64 for this call, exclusively
/// accessible by the caller/this call. A null/misaligned pointer is rejected.
#[no_mangle]
pub unsafe extern "C" fn mstya_transition(abi: u32, event: u32, generation: *mut u64) -> u32 {
    if abi != ABI_VERSION {
        return BAD_ABI;
    }
    if !pointer_ok(generation) {
        return BAD_POINTER;
    }
    // SAFETY: caller provides writable aligned storage; no reference retained.
    unsafe {
        generation.write(0);
    }
    boundary(|| {
        let event = match event_from_raw(event) {
            Ok(e) => e,
            Err(e) => return e,
        };
        let mut b = match bridge().lock() {
            Ok(b) => b,
            Err(_) => return INTERNAL,
        };
        match b.transition(event) {
            Ok(g) => {
                unsafe {
                    generation.write(g);
                }
                OK
            }
            Err(e) => e,
        }
    })
}

/// # Safety
/// `snapshot` must point to a fully initialized readable AbiSnapshot, aligned
/// and stable (not concurrently modified) until return. No pointer is retained.
#[no_mangle]
pub unsafe extern "C" fn mstya_publish(abi: u32, snapshot: *const AbiSnapshot, bytes: u32) -> u32 {
    if abi != ABI_VERSION {
        return BAD_ABI;
    }
    if bytes as usize != size_of::<AbiSnapshot>() {
        return BAD_SIZE;
    }
    if !pointer_ok(snapshot) {
        return BAD_POINTER;
    }
    boundary(|| {
        // SAFETY: caller supplies readable, aligned, initialized storage.
        let s = match Snapshot::try_from(unsafe { snapshot.read() }) {
            Ok(s) => s,
            Err(e) => return e,
        };
        let mut b = match bridge().lock() {
            Ok(b) => b,
            Err(_) => return INTERNAL,
        };
        status(b.publish(s))
    })
}

/// # Safety
/// `out` must point to writable aligned AbiFrame storage, with no concurrent
/// access until return. It need not be initialized. No pointer is retained.
#[no_mangle]
pub unsafe extern "C" fn mstya_get_frame(
    abi: u32,
    width: u32,
    height: u32,
    out: *mut AbiFrame,
    bytes: u32,
) -> u32 {
    if abi != ABI_VERSION {
        return BAD_ABI;
    }
    if bytes as usize != size_of::<AbiFrame>() {
        return BAD_SIZE;
    }
    if !pointer_ok(out) {
        return BAD_POINTER;
    }
    // SAFETY: caller provides writable storage; clear even on busy/invalid state.
    unsafe {
        out.write(AbiFrame::default());
    }
    boundary(|| {
        let mut b = match bridge().try_lock() {
            Ok(b) => b,
            Err(TryLockError::WouldBlock) => return BUSY,
            Err(TryLockError::Poisoned(_)) => return INTERNAL,
        };
        match b.frame(width, height) {
            Ok(f) => {
                unsafe {
                    out.write(f);
                }
                OK
            }
            Err(e) => e,
        }
    })
}

/// Advisory freshness check, not a lease; a transition can occur after return.
/// Render only after OK from both get_frame and this check.
#[no_mangle]
pub extern "C" fn mstya_frame_is_current(abi: u32, generation: u64, revision: u64) -> u32 {
    if abi != ABI_VERSION {
        return BAD_ABI;
    }
    boundary(|| match bridge().try_lock() {
        Ok(b) if b.store.generation() == generation && b.revision == revision => OK,
        Ok(_) => STALE,
        Err(TryLockError::WouldBlock) => BUSY,
        Err(TryLockError::Poisoned(_)) => INTERNAL,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(generation: u64, sequence: u64) -> AbiSnapshot {
        AbiSnapshot {
            generation,
            sequence,
            health: 75.,
            health_max: 100.,
            magicka: 100.,
            magicka_max: 100.,
            stamina: 50.,
            stamina_max: 100.,
            flags: ALIVE | IN_COMBAT,
            reserved: 0,
        }
    }
    #[test]
    fn local_bridge_rejects_bad_updates_without_revision_change() {
        let mut b = Bridge::new();
        let g = b.transition(Transition::NewGame).unwrap();
        b.publish(sample(g, 1).try_into().unwrap()).unwrap();
        let r = b.revision;
        assert_eq!(
            b.publish(sample(g, 1).try_into().unwrap()),
            Err(OUT_OF_ORDER)
        );
        let mut invalid = sample(g, 2);
        invalid.health_max = f32::NAN;
        assert_eq!(b.publish(invalid.try_into().unwrap()), Err(INVALID_VITALS));
        assert_eq!(b.revision, r);
        assert_eq!(b.frame(1920, 1080).unwrap().count, 9);
        let mut invalid_flags = sample(g, 2);
        invalid_flags.flags |= 128;
        assert_eq!(Snapshot::try_from(invalid_flags), Err(BAD_VALUE));
    }
    #[test]
    fn texture_and_geometry_share_revision() {
        let mut b = Bridge::new();
        let g = b.transition(Transition::NewGame).unwrap();
        b.publish(sample(g, 1).try_into().unwrap()).unwrap();
        let before = b.render_frame(1920, 1080).unwrap();
        b.set_theme(Theme::parse(b"version=1\ntexture=nordic").unwrap()).unwrap();
        let after = b.render_frame(1920, 1080).unwrap();
        assert_eq!(before.frame().generation, after.frame().generation);
        assert_eq!(before.frame().revision + 1, after.frame().revision);
        assert_eq!(before.frame().quads, after.frame().quads);
        assert_eq!(after.uvs().len(), 9);
        assert_ne!(before.uvs(), after.uvs());
        assert_eq!(after.uvs()[0], atlas::AtlasRegion::Metal.uv());
        b.set_theme(Theme::parse(b"version=1\ntexture=none").unwrap()).unwrap();
        assert_eq!(b.render_frame(1920, 1080).unwrap().uvs(), before.uvs());
        b.transition(Transition::BeginLoad).unwrap();
        assert!(b.render_frame(1920, 1080).unwrap().uvs().is_empty());
    }
    #[test]
    fn exported_abi_lifecycle_and_contention() {
        let abi = mstya_abi_version();
        let mut g = 0;
        let mut f = AbiFrame::default();
        let sz = size_of::<AbiSnapshot>() as u32;
        let fsz = size_of::<AbiFrame>() as u32;
        // SAFETY: all non-null pointers below refer to live, aligned local values;
        // null pointers intentionally exercise validation before dereference.
        unsafe {
            assert_eq!(mstya_transition(abi + 1, 4, &mut g), BAD_ABI);
            assert_eq!(mstya_transition(abi, 4, std::ptr::null_mut()), BAD_POINTER);
            assert_eq!(mstya_transition(abi, 4, &mut g), OK);
            assert_eq!(mstya_publish(abi, &sample(g, 1), sz - 1), BAD_SIZE);
            assert_eq!(mstya_publish(abi, std::ptr::null(), sz), BAD_POINTER);
            assert_eq!(mstya_publish(abi, &sample(g, 1), sz), OK);
            assert_eq!(mstya_get_frame(abi, 1920, 1080, &mut f, fsz), OK);
            assert_eq!(f.count, 9);
            let token = (f.generation, f.revision);
            assert_eq!(mstya_frame_is_current(abi, token.0, token.1), OK);
            let mut line = 99;
            assert_eq!(
                mstya_set_theme(abi, std::ptr::null(), 0, &mut line),
                BAD_SIZE
            );
            assert_eq!(
                mstya_set_theme(abi, std::ptr::null(), 1, &mut line),
                BAD_POINTER
            );
            assert_eq!(
                mstya_set_theme(abi, std::ptr::null(), MAX_THEME_BYTES as u32 + 1, &mut line),
                BAD_SIZE
            );
            let bad = b"version=1\nwidth=NaN";
            assert_eq!(
                mstya_set_theme(abi, bad.as_ptr(), bad.len() as u32, &mut line),
                BAD_VALUE
            );
            assert_eq!(line, 2);
            assert_eq!(mstya_frame_is_current(abi, token.0, token.1), OK);
            let good = b"version=1\nanchor=top-left\noffset_y=20\nwidth=400\nmagicka=#01020380";
            assert_eq!(
                mstya_set_theme(abi, good.as_ptr(), good.len() as u32, &mut line),
                OK
            );
            assert_eq!(line, 0);
            assert_eq!(mstya_frame_is_current(abi, token.0, token.1), STALE);
            assert_eq!(mstya_get_frame(abi, 1920, 1080, &mut f, fsz), OK);
            assert_eq!(f.generation, g);
            assert_eq!(f.quads[0].x, 0.);
            assert_eq!(f.quads[0].y, 20.);
            assert_eq!(f.quads[0].width, 400.);
            assert_eq!(f.quads[2].rgba, [1, 2, 3, 128]);
            let token = (f.generation, f.revision);
            let bad_texture = b"version=1\ntexture=missing";
            assert_eq!(mstya_set_theme(abi, bad_texture.as_ptr(), bad_texture.len() as u32, &mut line), BAD_VALUE);
            assert_eq!(line, 2);
            assert_eq!(mstya_frame_is_current(abi, token.0, token.1), OK);
            let packet = get_render_frame(1920, 1080).unwrap();
            assert_eq!(packet.frame().revision, token.1);
            assert!(packet.uvs().iter().all(|uv| *uv == UvRect::default()));
            let theme = include_bytes!("../../../assets/themes/artisan.theme");
            let png = include_bytes!("../../../assets/themes/artisan.png");
            assert_eq!(apply_theme_bundle(theme, b"bad"), Err((BAD_VALUE, 0)));
            assert_eq!(mstya_frame_is_current(abi, token.0, token.1), OK);
            apply_theme_bundle(theme, png).unwrap();
            let artisan = get_render_frame(1920, 1080).unwrap();
            assert_eq!(artisan.frame().count, 33);
            assert!(artisan.image().is_some());
            assert_eq!(mstya_frame_is_current(abi, token.0, token.1), STALE);
            let rev = artisan.frame().revision;
            assert_eq!(apply_theme_bundle(theme, &png[..png.len()/2]), Err((BAD_VALUE, 0)));
            assert_eq!(mstya_frame_is_current(abi, g, rev), OK);
            apply_theme_bundle(theme, png).unwrap();
            let next = get_render_frame(1920, 1080).unwrap();
            assert!(Arc::ptr_eq(artisan.image().unwrap(), next.image().unwrap()));
            apply_theme_bundle(good, &[]).unwrap();
            assert!(get_render_frame(1920, 1080).unwrap().image().is_none());
            // Old packet still owns the original atlas after switching back.
            assert_eq!(artisan.image().unwrap().width(), 128);
            // Deliberately hold the producer mutex: render must skip, not block.
            let guard = bridge().lock().unwrap();
            assert_eq!(get_render_frame(1920, 1080).err(), Some(BUSY));
            assert_eq!(mstya_get_frame(abi, 1920, 1080, &mut f, fsz), BUSY);
            assert_eq!(f.count, 0);
            assert_eq!(mstya_frame_is_current(abi, token.0, token.1), BUSY);
            drop(guard);
            let old = g;
            assert_eq!(mstya_transition(abi, 1, &mut g), OK);
            assert_eq!(mstya_frame_is_current(abi, token.0, token.1), STALE);
            assert_eq!(mstya_get_frame(abi, 1920, 1080, &mut f, fsz), OK);
            assert_eq!(f.count, 0);
            assert_eq!(mstya_publish(abi, &sample(old, 2), sz), WRONG_PHASE);
            assert_eq!(mstya_transition(abi, 2, &mut g), OK);
            assert_eq!(mstya_publish(abi, &sample(old, 2), sz), WRONG_GENERATION);
            assert_eq!(mstya_publish(abi, &sample(g, 1), sz), OK);
            assert_eq!(mstya_get_frame(abi, 1920, 1080, &mut f, fsz), OK);
            assert_eq!(f.quads[0].width, 400.);
            assert_eq!(mstya_get_frame(abi, 0, 1080, &mut f, fsz), BAD_VALUE);
            assert_eq!(f.count, 0);
            let mut dead = sample(g, 2);
            dead.flags = 0;
            assert_eq!(mstya_publish(abi, &dead, sz), OK);
            assert_eq!(mstya_get_frame(abi, 1920, 1080, &mut f, fsz), OK);
            assert_eq!(f.count, 0);
        }
    }
}
