# edk2's USB pointer drivers, built from source, for the VM tests. OVMF ships
# no mouse driver; real firmware (the laptop's included) uses these same drivers,
# whose idle-report behaviour is what chasm has to cope with.
#   nix-build vm/drivers.nix -I nixpkgs=flake:nixpkgs
{ pkgs ? import <nixpkgs> { } }:
let
  driver = name: pkgs.edk2.mkDerivation "MdeModulePkg/MdeModulePkg.dsc" {
    pname = "edk2-${pkgs.lib.toLower name}";
    inherit (pkgs.edk2) version;
    buildFlags = [ "-m" "MdeModulePkg/Bus/Usb/${name}/${name}.inf" ];
    nativeBuildInputs = [ pkgs.nasm ];
  };
in
pkgs.runCommand "edk2-usb-pointer-drivers" { } ''
  mkdir -p $out
  find ${driver "UsbMouseDxe"} ${driver "UsbMouseAbsolutePointerDxe"} -name 'UsbMouse*.efi' -exec cp {} $out/ \;
''
