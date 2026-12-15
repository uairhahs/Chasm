# boot.loader.chasm: Chasm as a NixOS machine's boot manager.
#
# Uses boot.loader.external: on every switch, install-chasm copies Chasm to
# the ESP and writes a Boot Loader Specification entry per generation
# (loader/entries/nixos-generation-N.conf, kernels and initrds in
# EFI/nixos), which Chasm shows as one "NixOS" entry with older
# generations in its submenu.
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
      inherit (cfg) installAsRemovable configurationLimit;
      theme = if cfg.theme == null then null else "${cfg.theme}";
      config = configText;
      defaultCurrent = cfg.defaultSelection == null;
      extraFiles = lib.mapAttrs (_: file: "${file}") cfg.extraFiles;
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
      default = !efi.canTouchEfiVariables;
      defaultText = lib.literalExpression "!config.boot.loader.efi.canTouchEfiVariables";
      description = ''
        Also install Chasm as the removable-media fallback,
        EFI/BOOT/BOOTX64.EFI, which firmware starts without a boot entry.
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
    ];
    boot.loader.external = {
      enable = true;
      inherit installHook;
    };
  };
}
