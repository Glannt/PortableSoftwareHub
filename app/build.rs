use slint_build::CompilerConfiguration;

fn main() {
    // Debug info cho phép tests/ui_smoke.rs tìm phần tử theo accessible-label; bản release không cần.
    let debug_info = std::env::var("PROFILE").as_deref() != Ok("release");
    let config = CompilerConfiguration::new()
        .with_edition((1, 19))
        .with_debug_info(debug_info);
    slint_build::compile_with_config("ui/app.slint", config).expect("slint build failed");

    // Icon nhúng trong exe: Explorer, shortcut desktop và taskbar (khi ghim) lấy icon từ đây.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=icons/icon.ico");
        winresource::WindowsResource::new()
            .set_icon("icons/icon.ico")
            .compile()
            .expect("embed exe icon");
    }
}
