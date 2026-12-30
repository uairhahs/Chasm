<!-- markdownlint-disable-file MD033 MD041 -->
<!-- Centred images and shields need inline HTML; the banner is the heading. -->

<p align="center">
  <img src="docs/assets/banner.svg" alt="Chasm: a fast, memory-safe boot manager for UEFI PCs" width="100%">
</p>

<p align="center">
  <a href="https://github.com/uairhahs/chasm/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/uairhahs/chasm/ci.yml?branch=dev&amp;label=CI%20(dev)&amp;style=flat-square"></a>
  <a href="https://github.com/uairhahs/chasm/tags"><img alt="Version 0.3.1" src="https://img.shields.io/badge/version-0.3.1-A88BFA?style=flat-square"></a>
  <a href="https://www.rust-lang.org"><img alt="Rust 2024 edition" src="https://img.shields.io/badge/rust-2024%20edition-2A2433?style=flat-square&amp;logo=rust&amp;logoColor=white"></a>
  <a href="#layout"><img alt="chasm-core: unsafe forbidden" src="https://img.shields.io/badge/chasm--core-unsafe%20forbidden-2A2433?style=flat-square"></a>
  <a href="#nixos"><img alt="Secure Boot through shim" src="https://img.shields.io/badge/Secure%20Boot-shim%20%2B%20MOK-7C5CF0?style=flat-square"></a>
  <a href="#what-it-does"><img alt="x86_64 UEFI and BIOS" src="https://img.shields.io/badge/x86__64-UEFI%20%7C%20BIOS-7C5CF0?style=flat-square"></a>
  <a href="COMPATIBILITY.md"><img alt="Reads rEFInd and RefindPlus configs" src="https://img.shields.io/badge/reads-rEFInd%20%7C%20RefindPlus%20configs-2A2433?style=flat-square"></a>
  <a href="#btrfs-snapshots"><img alt="btrfs snapshots: Arch package" src="https://img.shields.io/badge/btrfs%20snapshots-Arch%20package-1793D1?style=flat-square&amp;logo=archlinux&amp;logoColor=white"></a>
  <a href="#nixos"><img alt="NixOS module" src="https://img.shields.io/badge/NixOS-module-5277C3?style=flat-square&amp;logo=nixos&amp;logoColor=white"></a>
  <a href="LICENSE.txt"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-8F86A0?style=flat-square"></a>
  <a href="https://github.com/uairhahs/chasm/commits/dev"><img alt="Last commit" src="https://img.shields.io/github/last-commit/uairhahs/chasm/dev?style=flat-square&amp;color=8F86A0"></a>
</p>

<p align="center">
  <a href="#what-it-does">What it does</a> ·
  <a href="#build">Build</a> ·
  <a href="#install">Install</a> ·
  <a href="#nixos">NixOS</a> ·
  <a href="#btrfs-snapshots">Snapshots</a> ·
  <a href="COMPATIBILITY.md">Compatibility</a> ·
  <a href="FORK.md">Why the fork</a> ·
  <a href="CREDITS.md">Credits</a>
</p>

**A fast, memory-safe boot manager for UEFI PCs that reads rEFInd and RefindPlus configs and
themes.**

Chasm is a graphical boot manager for x86_64 UEFI PCs, written in Rust. All of its logic (config,
scanning, menu, drawing) lives in a crate that forbids `unsafe` code and is tested on the host; the
UEFI program around it uses `unsafe` only for a few firmware calls. It reads your existing rEFInd
or RefindPlus `config.conf` and theme, so switching to it is copying a few files. Beyond them, it
can start Windows so that the TPM sees a native boot, boot machines that only have a legacy BIOS,
and act as the boot loader of NixOS and other systems that use the Boot Loader Specification.

