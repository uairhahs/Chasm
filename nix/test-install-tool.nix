# chasm-install on a Linux system that boots with systemd-boot: it installs
# Chasm next to it, the firmware then starts Chasm, which starts the same
# system, and uninstalling goes back to systemd-boot.
self:
{ pkgs, ... }:
let
  inherit (self.packages.${pkgs.stdenv.hostPlatform.system}) chasm chasm-install;
  build = "${chasm}/share/chasm/chasm_x64.efi";
in
{
  name = "chasm-install-tool";

  nodes.machine =
    { pkgs, ... }:
    {
      virtualisation.useBootLoader = true;
      virtualisation.useEFIBoot = true;
      boot.loader.systemd-boot.enable = true;
      boot.loader.efi.canTouchEfiVariables = true;
      boot.loader.timeout = 1;
      # In the VM's store, for the test to install.
      environment.etc."chasm-build.efi".source = build;
      environment.systemPackages = [
        pkgs.efibootmgr
        chasm-install
      ];
    };

  testScript = ''
    def restart():
        machine.shutdown()
        machine.start()
        machine.wait_for_unit("multi-user.target")

    def loader():
        return machine.succeed("bootctl status 2>&1 | sed -n 's/^ *Product: //p' | head -1")

    machine.start()
    machine.wait_for_unit("multi-user.target")

    with subtest("it leaves NixOS to the module"):
        said = machine.fail("chasm-install install ${build} 2>&1")
        assert "boot.loader.chasm" in said, said
        # From here on, stand in for any other distribution.
        machine.succeed("rm /etc/NIXOS")

    with subtest("a dry run changes nothing"):
        before = machine.succeed("efibootmgr; find /boot -type f | sort")
        said = machine.succeed("chasm-install install --dry-run ${build}")
        assert "would create firmware entry" in said, said
        assert machine.succeed("efibootmgr; find /boot -type f | sort") == before

    with subtest("it installs, and the firmware lists the entry it wrote"):
        print(machine.succeed("chasm-install install ${build}"))
        machine.succeed("cmp ${build} /boot/EFI/chasm/chasm_x64.efi")
        entries = machine.succeed("efibootmgr --verbose")
        print(entries)
        guid = machine.succeed("lsblk -no PARTUUID $(findmnt -no SOURCE /boot)").strip()
        line = next(x for x in entries.splitlines() if "Chasm" in x)
        assert guid in line.lower(), line

    with subtest("the firmware starts Chasm, and Chasm this system"):
        restart()
        assert "Chasm" in loader(), loader()
        status = machine.succeed("chasm-install status")
        assert "first in the boot order" in status, status

    with subtest("an update keeps the earlier build, and rollback restores it"):
        machine.succeed("rm -f /etc/NIXOS; cp ${build} /tmp/new.efi; printf x >> /tmp/new.efi")
        order = machine.succeed("efibootmgr | grep BootOrder")
        machine.succeed("chasm-install install /tmp/new.efi")
        machine.succeed("cmp /tmp/new.efi /boot/EFI/chasm/chasm_x64.efi")
        assert machine.succeed("efibootmgr | grep BootOrder") == order
        machine.succeed("chasm-install rollback")
        machine.succeed("cmp ${build} /boot/EFI/chasm/chasm_x64.efi")

    with subtest("uninstalling goes back to systemd-boot"):
        machine.succeed("rm -f /etc/NIXOS; chasm-install uninstall")
        machine.fail("efibootmgr | grep Chasm")
        machine.fail("test -e /boot/EFI/chasm/chasm_x64.efi")
        restart()
        assert "systemd-boot" in loader(), loader()
  '';
}
