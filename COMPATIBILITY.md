# Chasm and rEFInd/RefindPlus configs

Chasm reads rEFInd and RefindPlus configs and themes. This file says how far
that goes.

## The promise

- **A rEFInd or RefindPlus `config.conf` and theme always load.** Every
  RefindPlus config token is accepted (`chasm-core/tests/tokens.rs` checks
  them all against RefindPlus's own parser's list). A token Chasm doesn't act
  on is written to `chasm.log`, as unknown, not yet done, no effect on a PC,
  or in the wrong place, and never stops the menu or a boot.
- **Behaviour that differs on purpose is listed**, with the reason: below,
  marked **Difference**, and in `README.md`.
- **Differential VM tests** guard what can be seen from outside: the same
  ESP, config and input go to stock RefindPlus (the pinned v0.14.2.AF release,
  `vm/refindplus.nix`) and to Chasm, and the tests compare what each one
  boots, stores in `PreviousBoot` or does with the countdown
  (`vm/tests/parity.rs`).

## Scope

- x86_64 UEFI PCs, which the VM (QEMU + OVMF) can test. Two groups of tokens
  are accepted but have no effect, because there is no hardware to test them
  on and they would be untested code:
  - **Mac-only:** listed under "Accepted, no effect" below.
  - **Legacy BIOS (CSM) booting** of other systems: `scanfor
hdbios,biosexternal,cd`, `uefi_deep_legacy_scan`, `disable_legacy_sync`.
    (Chasm itself runs on BIOS machines: see "Machines with only a legacy
    BIOS" below.)
- Filesystem drivers (ext4, btrfs, ...), `gptsync` and the MOK tools stay
  separate EFI programs, as with RefindPlus; Chasm loads and starts them, it
  doesn't reimplement them.

## Not a to-do list

Chasm started by aiming at everything RefindPlus does. Since the hard fork
(`FORK.md`) it no longer chases that: the open items below are a record of
what Chasm doesn't do. One gets done when someone needs it, test first, with
a VM test for anything visible from outside.

## What Chasm does

`[x]` done and tested, `[ ]` not done.

### Config

- [x] Tokenizer, quoting, `include`, `menuentry` stanzas, override order
- [x] Every token accepted; unknown, no-effect and not-yet tokens logged to
      `chasm.log` (the token list is read from `Main/config.c` by the tests)
- [ ] Defaults table matching RefindPlus for every token
- [x] `menuentry`: `options` and `initrd` passed to the loader exactly as
      RefindPlus does (VM parity test); `disabled` anywhere in a stanza drops it.
      RefindPlus reads one `initrd` per stanza (the last line wins), not several
- [x] `submenuentry` read with its own `loader`, `options`, `add_options`,
      `initrd`, `graphics`, `volume`. **Differs from RefindPlus on purpose:**
      RefindPlus copies the entry before storing its `options`, so a submenu
      loses them (the sample config's "fallback initramfs" entry would boot
      without `root=`); Chasm follows the docs and starts from the whole entry
- [ ] `graphics` read; its effect comes with `use_graphics_for` below
- [x] Token aliases (`renderer_text`/`text_renderer`, `don't_scan_*`,
      `disable_bootlogo*` for `disable_exitlogo*`, ...) work like their main
      name: the same settings, or the same log line where Chasm doesn't act
      on either (every group RefindPlus's parser compares in one condition,
      checked by `chasm-core/tests/tokens.rs`)

### Scanning (`scanfor`)

- [x] `manual`, `internal`, `external`, `optical` in the configured order
      (default `internal,external,optical,manual`), by each word's first
      letter; `hdbios`, `biosexternal`, `cd` have no effect on a PC
- [ ] `netboot`, `firmware` sources (reported as not supported yet)
- [x] Disk kinds as RefindPlus `ScanVolume`: external for USB, 1394, USB
      class and Fibre Channel nodes; optical for a CD-ROM node.
      **Difference:** 2048-byte blocks are not counted as optical (reading
      the block size would need a `BlockIO` open that can detach drivers)
- [x] Disks are connected before scanning, but only mass-storage and USB
      controllers. **Difference:** RefindPlus connects every controller;
      on the laptop that restarted the display and wiped the screen
- [x] Loader search as `ScanEfiFiles`: Windows (`bkpbootmgfw.efi` and
      `bootmgfw.efi`), volume root, `\EFI\Linux` UKIs (`.efi.signed` wins),
      each `\EFI\<dir>` but `tools` and `Linux`, then `\EFI\BOOT\bootx64.efi`
      only when nothing else was found or duplicates it; newest first in a
      directory; x64 PE images only; Chasm's own directory, memtest, shim,
      MOK, tool and other-architecture files skipped
- [x] Titles as `AddLoaderEntry` and `SetVol*` ("Load Instance: Windows
      (UEFI) from ...", "Instance: Linux via UKI - CachyOS", distribution
      guessed from the path)
- [x] A scanned Windows loader starts through `BootNext` like a stanza
- [x] `also_scan_dirs` (always scanned; RefindPlus skips them once it has
      found a loader on the volume). When nothing was found: `boot`,
      `@/boot`, `root/boot`, `@root/boot`. `dont_scan_dirs`,
      `dont_scan_files` (`+` adds to the list), `dont_scan_volumes`
      (default `LRS_ESP`), `volume:` prefixes
- [ ] `enable_esp_filter`, `follow_symlinks`, `scan_delay`,
      `scan_driver_dirs`, Ventoy handling
- [ ] Scanned entries' volume when it has no GUID, label or partition
      name (skipped and logged for now)
- [x] Linux kernels without `.efi` (`scan_all_linux_kernels`, default on;
      `linux_prefixes` added to `vmlinuz`, `kernel`, `bzImage`), newest
      first; initrd matching as `FindInitrd` (same version, most shared
      characters after it, then shortest); options from
      `refind_linux.conf` (and its other names) with `%v`; its other lines
      as submenu entries; `fold_linux_kernels` (default on) puts older
      kernels in the newest one's submenu; distribution from
      `os-release` `ID`/`DISTRIB_ID`/`NAME`/`ID_LIKE`, else the path;
      MX Linux from `etc/mx-version`; the icons of the distributions in
      `ID_LIKE` stand in for a missing one
- [ ] `extra_kernel_version_strings`; options from `/etc/fstab` or the
      partition types when there is no `refind_linux.conf` (Chasm passes
      only `initrd=` then); `CapitalisedCase`'s special cases (Chasm
      capitalises each word); the first submenu row's
      `refind_linux.conf` title
