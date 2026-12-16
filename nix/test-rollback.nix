# Rolling back from Chasm's menu: with two real generations, the newest
# starts by default and the older one sits in its submenu. Picking it
# there boots it once; the next boot starts the newest again, because the
# rollback was chosen in the menu, not made the default.
self:
{ lib, pkgs, ... }:
let
  common = {
    imports = [ self.nixosModules.chasm ];
    virtualisation.useBootLoader = true;
    virtualisation.useEFIBoot = true;
    boot.loader.chasm.enable = true;
    boot.loader.efi.canTouchEfiVariables = true;
    boot.loader.timeout = 1;
  };
in
{
  name = "chasm-rollback";

  nodes.machine =
    { nodes, ... }:
    {
      imports = [ common ];
      system.extraDependencies = [ nodes.newer.system.build.toplevel ];
    };

  nodes.newer = {
    imports = [ common ];
    environment.etc."chasm-newer".text = "newer\n";
  };

  testScript =
    { nodes, ... }:
    let
      newer = nodes.newer.system.build.toplevel;
    in
    ''
      def boot():
          machine.shutdown()
          machine.start()
          machine.wait_for_unit("multi-user.target")

      machine.start()
      machine.wait_for_unit("multi-user.target")

      with subtest("a second generation gets its own entry"):
          machine.succeed("nix-env -p /nix/var/nix/profiles/system --set ${newer}")
          machine.succeed("${newer}/bin/switch-to-configuration boot")
          entries = machine.succeed("ls /boot/loader/entries").split()
          assert "nixos-generation-1.conf" in entries, entries
          assert "nixos-generation-2.conf" in entries, entries

      with subtest("the newest generation starts by default"):
          boot()
          machine.succeed("test -e /etc/chasm-newer")

      with subtest("the older generation starts from the submenu"):
          # Show the menu without a countdown for this one boot.
          machine.succeed("bootctl set-timeout-oneshot menu-force")
          machine.shutdown()
          machine.start()
          machine.wait_for_console_text("chasm: menu")
          # Tab opens the entry's submenu: its own generation first, then
          # the older ones.
          for key in ["tab", "down", "ret"]:
              machine.send_key(key)
          machine.wait_for_unit("multi-user.target")
          machine.fail("test -e /etc/chasm-newer")
          machine.succeed("bootctl status 2>&1 | grep -q 'nixos-generation-1.conf'")

      with subtest("the next boot starts the newest generation again"):
          boot()
          machine.succeed("test -e /etc/chasm-newer")
    '';
}
