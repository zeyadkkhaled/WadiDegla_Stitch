fn main() {
    // One version string for About, Settings, diagnostics and the log header.
    // CI sets PANO_VERSION (tag builds: "0.3.8-beta.1"; dev builds: "0.3.8-dev+<sha>").
    // Local builds: "<tauri.conf version>-dev+<short sha>".
    println!("cargo:rerun-if-env-changed=PANO_VERSION");
    println!("cargo:rerun-if-changed=tauri.conf.json");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    let v = std::env::var("PANO_VERSION")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let conf: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string("tauri.conf.json").unwrap()).unwrap();
            let base = conf["version"].as_str().unwrap_or("0.0.0").to_owned();
            let sha = std::process::Command::new("git")
                .args(["rev-parse", "--short", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                .unwrap_or_else(|| "local".into());
            format!("{base}-dev+{sha}")
        });
    println!("cargo:rustc-env=PANO_APP_VERSION={v}");
    tauri_build::build()
}
