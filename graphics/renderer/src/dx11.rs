//! All COM objects are owned here, on the preview's UI/render thread.
//! No game hooks: borrowed-context rendering is isolated in the overlay module.
mod overlay;
mod game;
use crate::mesh::{Mesh, MeshError, Vertex, MAX_VERTICES};
use mstya_ffi::{atlas, AbiFrame, AtlasImage, UvRect};
pub use overlay::{run_overlay_self_test, OverlayRenderer};
use std::{
    marker::PhantomData,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    rc::Rc,
    sync::Arc,
};
use winapi::{
    shared::{
        dxgi::*,
        dxgiformat::*,
        dxgitype::*,
        minwindef::{FALSE, TRUE},
        windef::HWND,
    },
    um::{d3d11::*, d3dcommon::*, d3dcompiler::D3DCompile, unknwnbase::IUnknown},
    Interface,
};

#[derive(Debug)]
pub enum RenderError {
    HResult(&'static str, i32),
    Null(&'static str),
    Shader(String, i32),
    Mesh(MeshError),
    InvalidSize,
}
impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for RenderError {}
fn hr(name: &'static str, value: i32) -> Result<(), RenderError> {
    if value < 0 {
        Err(RenderError::HResult(name, value))
    } else {
        Ok(())
    }
}

// Own exactly one COM reference; !Send + !Sync, no manual release by clients.
struct Com<T> {
    ptr: *mut T,
    _thread: PhantomData<Rc<()>>,
}
impl<T> Com<T> {
    fn empty() -> Self {
        Self {
            ptr: null_mut(),
            _thread: PhantomData,
        }
    }
    fn out(&mut self) -> *mut *mut T {
        assert!(self.ptr.is_null());
        &mut self.ptr
    }
    fn checked(self, name: &'static str) -> Result<Self, RenderError> {
        if self.ptr.is_null() {
            Err(RenderError::Null(name))
        } else {
            Ok(self)
        }
    }
    fn get(&self) -> *mut T {
        self.ptr
    }
}
impl<T> Drop for Com<T> {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: all instances are COM interface pointers returned by DX APIs.
            unsafe {
                (*(self.ptr.cast::<IUnknown>())).Release();
            }
        }
    }
}

fn shader(entry: &[u8], target: &[u8]) -> Result<Com<ID3DBlob>, RenderError> {
    let source = include_bytes!("../../../assets/shaders/hud.hlsl");
    let mut blob = Com::<ID3DBlob>::empty();
    let mut errors = Com::<ID3DBlob>::empty();
    // SAFETY: static source and nul-terminated entry/target; output slots owned here.
    let result = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            null(),
            null(),
            null_mut(),
            entry.as_ptr().cast(),
            target.as_ptr().cast(),
            0,
            0,
            blob.out(),
            errors.out(),
        )
    };
    if result < 0 {
        let message = if errors.get().is_null() {
            String::new()
        } else {
            unsafe {
                let ptr = (*errors.get()).GetBufferPointer().cast::<u8>();
                let len = (*errors.get()).GetBufferSize();
                if ptr.is_null() || len == 0 {
                    String::new()
                } else {
                    String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned()
                }
            }
        };
        return Err(RenderError::Shader(message, result));
    }
    blob.checked("D3DCompile")
}

fn create_atlas_view(device: &Com<ID3D11Device>, width: u32, height: u32, rgba: &[u8]) -> Result<Com<ID3D11ShaderResourceView>, RenderError> {
    if width == 0 || height == 0 || width > 512 || height > 512
        || rgba.len() != width as usize * height as usize * 4 { return Err(RenderError::InvalidSize); }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width, Height: height, MipLevels: 1, ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_IMMUTABLE, BindFlags: D3D11_BIND_SHADER_RESOURCE,
        CPUAccessFlags: 0, MiscFlags: 0,
    };
    let initial = D3D11_SUBRESOURCE_DATA { pSysMem: rgba.as_ptr().cast(), SysMemPitch: width*4, SysMemSlicePitch: width*height*4 };
    let mut texture = Com::<ID3D11Texture2D>::empty();
    let mut view = Com::<ID3D11ShaderResourceView>::empty();
    // D3D11 copies the initial bytes synchronously. SRV retains the texture.
    unsafe { hr("Create atlas texture", (*device.get()).CreateTexture2D(&desc, &initial, texture.out()))?; }
    let texture = texture.checked("atlas texture")?;
    unsafe { hr("Create atlas SRV", (*device.get()).CreateShaderResourceView(texture.get().cast(), null(), view.out()))?; }
    view.checked("atlas SRV")
}

