{
  description = "Chasm: a fast, memory-safe boot manager for UEFI PCs that reads rEFInd and RefindPlus configs and themes";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    # QEMU for the VM tests (vm/). QEMU 11.1 with swtpm, under load, now
    # and then never hands the guest a TPM answer swtpm sent, and the
    # measured-boot test stalls; 9.2 doesn't.
    nixpkgs-qemu.url = "github:NixOS/nixpkgs/nixos-25.05";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      nixpkgs-qemu,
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
        vm-qemu = nixpkgs-qemu.legacyPackages.${system}.qemu;
        # For its ext4 driver (vm/tests/filesystem_driver.rs); newer nixpkgs
        # no longer has it.
        vm-refind = nixpkgs-qemu.legacyPackages.${system}.refind;
        default = chasm;
      };

      # `nix develop .#fuzz`: a nightly compiler (fixed by flake.lock) for
      # cargo-fuzz, and cargo-deny; everything else builds with rust-toolchain.toml's.
      devShells.${system}.fuzz = pkgs.mkShell {
        packages = [
          (pkgs.rust-bin.selectLatestNightlyWith (toolchain: toolchain.minimal))
          pkgs.cargo-fuzz
          pkgs.cargo-deny
        ];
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
        nixos-rollback = pkgs.testers.runNixOSTest (import ./nix/test-rollback.nix self);
      };

      formatter.${system} = pkgs.nixfmt-tree;
    };
}
