//! Game-facing ABI. No Skyrim types, no owned swap chain or backbuffer.
use super::*;
use std::{panic::{catch_unwind, AssertUnwindSafe}, sync::{Mutex, TryLockError, atomic::{AtomicI32, Ordering}}};
use mstya_ffi::{ABI_VERSION, OK, BUSY, STALE, get_render_frame, mstya_frame_is_current};

// Only this game cache may move between Present threads, never generic Com<T>.
// D3D11 device/children are free-threaded on a non-SINGLETHREADED device;
// the private deferred context is used by exactly one thread at a time.
// Neither the host immediate context nor its backbuffer/RTV is cached.
struct GameRenderer(OverlayRenderer);
// SAFETY: constructed only after checking GetCreationFlags; protected by
// RENDERER for every use/drop. The game still owns host-context synchronization.
unsafe impl Send for GameRenderer {}
// Static storage has no TLS destructor; the final cache lives until process exit.
static RENDERER: Mutex<Option<GameRenderer>> = Mutex::new(None);
static LAST_HRESULT: AtomicI32 = AtomicI32::new(0);
#[no_mangle]
pub extern "C" fn mstya_render_last_hresult() -> i32 { LAST_HRESULT.load(Ordering::Relaxed) }

// 0 skipped, 1 drawn, 2 transient contention, 3 unsupported/failed,
// 4 Rust panic. Caller permanently disables drawing on 3/4 (alpha policy).
fn render(swap: *mut IDXGISwapChain, visible: unsafe extern "C" fn() -> u32) -> Result<u32, RenderError> {
    if swap.is_null() || unsafe { visible() } == 0 { return Ok(0); }
    let mut cache = match RENDERER.try_lock() {
        Ok(cache) => cache,
        Err(TryLockError::WouldBlock) => return Ok(2),
        Err(TryLockError::Poisoned(_)) => return Err(RenderError::HResult("game renderer poisoned", -2147467259)),
    };
    // Reject single-threaded devices before accessing their rendering objects.
    let mut device = Com::<ID3D11Device>::empty();
    unsafe { hr("game GetDevice", (*swap).GetDevice(&ID3D11Device::uuidof(), device.out().cast()))?; }
    let device = device.checked("game device")?;
    if unsafe { (*device.get()).GetCreationFlags() } & D3D11_CREATE_DEVICE_SINGLETHREADED != 0 {
        return Err(RenderError::HResult("single-threaded D3D11 device", -2147024809));
    }
    let mut texture = Com::<ID3D11Texture2D>::empty();
    unsafe { hr("game GetBuffer", (*swap).GetBuffer(0, &ID3D11Texture2D::uuidof(), texture.out().cast()))?; }
    let texture = texture.checked("game backbuffer")?;
    let mut desc: D3D11_TEXTURE2D_DESC = unsafe { zeroed() };
    unsafe { (*texture.get()).GetDesc(&mut desc); }
    if desc.Width < 320 || desc.Height < 200 { return Ok(0); }
    // First Blood is deliberately restricted to ordinary SDR 8-bit surfaces.
    if !matches!(desc.Format, DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM |
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB)
        || desc.SampleDesc.Count != 1 || desc.ArraySize != 1 || desc.Width == 0 || desc.Height == 0
        || desc.Width > 16384 || desc.Height > 16384 { return Err(RenderError::InvalidSize); }
    let packet = match get_render_frame(desc.Width, desc.Height) {
        Ok(packet) => packet,
        Err(BUSY | STALE) => return Ok(2),
        Err(status) => return Err(RenderError::HResult("get render frame", status as i32)),
    };
    let frame = packet.frame();
    if frame.count == 0 { return Ok(0); }

    let mut context = Com::<ID3D11DeviceContext>::empty();
    let mut target = Com::<ID3D11RenderTargetView>::empty();
    unsafe {
        (*device.get()).GetImmediateContext(context.out());
        hr("game CreateRenderTargetView", (*device.get()).CreateRenderTargetView(texture.get().cast(), null(), target.out()))?;
    }
    let context = context.checked("game immediate context")?;
    let target = target.checked("game RTV")?;
    if cache.as_ref().map(|r| r.0.device_ptr()) != Some(device.get()) {
        *cache = Some(GameRenderer(unsafe { OverlayRenderer::new(device.get())? }));
    }
    let renderer = &mut cache.as_mut().expect("renderer initialized").0;
    if let Err(e) = renderer.set_atlas(packet.image()) {
        // Bad GPU upload is not a permanent hook failure. A new image or a
        // switch back to built-in can recover. Device loss remains fatal.
        unsafe { hr("GetDeviceRemovedReason after atlas upload", (*device.get()).GetDeviceRemovedReason())?; }
        let code = match e { RenderError::HResult(_, code) => code, _ => -2147467259 };
        LAST_HRESULT.store(code, Ordering::Relaxed);
        return Ok(2);
    }
    if unsafe { visible() } == 0 || mstya_frame_is_current(ABI_VERSION, frame.generation, frame.revision) != OK {
        return Ok(2);
    }
    // Advisory visibility/revision check immediately before submission.
    let drawn = unsafe { renderer.draw_with_uv(context.get(), target.get(), desc.Width, desc.Height, frame, Some(packet.uvs()))? };
    Ok(if drawn { 1 } else { 0 })
}

/// # Safety
/// Live D3D11 swap chain on its Present thread, exclusive immediate-context
/// access, not racing resize; visible callback is valid and never unwinds.
#[no_mangle]
pub unsafe extern "C" fn mstya_render_swapchain(swap: *mut IDXGISwapChain, visible: unsafe extern "C" fn() -> u32) -> u32 {
    match catch_unwind(AssertUnwindSafe(|| render(swap, visible))) {
        Ok(Ok(status)) => status,
        Ok(Err(error)) => {
            let code = match error {
                RenderError::HResult(_, code) | RenderError::Shader(_, code) => code,
                RenderError::Null(_) => -2147467261, // E_POINTER
                RenderError::Mesh(_) | RenderError::InvalidSize => -2147024809, // E_INVALIDARG
            };
            LAST_HRESULT.store(code, Ordering::Relaxed);
            if let Ok(mut cache) = RENDERER.try_lock() { *cache = None; }
            3
        },
        Err(_) => { LAST_HRESULT.store(-2147467259, Ordering::Relaxed); 4 },
    }
}
