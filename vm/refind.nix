# rEFInd's file system drivers, for the VM test that starts an entry from an
# ext4 disk (tests/filesystem_driver.rs).
#   nix-build vm/refind.nix -I nixpkgs=flake:nixpkgs
{ pkgs ? import <nixpkgs> { } }:
pkgs.refind
