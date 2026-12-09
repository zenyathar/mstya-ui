//! Offscreen GPU integration test. Runs without Skyrim or a window/swap chain.
use super::*;
use mstya_ffi::AbiQuad;

const WIDTH: u32 = 64;
const HEIGHT: u32 = 64;
fn ensure(ok: bool, label: &'static str) -> Result<(), RenderError> {
    if ok {
        Ok(())
    } else {
        Err(RenderError::HResult(label, -2147467259))
    }
}

/// Create a color target or a CPU-readable staging resource, on the QA device.
fn texture(
    device: &Com<ID3D11Device>,
    staging: bool,
    width: u32,
    height: u32,
) -> Result<Com<ID3D11Texture2D>, RenderError> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: if staging {
            D3D11_USAGE_STAGING
        } else {
            D3D11_USAGE_DEFAULT
        },
        BindFlags: if staging {
            0
        } else {
            D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE
        },
        CPUAccessFlags: if staging { D3D11_CPU_ACCESS_READ } else { 0 },
        MiscFlags: 0,
    };
    let mut t = Com::empty();
    unsafe {
        hr(
            "QA CreateTexture2D",
            (*device.get()).CreateTexture2D(&desc, null(), t.out()),
        )?;
    }
    t.checked("QA texture")
}
fn rtv(
    device: &Com<ID3D11Device>,
    texture: &Com<ID3D11Texture2D>,
) -> Result<Com<ID3D11RenderTargetView>, RenderError> {
    let mut v = Com::empty();
    unsafe {
        hr(
            "QA CreateRenderTargetView",
            (*device.get()).CreateRenderTargetView(texture.get().cast(), null(), v.out()),
        )?;
    }
    v.checked("QA target")
}

// Query selected host bindings with owned COM refs; compare before/after.
// This is a regression sample, not a proof of every possible D3D11 state.
struct HostState {
    layout: Com<ID3D11InputLayout>,
    vb: Com<ID3D11Buffer>,
    vs: Com<ID3D11VertexShader>,
    ps: Com<ID3D11PixelShader>,
    blend: Com<ID3D11BlendState>,
    raster: Com<ID3D11RasterizerState>,
    target: Com<ID3D11RenderTargetView>,
    depth: Com<ID3D11DepthStencilView>,
    depth_state: Com<ID3D11DepthStencilState>,
    srv: Com<ID3D11ShaderResourceView>,
    srv0: Com<ID3D11ShaderResourceView>,
    sampler0: Com<ID3D11SamplerState>,
    stride: u32,
    offset: u32,
    topology: D3D_PRIMITIVE_TOPOLOGY,
    factor: [f32; 4],
    mask: u32,
    stencil: u32,
    vp: [f32; 6],
    scissor: [i32; 4],
    vp_count: u32,
    scissor_count: u32,
}
impl HostState {
    fn capture(context: &Com<ID3D11DeviceContext>) -> Self {
        let mut s = Self {
            layout: Com::empty(),
            vb: Com::empty(),
            vs: Com::empty(),
            ps: Com::empty(),
            blend: Com::empty(),
            raster: Com::empty(),
            target: Com::empty(),
            depth: Com::empty(),
            depth_state: Com::empty(),
            srv: Com::empty(),
            srv0: Com::empty(),
            sampler0: Com::empty(),
            stride: 0,
            offset: 0,
            topology: D3D_PRIMITIVE_TOPOLOGY_UNDEFINED,
            factor: [0.; 4],
            mask: 0,
            stencil: 0,
            vp: [0.; 6],
            scissor: [0; 4],
            vp_count: 16,
            scissor_count: 16,
        };
        // SAFETY: live private immediate context; full arrays accommodate the
        // D3D11 maximum number of viewports/scissors. Getters AddRef COM outputs.
        unsafe {
            let c = &*context.get();
            let mut viewports: [D3D11_VIEWPORT; 16] = zeroed();
            let mut scissors: [D3D11_RECT; 16] = zeroed();
            c.IAGetInputLayout(s.layout.out());
            c.IAGetVertexBuffers(0, 1, s.vb.out(), &mut s.stride, &mut s.offset);
            c.IAGetPrimitiveTopology(&mut s.topology);
            c.VSGetShader(s.vs.out(), null_mut(), null_mut());
            c.PSGetShader(s.ps.out(), null_mut(), null_mut());
            c.PSGetShaderResources(3, 1, s.srv.out());
            c.PSGetShaderResources(0, 1, s.srv0.out());
            c.PSGetSamplers(0, 1, s.sampler0.out());
            c.RSGetState(s.raster.out());
            c.RSGetViewports(&mut s.vp_count, viewports.as_mut_ptr());
            c.RSGetScissorRects(&mut s.scissor_count, scissors.as_mut_ptr());
            let v = viewports[0];
            s.vp = [
                v.TopLeftX, v.TopLeftY, v.Width, v.Height, v.MinDepth, v.MaxDepth,
            ];
            let r = scissors[0];
            s.scissor = [r.left, r.top, r.right, r.bottom];
            c.OMGetRenderTargets(1, s.target.out(), s.depth.out());
            c.OMGetBlendState(s.blend.out(), &mut s.factor, &mut s.mask);
            c.OMGetDepthStencilState(s.depth_state.out(), &mut s.stencil);
        }
        s
    }
    fn compare(&self, b: &Self) -> Result<(), RenderError> {
        macro_rules! same { ($($f:ident),+) => { $(ensure(self.$f == b.$f, concat!("QA changed ", stringify!($f)))?;)+ }; }
        macro_rules! same_com { ($($f:ident),+) => { $(ensure(self.$f.get() == b.$f.get(), concat!("QA changed ", stringify!($f)))?;)+ }; }
        same_com!(
            layout,
            vb,
            vs,
            ps,
            blend,
            raster,
            target,
            depth,
            depth_state,
            srv,
            srv0,
            sampler0
        );
        same!(
            stride,
            offset,
            topology,
            factor,
            mask,
            stencil,
            vp,
            scissor,
            vp_count,
            scissor_count
        );
        Ok(())
    }
}

