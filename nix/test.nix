# A NixOS machine whose only boot manager is Chasm (boot.loader.chasm):
# the firmware starts Chasm, Chasm starts the newest generation from its
# Boot Loader Specification entry, and that kernel's command line is the
# one Chasm builds (the entry's options, then initrd=).
self:
{ lib, ... }:
{
  name = "chasm";

  nodes.machine =
    { pkgs, ... }:
    {
      imports = [ self.nixosModules.chasm ];
      virtualisation.useBootLoader = true;
      virtualisation.useEFIBoot = true;
      boot.loader.chasm.enable = true;
      boot.loader.efi.canTouchEfiVariables = true;
      boot.loader.timeout = 1;
      environment.systemPackages = [ pkgs.efibootmgr ];
      environment.etc."machine-id".text = "1234567890abcdef1234567890abcdef\n";
    };

  testScript = ''
    machine.start()
    machine.wait_for_unit("multi-user.target")

    with subtest("Chasm and the generation's entry are on the ESP"):
        machine.succeed("test -s /boot/EFI/chasm/chasm_x64.efi")
        machine.succeed("test -s /boot/EFI/chasm/config.conf")
        entry = machine.succeed("cat /boot/loader/entries/nixos-generation-1.conf")
        assert "title NixOS" in entry, entry
        assert "sort-key nixos" in entry, entry

    with subtest("the firmware has a Chasm boot entry"):
        machine.succeed("efibootmgr | grep -q Chasm")

    with subtest("Chasm started the kernel with the entry's options and initrd"):
        cmdline = machine.succeed("cat /proc/cmdline")
        assert "init=/nix/store/" in cmdline, cmdline
        assert "initrd=\\EFI\\nixos\\" in cmdline, cmdline
  '';
}
