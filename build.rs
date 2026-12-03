// Embeds the genkai icon into the Windows executable (Explorer, taskbar, Alt+Tab).
fn main() {
    println!("cargo:rerun-if-changed=assets/genkai.ico");
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/genkai.ico");
        if let Err(err) = res.compile() {
            println!("cargo:warning=could not embed the app icon: {err}");
        }
    }
}
