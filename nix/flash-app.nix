# chasm-flash: the window for chasm-install, with this Chasm next to it.
{
  lib,
  makeWrapper,
  pkg-config,
  makeRustPlatform,
  rust-bin,
  fontconfig,
  freetype,
  libxkbcommon,
  libxcb,
  libx11,
  vulkan-loader,
  wayland,
  chasm,
  chasm-install,
}:
let
  # GPUI needs a newer Rust than nixpkgs may have.
  toolchain = rust-bin.fromRustupToolchainFile ../rust-toolchain.toml;
  rustPlatform = makeRustPlatform {
    cargo = toolchain;
    rustc = toolchain;
  };
in
rustPlatform.buildRustPackage {
  pname = "chasm-flash";
  inherit (chasm) version;
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../chasm-core
      ../chasm-install
      ../chasm-flash/Cargo.toml
      ../chasm-flash/Cargo.lock
      ../chasm-flash/assets
      ../chasm-flash/build.rs
      ../chasm-flash/src
    ];
  };
  cargoRoot = "chasm-flash";
  buildAndTestSubdir = "chasm-flash";
  # The window tests need a debug build of GPUI; CI runs them.
  doCheck = false;
  cargoLock.lockFile = ../chasm-flash/Cargo.lock;
  nativeBuildInputs = [
    makeWrapper
    pkg-config
  ];
  buildInputs = [
    fontconfig
    freetype
    libxkbcommon
    libxcb
    libx11
    wayland
  ];
  postInstall = ''
    ln -s ${chasm-install}/bin/chasm-install $out/bin/
    ln -s ${chasm}/share/chasm/chasm_x64.efi $out/bin/
    wrapProgram $out/bin/chasm-flash --prefix LD_LIBRARY_PATH : ${
      lib.makeLibraryPath [
        libxkbcommon
        vulkan-loader
        wayland
      ]
    }
  '';
  meta = {
    description = "Installs and updates Chasm on a PC, in a window";
    license = lib.licenses.gpl3Plus;
    mainProgram = "chasm-flash";
    platforms = [ "x86_64-linux" ];
  };
}