fn verify_pixels(
    context: &Com<ID3D11DeviceContext>,
    src: &Com<ID3D11Texture2D>,
    staging: &Com<ID3D11Texture2D>,
    width: u32,
    height: u32,
    first: Option<[u8; 4]>,
    second: Option<[u8; 4]>,
) -> Result<(), RenderError> {
    let mut mapped: D3D11_MAPPED_SUBRESOURCE = unsafe { zeroed() };
    // SAFETY: resources have identical extent/format, staging is CPU-readable.
    // Map synchronizes completion. No references to mapped memory survive Unmap.
    unsafe {
        let c = &*context.get();
        c.CopyResource(staging.get().cast(), src.get().cast());
        hr(
            "QA Map staging",
            c.Map(staging.get().cast(), 0, D3D11_MAP_READ, 0, &mut mapped),
        )?;
        let result = (|| {
            ensure(
                !mapped.pData.is_null() && mapped.RowPitch as usize >= width as usize * 4,
                "QA invalid mapping",
            )?;
            for y in 0..height {
                for x in 0..width {
                    let ptr = mapped
                        .pData
                        .cast::<u8>()
                        .add(y as usize * mapped.RowPitch as usize + x as usize * 4);
                    let actual = [*ptr, *ptr.add(1), *ptr.add(2), *ptr.add(3)];
                    let blue = [0, 0, 255, 255];
                    let expected = if (8..24).contains(&y) && (8..24).contains(&x) {
                        first.unwrap_or(blue)
                    } else if (8..24).contains(&y) && (32..48).contains(&x) {
                        second.unwrap_or(blue)
                    } else {
                        blue
                    };
                    if actual.iter().zip(expected).any(|(a, b)| a.abs_diff(b) > 1) {
                        eprintln!("QA pixel ({x},{y}): got {actual:?}, expected {expected:?}");
                        return ensure(false, "QA pixel mismatch");
                    }
                }
            }
            Ok(())
        })();
        c.Unmap(staging.get().cast(), 0);
        result
    }
}

