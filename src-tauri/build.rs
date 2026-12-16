use slint_build::CompilerConfiguration;

fn main() {
    let config = CompilerConfiguration::new().with_edition((1, 19));
    slint_build::compile_with_config("ui/app.slint", config).expect("slint build failed");
}