- [ ] `support_gzipped_loaders`
- [ ] Firmware `Boot####` entries; `dont_scan_firmware`
- [ ] `windows_recovery_files`
- [x] Icons for scanned entries from the OS guess (`os_<distro>`,
      `os_linux`, `os_win11`/`os_win8`/`os_win`, `os_grub`, ...)
- [ ] Loader-named icon, directory icon, `.VolumeIcon`
      (`hidden_icons_*`), volume badges
- [ ] Rescan on Esc
- [ ] Btrfs snapshots as submenu items, `max_snapshots`

### Menu and input

- [x] Countdown, idle pointer reports, mouse, touch, arrows, Enter, F10
- [x] `default_selection` with `+` and names
- [ ] `default_selection` digits and time ranges (`1 Linux 3 Windows 08:00 18:00`)
- [x] `timeout 0`: no countdown
- [x] `timeout -1` (any negative value, RefindPlus's DirectBoot): start
      the default without drawing anything, so the firmware's screen stays
      up. A shortcut key held at start-up starts its item; any other key
      (Esc, Backspace, Space, arrows...) shows the menu with no countdown,
      as the sample config documents. Chasm watches for a held key for
      100 ms where RefindPlus reads the buffer once: firmware may clear it
      just before starting the boot manager (the VM's does), and a held key
      repeats only every 30 ms or so.
- [x] `shutdown_after_timeout`: the countdown reads "Shutdown in N
      Seconds" and powers off when it ends; Enter and clicks still start
- [x] Page Up/Down and Home/End as RefindPlus's `UpdateScroll` (a page
      is the whole entry row; Home and End reach across both rows)
- [x] Esc, Backspace and **Space** go back (close a submenu; on the main
      menu they only stop the countdown, as there is nothing to rescan).
      Chasm used to start the selection on Space; RefindPlus never did.
- [x] `\` takes a screenshot, like F10
- [x] Screenshots are PNGs, as RefindPlus saves them (rEFInd saves BMPs).
      Chasm names them `screenshot_NNN.png` from 001 and puts them next to
      itself, where RefindPlus writes `ScreenShot_NNN.png` from 000 to the
      root of its volume
- [x] Digits 1-9 start the first nine entries; `Z` starts Shutdown; `A` opens About
- [ ] Letters for entries past the ninth
- [x] Submenus on screen for `submenuentry` (Tab, `+`, Insert, F2): the
      entry with its default options, each submenu entry, then "Return to
      Main Menu", laid out as RefindPlus's `ComputeSubScreenWindowSize`;
      keys and pointer both work. Hints follow `hideui hints`.
- [ ] Boot-options line editor (Insert/F2 inside a submenu); the hint
      shown is RefindPlus's no-editor one
- [ ] The default row says "Load <title> with Default Options" for every
      entry; RefindPlus names some by OS ("Instance: Windows" and others)
- [ ] Hidden tags: Delete hides an entry, `hidden_tags` tool restores it
- [ ] `max_tags` scrolling rows
- [ ] `screensaver`
- [ ] `transient_boot`
- [x] About screen (`about` tool): Chasm's emblem, version, credits,
      licence, firmware and screen size; any key but F10, or a new click or
      touch, returns to the menu. Chasm's own text, not RefindPlus's.
- [ ] On-screen notices, `continue_on_warning`
- [ ] `mitigate_primed_buffer` (documented in RefindPlus's sample config, but
      its parser never reads it)

### Display

- [x] GOP, `resolution`, theme images, font strip, banner fill-scale,
      `selection_big/small`, `icons_dir`, `mouse_size`, HiDPI scaling, `screen_rgb`
- [x] Built-in theme for whatever a config's theme leaves out: icons (by
      icon name, else guessed from `ostype` or the loader path, else
      `os_unknown`), selection images, pointer, a proportional font scaled
      to the screen, and, when there is neither `screen_rgb` nor a banner,
      Chasm's banner (drawn at the screen's size: the canyon's terraces, a
      glow from below, the emblem and wordmark above the entry row).
      Chasm's own look, not rEFInd's.
- [ ] `banner_scale noscale` (crop or border)
- [ ] `textonly`, `textmode`, `renderer_text`, text-mode menu
- [ ] `hideui` values: `banner`, `label`, `singleuser`, `safemode`,
      `hwtest`, `arrows`, `hints`, `editor`, `badges`, `all`
- [ ] `small_icon_size`, `big_icon_size`, `scale_ui`, `decline_help_size`,
      `decline_help_icon`, `decline_help_text`
- [x] `row_icons_move`, `row_icons_tune` (also as `icon_row_move`,
      `icon_row_tune`) and `row_tools_tune`, from RefindPlus 0.14.2.AG; the
      rows always stay on the screen
- [ ] `use_graphics_for`; pre-launch text screen otherwise
- [ ] Exit logo (`disable_exitlogo_clear/image/scale`)
- [ ] `renderer_direct_gop`
- [ ] Screenshots: `decouple_key_f10`

### Tools (`showtools`)

- [x] `shell`, `gdisk`, `memtest`, `reboot`, `shutdown`, `firmware`, `about`, `exit`
- [x] `make_default` (Chasm's own, not RefindPlus's): puts the firmware's
      entry for Chasm first in `BootOrder`, creating it when there is none
      and marking it active when it isn't; every other entry keeps its
      place, and nothing is deleted. Done from UEFI, so it works on firmware
      that hides its boot entries from the running OS. The result shows on
      the About screen's layout and goes to chasm.log (VM test in
      `vm/tests/make_default.rs`).
- [ ] `hidden_tags`, `bootorder`, `fwupdate`, `mok_tool`,
      `netboot`, `install`, `windows_recovery`
- [ ] `also_scan_tool_dirs`, `dont_scan_tools`, `firmware_bootnum`

### Platform

- [x] `PreviousBoot` in `vars\` or NVRAM (`use_nvram`), Secure Boot via firmware
- [ ] `log_level` log file in RefindPlus's place and format
- [ ] `write_systemd_vars` (`LoaderDevicePartUUID`)
- [ ] Shim/MOK: loaders signed with a MOK key start when Chasm runs under shim
- [ ] `ransom_drives`, `unicode_collation`
- [ ] `badram_tag_list`, `badram_tag_mode`, `badram_tag_wide` (`badram_tag_qwik`)
- [ ] `supply_nvme`
- [x] `sync_trust`: start a loader by setting `BootNext` and rebooting, so
      the firmware starts it directly (see Windows below); `verify` is read
      but Chasm doesn't ask yet
- [x] Connect every driver to every controller at start-up, as RefindPlus
      always does (`ConnectAllDriversToAllControllers`); on a firmware's
      fast start-up path, disks other than the boot disk were invisible

### Accepted, no effect (Mac-only)

`active_csr`, `csr_dynamic`, `csr_normalise`, `csr_values`, `csr_rotate` tool,
`apple_recovery` tool, `clean_nvram` tool, `gptsync` tool,
`disable_apfs_load`, `disable_apfs_sync`, `disable_check_amfi`,
`disable_check_compat`, `disable_nvram_paniclog`, `disable_nvram_protect`,
`nvram_protect_ex`, `nvram_variable_limit`, `disable_set_applefb`,
`disable_pass_gop_thru`, `pass_uga_through`, `prefer_uga`,
`disable_set_consolegop`, `disable_reload_gop`, `disable_rescan_dxe`,
`set_boot_args`, `persist_boot_args`, `spoof_osx_version`, `sync_nvram`,
`supply_uefi`, `enable_and_lock_vmx`, `force_trim`.

## Extensions beyond RefindPlus

Done after the parity areas they build on; each follows the same rules
(tests first, VM tests for anything visible from outside).

### Windows boots that look native to the TPM

Goal: booting Windows through Chasm is indistinguishable, to BitLocker,
Windows' measured-boot attestation and kernel anti-cheat, from the firmware
starting Windows Boot Manager itself.

Why chain-loading isn't enough: when Chasm starts `bootmgfw.efi` itself,
the TPM measures Chasm into PCR 4 and the key that verified it into PCR 7,
and the measured-boot log shows a non-Microsoft boot application before
Windows. BitLocker then can't use PCR 7 binding (it falls back to a profile
that includes PCR 4, so any Chasm update asks for the recovery key), and
attestation sees an unusual boot chain.

- [x] Windows entries start by `BootNext` + reset (RefindPlus's
      `sync_trust windows`, on by default for Windows in Chasm; documented
      difference; `sync_trust none` turns it off). After the reset the
      firmware starts Windows Boot Manager directly and the TPM starts
      fresh. Cost: one extra firmware start-up. If anything fails (no GPT
      partition, loader missing, variable write refused), Chasm logs why and
      starts the loader itself, so Windows still boots.
- [x] Reuse the firmware's existing `Boot####` for the loader (partition
      GUID and file path match, ignoring case and slashes); create one only
      when none exists, and remove it on the next start if it is still
      exactly what Chasm wrote. Firmware based on edk2 (OVMF at least)
      deletes such entries by itself at the next start, because they aren't
      in `BootOrder`.
