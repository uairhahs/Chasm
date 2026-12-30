# chasm-setup on a desktop, as an ordinary user and with the keyboard: it
# shows this PC, plans, gets its rights through pkexec and installs Chasm,
# which then starts the system.
self:
{ pkgs, ... }:
let
  inherit (self.packages.${pkgs.stdenv.hostPlatform.system}) chasm chasm-setup;
in
{
  name = "chasm-setup-app";

  nodes.machine =
    { pkgs, ... }:
    {
      virtualisation.useBootLoader = true;
      virtualisation.useEFIBoot = true;
      virtualisation.memorySize = 2048;
      virtualisation.cores = 4;
      boot.loader.systemd-boot.enable = true;
      boot.loader.efi.canTouchEfiVariables = true;
      boot.loader.timeout = 1;
      users.users.alice.isNormalUser = true;
      services.xserver.enable = true;
      services.xserver.windowManager.icewm.enable = true;
      services.displayManager.defaultSession = "none+icewm";
      services.displayManager.autoLogin = {
        enable = true;
        user = "alice";
      };
      # Drawn without a graphics card (Mesa's software Vulkan).
      hardware.graphics.enable = true;
      # Stands in for typing the password.
      security.polkit.enable = true;
      security.polkit.enablePkexecWrapper = true;
      security.polkit.extraConfig = ''
        polkit.addRule(function(action, subject) {
          if (action.id == "org.freedesktop.policykit.exec" && subject.user == "alice")
            return polkit.Result.YES;
        });
      '';
      environment.etc."chasm-build.efi".source = "${chasm}/share/chasm/chasm_x64.efi";
      environment.systemPackages = [
        chasm-setup
        pkgs.efibootmgr
        pkgs.xdotool
      ];
    };

  testScript = ''
    machine.start()
    machine.wait_for_unit("multi-user.target")
    machine.wait_for_x()
    machine.wait_for_unit("user@1000.service")
    machine.succeed("rm /etc/NIXOS")
    machine.succeed(
        "su - alice -c 'XDG_RUNTIME_DIR=/run/user/$(id -u) systemd-run --user --setenv=DISPLAY=:0 --setenv=PATH=/run/wrappers/bin:/run/current-system/sw/bin --unit=setup chasm-setup'"
    )
    window = "su - alice -c 'DISPLAY=:0 xdotool search --onlyvisible --name \"Chasm setup\"'"
    machine.wait_until_succeeds(window, timeout=40)
    machine.sleep(4)
    machine.screenshot("overview")
    machine.succeed("pgrep -u root chasm-install")

    with subtest("nothing changes before the plan is accepted"):
        # Past "Choose a file" to Install.
        machine.send_key("tab")
        machine.send_key("tab")
        machine.send_key("ret")
        machine.sleep(2)
        machine.screenshot("plan")
        machine.fail("test -e /boot/EFI/chasm")

    with subtest("it installs"):
        machine.send_key("tab")
        machine.send_key("ret")
        machine.wait_until_succeeds("efibootmgr | grep Chasm", timeout=20)
        machine.sleep(2)
        machine.screenshot("done")
        machine.succeed("cmp /etc/chasm-build.efi /boot/EFI/chasm/chasm_x64.efi")

    with subtest("closing the window ends the helper"):
        machine.succeed("su - alice -c 'XDG_RUNTIME_DIR=/run/user/$(id -u) systemctl --user stop setup'")
        machine.wait_until_fails("pgrep chasm-install", timeout=10)

    with subtest("the firmware starts Chasm, and Chasm this system"):
        machine.shutdown()
        machine.start()
        machine.wait_for_unit("multi-user.target")
        machine.succeed("bootctl status 2>&1 | grep -q 'Product: Chasm'")
  '';
}
