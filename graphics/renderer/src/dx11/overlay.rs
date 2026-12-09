//! Borrowed-context rendering. Only our private deferred context is modified
//! directly; the host executes a command list with state restoration enabled.
use super::*;

/// One renderer per device/render thread. Owns no swap chain, window or RTV.
/// The host is responsible for target selection, synchronization and Present.
pub struct OverlayRenderer {
    deferred: Option<Com<ID3D11DeviceContext>>,
    pipeline: Pipeline,
    mesh: Mesh,
    device: Com<ID3D11Device>,
}

impl OverlayRenderer {
    pub(super) fn device_ptr(&self) -> *mut ID3D11Device { self.device.get() }

    /// # Safety
    /// `device` must point to a live ID3D11Device supporting FL 11_0 and deferred
    /// contexts. Call on the render thread; respect any device threading rules.
    /// We acquire one COM reference, released on drop.
    pub unsafe fn new(device: *mut ID3D11Device) -> Result<Self, RenderError> {
        if device.is_null() {
            return Err(RenderError::Null("overlay device"));
        }
        // SAFETY: caller supplies a live interface. AddRef before taking ownership.
        unsafe {
            (*device).AddRef();
        }
        let device = Com {
            ptr: device,
            _thread: PhantomData,
        };
        let mut deferred = Com::<ID3D11DeviceContext>::empty();
        unsafe {
            hr(
                "CreateDeferredContext",
                (*device.get()).CreateDeferredContext(0, deferred.out()),
            )?;
        }
        let pipeline = Pipeline::new(&device)?;
        Ok(Self {
            deferred: Some(deferred.checked("deferred context")?),
            pipeline,
            mesh: Mesh::default(),
            device,
        })
    }

    /// Select the immutable atlas belonging to the next frame. On failure
    /// keep the previous GPU resource; caller must skip the incompatible frame.
    pub fn set_atlas(&mut self, image: Option<&Arc<AtlasImage>>) -> Result<(), RenderError> {
        self.pipeline.select_atlas(&self.device, image)
    }

    /// Returns true if a nonempty command list was executed. Empty or fully
    /// clipped frames are no-ops. No clearing, resizing, or presenting the host.
    ///
    /// # Safety
    /// `immediate` and `target` must be live interfaces for this device for the
    /// entire call. Caller must have exclusive access to the immediate context
    /// on its render thread and provide an appropriate 2D color target whose
    /// extent matches width/height. Call outside host GPU queries whose results
    /// must exclude HUD work, at a verified render boundary. The target's color
    /// contents are intentionally modified; pipeline restoration is not GPU
    /// transaction rollback. Never call concurrently with resize/device loss.
    pub unsafe fn draw(
        &mut self,
        immediate: *mut ID3D11DeviceContext,
        target: *mut ID3D11RenderTargetView,
        width: u32,
        height: u32,
        frame: &AbiFrame,
    ) -> Result<bool, RenderError> {
        self.set_atlas(None)?;
        // SAFETY: identical requirements to draw_with_uv; None selects white texels.
        unsafe { self.draw_with_uv(immediate, target, width, height, frame, None) }
    }

    /// Same as draw, with one validated UV rectangle per quad. None samples
    /// the built-in white texel; select the built-in atlas first for solid draws.
    /// # Safety
    /// All of draw's device, thread, synchronization and lifetime requirements apply.
    pub unsafe fn draw_with_uv(
        &mut self,
        immediate: *mut ID3D11DeviceContext,
        target: *mut ID3D11RenderTargetView,
        width: u32,
        height: u32,
        frame: &AbiFrame,
        uvs: Option<&[UvRect]>,
    ) -> Result<bool, RenderError> {
        self.mesh
            .build_with_uv(frame, width, height, uvs)
            .map_err(RenderError::Mesh)?;
        if self.mesh.vertices().is_empty() {
            return Ok(false);
        }
        if immediate.is_null() || target.is_null() {
            return Err(RenderError::Null("overlay context/target"));
        }
        let mut context_device = Com::<ID3D11Device>::empty();
        let mut target_device = Com::<ID3D11Device>::empty();
        // SAFETY: live interfaces per caller; GetDevice owns output references.
        unsafe {
            if (*immediate).GetType() != D3D11_DEVICE_CONTEXT_IMMEDIATE {
                return Err(RenderError::HResult(
                    "expected immediate context",
                    -2147024809,
                ));
            }
            (*immediate).GetDevice(context_device.out());
            (*target).GetDevice(target_device.out());
        }
        // Conservative same-interface check: reject rather than draw on a
        // different device (including unusual proxy/identity implementations).
        if context_device.get() != self.device.get() || target_device.get() != self.device.get() {
            return Err(RenderError::HResult("overlay device mismatch", -2147024809));
        }
        unsafe {
            hr(
                "GetDeviceRemovedReason",
                (*self.device.get()).GetDeviceRemovedReason(),
            )?;
        }
        // If recording fails, drop this deferred context, including any pending
        // references, rather than reusing a partially recorded command stream.
        let deferred = self.deferred.take().ok_or(RenderError::Null(
            "overlay disabled after recording failure",
        ))?;
        let p = &self.pipeline;
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.,
            TopLeftY: 0.,
            Width: width as f32,
            Height: height as f32,
            MinDepth: 0.,
            MaxDepth: 1.,
        };
        let stride = size_of::<Vertex>() as u32;
        let offset = 0u32;
        let mut commands = Com::<ID3D11CommandList>::empty();
        // SAFETY: private deferred context and initialized full-sized buffer.
        // No nonzero-offset UpdateSubresource boxes (driver workaround not needed).
        // Finish(FALSE) resets deferred state, including the target binding.
        unsafe {
            let c = &*deferred.get();
            c.OMSetRenderTargets(1, &target, null_mut());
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
            c.OMSetBlendState(p.blend.get(), &[0.; 4], u32::MAX);
            c.Draw(self.mesh.vertices().len() as u32, 0);
            hr(
                "FinishCommandList",
                c.FinishCommandList(FALSE, commands.out()),
            )?;
        }
        let commands = commands.checked("overlay command list")?;
        self.deferred = Some(deferred);
        // SAFETY: same device; caller owns synchronization. TRUE is essential:
        // the D3D11 runtime saves/restores immediate pipeline state.
        unsafe {
            (*immediate).ExecuteCommandList(commands.get(), TRUE);
            hr(
                "GetDeviceRemovedReason after overlay",
                (*self.device.get()).GetDeviceRemovedReason(),
            )?;
        }
        Ok(true)
    }
}

mod qa;
pub use qa::run_overlay_self_test;
