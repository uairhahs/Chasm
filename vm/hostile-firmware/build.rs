//! A boot service driver stays loaded after it returns, so the functions it
//! puts in the firmware's tables stay there too.
fn main() {
    println!("cargo:rustc-link-arg=/SUBSYSTEM:EFI_BOOT_SERVICE_DRIVER");
}
