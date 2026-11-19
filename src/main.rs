// The app. Windows release builds have no console window; `finance-app` is
// the console build for terminals there.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    finance::cli::main()
}
