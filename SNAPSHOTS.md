# Booting btrfs snapshots from Chasm (design)

A Chasm extension: an OS entry's submenu lists its snapper snapshots, and
picking one boots that snapshot with a writable overlay in RAM. Built for
an Arch-based system (CachyOS) that boots signed unified kernel images
(UKIs) under Secure Boot from manual `menuentry` stanzas; nothing in it is
tied to one machine.

## The constraints

- **A signed UKI's command line can't be changed.** When Secure Boot is
  on and a UKI has a `.cmdline` section, systemd-stub ignores any command
  line the boot manager passes. So Chasm can't boot a snapshot by adding
  `rootflags=subvol=...`.
- **A snapshot only boots with the kernel it was taken with.** Its
  `/usr/lib/modules` (and, with NVIDIA, its userspace driver) match that
  kernel only.
- **Snapper snapshots are read-only**, and a desktop doesn't start on a
  read-only root.
- **The root may be encrypted**, so Chasm can't read the btrfs volume
  itself.

## The design

Three parts: an OS-side tool that keeps the ESP in step with snapper,
Chasm, and an initramfs part.

### 1. `chasm-snapshots sync` (OS side)

A Rust command, run by a snapper plugin (after a snapshot is created or
deleted) and by a pacman hook (after a kernel or UKI changes). It:

- **Keeps one UKI per kernel version a snapshot needs**: when a snapshot's
  kernel version (from `/usr/lib/modules/*/pkgbase` in the snapshot) has
  no kept UKI yet and the installed UKI is that version, it copies the
  signed UKI to `EFI/Linux/chasm-kept/<kver>.efi`. Copies are shared by
  every snapshot with that kernel and removed when no snapshot needs them.
  A snapshot whose kernel has no kept UKI (taken before this was set up)
  isn't listed.
- **Writes one Boot Loader Specification entry per bootable snapshot**,
  `loader/entries/chasm-snapshot-<config>-<number>.conf`:

  ```
  title CachyOS
  version Snapshot 42, 2026-12-15 10:02, pre pacman -Syu
  sort-key cachyos
  efi /EFI/Linux/chasm-kept/6.18.2-2-cachyos.efi
  chasm-root-subvol @/.snapshots/42/snapshot
  ```

  and removes entries for deleted snapshots. Every write is atomic.

### 2. Chasm

- **`snapshots <sort-key>`** inside a `menuentry` attaches the BLS
  entries with that sort key and a `chasm-root-subvol` line to that
  entry's submenu, newest first. They are read from the entry's volume
  whatever `scanfor` says. Elsewhere, entries with `chasm-root-subvol`
  are never shown as entries of their own.
- **Starting a snapshot entry** sets the volatile variable
  `ChasmRootSubvol` (Chasm's vendor GUID, boot-service and runtime access,
  **not** non-volatile) to the subvolume, measures the value into PCR 12
  (where systemd-stub measures command-line additions), then starts the
  kept UKI. Starting anything else deletes the variable.

### 3. The initramfs (dracut module and systemd generator)

`chasm-snapshots generator`, installed in the initramfs by a dracut
module, runs as a systemd generator. If `ChasmRootSubvol` exists **and is
volatile**, it replaces `sysroot.mount` with:

1. the snapshot subvolume mounted read-only at `/run/chasm/lower`;
2. a tmpfs at `/run/chasm/upper`;
3. an overlay of the two at `/sysroot`.

Without the variable it does nothing, so normal boots are unchanged.

**Why the variable must be volatile:** firmware doesn't let the running OS
create volatile variables, only boot-time code. A volatile
`ChasmRootSubvol` was therefore set by Chasm on this boot, not left by an
earlier one or planted from the OS. EDK2 refuses it (checked in the NixOS
VM test: `Invalid argument`); each real machine's firmware needs the same
check before this is relied on.

Once booted, `snapper rollback` makes the snapshot permanent.

## Status

- [x] Chasm: `chasm-root-subvol`, `snapshots <sort-key>`, the volatile
      variable and the PCR 12 measurement (VM tests in
      `vm/tests/snapshots.rs`)
- [x] `chasm-snapshots sync` (kept UKIs, entries, ESP space guard), its
      snapper plugin and pacman hook (`chasm-snapshots/packaging/`); host tests
- [x] `chasm-snapshots generator` (installed as
      `chasm-snapshots-generator`) and its dracut module; host tests for
      the units
- [x] Packaging for Arch: `chasm-snapshots/packaging/arch/PKGBUILD`
      (`CHASM_REF=branch=dev makepkg -si` builds another branch); the
      snapper plugin is installed as `50-chasm-snapshots`, because snapper
      only runs plugins whose names start with digits
- [x] The generator in a real initramfs: `vm/arch/run.sh` builds the
      package on an Arch cloud image laid out like the CachyOS machines
      (root in `@`, `@snapshots`, a dracut + ukify UKI), takes a snapshot,
      boots it from Chasm's submenu onto a writable overlay, then checks
      the next boot is the normal system
- [x] Installing it on the CachyOS machines (a laptop with Secure Boot on
      and a handheld PC); their menuentry gets `snapshots <sort_key>`
- [x] The firmware check on real hardware: the OS can't create a volatile
      variable (both machines refuse it with `Invalid argument`)
- [x] A snapshot booted on real hardware, from a one-shot
      `LoaderEntryOneShot`, onto a writable overlay; the next boot was the
      normal system. The handheld's Insyde firmware hides most EFI
      variables from efivarfs's listing, `ChasmRootSubvol` included, so the
      generator reads it by name (opening the missing file read-write asks
      the firmware); before that, the snapshot boot came up on the normal root
- [x] A kept UKI follows rebuilds of its kernel version: each sync copies
      the newest installed UKI of a needed kernel again when it differs from
      the kept copy (the initramfs module installed or upgraded, DKMS, ...).
      A UKI named as a fallback counts only when no other UKI has its
      kernel version: after a same-version rebuild it is the older build,
      and FAT's 2-second times can't tell the two apart
      A kernel whose UKI is gone keeps the copy it has: one kept before the
      package was installed has no generator, and its snapshots boot the
      normal root

## Tests

- Host tests: entry generation, kept-UKI bookkeeping, pruning, the
  generator's units (from a fake efivars directory).
- VM (harness): a snapshot entry under `snapshots`; starting it sets the
  variable (the payload prints it) and starting the main entry clears it.
- Arch VM (`vm/arch/run.sh`, by hand, not in CI: it downloads the Arch
  cloud image and packages and takes about ten minutes): the package,
  snapper plugin, dracut module and generator on a real Arch system,
  through a snapshot boot and back.
- Real hardware: booting a snapshot on the CachyOS machine.

## Not covered

- Snapshots of NixOS: generations already are its rollbacks.
- Kernels from snapshots taken before the tool was installed.
- Non-UKI setups (separate kernel and initrd): `rootflags=` would do there,
  and may be added later.
