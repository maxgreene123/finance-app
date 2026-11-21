fn main() {
    // fluent-dark: dark, thin std-widgets scrollbars.
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint build failed");
}