struct Pipeline {
    vertex: Com<ID3D11VertexShader>,
    pixel: Com<ID3D11PixelShader>,
    layout: Com<ID3D11InputLayout>,
    buffer: Com<ID3D11Buffer>,
    blend: Com<ID3D11BlendState>,
    raster: Com<ID3D11RasterizerState>,
    atlas: Com<ID3D11ShaderResourceView>,
    external: Option<(Arc<AtlasImage>, Com<ID3D11ShaderResourceView>)>,
    rejected: Option<(Arc<AtlasImage>, i32)>,
    sampler: Com<ID3D11SamplerState>,
}
impl Pipeline {
    fn active_atlas(&self) -> *mut ID3D11ShaderResourceView {
        self.external.as_ref().map_or_else(|| self.atlas.get(), |(_, view)| view.get())
    }
    fn select_atlas(&mut self, device: &Com<ID3D11Device>, image: Option<&Arc<AtlasImage>>) -> Result<(), RenderError> {
        let Some(image) = image else {
            self.external = None;
            self.rejected = None;
            return Ok(());
        };
        if self.external.as_ref().is_some_and(|(old, _)| Arc::ptr_eq(old, image)) { return Ok(()); }
        if let Some((old, code)) = &self.rejected {
            if Arc::ptr_eq(old, image) { return Err(RenderError::HResult("atlas previously rejected", *code)); }
        }
        match create_atlas_view(device, image.width(), image.height(), image.rgba()) {
            Ok(view) => {
                self.external = Some((Arc::clone(image), view));
                self.rejected = None;
                Ok(())
            }
            Err(e) => {
                let code = match &e { RenderError::HResult(_, code) => *code, _ => -2147467259 };
                self.rejected = Some((Arc::clone(image), code));
                // Never replace a live SRV with a failed upload. Caller must not
                // submit geometry for the rejected atlas against the old SRV.
                Err(e)
            }
        }
    }
    fn new(device: &Com<ID3D11Device>) -> Result<Self, RenderError> {
        let vs = shader(b"vs_main\0", b"vs_5_0\0")?;
        let ps = shader(b"ps_main\0", b"ps_5_0\0")?;
        let mut vertex = Com::empty();
        let mut pixel = Com::empty();
        let mut layout = Com::empty();
        let mut buffer = Com::empty();
        let mut blend = Com::empty();
        let mut raster = Com::empty();
        let mut sampler = Com::empty();
        // SAFETY: valid device and shader blobs; fixed initialized descriptions and output slots.
        unsafe {
            let d = &*device.get();
            hr(
                "CreateVertexShader",
                d.CreateVertexShader(
                    (*vs.get()).GetBufferPointer(),
                    (*vs.get()).GetBufferSize(),
                    null_mut(),
                    vertex.out(),
                ),
            )?;
            hr(
                "CreatePixelShader",
                d.CreatePixelShader(
                    (*ps.get()).GetBufferPointer(),
                    (*ps.get()).GetBufferSize(),
                    null_mut(),
                    pixel.out(),
                ),
            )?;
            let inputs = [
                D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: b"POSITION\0".as_ptr().cast(),
                    SemanticIndex: 0,
                    Format: DXGI_FORMAT_R32G32_FLOAT,
                    InputSlot: 0,
                    AlignedByteOffset: 0,
                    InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                    InstanceDataStepRate: 0,
                },
                D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: b"COLOR\0".as_ptr().cast(),
                    SemanticIndex: 0,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    InputSlot: 0,
                    AlignedByteOffset: 8,
                    InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                    InstanceDataStepRate: 0,
                },
                D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: b"TEXCOORD\0".as_ptr().cast(),
                    SemanticIndex: 0,
                    Format: DXGI_FORMAT_R32G32_FLOAT,
                    InputSlot: 0,
                    AlignedByteOffset: 12,
                    InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                    InstanceDataStepRate: 0,
                },
            ];
            hr(
                "CreateInputLayout",
                d.CreateInputLayout(
                    inputs.as_ptr(),
                    inputs.len() as u32,
                    (*vs.get()).GetBufferPointer(),
                    (*vs.get()).GetBufferSize(),
                    layout.out(),
                ),
            )?;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: (MAX_VERTICES * size_of::<Vertex>()) as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_VERTEX_BUFFER,
                CPUAccessFlags: 0,
                MiscFlags: 0,
                StructureByteStride: 0,
            };
            hr("CreateBuffer", d.CreateBuffer(&desc, null(), buffer.out()))?;
            let sampler_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MipLODBias: 0.,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                BorderColor: [0.; 4],
                MinLOD: 0.,
                MaxLOD: 0.,
            };
            hr("Create atlas sampler", d.CreateSamplerState(&sampler_desc, sampler.out()))?;
            let target = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: TRUE,
                SrcBlend: D3D11_BLEND_SRC_ALPHA,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL as u8,
            };
            let desc = D3D11_BLEND_DESC {
                AlphaToCoverageEnable: FALSE,
                IndependentBlendEnable: FALSE,
                RenderTarget: [target; 8],
            };
            hr("CreateBlendState", d.CreateBlendState(&desc, blend.out()))?;
            let desc = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                FrontCounterClockwise: FALSE,
                DepthBias: 0,
                DepthBiasClamp: 0.,
                SlopeScaledDepthBias: 0.,
                DepthClipEnable: TRUE,
                ScissorEnable: FALSE,
                MultisampleEnable: FALSE,
                AntialiasedLineEnable: FALSE,
            };
            hr(
                "CreateRasterizerState",
                d.CreateRasterizerState(&desc, raster.out()),
            )?;
        }
        Ok(Self {
            vertex: vertex.checked("VS")?,
            pixel: pixel.checked("PS")?,
            layout: layout.checked("layout")?,
            buffer: buffer.checked("buffer")?,
            blend: blend.checked("blend")?,
            raster: raster.checked("raster")?,
            atlas: create_atlas_view(device, atlas::ATLAS_WIDTH as u32, atlas::ATLAS_HEIGHT as u32, &atlas::ATLAS_RGBA)?,
            external: None,
            rejected: None,
            sampler: sampler.checked("atlas sampler")?,
        })
    }
}

