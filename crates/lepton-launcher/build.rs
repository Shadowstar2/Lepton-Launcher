fn main() {
    #[cfg(windows)]
    {
        let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
        if target_os == "windows" {
            let icon_path = std::path::Path::new("../../assets/icon.ico");
            if icon_path.exists() {
                println!("cargo:rerun-if-changed=../../assets/icon.ico");
                let mut res = winresource::WindowsResource::new();
                res.set_icon("../../assets/icon.ico");
                if let Err(err) = res.compile() {
                    // Emit a warning instead of failing `cargo check` on machines without rc.exe yet.
                    println!(
                        "cargo:warning=Could not embed Windows icon (install Visual Studio Build Tools): {err}"
                    );
                }
            }
        }
    }
}
