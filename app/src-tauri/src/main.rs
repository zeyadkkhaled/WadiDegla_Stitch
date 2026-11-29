// Prevents an extra console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Headless check for CI / support: `panorama-studio --self-check [report.txt]`.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--self-check") {
        std::process::exit(panorama_studio_lib::self_check_cli(args.get(i + 1).map(std::path::PathBuf::from)));
    }
    panorama_studio_lib::run()
}
