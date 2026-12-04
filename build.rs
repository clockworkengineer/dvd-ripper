fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");

    #[cfg(windows)]
    {
        // Only embed the Windows application icon/version resource when building CLI/GUI binaries,
        // keeping pure library builds (`--no-default-features --features core`) free of `.rc` artifacts.
        let is_app_build = std::env::var_os("CARGO_FEATURE_CLI").is_some()
            || std::env::var_os("CARGO_FEATURE_GUI").is_some();
        if is_app_build {
            let mut res = winres::WindowsResource::new();
            res.set_icon("assets/icon.ico");
            res.set("ProductName", "DVD Ripper");
            res.set(
                "FileDescription",
                "Fast, automated DVD & TV Series backup tool",
            );
            res.set("LegalCopyright", "Copyright (c) 2026");
            if let Err(e) = res.compile() {
                eprintln!("Warning: Failed to compile Windows resource: {}", e);
            }
        }
    }
}
