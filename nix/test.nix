# A NixOS machine whose only boot manager is Chasm (boot.loader.chasm):
# the firmware starts Chasm, Chasm starts the newest generation from its
# Boot Loader Specification entry, and that kernel's command line is the
# one Chasm builds (the entry's options, then initrd=).
self:
{ lib, pkgs, ... }:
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
      boot.loader.chasm.keepFirst = true;
      boot.loader.timeout = 1;
      environment.systemPackages = [ pkgs.efibootmgr ];
      environment.etc."machine-id".text = "1234567890abcdef1234567890abcdef\n";
      boot.loader.chasm.extraFiles."EFI/tools/shellx64.efi" = "${pkgs.edk2-uefi-shell}/shell.efi";
      specialisation.other.configuration = {
        environment.etc."chasm-specialisation".text = "other\n";
        boot.loader.chasm.extraFiles = lib.mkForce { };
      };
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

    with subtest("extraFiles are copied to the ESP"):
        machine.succeed("cmp /boot/EFI/tools/shellx64.efi ${pkgs.edk2-uefi-shell}/shell.efi")

    with subtest("the firmware has a Chasm boot entry"):
        machine.succeed("efibootmgr | grep -q Chasm")

    with subtest("keepFirst puts Chasm back at the front of BootOrder"):
        chasm = machine.succeed(
            "efibootmgr | sed -nE 's/^Boot([0-9A-Fa-f]{4})\\*? Chasm.*/\\1/p'"
        ).strip()
        assert chasm, "no Chasm entry"
        # A new entry goes to the front, as another loader's installer would.
        machine.succeed(
            "src=$(findmnt -no SOURCE /boot); "
            "efibootmgr --quiet --create --disk /dev/$(lsblk -no PKNAME $src) "
            "--part $(cat /sys/class/block/$(basename $src)/partition) "
            "--loader '\\EFI\\BOOT\\BOOTX64.EFI' --label Other"
        )
        order = machine.succeed("efibootmgr | sed -n 's/^BootOrder: //p'").strip()
        assert not order.startswith(chasm), order
        machine.succeed("/run/current-system/bin/switch-to-configuration boot")
        order = machine.succeed("efibootmgr | sed -n 's/^BootOrder: //p'").strip()
        assert order.split(",")[0] == chasm, order

    with subtest("Chasm started the kernel with the entry's options and initrd"):
        cmdline = machine.succeed("cat /proc/cmdline")
        assert "init=/nix/store/" in cmdline, cmdline
        assert "initrd=\\EFI\\nixos\\" in cmdline, cmdline

    with subtest("bootctl sees Chasm, its entries and the one it started"):
        status = machine.succeed("bootctl status 2>&1")
        assert "Chasm" in status, status
        entries = machine.succeed("bootctl list --json=short 2>&1")
        assert "nixos-generation-1.conf" in entries, entries
        assert "nixos-generation-1-specialisation-other.conf" in entries, entries
        machine.succeed("bootctl status 2>&1 | grep -q 'nixos-generation-1.conf'")

    with subtest("systemd-analyze shows the firmware's and Chasm's time"):
        analyze = machine.succeed("systemd-analyze time 2>&1")
        assert "(firmware)" in analyze, analyze
        assert "(loader)" in analyze, analyze

    with subtest("the running OS can't create a volatile EFI variable"):
        # Attributes 0x6: boot-service and runtime access, not non-volatile.
        # Snapshot boots rely on this (SNAPSHOTS.md).
        machine.fail(
            "printf '\\x06\\x00\\x00\\x00x' > "
            "/sys/firmware/efi/efivars/ChasmProbe-d8f6c1e2-0b7a-4c3e-9a51-6e2f4b8d7c10"
        )
        machine.succeed(
            "printf '\\x07\\x00\\x00\\x00x' > "
            "/sys/firmware/efi/efivars/ChasmProbe-d8f6c1e2-0b7a-4c3e-9a51-6e2f4b8d7c10"
        )
        machine.succeed("chattr -i /sys/firmware/efi/efivars/ChasmProbe-* ; rm /sys/firmware/efi/efivars/ChasmProbe-*")

    with subtest("bootctl set-oneshot starts the specialisation once"):
        machine.succeed("bootctl set-oneshot nixos-generation-1-specialisation-other.conf")
        machine.shutdown()
        machine.start()
        machine.wait_for_unit("multi-user.target")
        machine.succeed("test -e /etc/chasm-specialisation")
        machine.shutdown()
        machine.start()
        machine.wait_for_unit("multi-user.target")
        machine.fail("test -e /etc/chasm-specialisation")

    with subtest("a file dropped from extraFiles leaves the ESP"):
        machine.succeed(
            "/run/current-system/specialisation/other/bin/switch-to-configuration boot"
        )
        machine.fail("test -e /boot/EFI/tools/shellx64.efi")
        machine.succeed("test -s /boot/EFI/chasm/chasm_x64.efi")
  '';
}
