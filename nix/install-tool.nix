# chasm-install: installs Chasm on the running PC's ESP.
{
  lib,
  makeWrapper,
  rustPlatform,
  util-linux,
  chasm,
}:
rustPlatform.buildRustPackage {
  pname = "chasm-install";
  inherit (chasm) version src;
  cargoLock.lockFile = ../Cargo.lock;
  cargoBuildFlags = [
    "-p"
    "chasm-install"
  ];
  # The tests are not in the package's source; CI runs them.
  doCheck = false;
  nativeBuildInputs = [ makeWrapper ];
  postInstall = ''
    wrapProgram $out/bin/chasm-install --prefix PATH : ${lib.makeBinPath [ util-linux ]}
  '';
  meta = {
    description = "Installs, updates and removes Chasm on a PC's EFI system partition";
    license = lib.licenses.gpl3Plus;
    mainProgram = "chasm-install";
    platforms = [ "x86_64-linux" ];
  };
}
