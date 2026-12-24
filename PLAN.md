# Chasm: plan

Chasm, developed test-first with the `tdd` skill from mattpocock/skills
(pinned in `skills-lock.json`, not vendored) and checked in a QEMU + OVMF VM
before it goes near real hardware. It started as a Rust rewrite of the C
Chasm (RefindPlus with a timeout fix), which was the reference implementation
until the hard fork (`FORK.md`); stock RefindPlus, pinned in
`vm/refindplus.nix`, is the reference now.

## Scope of the first milestone

Only what the owner's own setup uses (see the laptop `config.conf` this replaces):

- Parse `config.conf` and `include`d files: `timeout`, `default_selection`
  (with `+` = last booted), `use_nvram`, `icons_dir`, `banner`, `banner_scale
  fillscreen`, `selection_big`/`selection_small`, `font`, `screen_rgb`,
  `hideui`, `decline_help_text`, `enable_mouse`, `mouse_size`, `mouse_speed`,
  `showtools`, `scanfor manual,external`, `dont_scan_firmware`,
  `menuentry { icon, loader, volume UUID, ostype }`. Later directives win.
- Graphical menu: background fill-scaled, icons, selection images, PNG font
  strip, tools row (shell, gdisk, memtest, reboot, shutdown, firmware).
- Keyboard and mouse. The countdown only stops on real input: idle pointer
  reports must not cancel it (the bug Chasm exists to fix).
- Last-booted entry stored in `EFI/refind/vars/PreviousBoot` (`use_nvram false`).
- Boot by `LoadImage`/`StartImage`, including a loader on another partition
  found by partition UUID (Windows). Secure Boot is left to firmware: the
  binary is signed with sbctl like the C build.

Out of scope: Mac/Apple support, legacy BIOS, auto-scanning, filesystem
drivers, the config editor, everything else RefindPlus does.

## Test seams (agreed 2026-12-14)

Tests are written only at these seams, one red-green slice at a time.

| Seam | Where | Catches | Misses |
| --- | --- | --- | --- |
| Config parsing | `chasm-core`, host `cargo test` | tokens, quoting, include order, overrides | whether settings are acted on |
| Menu + countdown | `chasm-core`, host | idle-pointer bug class, key cancel, `+` default; time is injected | real firmware event timing |
| Layout + rendering | `chasm-core`, host | geometry, hit boxes, fill-scale, font strip; renders to an RGBA buffer | GOP quirks on real panels |
| VM end-to-end | `vm/`, QEMU + OVMF | autoboot with an idle USB mouse, key cancel, last-boot memory, Secure Boot; same scenarios against the C Chasm for parity | the laptop dock and panel |

Expected values come from independent sources: the owner's real config,
RefindPlus behaviour observed in the VM, the UEFI spec. Not from re-running
the code under test.

## Layout

- `chasm-core`: `no_std` + `alloc`, pure logic, host-testable.
- `chasm`: the `x86_64-unknown-uefi` binary, thin adapters over the
  `uefi` crate (GOP, text input, simple/absolute pointer, file system,
  LoadImage/StartImage).
- `vm`: QEMU + OVMF harness (`/usr/share/edk2/x64/OVMF_*.4m.fd`), a FAT
  ESP built per scenario, test payload EFI apps that print their name on the
  serial port and power off, QMP for mouse/key injection and screendumps.

## Running the tests

- Host: `cargo test` runs `chasm-core` and the VM tests (they build the EFI binaries themselves).
- VM tests need `qemu-system-x86_64` with OVMF, mtools and `nix-build` (for the mouse driver); `CHASM_VM_KEEP=1` keeps each test's ESP image and vars under `target/vm/`.
- Parity tests use the C binaries from arch-uki's `refindplus/out` (`CHASM_STOCK_EFI`, `CHASM_C_EFI` override) and skip with a message when they are missing.
- One-letter `default_selection` values are shortcut keys in RefindPlus, so tests use multi-letter titles.

## Analysis and checks

