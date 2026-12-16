# boot.loader.chasm's automatic boot assessment and initrd secrets.
#
# Generation 1 boots, systemd-bless-boot removes its counter, and the
# secret given in boot.initrd.secrets reached the initrd. Generation 2 is
# broken (a unit boot-complete.target needs fails), so it is never
# blessed: it gets its two tries, then Chasm starts generation 1 again.
self:
{ lib, pkgs, ... }:
let
  secret = pkgs.writeText "chasm-secret" "not in the store's initrd\n";
  common = {
    imports = [ self.nixosModules.chasm ];
    virtualisation.useBootLoader = true;
    virtualisation.useEFIBoot = true;
    boot.loader.chasm.enable = true;
    boot.loader.chasm.bootCounting = {
      enable = true;
      tries = 2;
    };
    boot.loader.efi.canTouchEfiVariables = true;
    boot.loader.timeout = 1;
    # Under /run, the initrd's copy is what the system sees.
    boot.initrd.secrets."/run/chasm-secret" = secret;
  };
in
{
  name = "chasm-assessment";

  nodes.machine =
    { nodes, ... }:
    {
      imports = [ common ];
      system.extraDependencies = [ nodes.broken.system.build.toplevel ];
    };

  nodes.broken = {
    imports = [ common ];
    environment.etc."chasm-broken".text = "broken\n";
    systemd.services.never-healthy = {
      wantedBy = [ "boot-complete.target" ];
      requiredBy = [ "boot-complete.target" ];
      before = [ "boot-complete.target" ];
      serviceConfig.Type = "oneshot";
      script = "exit 1";
    };
  };

  testScript =
    { nodes, ... }:
    let
      broken = nodes.broken.system.build.toplevel;
    in
    ''
      def entries():
          return machine.succeed("ls /boot/loader/entries").split()

      def boot():
          machine.shutdown()
          machine.start()
          machine.wait_for_unit("multi-user.target")

      machine.start(allow_reboot=True)
      machine.wait_for_unit("multi-user.target")

      with subtest("a good generation is blessed: its counter is gone"):
          machine.wait_for_unit("systemd-bless-boot.service")
          assert "nixos-generation-1.conf" in entries(), entries()

      with subtest("the initrd carried the secret"):
          machine.succeed("cmp ${secret} /run/chasm-secret")
          cmdline = machine.succeed("cat /proc/cmdline")
          assert "-initrd.efi" in cmdline, cmdline

      with subtest("a new generation gets a counter"):
          machine.succeed("nix-env -p /nix/var/nix/profiles/system --set ${broken}")
          machine.succeed("${broken}/bin/switch-to-configuration boot")
          assert "nixos-generation-2+2.conf" in entries(), entries()

      with subtest("each start of the broken generation counts a try"):
          boot()
          machine.succeed("test -e /etc/chasm-broken")
          assert "nixos-generation-2+1-1.conf" in entries(), entries()

      with subtest("a switch keeps the count"):
          machine.succeed("${broken}/bin/switch-to-configuration boot")
          assert "nixos-generation-2+1-1.conf" in entries(), entries()

      with subtest("with no tries left, the generation before it starts"):
          boot()
          machine.succeed("test -e /etc/chasm-broken")
          assert "nixos-generation-2+0-2.conf" in entries(), entries()
          boot()
          machine.fail("test -e /etc/chasm-broken")
          machine.succeed("bootctl status 2>&1 | grep -q 'nixos-generation-1.conf'")
    '';
}
