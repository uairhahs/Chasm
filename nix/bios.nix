# Chasm's BIOS boot code, laid out as GRUB's is (rust/bios/stage1.nasm):
#   stage1.bin  440 bytes for the disk's MBR; install-chasm patches in where
#               stage 2 starts (offset 0x10, 8 bytes) and its length in
#               sectors (offset 0x18, 2 bytes);
#   stage2.bin  OpenDuet's UEFI environment (nix/openduet.nix), written as
#               raw sectors to a GPT disk's BIOS boot partition or an MBR
#               disk's gap before its first partition.
#   nix-build nix/bios.nix -I nixpkgs=flake:nixpkgs
{
  pkgs ? import <nixpkgs> { },
}:
let
  openduet = import ./openduet.nix { inherit pkgs; };
in
pkgs.runCommand "chasm-bios" { nativeBuildInputs = [ pkgs.nasm ]; } ''
  mkdir -p $out
  nasm -f bin -o $out/stage1.bin ${../rust/bios/stage1.nasm}
  cp ${openduet}/bootX64-blockio $out/stage2.bin
  cp ${openduet}/LICENSE.txt $out/LICENSE.OpenDuet.txt
''
