# Stock RefindPlus, the upstream release Chasm forked from, for the
# differential VM tests (tests/parity.rs): the same ESP, config and input go to
# RefindPlus and to Chasm, and the tests compare what each one boots or stores.
#   nix-build vm/refindplus.nix -I nixpkgs=flake:nixpkgs
{ pkgs ? import <nixpkgs> { } }:
pkgs.stdenvNoCC.mkDerivation {
  pname = "refindplus-stock";
  version = "0.14.2.AF";
  src = pkgs.fetchurl {
    url = "https://github.com/RefindPlusRepo/RefindPlus/releases/download/v0.14.2.AF/x64-RefindPlus_001402-AF.zip";
    hash = "sha256-jjquL9Yi5fVjLvV/bPi2ksFNJ4QWyTbaU1d50uQTNDQ=";
  };
  nativeBuildInputs = [ pkgs.unzip ];
  unpackPhase = "unzip -q $src";
  installPhase = ''
    install -Dm644 x64-RefindPlus_001402-AF/x64_RefindPlus_REL.efi $out/refindplus_x64.efi
    install -Dm644 x64-RefindPlus_001402-AF/LICENSE.txt $out/LICENSE.txt
  '';
}