Chasm began as a fork of [RefindPlus](https://github.com/RefindPlusRepo/RefindPlus), itself a fork
of [rEFInd](https://www.rodsbooks.com/refind/). It is not affiliated with either project; please
don't report problems with Chasm to them.

- **Personal and AI-assisted.** Written test-first with AI assistance (Claude, Anthropic) and
  reviewed by its author, for the author's own machines. It has a shorter record on real hardware
  than upstream: no support, no warranty (see the GPL). If you need something proven,
  use rEFInd or RefindPlus.
- **Licence:** GPL-3.0-or-later (`LICENSE.txt`). Credits: [`CREDITS.md`](CREDITS.md).
- **History:** the C fork of RefindPlus (RefindPlus plus a menu-timeout fix) ends at the tag
  `c-chasm-final`. [`FORK.md`](FORK.md) explains the split.

<p align="center">
  <img src="docs/assets/screenshots/menu.png" alt="Chasm's menu in its built-in theme: Linux, Windows and an unknown loader, the tools row (About, Restart, Shutdown, Exit) and the selected entry's title" width="49%">
  <img src="docs/assets/screenshots/about.png" alt="Chasm's About screen: the emblem, version, credits, licence, firmware and screen size" width="49%">
</p>
<p align="center"><sub>The built-in theme and the About screen, captured in the QEMU test VM at 1920 x 1080.</sub></p>

## What it does

- **Menu:** manual `menuentry` stanzas with `submenuentry` blocks, scanned loaders (Windows, UKIs,
  Linux kernels with their initrds, other EFI programs), Boot Loader Specification entries, the
  tools row (shell, gdisk, memtest, reboot, shutdown, firmware, about, exit), `timeout` and
  `default_selection` (including `+` for the last booted entry), keyboard, mouse and touch.
- **Looks:** rEFInd/RefindPlus themes: banner, selection images, PNG font, icons, HiDPI scaling.
  Whatever a theme leaves out (or everything, with no theme at all) comes from Chasm's built-in
  theme: its own icons, selection, pointer and a proportional font (Saira), and, when the config
  sets neither a banner nor `screen_rgb`, Chasm's banner: the canyon's terraces, a violet glow and
  the emblem and wordmark above the entries.
- **About screen:** the `about` tool (or `A`) shows Chasm's emblem, version, credits, licence,
  and the firmware and screen it is running on; any key or click goes back.
- **Make Chasm the default:** the `make_default` tool puts Chasm first in the firmware's boot
  order from inside UEFI, for firmware that hides its boot entries from the OS. Other entries
  keep their order as the fallback; none is deleted.
- **Windows:** started through the firmware (`BootNext`), so the TPM measurements match a native
  boot and BitLocker and attestation see no extra boot application.
- **Legacy BIOS machines:** its own stage 1 in the MBR and OpenDuet as stage 2 (see NixOS below).
- **NixOS and systemd:** a NixOS module, systemd's Boot Loader Interface (`bootctl`,
  `systemctl reboot --boot-loader-entry=`, and `systemd-analyze` showing firmware and loader
  time), and automatic boot assessment: an entry with a boot counter (`+3`) that never comes up
  healthy is passed over for the one before it.
- **Recovers from a bad start:** if Chasm hangs or panics while it starts, the machine resets and
  the next start leaves out what it stopped in: the one driver, the theme or the pointers. After
  trouble with the screen it draws a plain graphical menu, and if that fails as well, a text one.
  When nothing is left to leave out, the firmware's next boot option takes over. `chasm.log` says
  where it stopped.
- **Copes with bad firmware:** VM tests make the firmware fail on purpose (screens that reject or
  hang on images, full or read-only variable storage, short disk reads and more), and the default
  entry still has to start. With several screens, the menu is on all of them.
- **Btrfs snapshots:** an entry's submenu can list its snapper snapshots; picking one boots it
  on a writable overlay in RAM, even from a signed UKI (see [below](#btrfs-snapshots)).
- **Every rEFInd/RefindPlus token is accepted**, and every alias (`don't_scan_dirs`,
  `text_renderer`, ...) works like its main name. What Chasm doesn't do is written to `chasm.log`
  and never stops the menu or a boot. [`COMPATIBILITY.md`](COMPATIBILITY.md) lists what is done,
  what isn't, and where Chasm differs on purpose.

**Behaviour that differs from RefindPlus:**

- The countdown is only stopped by real input. Pointer reports with no movement or button change
  are ignored, and pointer input in the menu's first 300 ms is ignored (some firmware mouse drivers
  hand over a stale click as the menu opens). This is the bug Chasm was started to fix.
- Choosing an entry shows a start screen (the entry's icon, centred, and "Starting <title>"),
  then fades to black before the loader starts, so no menu is left in display memory for the OS
  to flash.
- Only what changed is redrawn (selection, countdown, pointer), and theme images are scaled once.
- No text is printed over the menu; firmware consoles may draw it over the graphics. Instead,
  `chasm.log` is written next to Chasm before each start: graphics outputs and modes, screen
  updates, pointer reports per poll, special keys, what stopped the countdown, screenshots.
- F10 saves a screenshot read back from the screen as a PNG, `screenshot_NNN.png`, next to Chasm
  (about 200 KB for a 3200x2000 menu, where rEFInd's BMPs take 19 MB); a camera icon shows in the
  top-right corner for 1.5 s.
- Tools whose program isn't installed are hidden.
- `volume UUID <guid>` matches the GUID (RefindPlus reads the word `UUID` and falls back to its own
  volume). See [`COMPATIBILITY.md`](COMPATIBILITY.md) and [`PLAN.md`](PLAN.md) for the rest.

## Layout

`chasm-core` (`no_std`, all the logic, host-tested, `#![forbid(unsafe_code)]`; its `builtin/`
folder holds the built-in theme's SVG sources, the PNGs compiled in and `render.sh`), `chasm` (the
`x86_64-unknown-uefi` program), `chasm-snapshots` (btrfs snapshot boots, [`SNAPSHOTS.md`](SNAPSHOTS.md)),
`chasm-install` (installs Chasm on a PC's ESP, from Linux or Windows), `chasm-flash` (its window,
made with GPUI),
`bios` (stage 1 for legacy BIOS machines), `payload` (test loaders), `vm` (QEMU + OVMF test
harness), `nix` (package, NixOS module and tests). Plan, test seams and status: [`PLAN.md`](PLAN.md).

## Build

```sh
cargo build --release --target x86_64-unknown-uefi -p chasm
# target/x86_64-unknown-uefi/release/chasm.efi
```

`rust-toolchain.toml` pins the toolchain and target, so `rustup` installs both. With Nix:
`nix build .#chasm`.

## Test

`cargo test` runs the host tests and the VM tests. The VM tests need QEMU with OVMF, mtools,
`uv` (the firmware-variable tests run virt-firmware through `uvx`), `sbsign` and `openssl` (the
Secure Boot tests), and `nix-build`, which builds EDK2's USB mouse driver (OVMF doesn't ship one), a software TPM and the
BIOS boot code, and fetches the pinned RefindPlus release the differential tests compare Chasm
with. CI runs them with the flake's pinned QEMU (`vm-qemu`, 9.2; 11.1 stalls the measured-boot
test under load):

```sh
nix shell .#vm-qemu nixpkgs#mtools nixpkgs#uv nixpkgs#sbsigntool -c cargo test -p chasm-vm
```

`nix flake check` adds the NixOS VM tests. `vm/arch/run.sh` (by hand; it downloads the Arch
cloud image and takes about ten minutes) tests snapshot boots end to end on a real Arch system.

Lints: `cargo clippy` (pedantic, `-D warnings`) with `--all-targets` for the host crates, and with
`--target x86_64-unknown-uefi` for `chasm` and `chasm-payload`.

## Branches

Pull requests go to `dev`, the default branch. `main` takes changes only by merging `dev` into it,
so `main` is what has been tried; follow `main` to install, `dev` for the latest.

A version's tag (`v1.2.3`, on `main`) makes `.github/workflows/release.yml` build the downloads and
draft a release with them; check it on the Releases page and publish it there.

## Try it from a USB stick

This starts Chasm without installing it. It lists what is on the computer's disks and waits.

1. `nix build github:uairhahs/chasm#usb-image` makes `result/chasm-usb.img`.
2. Write it to a stick, which erases the stick: `sudo dd if=result/chasm-usb.img of=/dev/sdX bs=4M
conv=fsync`, with your stick's name for `sdX`.
3. Start the computer from the stick. The image isn't signed, so Secure Boot has to be off. **If
   Windows uses BitLocker, have its recovery key ready:** it may ask for it once Secure Boot changes.

Starting something from the menu writes `EFI/BOOT/chasm.log` on the stick. It says which firmware and
machine it ran on, how long each stage took and what went wrong, without serial numbers.

## Install

The [Releases page](https://github.com/uairhahs/chasm/releases) has Chasm, the installer for Windows
and Linux, and the USB image, ready to download. The commands below build them instead.

Chasm lives in its own folder, `EFI\chasm\`, with its own `config.conf` (same name and format as
rEFInd's and RefindPlus's). Coming from either: copy your `config.conf` and theme into
`EFI\chasm\` and fix any absolute `/EFI/refind/...` paths in it.

`chasm-install` does this from the running Linux or Windows (as root or administrator):

```sh
cargo build --release -p chasm-install
chasm-install status
chasm-install install --dry-run chasm.efi   # shows each step, changes nothing
chasm-install install chasm.efi             # installs, or updates and keeps the earlier build
chasm-install rollback                      # puts the earlier build back
chasm-install uninstall
```

A first install puts Chasm first in the boot order and keeps every other entry; an update changes
only the program. With Secure Boot on, it warns about a build that the PC's firmware won't start.
`--key db.key` signs the build with your own key first, on Windows too (`--cert db.pem` if the
certificate isn't next to it); the firmware has to trust that key already. It leaves NixOS to the module below, and doesn't replace a Chasm that `sbctl`
signs from its own copy.

`chasm-flash` does the same in a window, and shows each step before you agree to it. On Windows it
is one portable program: copy it anywhere and start it, and it asks for administrator rights. It
installs the Chasm built into it, or a `chasm.efi` next to it (your own signed one, for Secure Boot),
or any you choose. If that version is already installed, it offers to re-flash it. "Choose a key" signs
the build as `--key` does:

```sh
cargo build --release --target x86_64-unknown-uefi -p chasm
CHASM_EFI=$PWD/target/x86_64-unknown-uefi/release/chasm.efi \
  cargo build --release --manifest-path chasm-flash/Cargo.toml
```

On Linux, `nix build .#chasm-flash` builds it with `chasm-install`, which it starts through `pkexec`.

By hand:

1. Copy `chasm.efi` to `EFI/chasm/chasm_x64.efi` on the ESP.
2. Sign it with your Secure Boot keys if Secure Boot is on (e.g. `sbctl sign -s`).
3. Add a firmware boot entry for it (e.g. `efibootmgr --create --label Chasm --loader
'\EFI\chasm\chasm_x64.efi' ...`), keeping your previous boot manager as a fallback entry.

On NixOS the module does all of this (below).

## NixOS

The flake in this repo builds Chasm and provides a NixOS module,
`boot.loader.chasm`, that makes Chasm a NixOS machine's boot manager in place
of systemd-boot:

```nix
{
  inputs.chasm.url = "github:uairhahs/chasm/main";

  outputs = { nixpkgs, chasm, ... }: {
    nixosConfigurations.example = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        chasm.nixosModules.chasm
        {
          boot.loader.chasm.enable = true;
          boot.loader.efi.canTouchEfiVariables = true;
        }
      ];
    };
  };
}
```

On every switch the module copies Chasm to `EFI/chasm/` on the ESP, writes
its `config.conf`, and writes a Boot Loader Specification entry for each
generation and specialisation (`loader/entries/nixos-generation-N.conf`,
kernels and initrds in `EFI/nixos/`). Chasm shows them as one "NixOS" entry
with older generations in its submenu, and writes `loader/loader.conf`
naming the current generation as the default. Options:
`configurationLimit`, `installAsRemovable`, `defaultSelection`, `theme`,
`extraFiles` (files to copy to the ESP, such as a UEFI shell for
`showtools shell` at `EFI/tools/shellx64.efi`), `extraConfig`,
`keepFirst`, `bootCounting`, `secureBoot` and `bios` (all below).

The first install puts Chasm's firmware entry at the front of BootOrder,
but later installs leave the order alone. If the firmware or another boot
loader's installer then moves a different entry ahead, the machine keeps
booting that one. `keepFirst = true` moves Chasm back to the front on
every switch. Leave it off on firmware that cannot start Chasm, or every
boot will fail.

**Machines with only a legacy BIOS** (a VPS, an old PC):
`boot.loader.chasm.bios = { enable = true; device = "/dev/vda"; }` installs
Chasm's boot code as GRUB lays out its own. Stage 1 (`bios/stage1.nasm`)
replaces the first 440 bytes of the disk's MBR; the partition table stays.
Stage 2 is OpenDuet, OpenCore's small UEFI environment (BSD-3-Clause,
prebuilt from OpenCore's release). It goes as raw sectors in the BIOS boot
partition on a GPT disk, or the gap before the first partition on an MBR
disk: where GRUB keeps its `core.img`. OpenDuet reads the ESP (any FAT) and
starts Chasm, installed there as `EFI/OC/OpenCore.efi`. The kernel then
sees OpenDuet's UEFI, so `/sys/firmware/efi` exists. Moving a machine from
GRUB is one switch: Chasm's install overwrites GRUB's two stages.

Chasm speaks systemd's Boot Loader Interface, so the usual tools work
with it: `bootctl status` and `bootctl list` show Chasm and its entries,
`bootctl set-default` and `bootctl set-oneshot` pick what starts next,
and so does `systemctl reboot --boot-loader-entry=`. An older generation
chosen that way starts from the NixOS entry itself.

`boot.loader.chasm.bootCounting.enable` turns on systemd's
[automatic boot assessment](https://systemd.io/AUTOMATIC_BOOT_ASSESSMENT/):
a new generation gets `tries` starts (default 3) to reach
`boot-complete.target`, after which `systemd-bless-boot` marks it good. Each
start counts a try in the entry's file name (`+2-1`). A generation that runs
out of tries is passed over, and Chasm starts the newest one that still has
some. `boot.initrd.secrets` work too: each generation's initrd on the ESP
gets its secrets appended at every switch.

**Secure Boot** works as it does on Fedora and Ubuntu, through shim:
`boot.loader.chasm.secureBoot.enable = true`. The firmware starts
Fedora's shim, which Microsoft signed, so firmware with the usual keys
accepts it. shim starts Chasm, and shim checks Chasm and every kernel
against the Machine Owner Keys (MOKs) enrolled in it. On the first install
the module makes the machine's MOK in `/var/lib/chasm/mok` (`keyDir`) and
signs Chasm and the kernels with it at every switch. Enroll it once,
before turning Secure Boot on in the firmware:

```sh
sudo mokutil --import /var/lib/chasm/mok/mok.der   # asks for a one-time password
reboot                                             # MokManager: Enroll MOK, then that password
```

As with GRUB under shim, initrds and kernel command lines aren't checked.
Keep `keyDir` (back it up): with a new key, every signed file changes.
Chasm carries an SBAT section, which shim requires of what it starts.

`nix flake check` runs five NixOS VM tests: a UEFI machine built with the
module boots through Chasm; a machine with two generations rolls back to
the older one from Chasm's submenu; a BIOS machine moves from GRUB to Chasm and
boots through stage 1, OpenDuet and Chasm; a machine with boot counting
and an initrd secret rolls back from a generation that never comes up
healthy; and a machine with Microsoft's keys boots with Secure Boot on
through Fedora's shim and Chasm, and refuses a kernel that isn't signed.

## Btrfs snapshots

On an Arch-based system with a btrfs root, snapper and unified kernel images, Chasm can boot a
snapper snapshot from the submenu of the system's entry. The snapshot comes up read-only under a
writable overlay in RAM, with the kernel it was taken with; `snapper rollback` then makes it
permanent. This works with signed UKIs under Secure Boot, whose command line can't be changed:
Chasm hands the snapshot over in a volatile EFI variable that only boot-time code can create.
[`SNAPSHOTS.md`](SNAPSHOTS.md) has the design.

The OS side is the `chasm-snapshots` package
([`chasm-snapshots/packaging/arch/PKGBUILD`](chasm-snapshots/packaging/arch/PKGBUILD)): a snapper
plugin and pacman hook keep one UKI per kernel a snapshot needs and a Boot Loader Specification
entry per snapshot on the ESP, and a dracut module mounts the snapshot in the initramfs.

```sh
cd chasm-snapshots/packaging/arch && makepkg -si   # CHASM_REF=branch=dev for the latest
sudoedit /etc/chasm-snapshots.conf                 # ESP, snapshot subvolume, title, sort key
```

Then add `snapshots <sort_key>` to the system's `menuentry` in Chasm's `config.conf`, and rebuild
the UKI so dracut picks up the module. Tested end to end in an Arch VM; not yet on real hardware.