- `cargo clippy` (pedantic), `cargo deny` (`deny.toml`), and fuzzing of
  everything Chasm reads that it didn't write itself (`fuzz/`; try
  `nix develop .#fuzz -c fuzz/run.sh 60`). No Miri: `chasm-core` has no
  unsafe code, and the PNG library, which has, is fuzzed under
  AddressSanitizer.
- rust-anything (github.com/erkamyaman/rust-anything): its record/replay needs
  callable units, which RefindPlus's EDK2-bound C does not offer directly, so
  its approach is applied through the VM: run each scenario on the C Chasm and
  the Rust Chasm and diff the outcome (entry booted, serial log, screendump).

## Status

- [x] Branch `rust`, toolchain pinned (`rust-toolchain.toml`), TDD skill installed
- [x] Seams agreed
- [x] Workspace skeleton (`chasm-core`, clippy pedantic, `unsafe` forbidden, builds for `x86_64-unknown-uefi`)
- [x] Config parsing seam: tokenizer, includes, stanzas, every setting laptop uses (14 tests)
- [x] Menu + countdown seam: countdown, idle pointer reports, mouse and touch, keys, default entry (18 tests)
- [x] Layout seam: HiDPI icon scaling, centred rows, click targets (4 tests)
- [x] Rendering seam, first part: PNG decoding (zune-png, no_std, real theme files), fill-scaled banner, icons with alpha, selection images, selected title from the font strip (9 tests, plus the text line in layout)
- [x] Rendering: tool icons, countdown line, pointer (hidden until a pointer is really used); theme images are scaled once per screen size and drawn without copies
- [x] UEFI binary, first slice: reads config.conf from its own directory, loads `drivers_x64`, keyboard and USB mice, countdown, starts the chosen loader (no graphics yet)
- [x] VM harness (`vm`): FAT ESP via mtools, QEMU + OVMF with KVM, serial log, QMP input; edk2's `UsbMouseDxe` built from source with Nix (`vm/drivers.nix`) because OVMF has no mouse driver
- [x] VM tests: default entry after the countdown, a real mouse move stops it, idle mouse reports don't (4 tests)
- [x] Parity in the VM: stock RefindPlus never autoboots while a mouse sends idle reports; the C Chasm and the Rust Chasm do (3 tests)
- [x] Graphics in the binary: GOP, theme loading (banner, selection, font, icons, tool icons, `mouse.png`), redraw only when the menu changes; VM test checks screenshot pixels (1 test); `vm/tests/preview.rs` (ignored) renders the laptop's real config and theme for a visual check
- [x] `PreviousBoot` as a file in `vars\` (RefindPlus's format, written only when it changes); parity tests show RefindPlus and Rust Chasm each pick up what the other stored
- [x] Tools row: shell, gdisk and memtest searched in RefindPlus's folders and names; reboot, shutdown, firmware (offered only when `OsIndicationsSupported` allows it), exit. Unlike RefindPlus, tools whose binary is missing are hidden instead of shown as empty submenus; `about` is not supported and is hidden
- [x] `volume` lines: every word is tried against partition GUIDs (GUIDs only) and filesystem labels / partition names; falls back to Chasm's own volume when nothing matches or the loader is not on the matched one. A parity test shows RefindPlus cannot boot from the laptop's `volume UUID <guid>` line
- [x] Touch (`enable_touch`, which turns `enable_mouse` off as in RefindPlus): absolute pointers mapped min..max onto the screen (RefindPlus ignores the minimum, divides by the maximum and can land one pixel off-screen); no cursor in touch mode; the console splitter's merged copy of each pointer is skipped. VM: edk2's absolute driver over a USB mouse (QEMU's usb-tablet is not understood by it)
- [x] Secure Boot in the VM: a throwaway key enrolled as PK, KEK and db (virt-firmware 26.12 on Python 3.12, no Microsoft keys); a signed Chasm starts a signed loader and refuses an unsigned one, and the firmware refuses an unsigned Chasm
- [x] Screen mode: the largest width + height by default (as RefindPlus), `resolution W H` exact match, `resolution N` mode number (counting working modes only, because the uefi crate's mode list skips failed queries; RefindPlus also reads a mode's info before checking its query succeeded). OVMF offers no 3200x2000; the preview test runs at 4096x2160, the same x2 icon scaling
- [x] Pointer moves repaint only the old and new pointer squares (a full redraw at 3200x2000 measured 21 ms on the dev machine's CPU before the blit); full redraws only when the selection or countdown changes. VM test counts pointer pixels after two moves (fails with two pointers if the restore is skipped)
- [ ] Real-hardware trial on the laptop
- Note: zune-png 0.5.2 has a future-incompatibility warning in its own SIMD code (rust-lang/rust#117938); upstream's to fix

## Firmware reports

Real machines where Chasm misbehaves and a VM cannot show why. Each stays
open until it is understood.

- **Powers off right after the firmware starts it (2026-12-19, solved
  2026-12-20).** On one desktop with a 2019 AMI firmware (UHD 630, a 4K
  screen on DisplayPort), picking Chasm in the firmware's boot menu turned
  the machine off; it had never reached the menu there. A byte copy of
  that machine's ESP reached the menu under QEMU + OVMF, so the trigger was
  the firmware. The power-off was the `uefi` crate's panic handler, and its
  `[PANIC]` text never showed, for the same reason as the panic:
  - [x] Make a panic leave a trace that outlives the screen: Chasm's own
        panic handler saves the message, with the start-up stage, in the
        non-volatile `ChasmPanic` variable; the next start writes it to
        `chasm.log` as `note: last start panicked: ...` and removes it
        (`vm/tests/panic.rs`).
  - [x] Read the panic: `stage menu: panicked at uefi-0.42.0/src/helpers/println.rs:11:36:
        Failed to write to stdout: Error`. Once Chasm has the screen, that
        firmware's console reports every write as failed, and
        `uefi::println!` panics on a failed write. Chasm's own `println!`
        (`chasm/src/console.rs`) ignores console errors; a test driver that
        makes every console write fail (now `vm/hostile-firmware`, `console-fails`) reproduces the
        panic in the VM.
  - [x] Confirmed on the machine (2026-12-20): the menu appears, the
        default entry starts on its own, and the previous panic is in
        `chasm.log`.

## RefindPlus behaviour found while porting

Each is either fixed in the Rust version or noted as a deliberate difference.

| Where | RefindPlus | Chasm |
| --- | --- | --- |
| `menuentry` → `ostype` with no value | reads `TokenList[1]` past the end of the list | ignored |
| `default_selection +,CachyOS` (unquoted) | three tokens, so `HandleString` ignores it after freeing the old value: no default at all | read the same as the quoted form |
| `default_selection "+,X"` | only the first usable element is kept: with a stored `PreviousBoot`, `X` is never tried, even if the stored entry no longer exists | each element is tried in order until one matches (`pick_default`) |
| `volume UUID <guid>` (the laptop's Windows entry) | `FindVolume` gets the word `UUID`, matches nothing, and the loader is looked up on the config's own volume | to decide: accept `UUID <guid>` or keep the fallback; check where the laptop's Windows loader lives |
| idle pointer reports (the reason Chasm exists) | any successful `GetState` cancels the countdown; a pointer wake-up stalls it | only movement or a button change is input; the first absolute report is a baseline |
| countdown display | rounds tenths, so `3` becomes `2` after 0.5 s | whole seconds, rounded up |
| `PreviousBoot` | stores the menu title, `Load Manual Stanza: <title>` | stores the bare title; reads the old form too |
| countdown re-fires every tick after a failed autoboot (found in the Rust port, fixed there) | — |
| one-letter `default_selection` items | shortcut keys | not supported (no shortcut keys yet); treated as title text |
| connecting drivers | connects every driver to every controller at startup | binds drivers to USB devices only (enough for USB mice); measure on the laptop's dock |
