# boot.loader.chasm.secureBoot: Secure Boot through Fedora's
# Microsoft-signed shim, on firmware with Microsoft's keys.
#
# The machine first boots with Secure Boot off: the module has installed
# shim, made the machine's MOK and signed Chasm and the kernels with it.
# Then, between boots, the firmware variables get Microsoft's keys (as a
# PC ships with them), the MOK is enrolled in shim (as `mokutil --import`
# and MokManager would) and Secure Boot is turned on. The machine boots through shim and Chasm, and
# a kernel that isn't signed is refused.
self:
{ lib, pkgs, ... }:
let
  virt-fw-vars = "${pkgs.python3Packages.virt-firmware}/bin/virt-fw-vars";
in
{
  name = "chasm-secure-boot";

  nodes.machine =
    { pkgs, ... }:
    {
      imports = [ self.nixosModules.chasm ];
      virtualisation.useBootLoader = true;
      virtualisation.useEFIBoot = true;
      boot.loader.chasm.enable = true;
      boot.loader.chasm.secureBoot.enable = true;
      boot.loader.efi.canTouchEfiVariables = true;
      boot.loader.timeout = 1;
      environment.systemPackages = [
        pkgs.efibootmgr
        pkgs.mokutil
        pkgs.sbsigntool
      ];
    };

  testScript = ''
    import base64
    import subprocess

    MOK = "/var/lib/chasm/mok"

    def signed_files():
        return machine.succeed(
            "sha256sum /boot/EFI/chasm/grubx64.efi /boot/EFI/nixos/*-bzImage.efi"
        )

    machine.start()
    machine.wait_for_unit("multi-user.target")

    with subtest("shim, MokManager and a signed Chasm are installed"):
        machine.succeed("mokutil --sb-state | grep -q 'SecureBoot disabled'")
        machine.succeed("test -s /boot/EFI/chasm/shimx64.efi")
        machine.succeed("test -s /boot/EFI/chasm/mmx64.efi")
        machine.fail("test -e /boot/EFI/chasm/chasm_x64.efi")
        machine.succeed(f"sbverify --cert {MOK}/mok.crt /boot/EFI/chasm/grubx64.efi")
        machine.succeed("efibootmgr --verbose | grep Chasm | grep -qi shimx64.efi")

    with subtest("the kernels are signed with the MOK, which only root can read"):
        machine.succeed(
            f"for k in /boot/EFI/nixos/*-bzImage.efi; do sbverify --cert {MOK}/mok.crt $k || exit 1; done"
        )
        machine.succeed(f"test $(stat -c %a {MOK}/mok.key) = 600")
        machine.succeed(f"test $(stat -c %a {MOK}) = 700")

    with subtest("a switch doesn't sign unchanged files again"):
        before = signed_files()
        machine.succeed("/run/current-system/bin/switch-to-configuration boot")
        assert signed_files() == before

    with subtest("the MOK is enrolled and Secure Boot turned on"):
        der = base64.b64decode(machine.succeed(f"base64 -w0 {MOK}/mok.der"))
        machine.shutdown()
        vars_file = machine.state_dir / "machine-efi-vars.fd"
        mok_file = machine.state_dir / "mok.der"
        mok_file.write_bytes(der)
        subprocess.run(
            [
                "${virt-fw-vars}", "-i", str(vars_file), "-o", str(vars_file) + ".new",
                # Microsoft's KEKs and db certificates, the UEFI CA that
                # signs shim among them.
                "--enroll-redhat", "--microsoft-kek", "all", "--microsoft-db", "all",
                "--add-mok", "a0baa8a3-041d-48a8-bc87-c36d121b5e3d", str(mok_file), "--sb",
            ],
            check=True,
        )
        (machine.state_dir / "machine-efi-vars.fd.new").replace(vars_file)

    with subtest("the machine boots through shim and Chasm with Secure Boot on"):
        machine.start()
        machine.wait_for_unit("multi-user.target")
        machine.succeed("mokutil --sb-state | grep -q 'SecureBoot enabled'")
        machine.succeed("mokutil --list-enrolled | grep -q 'Chasm MOK'")
        machine.succeed("bootctl status 2>&1 | grep -q Chasm")

    with subtest("an unsigned kernel is refused"):
        kernel = machine.succeed(
            "sed -n 's|^linux ||p' /boot/loader/entries/nixos-generation-1.conf"
        ).strip()
        machine.succeed(f"cp /run/current-system/kernel /boot{kernel}")
        machine.shutdown()
        machine.start()
        machine.wait_for_console_text("chasm: load")
  '';
}
