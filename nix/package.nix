# Chasm as a UEFI application: share/chasm/chasm_x64.efi.
{
  lib,
  rust-bin,
  makeRustPlatform,
}:
let
  # The toolchain in rust-toolchain.toml, with the x86_64-unknown-uefi
  # standard library (rust-overlay).
  toolchain = rust-bin.fromRustupToolchainFile ../rust-toolchain.toml;
  rustPlatform = makeRustPlatform {
    cargo = toolchain;
    rustc = toolchain;
  };
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../chasm
      ../chasm-core/Cargo.toml
      ../chasm-core/src
      ../chasm-core/builtin/png # the built-in theme, compiled in
      ../chasm-snapshots/Cargo.toml
      ../chasm-snapshots/src
      ../chasm-install/Cargo.toml
      ../chasm-install/src
      ../payload
      ../vm/Cargo.toml
      ../vm/src
      ../vm/hostile-firmware # a workspace member, so cargo needs it
      ../vm/fast-watchdog # likewise
    ];
  };
in
rustPlatform.buildRustPackage {
  pname = "chasm";
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;
  inherit src;
  cargoLock.lockFile = ../Cargo.lock;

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
