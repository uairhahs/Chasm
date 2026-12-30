# chasm-flash: the window for chasm-install, with this Chasm next to it.
{
  lib,
  makeWrapper,
  pkg-config,
  makeRustPlatform,
  rust-bin,
  zstd,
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
  manifests = [
    ../Cargo.toml
    ../chasm-core/Cargo.toml
    ../chasm-install/Cargo.toml
    ../chasm-flash/Cargo.toml
    ../chasm-flash/Cargo.lock
  ];
  # What the program and its dependencies are both built with; cargo builds a
  # dependency again if anything here differs.
  common = {
    inherit (chasm) version;
    cargoRoot = "chasm-flash";
    buildAndTestSubdir = "chasm-flash";
    # The window tests need a debug build of GPUI; CI runs them.
    doCheck = false;
    cargoLock.lockFile = ../chasm-flash/Cargo.lock;
    # The vendored crates are copied for each build: without one fixed time
    # they look changed, and cargo builds them again.
    prePatch = ''
      find "$cargoDepsCopy" -exec touch -h -d @1 {} +
    '';
    buildInputs = [
      fontconfig
      freetype
      libxkbcommon
      libxcb
      libx11
      wayland
    ];
  };

  # GPUI and the other crates from crates.io, compiled: cargo's target folder
  # after building the manifests with empty sources. It changes only with
  # them and the toolchain, so CI keeps it between runs.
  deps = rustPlatform.buildRustPackage (
    common
    // {
      pname = "chasm-flash-deps";
      src = lib.fileset.toSource {
        root = ../.;
        fileset = lib.fileset.unions manifests;
      };
      postPatch = ''
        mkdir chasm-{core,install,flash}/src
        touch chasm-{core,install,flash}/src/lib.rs
        echo 'fn main() {}' | tee chasm-{install,flash}/src/main.rs > chasm-flash/build.rs
      '';
      nativeBuildInputs = [
        pkg-config
        zstd
      ];
      # Without the empty crates themselves, so that they are never used.
      installPhase = ''
        find target -depth -name '*chasm*' -exec rm -r {} +
        tar -c target | zstd -T0 -o $out
      '';
      dontFixup = true;
    }
  );
in
rustPlatform.buildRustPackage (
  common
  // {
    pname = "chasm-flash";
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
    nativeBuildInputs = [
      makeWrapper
      pkg-config
      zstd
    ];
    preBuild = ''
      zstd -dc ${deps} | tar -x
    '';
    passthru = { inherit deps; };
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
)
