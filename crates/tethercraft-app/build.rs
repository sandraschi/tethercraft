//! Puts the application manifest (see `tethercraft.manifest`) and the icon
//! into the program file. Without a resource compiler the program still
//! builds, only with the default icon.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=tethercraft.manifest");
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    if var("CARGO_CFG_TARGET_ENV") == "msvc" {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}\\tethercraft.manifest",
            var("CARGO_MANIFEST_DIR")
        );
        // Windows gives the main thread 1 MB of stack, which the window start and
        // the command line overflow in debug builds; Linux gives 8 MB.
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon.ico");
        res.set("ProductName", "TetherCraft");
        res.set("FileDescription", "TetherCraft");
        if let Err(e) = res.compile() {
            println!("cargo:warning=no program icon: {e}");
        }
    }
}
