# chasm (Rust): road to full parity

The same three stages the author used for an earlier Rust port:

1. **Parity.** Everything RefindPlus does on a UEFI PC, chasm (Rust) does too,
   checked by tests. Where RefindPlus has a bug, chasm (Rust) behaves the way
   the docs say and the difference is written down.
2. **Modularisation.** Once the behaviour is pinned by tests, split the code
   into crates along the seams the parity work exposed (config, scanning,
   menu, rendering, platform), each testable on the host.
3. **Rust-specific improvements.** With the tests and the crates in place:
   typed configuration instead of strings, no allocation in the input loop,
   fuzzing of the config and image parsers, faster scanning, smaller binary.

## Rules for the parity stage

- Test first (the `tdd` skill), through the seams in `PLAN.md`.
- **Differential VM tests** wherever the behaviour is visible from outside:
  the same ESP, config and input go to RefindPlus (the C chasm) and to
  chasm (Rust), and the tests compare what each one boots, stores or draws.
  This is how the countdown, `PreviousBoot` and `volume` parity were checked.
- Every RefindPlus config token is **accepted**: a config written for
  RefindPlus never makes chasm (Rust) fail. Tokens that have no effect on a
  PC are accepted and logged, not silently dropped.
- Scope is x86_64 UEFI PCs, which the VM (QEMU + OVMF) can test. Two groups
  are accepted but have no effect, because there is no hardware to test them
  on and they would be untested code:
  - **Mac-only:** listed under "Accepted, no effect" below.
  - **Legacy BIOS (CSM) booting:** `scanfor hdbios,biosexternal,cd`,
    `uefi_deep_legacy_scan`, `disable_legacy_sync`.
- Filesystem drivers (ext4, btrfs, ...), `gptsync` and the MOK tools stay
  separate EFI programs, as with RefindPlus; chasm (Rust) loads and starts
  them, it doesn't reimplement them.

## Checklist

`[x]` done and tested, `[ ]` to do. Each area becomes one or more slices.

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
      without `root=`); chasm follows the docs and starts from the whole entry
- [ ] `graphics` read; its effect comes with `use_graphics_for` below
- [ ] Token aliases (`renderer_text`/`text_renderer`, `don't_scan_*`,
      `disable_bootlogo*` for `disable_exitlogo*`, ...) applied like their main name

### Scanning (`scanfor`)

- [ ] `manual`, `internal`, `external`, `optical`, `netboot`, `firmware` in the
      configured order (default on PCs `internal,external,optical,manual`);
      RefindPlus reads only each word's first letter
- [ ] Loader search: `\EFI\*\*.efi`, `\EFI\BOOT\bootx64.efi`, volume root,
      Windows and fallback loader in their fixed places
- [ ] `also_scan_dirs`, `dont_scan_dirs`, `dont_scan_files`,
      `dont_scan_volumes`, `enable_esp_filter`, `follow_symlinks`,
      `scan_delay`, `scan_driver_dirs`
- [ ] Linux kernels: `linux_prefixes`, `scan_all_linux_kernels`,
      `extra_kernel_version_strings`, version sorting, initrd matching,
      `refind_linux.conf` options and submenus, `fold_linux_kernels`
- [ ] `support_gzipped_loaders`
- [ ] Firmware `Boot####` entries; `dont_scan_firmware`
- [ ] `windows_recovery_files`
- [ ] Icons for scanned entries: loader-named icon, directory icon,
      `.VolumeIcon` (`hidden_icons_*`), OS guess from name, volume badges
- [ ] Rescan on Esc
- [ ] Btrfs snapshots as submenu items, `max_snapshots`

### Menu and input

- [x] Countdown, idle pointer reports, mouse, touch, arrows, Enter, F10
- [x] `default_selection` with `+` and names
- [ ] `default_selection` digits and time ranges (`1 Linux 3 Windows 08:00 18:00`)
- [ ] `timeout -1` (DirectBoot), `timeout 0`, `shutdown_after_timeout`
- [ ] Page Up/Down, Home/End, Tab, digit and letter accelerators
- [ ] Submenus on screen (Insert, F2, Tab) for `submenuentry`, boot-options line editor
- [ ] Hidden tags: Delete hides an entry, `hidden_tags` tool restores it
- [ ] `max_tags` scrolling rows
- [ ] `screensaver`
- [ ] `transient_boot`
- [ ] Help/about screen (`about` tool)
- [ ] On-screen notices, `continue_on_warning`
- [ ] `mitigate_primed_buffer` (documented in RefindPlus's sample config, but
      its parser never reads it)

### Display

- [x] GOP, `resolution`, theme images, font strip, banner fill-scale,
      `selection_big/small`, `icons_dir`, `mouse_size`, HiDPI scaling, `screen_rgb`
- [ ] Built-in banner, icons and font for configs without a theme
- [ ] `banner_scale noscale` (crop or border)
- [ ] `textonly`, `textmode`, `renderer_text`, text-mode menu
- [ ] `hideui` values: `banner`, `label`, `singleuser`, `safemode`,
      `hwtest`, `arrows`, `hints`, `editor`, `badges`, `all`
- [ ] `small_icon_size`, `big_icon_size`, `scale_ui`, `decline_help_size`,
      `decline_help_icon`, `decline_help_text`
- [ ] `icon_row_move`, `icon_row_tune`
- [ ] `use_graphics_for`; pre-launch text screen otherwise
- [ ] Exit logo (`disable_exitlogo_clear/image/scale`)
- [ ] `renderer_direct_gop`
- [ ] Screenshots: `decouple_key_f10`

### Tools (`showtools`)

- [x] `shell`, `gdisk`, `memtest`, `reboot`, `shutdown`, `firmware`, `exit`
- [ ] `about`, `hidden_tags`, `bootorder`, `fwupdate`, `mok_tool`,
      `netboot`, `install`, `windows_recovery`
- [ ] `also_scan_tool_dirs`, `dont_scan_tools`, `firmware_bootnum`

### Platform

- [x] `PreviousBoot` in `vars\` or NVRAM (`use_nvram`), Secure Boot via firmware
- [ ] `log_level` log file in RefindPlus's place and format
- [ ] `write_systemd_vars` (`LoaderDevicePartUUID`)
- [ ] Shim/MOK: loaders signed with a MOK key start when chasm runs under shim
- [ ] `ransom_drives`, `unicode_collation`
- [ ] `badram_tag_list`, `badram_tag_mode`, `badram_tag_wide`
- [ ] `supply_nvme`

### Accepted, no effect (Mac-only)

`active_csr`, `csr_dynamic`, `csr_normalise`, `csr_values`, `csr_rotate` tool,
`apple_recovery` tool, `clean_nvram` tool, `gptsync` tool,
`disable_apfs_load`, `disable_apfs_sync`, `disable_check_amfi`,
`disable_check_compat`, `disable_nvram_paniclog`, `disable_nvram_protect`,
`nvram_protect_ex`, `nvram_variable_limit`, `disable_set_applefb`,
`disable_pass_gop_thru`, `pass_uga_through`, `prefer_uga`,
`disable_set_consolegop`, `disable_reload_gop`, `disable_rescan_dxe`,
`set_boot_args`, `persist_boot_args`, `spoof_osx_version`, `sync_nvram`,
`sync_trust`, `supply_uefi`, `enable_and_lock_vmx`, `force_trim`.
