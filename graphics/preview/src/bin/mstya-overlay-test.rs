#[cfg(windows)]
fn main() {
    let warp = std::env::args().skip(1).any(|arg| arg == "--warp");
    if let Err(error) = mstya_render_dx11::run_overlay_self_test(warp) {
        eprintln!("MSTYA overlay QA FAIL: {error}");
        std::process::exit(1);
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("MSTYA overlay GPU QA requires Windows or Wine.");
    std::process::exit(1);
}