- [ ] Created entries in short form (`HD(...)/File`) as Windows writes its
      own, instead of the volume's full device path
- [x] Chasm writes nothing Windows reads besides `BootNext` and, only when
      the firmware has no entry for the loader, one temporary `Boot####`:
      no Secure Boot variables, no changes to Windows Boot Manager or its
      BCD, no protocols left installed.
- [x] **VM proof** (`vm/tests/measured_boot.rs`): Secure Boot on, a
      software TPM (swtpm, built with Nix), and the stand-in for Windows
      Boot Manager signed by a second db key, as Windows is by Microsoft's
      while Chasm is by the owner's. SHA-256 PCRs 0-7 after Chasm starts it
      through `BootNext` are **identical** to the firmware starting it
      directly. Chain-loading it from Chasm changes **PCR 4** (Chasm
      measured as a boot application) and **PCR 7** (Chasm's signing key
      recorded as an authority), the two BitLocker and attestation use.

What this can't promise: anti-cheat vendors don't publish their checks.
Chasm can only make the boot chain identical to a native one, and prove
that with the PCRs.

### Machines with only a legacy BIOS

Goal: Chasm boots machines whose firmware is a legacy BIOS (VPSes, old
PCs), so a fleet can use one boot manager everywhere.

- [x] Stage 1 (`bios/stage1.nasm`), laid out as GRUB's `boot.img`: the
      MBR's first 440 bytes, reading stage 2 by LBA from where the
      installer says (patched at offset 0x10), no filesystem involved
