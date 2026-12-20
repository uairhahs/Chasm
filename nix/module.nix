# boot.loader.chasm: Chasm as a NixOS machine's boot manager.
#
# Uses boot.loader.external: on every switch, install-chasm copies Chasm to
# the ESP and writes a Boot Loader Specification entry per generation
# (loader/entries/nixos-generation-N.conf, kernels and initrds in
# EFI/nixos), which Chasm shows as one "NixOS" entry with older
# generations in its submenu.
#
# On a machine with only a legacy BIOS (boot.loader.chasm.bios), Chasm's
# boot code is laid out as GRUB's (nix/bios.nix): stage 1 in the MBR,
# stage 2 (OpenDuet's UEFI environment) in the BIOS boot partition or the
# gap before the first partition, and Chasm in EFI/OC as OpenCore.efi, the
# one file OpenDuet starts.
self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.boot.loader.chasm;
  efi = config.boot.loader.efi;

  settings = pkgs.writeText "chasm-install.json" (
    builtins.toJSON {
      efi = "${cfg.package}/share/chasm/chasm_x64.efi";
      inherit (efi) efiSysMountPoint canTouchEfiVariables;
      inherit (cfg) installAsRemovable configurationLimit keepFirst;
      theme = if cfg.theme == null then null else "${cfg.theme}";
      config = configText;
      defaultCurrent = cfg.defaultSelection == null;
      bootCountingTries = if cfg.bootCounting.enable then cfg.bootCounting.tries else null;
      secureBoot =
        if cfg.secureBoot.enable then
          {
            shim = "${cfg.secureBoot.shim}/share/shim";
            inherit (cfg.secureBoot) keyDir;
          }
        else
          null;
      extraFiles = lib.mapAttrs (_: file: "${file}") cfg.extraFiles;
      bios =
        if cfg.bios.enable then
          {
            inherit (cfg.bios) device;
            files = "${cfg.bios.package}";
          }
        else
          null;
    }
  );

  timeout = config.boot.loader.timeout;
  configText = lib.concatLines (
    lib.optional (timeout != null) "timeout ${toString timeout}"
    ++ lib.optional (cfg.defaultSelection != null) "default_selection \"${cfg.defaultSelection}\""
    ++ lib.optional (cfg.theme != null) "include themes/nixos/theme.conf"
    ++ [ cfg.extraConfig ]
  );

  installer = pkgs.writers.writePython3Bin "install-chasm" {
    flakeIgnore = [ "E501" ];
  } (builtins.readFile ./install-chasm.py);

  installHook = pkgs.writeShellScript "install-chasm-hook" ''
    export PATH=${
      lib.makeBinPath [
        pkgs.coreutils
        pkgs.util-linux
        pkgs.efibootmgr
        pkgs.openssl
        pkgs.sbsigntool
      ]
    }:$PATH
    exec ${installer}/bin/install-chasm ${settings} "$@"
  '';
