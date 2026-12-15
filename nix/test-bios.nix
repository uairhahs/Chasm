# A NixOS machine with only a legacy BIOS (QEMU's SeaBIOS) moved from GRUB
# to boot.loader.chasm.bios, as a VPS would be: it first boots with GRUB,
# then the specialisation that turns Chasm on installs it in GRUB's place.
# Chasm's stage 1 replaces GRUB's in the MBR, stage 2 (OpenDuet) its
# core.img in the gap before the first partition, and OpenDuet reads the
# FAT16 /boot and starts Chasm, which starts the generation.
# The disk is MBR (the VM's "legacy+boot" layout); the Rust VM tests cover
# a GPT disk with a BIOS boot partition.
self:
{ lib, ... }:
{
  name = "chasm-bios";

  nodes.machine =
    { config, ... }:
    {
      imports = [ self.nixosModules.chasm ];
      virtualisation.useBootLoader = true;
      virtualisation.useBIOSBoot = true;
      boot.loader.timeout = 1;
      environment.etc."machine-id".text = "1234567890abcdef1234567890abcdef\n";
      specialisation.chasm.configuration = {
        boot.loader.grub.enable = lib.mkForce false;
        boot.loader.chasm.enable = true;
        boot.loader.chasm.bios = {
          enable = true;
          device = config.virtualisation.bootLoaderDevice;
        };
      };
    };

  testScript = ''
    machine.start()
    machine.wait_for_unit("multi-user.target")
    install = "/run/current-system/specialisation/chasm/bin/switch-to-configuration boot"
    # The disk's own part of the MBR: disk signature, partition table, 55AA.
    table = "dd if=/dev/vda bs=1 skip=440 count=72 status=none | sha256sum"
    boot_code = "dd if=/dev/vda bs=512 count=2048 status=none | sha256sum"

    with subtest("the machine boots by BIOS, first with GRUB"):
        machine.fail("test -d /sys/firmware/efi")
        machine.fail("grep -q 'initrd=' /proc/cmdline")
        machine.succeed("blkid -p -o value -s VERSION /dev/vda1 | grep -qx FAT16")

    with subtest("Chasm installs in GRUB's place, leaving the partition table"):
        before = machine.succeed(table)
        machine.succeed(install)
        assert machine.succeed(table) == before
        machine.succeed("dd if=/dev/vda bs=1 skip=3 count=6 status=none | grep -q CHASM1")
        machine.succeed("test -s /boot/EFI/OC/OpenCore.efi")
        machine.succeed("test -s /boot/EFI/OC/config.conf")
        machine.succeed("test -s /boot/loader/entries/nixos-generation-1.conf")

    with subtest("a second install writes nothing new"):
        before = machine.succeed(boot_code)
        machine.succeed(install)
        assert machine.succeed(boot_code) == before

    with subtest("stage 1, OpenDuet and Chasm start the generation"):
        machine.shutdown()
        machine.start()
        machine.wait_for_unit("multi-user.target")
        cmdline = machine.succeed("cat /proc/cmdline")
        # Chasm adds initrd= to the entry's options; GRUB doesn't.
        assert "initrd=\\EFI\\nixos\\" in cmdline, cmdline
        assert "init=/nix/store/" in cmdline, cmdline
        # The kernel was started by OpenDuet's UEFI, so it sees one.
        machine.succeed("test -d /sys/firmware/efi")
  '';
}
