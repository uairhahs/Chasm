# Chasm

**A personal fork of [RefindPlus](https://github.com/RefindPlusRepo/RefindPlus), built for my own
machines. Its changes were developed with AI assistance (Claude, Anthropic) and reviewed by me.**

- Not affiliated with, endorsed by or supported by the RefindPlus or rEFInd projects. Please don't
  report problems with Chasm builds to them.
- No support, no release schedule, no warranty (see the GPL). If you're not me, use upstream
  RefindPlus.
- Licence: GPL-3.0-or-later, as upstream (see `LICENSE.txt`, `COPYING.txt`). Upstream copyright
  notices are kept; changed files are listed below.

This branch holds two boot managers:

- **Chasm (Rust)**, in [`rust/`](rust/): a rewrite from scratch, covering only what my own setup uses.
  It is my default boot manager. See [Chasm (Rust)](#chasm-rust) below.
- **Chasm (C)**: RefindPlus plus the small changes listed under [Changes from upstream](#changes-from-upstream),
  kept as the reference the Rust version is tested against and as a fallback boot entry.

## Versioning

The C sources are upstream's release tag plus the changes below. Versions are the upstream version
plus `-chasmN`, e.g. `0.14.2.AF-chasm1`, shown on the About screen and in the SBAT
`refindplus.chasm` entry.

## Changes from upstream

### Menu timeout ignores idle pointer reports (`Main/pointer.c`, `Main/menu.c`)

With `enable_mouse`, the menu treats every successful pointer `GetState` as user input and cancels
the timeout, and a pointer wait event stops the countdown. Some firmware drivers (EDK2's
UsbMouseDxe flags every HID report as a change) and wireless receivers return reports with no
movement, so the menu never autoboots while such a device is attached. The same logic is in
rEFInd's `menu.c` and `pointer.c`.

- `pdUpdateState()` returns `EFI_NOT_READY` for reports with no movement and no button change
  (relative pointers), or the same position and buttons as the last report (absolute pointers).
- In the countdown loop, a pointer wake-up counts as 0.1 s (after a 0.1 s pause) instead of
  stopping the countdown. Real movement still cancels the timeout, as before.

### Identification (`include/version.h`, `Main/main.c`)

Version suffix `-chasm1`; upstream's placeholder SBAT user entry is filled in as `refindplus.chasm`.

## Building

Actions → "Build Artefacts" (upstream's workflow, macOS runner), `commit_id` = the `chasm` commit
to build, signing off. Binaries are signed locally with my own Secure Boot keys.

### Build workflow on a fork (`.github/workflows/build_artefacts.yml`)

The commit-to-branch lookup took `origin/HEAD -> origin/chasm` as a branch name when the fork's
default branch contains the commit; the alias line is now skipped.

## Chasm (Rust)

A UEFI boot manager in Rust (`rust/`), written test-first with AI assistance. It is a drop-in for
the subset of RefindPlus I use: put `chasm_x64.efi` next to RefindPlus in `EFI/refind/` and it
reads the same `config.conf` (and `include`s), theme, `drivers_x64` and `vars/PreviousBoot`, so the
two can be switched freely. It is not a general replacement for RefindPlus.

**Supported:** manual `menuentry` stanzas (`loader`, `icon`, `volume` by partition GUID, label or
name, `ostype`) and their `submenuentry` blocks (own `loader`, `initrd`, `options`, `add_options`,
`volume`; opened with Tab, `+`, Insert or F2, as in RefindPlus); `timeout` and `default_selection` (including `+` for the last booted entry); the
graphical menu with banner, selection images, PNG font and icons; `showtools` (shell, gdisk,
memtest, reboot, shutdown, firmware, exit); keyboard, mouse (`enable_mouse`, `mouse_size`,
`mouse_speed`) and touch (`enable_touch`); `resolution`; Secure Boot (firmware verifies whatever
Chasm loads). **Not supported:** auto-scanning, Mac and legacy BIOS support, filesystem drivers,
the config editor, and anything else not listed.

**Behaviour that differs from RefindPlus:**

- The countdown is only stopped by real input. Pointer reports with no movement or button change
  are ignored, and pointer input in the menu's first 300 ms is ignored (some firmware mouse drivers
  hand over a stale click as the menu opens).
- Choosing an entry shows a start screen (the entry's icon, centred, and "Starting <title>"),
  then fades to black before the loader starts, so no menu is left in display memory for the OS
  to flash.
- Only what changed is redrawn (selection, countdown, pointer), and theme images are scaled once.
- No text is printed over the menu; firmware consoles may draw it over the graphics. Instead,
  `chasm.log` is written next to Chasm before each start: graphics outputs and modes, screen
  updates, pointer reports per poll, special keys, what stopped the countdown, screenshots.
- F10 saves a screenshot read back from the screen as `screenshot_NNN.bmp` next to Chasm; a camera
  icon shows in the top-right corner for 1.5 s.
- Tools whose program isn't installed are hidden.
- `volume UUID <guid>` matches the GUID (RefindPlus reads the word `UUID` and falls back to its own
  volume). See `rust/PLAN.md` for other RefindPlus behaviour found while porting.

**Layout:** `rust/chasm-core` (`no_std`, all the logic, host-tested), `rust/chasm` (the
`x86_64-unknown-uefi` binary, no `unsafe`), `rust/payload` (test loaders), `rust/vm` (QEMU + OVMF
test harness). Plan, test seams and status: [`rust/PLAN.md`](rust/PLAN.md).

**Build:**

```sh
cd rust
cargo build --release --target x86_64-unknown-uefi -p chasm
# target/x86_64-unknown-uefi/release/chasm.efi
```

`rust-toolchain.toml` pins the toolchain and target, so `rustup` installs both.

**Test:** `cargo test` in `rust/` runs the host tests and the VM tests. The VM tests need QEMU with
OVMF, mtools and `nix-build` (to build EDK2's USB mouse driver, which OVMF doesn't ship). Parity
tests run the same scenarios on stock RefindPlus and Chasm (C) when `CHASM_STOCK_EFI` and
`CHASM_C_EFI` point at those binaries, and skip otherwise. Lints: `cargo clippy` (pedantic) for the
host crates and for `--target x86_64-unknown-uefi`.

**Install:** copy `chasm.efi` to `EFI/refind/chasm_x64.efi`, sign it with your Secure Boot keys
(e.g. `sbctl sign -s`), and add a firmware boot entry for it (e.g. `efibootmgr --create`), keeping
RefindPlus as a fallback entry.

## NixOS

The flake in this repo builds Chasm (Rust) and provides a NixOS module,
`boot.loader.chasm`, that makes Chasm a NixOS machine's boot manager in place
of systemd-boot:

```nix
{
  inputs.chasm.url = "github:uairhahs/chasm";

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
`showtools shell` at `EFI/tools/shellx64.efi`), `extraConfig`, and `bios`
(below).

**Machines with only a legacy BIOS** (a VPS, an old PC):
`boot.loader.chasm.bios = { enable = true; device = "/dev/vda"; }` installs
Chasm's boot code as GRUB lays out its own. Stage 1 (`rust/bios/stage1.nasm`)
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

Not yet: Secure Boot signing, initrd secrets (`boot.initrd.secrets`),
boot counting.

`nix flake check` runs two NixOS VM tests: a UEFI machine built with the
module boots through Chasm, and a BIOS machine moves from GRUB to Chasm and
boots through stage 1, OpenDuet and Chasm.