- [x] Stage 2: OpenDuet (OpenCore's UEFI environment, BSD-3-Clause,
      `nix/openduet.nix`), entered as OpenCore's `boot1f32` enters it;
      it starts `\EFI\OC\OpenCore.efi`, which is Chasm. OpenCore's own
      `boot0`/`boot1f32` aren't used: FAT32-only, Apple Public Source
      License, and they hung on an MBR disk in the NixOS test
- [x] Chasm finds its own directory without `DevicePathToText`, which
      OpenDuet doesn't provide (`bootnext::file_path_text`)
- [x] VM tests (`vm/tests/bios.rs`): SeaBIOS, a GPT disk with a BIOS boot
      partition and a FAT16 ESP; a stanza and a BLS entry start
- [x] NixOS module `boot.loader.chasm.bios` (stage 2 in the BIOS boot
      partition or the MBR gap, as GRUB embeds `core.img`); NixOS VM test
      moving an MBR machine from GRUB to Chasm and booting NixOS
- [x] A loader can open the volume Chasm was started from exclusively
      (the test payload does)
- [x] Try on a real VPS (SeaBIOS, GPT disk with a BIOS boot partition)
- [ ] Try on real hardware with a legacy BIOS

### NixOS

Goal: Chasm can be the boot manager of a NixOS machine, with every
generation bootable and `nixos-rebuild`, `bootctl` and
`systemctl reboot --boot-loader-entry=` working.

