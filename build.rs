//! The icon, the name and the version of the Windows .exe. Nothing happens on other systems; the
//! dependency is for Windows only, so a Windows `cargo check` on Linux stays as it was.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "JK Pulse")
        .set("FileDescription", "JK Pulse")
        .compile()
        .expect("the Windows resource");
}
