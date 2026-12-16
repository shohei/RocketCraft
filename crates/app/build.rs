//! Puts the name, version, copyright and icon into the executable.
use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets");
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        // With an embedded Info.plist the menu bar and the standard About
        // panel are right even outside an .app bundle.
        Ok("macos") => {
            let plist = include_str!("assets/Info.plist").replace("@VERSION@", &env::var("CARGO_PKG_VERSION").unwrap());
            let path = Path::new(&env::var("OUT_DIR").unwrap()).join("Info.plist");
            fs::write(&path, plist).unwrap();
            println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}", path.display());
        }
        Ok("windows") => winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "RocketCraft")
            .set("FileDescription", "RocketCraft")
            .set("OriginalFilename", "RocketCraft.exe")
            .set("LegalCopyright", "(c) 2026 Shohei Aoki")
            .compile()
            .expect("the Windows resource compiler failed"),
        _ => {}
    }
}