/// Private preview swap chain. Not suitable for borrowing Skyrim's immediate context.
pub struct PreviewSurface {
    target: Option<Com<ID3D11RenderTargetView>>,
    pipeline: Pipeline,
    mesh: Mesh,
    context: Com<ID3D11DeviceContext>,
    swap: Com<IDXGISwapChain>,
    device: Com<ID3D11Device>,
    width: u32,
    height: u32,
}
impl PreviewSurface {
    /// # Safety
    /// `hwnd` must be a live window on this thread, and remain live until this surface is dropped.
    /// The caller must exclusively own the window's swap chain and pump its messages.
    pub unsafe fn new(
        hwnd: HWND,
        width: u32,
        height: u32,
        warp: bool,
    ) -> Result<Self, RenderError> {
        if hwnd.is_null() || width == 0 || height == 0 || width > 16384 || height > 16384 {
            return Err(RenderError::InvalidSize);
        }
        let mut device = Com::empty();
        let mut context = Com::empty();
        let mut swap = Com::empty();
        let mut desc: DXGI_SWAP_CHAIN_DESC = unsafe { zeroed() };
        desc.BufferDesc.Width = width;
        desc.BufferDesc.Height = height;
        desc.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
        desc.SampleDesc.Count = 1;
        desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
        desc.BufferCount = 2;
        desc.OutputWindow = hwnd;
        desc.Windowed = TRUE;
        desc.SwapEffect = DXGI_SWAP_EFFECT_DISCARD;
        let levels = [D3D_FEATURE_LEVEL_11_0];
        // SAFETY: live HWND per caller; valid descriptors and distinct output storage.
        unsafe {
            hr(
                "D3D11CreateDeviceAndSwapChain",
                D3D11CreateDeviceAndSwapChain(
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
                    &desc,
                    swap.out(),
                    device.out(),
                    null_mut(),
                    context.out(),
                ),
            )?;
        }
        let device = device.checked("device")?;
        let context = context.checked("context")?;
        let swap = swap.checked("swap chain")?;
        let pipeline = Pipeline::new(&device)?;
        let mut surface = Self {
            target: None,
            pipeline,
            mesh: Mesh::default(),
            context,
            swap,
            device,
            width,
            height,
        };
        surface.create_target()?;
        Ok(surface)
    }
    fn create_target(&mut self) -> Result<(), RenderError> {
        let mut texture = Com::<ID3D11Texture2D>::empty();
        let mut target = Com::<ID3D11RenderTargetView>::empty();
        // SAFETY: private live swap chain; IID matches output interface; no retained texture pointer.
        unsafe {
            hr(
                "GetBuffer",
                (*self.swap.get()).GetBuffer(0, &ID3D11Texture2D::uuidof(), texture.out().cast()),
            )?;
            let texture = texture.checked("backbuffer")?;
            hr(
                "CreateRenderTargetView",
                (*self.device.get()).CreateRenderTargetView(
                    texture.get().cast(),
                    null(),
                    target.out(),
                ),
            )?;
        }
        self.target = Some(target.checked("render target")?);
        Ok(())
    }
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        if width == 0 || height == 0 || width > 16384 || height > 16384 {
            return Err(RenderError::InvalidSize);
        }
        if (width, height) == (self.width, self.height) && self.target.is_some() {
            return Ok(());
        }
        // SAFETY: private immediate context; release ALL backbuffer references before resize.
        unsafe {
            (*self.context.get()).ClearState();
        }
        self.target = None;
        unsafe {
            hr(
                "ResizeBuffers",
                (*self.swap.get()).ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, 0),
            )?;
        }
        self.width = width;
        self.height = height;
        self.create_target()
    }
    /// Select the image belonging to the next frame, on the preview thread.
    pub fn set_atlas(&mut self, image: Option<&Arc<AtlasImage>>) -> Result<(), RenderError> {
        self.pipeline.select_atlas(&self.device, image)
    }
    pub fn draw(&mut self, frame: &AbiFrame) -> Result<(), RenderError> {
        if frame.count != 0 { self.set_atlas(None)?; }
        self.draw_with_uv(frame, None)
    }
    pub fn draw_with_uv(&mut self, frame: &AbiFrame, uvs: Option<&[UvRect]>) -> Result<(), RenderError> {
        self.mesh
            .build_with_uv(frame, self.width, self.height, uvs)
            .map_err(RenderError::Mesh)?;
        let target = self
            .target
            .as_ref()
            .ok_or(RenderError::Null("render target"))?
            .get();
        let p = &self.pipeline;
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.,
            TopLeftY: 0.,
            Width: self.width as f32,
            Height: self.height as f32,
            MinDepth: 0.,
            MaxDepth: 1.,
        };
        let stride = size_of::<Vertex>() as u32;
        let offset = 0u32;
        // SAFETY: exclusively owned context, all pointers live during calls. UpdateSubresource
        // copies the entire initialized fixed-size CPU array matching buffer ByteWidth.
        unsafe {
            let c = &*self.context.get();
            c.OMSetRenderTargets(1, &target, null_mut());
            c.ClearRenderTargetView(target, &[0.145, 0.176, 0.188, 1.0]);
            if !self.mesh.vertices().is_empty() {
                c.UpdateSubresource(
                    p.buffer.get().cast(),
                    0,
                    null(),
                    self.mesh.storage().as_ptr().cast(),
                    0,
                    0,
                );
                c.RSSetViewports(1, &viewport);
                c.RSSetState(p.raster.get());
                c.IASetInputLayout(p.layout.get());
                c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                c.IASetVertexBuffers(0, 1, &p.buffer.get(), &stride, &offset);
                c.VSSetShader(p.vertex.get(), null(), 0);
                c.PSSetShader(p.pixel.get(), null(), 0);
                c.PSSetShaderResources(0, 1, &p.active_atlas());
                c.PSSetSamplers(0, 1, &p.sampler.get());
                c.OMSetBlendState(p.blend.get(), &[0.0; 4], u32::MAX);
                c.Draw(self.mesh.vertices().len() as u32, 0);
            }
            hr("Present", (*self.swap.get()).Present(1, 0))?;
        }
        Ok(())
    }
}
impl Drop for PreviewSurface {
    fn drop(&mut self) {
        // SAFETY: this is our private immediate context, never the game's.
        unsafe {
            (*self.context.get()).ClearState();
        }
    }
}