- [x] Boot Loader Specification type 1 entries (`\loader\entries\*.conf`:
      `title`, `version`, `sort-key`, `machine-id`, `linux`, several
      `initrd`, several `options`, `efi`, `architecture`), as NixOS's
      systemd-boot builder writes them, on every scanned volume; the
      programs they start are left out of plain scanning
- [ ] Type 2 entries: unified kernel images in `\EFI\Linux\`, titled from
      their `.osrel` section (as lanzaboote writes them, signed for Secure Boot)
- [x] BLS ordering (`sort-key`, `machine-id`, then version newest first,
      UAPI version comparison; then file name); entries with the same sort
      key, machine ID and title shown as one entry, older versions (NixOS
      generations) in its submenu
- [x] Boot counting (`+N-M` file name suffixes), as systemd-boot does it:
      the counter is left out of the entry's ID; starting the entry renames
      its file (one try fewer left, one more done) and sets
      `LoaderBootCountPath` for `systemd-bless-boot`; entries with no tries
      left sort last, and a default naming one gives way to its menu entry
      (`LoaderFeatures` bit `BOOT_COUNTING`). The module's
      `bootCounting.enable` writes new entries with `+tries` and keeps an
      entry's counter across switches (`vm/tests/boot_counting.rs`,
      `nix/test-assessment.nix`)
- [x] `boot.initrd.secrets`: the installer appends each generation's
      secrets to its own copy of the initrd at every switch (as NixOS's
      systemd-boot builder does)
- [x] `\loader\loader.conf` `default` (an ID or glob) and `timeout`, on
      Chasm's own volume; the OS's variables override it. `@saved`,
      `@current` and `@default` are ignored
- [x] systemd's Boot Loader Interface (`chasm-core/src/bli.rs`): writes
      `LoaderInfo`, `LoaderFirmwareInfo`, `LoaderFirmwareType`,
      `LoaderDevicePartUUID`, `LoaderEntries`, `LoaderEntrySelected`,
      `LoaderFeatures` (timeout, one-shot timeout, default, one-shot
      entry); reads and clears `LoaderEntryOneShot` (started without the
      menu; a held key still shows it), reads `LoaderEntryDefault`
      (globs allowed) and `LoaderConfigTimeout(OneShot)`. IDs: a BLS
      entry's file name, `auto-windows`, `auto-efi-shell`,
      `auto-reboot-to-firmware-setup`, `auto-reboot`, `auto-poweroff`.
      An older generation named as the default is swapped onto its
      entry, so the submenu still lists every generation
- [x] `LoaderTimeInitUSec`/`LoaderTimeExecUSec`: microseconds since reset
      when Chasm starts and just before it starts a loader, from the CPU's
      timestamp counter calibrated against the firmware's stall, so
      `systemd-analyze` shows firmware and loader time
      (`vm/tests/loader_interface.rs`, `nix/test.nix`)
- [ ] `LoaderEntryRebootReason`, `LoaderSystemToken`
- [x] A NixOS module in a flake in this repo (`boot.loader.chasm`, using
      NixOS's `boot.loader.external`, `nix/`): installs Chasm and its
      config (and a theme) and writes an entry per generation and
      specialisation, kernels and initrds in `EFI/nixos`, removing what
      old generations left; registers a "Chasm" firmware entry
- [x] Secure Boot from the module, through shim (`secureBoot.enable`):
      Fedora's Microsoft-signed shim and MokManager, Chasm as shim's
      `grubx64.efi`, Chasm and the kernels signed with a MOK the module
      makes in `/var/lib/chasm/mok`; signed again only when the source or
      key changed, or the signature no longer checks. Chasm has an SBAT
      section, and shim 16 checks what Chasm loads (it replaces the
      firmware's LoadImage); shims before 16 aren't supported
      (`vm/tests/shim.rs`, `nix/test-secure-boot.nix`)
- [x] VM test (`nix flake check`): a NixOS system built with the module
      boots through Chasm, which starts the newest generation; `bootctl`
      reports Chasm, its entries and the current one; `bootctl
set-oneshot` boots a specialisation once, then the current
      generation again (the module writes it to `loader.conf`)
- [x] VM test (harness): an older generation started as a one-shot or
      default (`vm/tests/loader_interface.rs`)
- [x] NixOS VM test with two real generations: the newest starts by
      default, the older one starts once from the entry's submenu, then
      the newest again (`nix/test-rollback.nix`)
- [ ] Filesystem snapshots (btrfs/snapper) as submenu entries: a Chasm
      extension still to design
