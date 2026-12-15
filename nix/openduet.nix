# OpenDuet, OpenCore's UEFI environment for machines with only a legacy BIOS
# (github.com/acidanthera/OpenCorePkg, BSD-3-Clause), prebuilt from
# OpenCore's release. Chasm uses it as its BIOS stage 2 (nix/bios.nix):
# Chasm's own stage 1 loads it, and it starts \EFI\OC\OpenCore.efi, which
# is Chasm.
#
# bootX64-blockio reads disks through the BIOS (INT 13h) instead of its own
# drivers, so it reaches any disk the BIOS can boot from, virtio included.
# OpenCore's boot0 and boot1f32 sectors (Apple Public Source License, and
# FAT32-only) are not used.
#   nix-build nix/openduet.nix -I nixpkgs=flake:nixpkgs
{
  pkgs ? import <nixpkgs> { },
}:
let
  version = "1.0.8";
  release = pkgs.fetchurl {
    url = "https://github.com/acidanthera/OpenCorePkg/releases/download/${version}/OpenCore-${version}-RELEASE.zip";
    hash = "sha256-IBHotyFuyyZF2X6nEN+WWUft1AaEbpIFC5vEGQvm0ns=";
  };
  license = pkgs.fetchurl {
    url = "https://raw.githubusercontent.com/acidanthera/OpenCorePkg/${version}/LICENSE.txt";
    hash = "sha256-TKcJqsiOeyl+eU9GTWVXIDsjpOkueStXm7lo/vK85MQ=";
  };
in
pkgs.runCommand "openduet-${version}"
  {
    nativeBuildInputs = [ pkgs.unzip ];
    meta.license = pkgs.lib.licenses.bsd3;
  }
  ''
    unzip -q ${release} Utilities/LegacyBoot/bootX64-blockio
    mkdir -p $out
    cp Utilities/LegacyBoot/bootX64-blockio $out/
    cp ${license} $out/LICENSE.txt
  ''
