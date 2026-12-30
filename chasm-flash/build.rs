//! `CHASM_EFI=<chasm.efi>` at build time puts that Chasm in the program;
//! on Windows the program also gets its icon and description.

use std::path::PathBuf;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(chasm_included)");
    println!("cargo::rerun-if-env-changed=CHASM_EFI");
    if let Some(efi) = std::env::var_os("CHASM_EFI").map(PathBuf::from) {
        println!("cargo::rerun-if-changed={}", efi.display());
        let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
        std::fs::copy(&efi, out.join("chasm.efi"))
            .unwrap_or_else(|e| panic!("CHASM_EFI {}: {e}", efi.display()));
        println!("cargo::rustc-cfg=chasm_included");
    }
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        println!("cargo::rerun-if-changed=assets/chasm.ico");
        embed_resource::compile("assets/chasm-flash.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("the program's icon and description");
    }
}
