{
  description = "Chasm: a fast, memory-safe boot manager for UEFI PCs that reads rEFInd and RefindPlus configs and themes";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      };
    in
    {
      packages.${system} = rec {
        chasm = pkgs.callPackage ./nix/package.nix { };
        bios = import ./nix/bios.nix { inherit pkgs; };
        shim-fedora = import ./nix/shim-fedora.nix { inherit pkgs; };
        default = chasm;
      };

      nixosModules = rec {
        chasm = import ./nix/module.nix self;
        default = chasm;
      };

      checks.${system} = {
        nixos = pkgs.testers.runNixOSTest (import ./nix/test.nix self);
        nixos-bios = pkgs.testers.runNixOSTest (import ./nix/test-bios.nix self);
        nixos-assessment = pkgs.testers.runNixOSTest (import ./nix/test-assessment.nix self);
        nixos-secure-boot = pkgs.testers.runNixOSTest (import ./nix/test-secure-boot.nix self);
      };

      formatter.${system} = pkgs.nixfmt-tree;
    };
}
