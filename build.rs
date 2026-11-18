fn main() {
    // fluent-dark keeps std-widgets scrollbars dark and thin on every OS.
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint build failed");

    // Embed the icon in finance.exe so Explorer and the taskbar show it.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon/icon.ico");
        res.compile().expect("embedding Windows icon");
    }
}