/// Offscreen QA: a deliberately different host pipeline, target and SRV;
/// read back every pixel and compare host state after every overlay call.
/// Recreate targets at alternating dimensions to exercise resource lifetimes.
pub fn run_overlay_self_test(warp: bool) -> Result<(), RenderError> {
    let mut device = Com::<ID3D11Device>::empty();
    let mut context = Com::<ID3D11DeviceContext>::empty();
    let levels = [D3D_FEATURE_LEVEL_11_0];
    unsafe {
        hr(
            "QA D3D11CreateDevice",
            D3D11CreateDevice(
                null_mut(),
                if warp {
                    D3D_DRIVER_TYPE_WARP
                } else {
                    D3D_DRIVER_TYPE_HARDWARE
                },
                null_mut(),
                0,
                levels.as_ptr(),
                1,
                D3D11_SDK_VERSION,
                device.out(),
                null_mut(),
                context.out(),
            ),
        )?;
    }
    let device = device.checked("QA device")?;
    let context = context.checked("QA context")?;
    let host = Pipeline::new(&device)?;
    // Use a DIFFERENT sampler description: identical D3D11 state objects may be deduplicated.
    let mut sentinel_sampler = Com::<ID3D11SamplerState>::empty();
    let sampler_desc = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_MIN_MAG_MIP_POINT,
        AddressU: D3D11_TEXTURE_ADDRESS_WRAP,
        AddressV: D3D11_TEXTURE_ADDRESS_WRAP,
        AddressW: D3D11_TEXTURE_ADDRESS_WRAP,
        MipLODBias: 0.,
        MaxAnisotropy: 1,
        ComparisonFunc: D3D11_COMPARISON_NEVER,
        BorderColor: [0.; 4],
        MinLOD: 0.,
        MaxLOD: 0.,
    };
    unsafe { hr("QA sentinel sampler", (*device.get()).CreateSamplerState(&sampler_desc, sentinel_sampler.out()))?; }
    let sentinel_sampler = sentinel_sampler.checked("QA sentinel sampler")?;
    let mut overlay = unsafe { OverlayRenderer::new(device.get())? };
    let host_texture = texture(&device, false, WIDTH, HEIGHT)?;
    let host_target = rtv(&device, &host_texture)?;
    let mut frame = AbiFrame::default();
    frame.count = 1;
    frame.quads[0] = AbiQuad {
        x: 8.,
        y: 8.,
        width: 16.,
        height: 16.,
        rgba: [255, 0, 0, 128],
    };
    let empty = AbiFrame::default();
    let mut invalid = AbiFrame::default();
    invalid.count = 1;
    invalid.quads[0] = frame.quads[0];
    invalid.quads[0].x = f32::NAN;
    for i in 0..64 {
        let (w, h) = if i % 2 == 0 {
            (WIDTH, HEIGHT)
        } else {
            (96, 48)
        };
        let tex = texture(&device, false, w, h)?;
        let target = rtv(&device, &tex)?;
        let staging = texture(&device, true, w, h)?;
        let mut srv = Com::<ID3D11ShaderResourceView>::empty();
        // Host deliberately binds the overlay texture as a shader input, and a
        // different output. Playback must restore that input binding as well.
        unsafe {
            hr(
                "QA CreateShaderResourceView",
                (*device.get()).CreateShaderResourceView(tex.get().cast(), null(), srv.out()),
            )?;
            let c = &*context.get();
            c.ClearRenderTargetView(target.get(), &[0., 0., 1., 1.]);
            c.OMSetRenderTargets(1, &host_target.get(), null_mut());
            c.PSSetShaderResources(3, 1, &srv.get());
            c.PSSetShaderResources(0, 1, &host.atlas.get());
            c.PSSetSamplers(0, 1, &sentinel_sampler.get());
            c.IASetInputLayout(host.layout.get());
            c.IASetVertexBuffers(0, 1, &host.buffer.get(), &24, &12);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_LINELIST);
            c.VSSetShader(host.vertex.get(), null(), 0);
            c.PSSetShader(host.pixel.get(), null(), 0);
            c.RSSetState(host.raster.get());
            c.RSSetViewports(
                1,
                &D3D11_VIEWPORT {
                    TopLeftX: 2.,
                    TopLeftY: 3.,
                    Width: 40.,
                    Height: 30.,
                    MinDepth: 0.1,
                    MaxDepth: 0.9,
                },
            );
            c.RSSetScissorRects(
                1,
                &D3D11_RECT {
                    left: 3,
                    top: 4,
                    right: 35,
                    bottom: 29,
                },
            );
            c.OMSetBlendState(host.blend.get(), &[0.2, 0.3, 0.4, 0.5], 0x5555_5555);
            c.OMSetDepthStencilState(null_mut(), 23);
        }
        let before = HostState::capture(&context);
        ensure(
            before.srv.get() == srv.get() && before.target.get() == host_target.get()
                && before.srv0.get() == host.atlas.get()
                && before.sampler0.get() == sentinel_sampler.get(),
            "QA sentinel setup failed",
        )?;
        ensure(
            !unsafe { overlay.draw(context.get(), target.get(), w, h, &empty)? },
            "QA empty draw executed",
        )?;
        before.compare(&HostState::capture(&context))?;
        verify_pixels(&context, &tex, &staging, w, h, None, None)?;
        ensure(
            unsafe { overlay.draw(context.get(), target.get(), w, h, &invalid) }.is_err(),
            "QA invalid geometry accepted",
        )?;
        before.compare(&HostState::capture(&context))?;
        ensure(
            unsafe { overlay.draw(context.get(), target.get(), w, h, &frame)? },
            "QA overlay did not draw",
        )?;
        before.compare(&HostState::capture(&context))?;
        verify_pixels(&context, &tex, &staging, w, h, Some([128, 0, 127, 255]), None)?;
        // Mix solid and textured quads in one submission. Sample a non-white texel
        // at its exact center; opaque red overwrites the first rectangle.
        let mut mixed = AbiFrame::default();
        mixed.count = 2;
        mixed.quads[0] = frame.quads[0];
        mixed.quads[0].rgba[3] = 255;
        mixed.quads[1] = AbiQuad { x: 32., rgba: [0, 255, 0, 128], ..frame.quads[0] };
        let u = 20.5 / atlas::ATLAS_WIDTH as f32;
        let v = 31.5 / atlas::ATLAS_HEIGHT as f32;
        let uv = UvRect { u0: u, v0: v, u1: u, v1: v };
        let expected = atlas::ATLAS_RGBA[(31 * atlas::ATLAS_WIDTH + 20) * 4];
        ensure(expected == 105, "QA expected non-white metal texel")?;
        ensure(unsafe { overlay.draw_with_uv(context.get(), target.get(), w, h, &mixed, Some(&[uv])) }.is_err(), "QA mismatched UV count accepted")?;
        before.compare(&HostState::capture(&context))?;
        ensure(unsafe { overlay.draw_with_uv(context.get(), target.get(), w, h, &mixed, Some(&[uv, UvRect::default()]))? }, "QA mixed draw missing")?;
        before.compare(&HostState::capture(&context))?;
        verify_pixels(&context, &tex, &staging, w, h, Some([expected, 0, 0, 255]), Some([0, 128, 127, 255]))?;
        if i == 0 {
            let image = Arc::new(AtlasImage::from_rgba(1, 1, vec![0, 255, 0, 128]).unwrap());
            overlay.set_atlas(Some(&image))?;
            let mut external = AbiFrame::default();
            external.count = 1;
            external.quads[0] = AbiQuad { rgba: [255; 4], ..frame.quads[0] };
            let uv = UvRect { u0: 0.5, v0: 0.5, u1: 0.5, v1: 0.5 };
            unsafe { (*context.get()).ClearRenderTargetView(target.get(), &[0., 0., 1., 1.]); }
            ensure(unsafe { overlay.draw_with_uv(context.get(), target.get(), w, h, &external, Some(&[uv]))? }, "QA external atlas draw missing")?;
            before.compare(&HostState::capture(&context))?;
            verify_pixels(&context, &tex, &staging, w, h, Some([0, 128, 127, 255]), None)?;
            overlay.set_atlas(None)?;
            unsafe { (*context.get()).ClearRenderTargetView(target.get(), &[0., 0., 1., 1.]); }
            ensure(unsafe { overlay.draw(context.get(), target.get(), w, h, &frame)? }, "QA built-in atlas restore missing")?;
            before.compare(&HostState::capture(&context))?;
            verify_pixels(&context, &tex, &staging, w, h, Some([128, 0, 127, 255]), None)?;
        }
        // Clear only the private QA host. The production overlay never does so.
        unsafe {
            (*context.get()).ClearState();
        }
    }
    println!("MSTYA overlay QA PASS: 64 target recreations, 322 calls (130 drawn), solid/mixed/external pixel readback and host SRV/sampler/state verified");
    Ok(())
}
