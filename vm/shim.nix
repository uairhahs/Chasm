# shim (rhboot/shim, unsigned, from nixpkgs) with a vendor certificate built
# in, for the VM tests (tests/shim.rs): the firmware trusts only the test
# key that signs shim, and shim trusts what `vendorCert` signed, as a
# Microsoft-signed shim trusts a distribution's (or a MOK's) key.
#   nix-build vm/shim.nix -I nixpkgs=flake:nixpkgs --arg vendorCert ./mok.der
{
  pkgs ? import <nixpkgs> { },
  vendorCert,
}:
pkgs.shim-unsigned.override { vendorCertFile = vendorCert; }
