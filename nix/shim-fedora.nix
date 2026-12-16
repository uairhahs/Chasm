# Fedora's shim, signed by Microsoft's UEFI CA (2011 and 2023), for
# boot.loader.chasm.secureBoot (github.com/rhboot/shim, BSD-2-Clause). The
# firmware trusts it as it trusts any shim Microsoft signed; shim then
# trusts the keys enrolled as Machine Owner Keys (MOKs), and the module
# signs Chasm and the kernels with one. Chasm starts as shim's second
# stage, grubx64.efi. MokManager (mmx64.efi) is where a MOK is enrolled.
#
# Fedora's own key (its vendor certificate) is trusted too, as on every
# machine that boots Fedora's shim.
#   nix-build nix/shim-fedora.nix -I nixpkgs=flake:nixpkgs
{
  pkgs ? import <nixpkgs> { },
}:
let
  version = "16.1";
  release = "7";
in
pkgs.runCommand "shim-fedora-${version}-${release}"
  {
    src = pkgs.fetchurl {
      url = "https://kojipkgs.fedoraproject.org/packages/shim/${version}/${release}/x86_64/shim-x64-${version}-${release}.x86_64.rpm";
      hash = "sha256-ChGfNIjl2ifKVcGGTujhMa+l7PJ2iThboJuAXrAN1gg=";
    };
    nativeBuildInputs = [ pkgs.libarchive ];
    meta.license = pkgs.lib.licenses.bsd2;
    passthru = { inherit version release; };
  }
  ''
    bsdtar -xf $src
    dir=usr/lib/efi/shim/${version}-${release}/EFI/fedora
    mkdir -p $out/share/shim
    cp $dir/shimx64.efi $dir/mmx64.efi $out/share/shim/
  ''