in
{
  options.boot.loader.chasm = {
    enable = lib.mkEnableOption "Chasm, a personal boot manager forked from RefindPlus";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.chasm;
      defaultText = lib.literalExpression "chasm.packages.\${system}.chasm";
      description = "The Chasm package (provides share/chasm/chasm_x64.efi).";
    };

    configurationLimit = lib.mkOption {
      type = lib.types.nullOr lib.types.ints.positive;
      default = null;
      example = 20;
      description = "Most generations to keep on the ESP; null keeps all.";
    };

    installAsRemovable = lib.mkOption {
      type = lib.types.bool;
      default = !efi.canTouchEfiVariables && !cfg.bios.enable;
      defaultText = lib.literalExpression "!config.boot.loader.efi.canTouchEfiVariables && !config.boot.loader.chasm.bios.enable";
      description = ''
        Also install Chasm as the removable-media fallback,
        EFI/BOOT/BOOTX64.EFI, which firmware starts without a boot entry.
      '';
    };

    keepFirst = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = ''
        Move Chasm's firmware boot entry back to the front of BootOrder on
        every install. Without it the entry goes first only when it is
        created, so if the firmware or another installer later puts a
        different loader ahead, the machine keeps booting that one. Leave
        it off on firmware that cannot start Chasm, where it would make
        every boot fail. Needs boot.loader.efi.canTouchEfiVariables.
      '';
    };

    defaultSelection = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "+";
      description = ''
        Chasm's default_selection: the entry whose title contains this
        text is selected first; "+" selects the last entry booted. null
        selects the current generation (written to loader/loader.conf, as
        systemd-boot does). `bootctl set-default` overrides either.
      '';
    };

    theme = lib.mkOption {
      type = lib.types.nullOr lib.types.path;
      default = null;
      description = ''
        A RefindPlus/rEFInd theme directory with a theme.conf; copied to
        EFI/chasm/themes/nixos and included from config.conf.
      '';
    };

    extraFiles = lib.mkOption {
      type = lib.types.attrsOf lib.types.path;
      default = { };
      example = lib.literalExpression ''
        { "EFI/tools/shellx64.efi" = "''${pkgs.edk2-uefi-shell}/shell.efi"; }
      '';
      description = ''
        Files to copy to the ESP, by path relative to its root, as
        systemd-boot's extraFiles. A file dropped from this set is removed
        from the ESP on the next switch. Chasm finds the UEFI shell for
        `showtools shell` at EFI/tools/shellx64.efi.
      '';
    };

    bios = {
      enable = lib.mkEnableOption ''
        booting on a machine with only a legacy BIOS (a VPS, an old PC),
        as GRUB does there. Chasm's stage 1 replaces the boot code in
        `device`'s MBR (its first 440 bytes; the partition table stays).
        Stage 2, OpenDuet's UEFI environment, goes in the disk's BIOS boot
        partition (GPT) or the gap before its first partition (MBR), where
        GRUB keeps its core.img. OpenDuet reads the ESP (FAT12, 16 or 32)
        and starts Chasm, which moves to EFI/OC/OpenCore.efi
      '';
      device = lib.mkOption {
        type = lib.types.str;
        example = "/dev/vda";
        description = "The disk the BIOS boots from, whose MBR boot code Chasm's stage 1 replaces.";
      };
      package = lib.mkOption {
        type = lib.types.package;
        default = self.packages.${pkgs.stdenv.hostPlatform.system}.bios;
        defaultText = lib.literalExpression "chasm.packages.\${system}.bios";
        description = "Chasm's BIOS boot code: stage1.bin and stage2.bin (nix/bios.nix).";
      };
    };

    secureBoot = {
      enable = lib.mkEnableOption ''
        booting with Secure Boot on, through shim, as Fedora and Ubuntu do.
        The firmware starts shim (signed by Microsoft, so firmware with the
        usual keys accepts it), shim starts Chasm, and shim checks Chasm and
        every kernel against the Machine Owner Keys (MOKs) enrolled in it.
        On the first install the module makes this machine's MOK in
        `keyDir` and signs Chasm and the kernels with it at every switch.
        Enroll it once, before turning Secure Boot on: run
        `mokutil --import <keyDir>/mok.der` (it asks for a one-time
        password), reboot, and confirm it in MokManager. Initrds and kernel
        command lines are not checked, as with GRUB under shim
      '';
      shim = lib.mkOption {
        type = lib.types.package;
        default = self.packages.${pkgs.stdenv.hostPlatform.system}.shim-fedora;
        defaultText = lib.literalExpression "chasm.packages.\${system}.shim-fedora";
        description = "A signed shim: share/shim/shimx64.efi and mmx64.efi (MokManager).";
      };
      keyDir = lib.mkOption {
        type = lib.types.str;
        default = "/var/lib/chasm/mok";
        description = ''
          Where this machine's MOK lives (mok.key, readable by root only;
          mok.crt; mok.der for mokutil). Made on the first install if
          missing; keep it, or every signed file changes key.
        '';
      };
    };

    bootCounting = {
      enable = lib.mkEnableOption ''
        automatic boot assessment (https://systemd.io/AUTOMATIC_BOOT_ASSESSMENT/),
        as systemd-boot does it. A new generation's entry is written with
        a boot counter in its file name, and Chasm counts a try each time
        it starts it. Once the system reaches boot-complete.target,
        systemd-bless-boot removes the counter. A generation that runs out
        of tries without that is passed over for the newest one that
        still has some
      '';
      tries = lib.mkOption {
        type = lib.types.ints.positive;
        default = 3;
        description = "Tries a new generation gets before it counts as bad.";
      };
    };

    extraConfig = lib.mkOption {
      type = lib.types.lines;
      default = "";
      example = ''
        scanfor internal,manual
        showtools reboot, shutdown, firmware
      '';
      description = "Lines appended to Chasm's config.conf.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = pkgs.stdenv.hostPlatform.isx86_64;
        message = "boot.loader.chasm: Chasm is built for x86_64 UEFI only.";
      }
      {
        assertion = !(cfg.bios.enable && cfg.secureBoot.enable);
        message = "boot.loader.chasm: a BIOS machine has no Secure Boot.";
      }
      {
        assertion = cfg.bios.enable -> !efi.canTouchEfiVariables;
        message = "boot.loader.chasm.bios: a BIOS machine has no EFI variables to touch.";
      }
    ];
    boot.loader.external = {
      enable = true;
      inherit installHook;
    };
    # install-chasm appends boot.initrd.secrets to each generation's initrd.
    boot.loader.supportsInitrdSecrets = true;
  };
}
