#![deny(unsafe_op_in_unsafe_fn)]
#[cfg(not(windows))]
fn main() {
    eprintln!("DX11 preview is Windows-only; cross-build and run via Wine.");
}
#[cfg(windows)]
fn main() {
    if let Err(e) = app::run() {
        eprintln!("MSTYA preview failed: {e}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod app {
    use mstya_ffi::{self as ffi, AbiFrame, AbiSnapshot};
    use mstya_render_dx11::PreviewSurface;
    use std::{
        mem::{size_of, zeroed},
        ptr::{null, null_mut},
        sync::atomic::{AtomicU32, Ordering},
        time::Duration,
    };
    use winapi::{
        shared::{
            minwindef::{LPARAM, LRESULT, UINT, WPARAM},
            windef::{HWND, RECT},
        },
        um::{libloaderapi::GetModuleHandleW, winuser::*},
    };
    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
    static SCENE: AtomicU32 = AtomicU32::new(3);
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    unsafe extern "system" fn wndproc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
        match msg {
            WM_CLOSE => {
                unsafe { PostQuitMessage(0) };
                0
            } // drop surface before destroying HWND
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                0
            }
            WM_KEYDOWN => {
                match w {
                    0x31..=0x36 => SCENE.store((w - 0x30) as u32, Ordering::Relaxed),
                    0x1b => unsafe { PostQuitMessage(0) },
                    _ => {}
                };
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
        }
    }
    struct Window(HWND);
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                if IsWindow(self.0) != 0 {
                    DestroyWindow(self.0);
                }
            }
        }
    }
    fn status(call: &str, s: u32) -> Result<()> {
        if s == ffi::OK {
            Ok(())
        } else {
            Err(format!("{call}: status {s}").into())
        }
    }
    fn transition(event: u32) -> Result<u64> {
        let mut generation = 0;
        status("transition", unsafe {
            ffi::mstya_transition(ffi::ABI_VERSION, event, &mut generation)
        })?;
        Ok(generation)
    }
    fn scene(index: u32) -> Result<&'static str> {
        let (name, flags, values) = match index {
            1 => ("Exploration", ffi::ALIVE, [100., 100., 100.]),
            2 => ("Sprint", ffi::ALIVE, [100., 100., 43.]),
            3 => ("Combat", ffi::ALIVE | ffi::IN_COMBAT, [65., 82., 34.]),
            4 => ("Death", ffi::IN_COMBAT, [0., 30., 20.]),
            5 => {
                transition(1)?;
                return Ok("Loading");
            }
            6 => ("Reloaded", ffi::ALIVE, [95., 100., 100.]),
            _ => return Err("invalid scene".into()),
        };
        let generation = if index == 6 {
            transition(1)?;
            transition(2)?
        } else {
            transition(4)?
        };
        let snapshot = AbiSnapshot {
            generation,
            sequence: 1,
            health: values[0],
            health_max: 100.,
            magicka: values[1],
            magicka_max: 100.,
            stamina: values[2],
            stamina_max: 100.,
            flags,
            reserved: 0,
        };
        status("publish", unsafe {
            ffi::mstya_publish(ffi::ABI_VERSION, &snapshot, size_of::<AbiSnapshot>() as u32)
        })?;
        Ok(name)
    }
    fn client(hwnd: HWND) -> Result<(u32, u32)> {
        let mut r: RECT = unsafe { zeroed() };
        if unsafe { GetClientRect(hwnd, &mut r) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok((
            (r.right - r.left).max(0) as u32,
            (r.bottom - r.top).max(0) as u32,
        ))
    }
    pub fn run() -> Result<()> {
        use std::io::Read;
        let mut warp = false;
        let mut theme_path = None;
        let mut atlas_path = None;
        let mut args = std::env::args_os().skip(1);
        while let Some(arg) = args.next() {
            if arg == "--warp" {
                warp = true;
            } else if arg == "--theme" && theme_path.is_none() {
                theme_path = Some(args.next().ok_or("--theme requires a file")?);
            } else if arg == "--atlas" && atlas_path.is_none() {
                atlas_path = Some(args.next().ok_or("--atlas requires a file")?);
            } else {
                return Err("usage: mstya-dx11-preview [--warp] [--theme FILE] [--atlas PNG]".into());
            }
        }
        if let Some(path) = theme_path {
            let path = std::path::PathBuf::from(path);
            let mut data = Vec::new();
            std::fs::File::open(&path)?.take((ffi::MAX_THEME_BYTES + 1) as u64).read_to_end(&mut data)?;
            let explicit = atlas_path.is_some();
            let png_path = atlas_path.map(std::path::PathBuf::from).unwrap_or_else(|| path.with_extension("png"));
            let mut png = Vec::new();
            if explicit || png_path.is_file() {
                std::fs::File::open(png_path)?.take((ffi::MAX_PNG_BYTES + 1) as u64).read_to_end(&mut png)?;
            }
            ffi::apply_theme_bundle(&data, &png).map_err(|(rc, line)| format!("theme/PNG rejected: status={rc} line={line}"))?;
        } else if atlas_path.is_some() {
            return Err("--atlas requires --theme".into());
        }
        // SAFETY: all window/graphics operations occur on this one thread;
        // Window outlives PreviewSurface (reverse local drop order).
        let window = unsafe {
            SetProcessDPIAware();
            let instance = GetModuleHandleW(null());
            if instance.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            let class = wide("MSTYA_DX11_Preview");
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = instance;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            if RegisterClassW(&wc) == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            let title = wide("MSTYA DX11 Preview");
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1280,
                800,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            );
            if hwnd.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            Window(hwnd)
        };
        let (w, h) = client(window.0)?;
        let mut surface = unsafe { PreviewSurface::new(window.0, w, h, warp) }?;
        unsafe {
            ShowWindow(window.0, SW_SHOW);
        }
        let mut active = 0;
        println!("MSTYA DX11 preview: 1 exploration | 2 sprint | 3 combat | 4 death | 5 load | 6 reload | Esc exit");
        'running: loop {
            let mut msg: MSG = unsafe { zeroed() };
            while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                if msg.message == WM_QUIT {
                    break 'running;
                }
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let desired = SCENE.load(Ordering::Relaxed);
            if active != desired {
                let name = scene(desired)?;
                active = desired;
                unsafe {
                    SetWindowTextW(
                        window.0,
                        wide(&format!("MSTYA DX11 | {name} | 1-6 scenes | Esc exit")).as_ptr(),
                    );
                }
                println!("Scene: {name}");
            }
            let (w, h) = client(window.0)?;
            if w == 0 || h == 0 || unsafe { IsIconic(window.0) } != 0 {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            surface.resize(w, h)?;
            match ffi::get_render_frame(w, h) {
                Ok(packet) => {
                    let frame = packet.frame();
                    match ffi::mstya_frame_is_current(ffi::ABI_VERSION, frame.generation, frame.revision) {
                        ffi::OK => {
                            surface.set_atlas(packet.image())?;
                            surface.draw_with_uv(frame, Some(packet.uvs()))?;
                        },
                        ffi::STALE | ffi::BUSY => surface.draw(&AbiFrame::default())?,
                        s => status("freshness", s)?,
                    }
                }
                Err(ffi::BUSY | ffi::STALE) => surface.draw(&AbiFrame::default())?,
                Err(s) => status("get_render_frame", s)?,
            }
            // Avoid a hot spin if an implementation returns immediately from Present.
            std::thread::sleep(Duration::from_millis(2));
        }
        println!("MSTYA DX11 preview: clean shutdown");
        Ok(())
    }
}
