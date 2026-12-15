# Chasm (Rust) as a UEFI application: share/chasm/chasm_x64.efi.
{
  lib,
  rust-bin,
  makeRustPlatform,
}:
let
  # The toolchain in rust/rust-toolchain.toml, with the x86_64-unknown-uefi
  # standard library (rust-overlay).
  toolchain = rust-bin.fromRustupToolchainFile ../rust/rust-toolchain.toml;
  rustPlatform = makeRustPlatform {
    cargo = toolchain;
    rustc = toolchain;
  };
  src = lib.fileset.toSource {
    root = ../rust;
    fileset = lib.fileset.unions [
      ../rust/Cargo.toml
      ../rust/Cargo.lock
      ../rust/chasm
      ../rust/chasm-core/Cargo.toml
      ../rust/chasm-core/src
      ../rust/chasm-snapshots/Cargo.toml
      ../rust/chasm-snapshots/src
      ../rust/payload
      ../rust/vm/Cargo.toml
      ../rust/vm/src
    ];
  };
in
rustPlatform.buildRustPackage {
  pname = "chasm";
  version = (lib.importTOML ../rust/chasm/Cargo.toml).package.version;
  inherit src;
  cargoLock.lockFile = ../rust/Cargo.lock;

  buildPhase = ''
    runHook preBuild
    cargo build --release --frozen --offline --target x86_64-unknown-uefi -p chasm
    runHook postBuild
  '';
  installPhase = ''
    runHook preInstall
    install -Dm444 target/x86_64-unknown-uefi/release/chasm.efi $out/share/chasm/chasm_x64.efi
    runHook postInstall
  '';
  doCheck = false;
  # cargo-auditable links an ELF object, which the UEFI (PE) linker rejects.
  auditable = false;

  meta = {
    description = "Personal, AI-assisted boot manager: a Rust rewrite of a RefindPlus fork";
    homepage = "https://github.com/uairhahs/chasm";
    license = lib.licenses.gpl3Plus;
    platforms = [ "x86_64-linux" ];
  };
}
