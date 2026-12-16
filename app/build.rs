use slint_build::CompilerConfiguration;

fn main() {
    // Debug info cho phép tests/ui_smoke.rs tìm phần tử theo accessible-label; bản release không cần.
    let debug_info = std::env::var("PROFILE").as_deref() != Ok("release");
    let config = CompilerConfiguration::new()
        .with_edition((1, 19))
        .with_debug_info(debug_info);
    slint_build::compile_with_config("ui/app.slint", config).expect("slint build failed");
}
