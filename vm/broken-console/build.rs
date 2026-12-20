//! A boot service driver stays loaded after it returns, so the function it
//! puts in the console protocol stays there too.
fn main() {
    println!("cargo:rustc-link-arg=/SUBSYSTEM:EFI_BOOT_SERVICE_DRIVER");
}
