fn main() {
    // fluent-dark keeps std-widgets scrollbars dark and thin on every OS.
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint build failed");
}
