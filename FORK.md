# Chasm: the hard fork

Done on 2026-12-15, in version 0.2.0. This file records what was decided
and what changed; the decisions are at the end.

Chasm started as a small patch on RefindPlus (the menu countdown never
fired while a pointer device sent idle reports) and grew into a test-first
Rust rewrite in `rust/`. The rewrite is now the boot manager in use. It has
features RefindPlus doesn't (TPM-clean Windows boots, legacy-BIOS machines,
Boot Loader Specification entries, systemd's Boot Loader Interface, a NixOS
module), and it differs from RefindPlus on purpose in a number of places.
Following RefindPlus releases no longer makes sense: the two share no code.

The fork turned the repository into Chasm's own project: Rust only, its
own name and identity, still able to read rEFInd and RefindPlus configs.

## Identity

**Name:** Chasm. Always on its own, never "rEFInd 2", "RefindPlus-RS"
or similar. The upstream names appear only to say what Chasm is compatible
with and where it came from.

**One-line description** (repository, flake, crate, README):

> Chasm: a fast, memory-safe boot manager for UEFI PCs that reads rEFInd
> and RefindPlus configs and themes.

**Longer description** (README introduction):

> Chasm is a graphical boot manager for x86_64 UEFI PCs, written in Rust.
> All of its logic (config, scanning, menu, drawing) lives in a crate that
> forbids `unsafe` code and is tested on the host; the UEFI program around it
> uses `unsafe` only for a few firmware calls. It reads your existing rEFInd or
> RefindPlus `config.conf` and theme, so you can switch to it by copying one
> file. Beyond them, it can start Windows so that the TPM sees a native boot,
> boot machines that only have a legacy BIOS, and act as the boot loader of
> NixOS and other systems that use the Boot Loader Specification.
>
> Chasm began as a fork of RefindPlus, itself a fork of rEFInd. It is not
> affiliated with either project.

**What makes it Chasm, in the product itself:**

| Where | Before the fork | After the fork |
|---|---|---|
| Binary | `chasm_x64.efi` | unchanged |
| Firmware boot entry | "Chasm" | unchanged |
| Log | `chasm.log`, `chasm.previous.log` | unchanged |
| Version | `0.1.0` in Cargo, `-chasmN` for the C build | Chasm's own SemVer from `0.2.0`; the `-chasmN` scheme ends with the C build |
| Default theme | none (a theme is required) | a built-in Chasm theme for whatever a theme leaves out: icons, selection, pointer, a proportional Saira font, and a banner (the canyon's terraces, a glow, the emblem and wordmark) |
| About screen | not implemented | the emblem, "Chasm <version>", credits to RefindPlus, rEFInd and rEFIt, the licence, the firmware and screen |
| Install folder | `EFI\chasm\` (NixOS module) or next to RefindPlus in `EFI\refind\` | `EFI\chasm\` everywhere, with its own `config.conf` (Decisions 1, 2) |
| Logo | none | the emblem (a canyon in a ring) and the wordmark: README banner, About screen, `os_chasm` icon |


## Licence and credits

Chasm stays **GPL-3.0-or-later**. The Rust code was written from
RefindPlus's behaviour and sources (its comments cite `Main/*.c` throughout),
so it is treated as a derived work. `CREDITS.md` replaces `CREDITS.txt`:
Chasm's own authors first, then Christoph Pfisterer (rEFIt), Roderick W.
Smith (rEFInd) and Dayo Akanji (RefindPlus), keeping their existing credit
text. OpenDuet (stage 2 of the BIOS boot path) keeps its BSD-3-Clause notice.

## Repository after the fork

```
chasm/                     (default branch: chasm)
├── README.md              from CHASM.md: what Chasm is, install, build
├── COMPATIBILITY.md       from rust/PARITY.md (see below)
├── PLAN.md                from rust/PLAN.md
├── CREDITS.md, LICENSE.txt
├── Cargo.toml, Cargo.lock, rust-toolchain.toml, clippy.toml
├── chasm/ chasm-core/ chasm-snapshots/ payload/ vm/ bios/
├── chasm-core/builtin/    the built-in theme: SVG sources, PNGs, render.sh
├── docs/assets/           README banner and screenshots
├── nix/                   flake module, package, tests (paths updated)
└── flake.nix, flake.lock
```

Everything of RefindPlus's went: `Main/`, `libeg/`, `EfiLib/`, `Library/`,
`include/`, `filesystems/`, `gptsync/`, `mok/`, `net/`, `keys/`, the `.dsc`,
`.dec` and `.inf` files, `BUILDING.md`, `BADRAM.md`, `README-Dev.md`, the
upstream `README.md`, the sample configs and upstream's issue-helper
workflows.

## Steps

Each step was one commit (or a short series) and left the tree building
and tested.

1. **Froze the C fork.** Tag `c-chasm-final` marks the last commit that
   builds the C Chasm, with upstream's history and the `-chasmN` builds. The
   `refindplus` branch at the same commit was deleted on 2026-12-24.
2. **Cut the tests loose from the C tree.**
   - `chasm-core/tests/tokens.rs` used to read `Main/config.c` for
     RefindPlus's token list. It reads a fixture now,
     `tests/fixtures/refindplus-tokens.txt`, extracted from RefindPlus
     `v0.14.2.AF` by the script next to it, so the "every RefindPlus token
     is accepted" rule still holds.
   - `vm/tests/parity.rs` compares against a Nix-fetched, hash-pinned
     RefindPlus release (`vm/refindplus.nix`) instead of a binary in the
     author's home folder. The C Chasm comparison went with the C build.
3. **Moved `rust/` to the top level** and deleted the RefindPlus tree
   listed above; `nix/package.nix`, the flake, the VM harness and the
   docs' links followed.
4. **Renamed the docs.** `CHASM.md` became `README.md`, with the identity
   text above and without its old claim that the UEFI binary has no
   `unsafe` (`main.rs` and `pci.rs` have three blocks, for load options and
   PCI I/O); `rust/PARITY.md` became `COMPATIBILITY.md` (next section);
   `CREDITS.txt` became `CREDITS.md`.
5. **CI.** Upstream's workflows went. One workflow runs `cargo fmt
   --check`, `cargo clippy`, `cargo test` and the UEFI build, the VM tests,
   and `nix flake check` for the NixOS tests.
6. **Names in metadata.** Repository description and topics, flake and
   crate descriptions, and one workspace version, 0.2.0, tagged `v0.2.0`
   (a git tag only; see Decisions 4). The `upstream` remote was dropped.
7. **Downstream repositories** (the author's own). Installs next to
   RefindPlus moved from `EFI\refind\` to `EFI\chasm\` with their own
   `config.conf`, theme, drivers and `vars`, and their own firmware entry;
   RefindPlus stays in `EFI\refind\` as the fallback. The script that
   installed signed C builds now installs only the frozen fallback, and a
   new one installs Chasm. The NixOS hosts follow the flake's new layout;
   the flake input URL (`github:uairhahs/chasm`) and the module name
   (`boot.loader.chasm`) are unchanged.
8. **Identity.** The emblem and wordmark (README banner), a built-in theme
   compiled into Chasm for whatever a config's theme leaves out (icons,
   selection, pointer, a proportional Saira font, Chasm's banner), and
   an About screen (the `about` tool, or `A`).

## From parity to compatibility

The parity stage aimed at everything RefindPlus does. After the fork the
goal is narrower and permanent:

- **Promise:** a rEFInd or RefindPlus `config.conf` and theme always load.
  Every token is accepted; anything Chasm doesn't do is written to
  `chasm.log` and never stops the menu or a boot. Behaviour that differs on
  purpose is listed, with the reason.
- **No more chasing parity.** The open checklist items are kept as a list
  of what Chasm doesn't do, not a to-do list. One is done when someone needs
  it, test first, as before.
- **The differential VM tests stay** (against the pinned RefindPlus
  release), because they guard the parts of the promise that can be seen
  from outside: what boots, what is stored in `PreviousBoot`, the countdown.

Still open at the time of writing, grouped: the remaining `hideui` values
and `decline_help_*`; built-in theme; text mode; `netboot` and firmware
scanning; icon sources (loader-named, directory, `.VolumeIcon`, badges);
rescan on Esc; the boot-options editor; hidden tags; `max_tags`;
screensaver; `transient_boot`; the About screen; most extra tools
(`bootorder`, `fwupdate`, `mok_tool`, ...); shim/MOK; `write_systemd_vars`;
the `badram_*` and `supply_nvme` settings.

## Decisions

Made 2026-12-15.

1. **Install folder: `EFI\chasm\`.** Chasm no longer shares RefindPlus's
   folder. Everything it reads or writes is relative to its own folder:
   `config.conf`, themes, `drivers_x64`, `vars\PreviousBoot`, the logs. The
   NixOS module already installs this way; installs that sit next to
   RefindPlus in `EFI\refind\` moved (step 7). Chasm and RefindPlus then
   keep separate last-booted entries.
2. **Config file: `config.conf`.** Same name, same format as rEFInd and
   RefindPlus, for as much interoperability as possible: switching is
   copying `config.conf` and the theme into `EFI\chasm\`. No `chasm.conf`.
   Settings only Chasm knows go in `config.conf` too; RefindPlus ignores
   tokens it doesn't know, so a config stays usable by both.
3. **History: kept.** The default branch keeps upstream's history, so
   `git blame` still reaches RefindPlus for ported behaviour, and the
   `c-chasm-final` tag marks where the C fork ends.
4. **Publishing: binaries on the Releases page**, built by CI from a
   version tag, now that there is an installer for them. Until then the
   repository and its Nix flake were the only way to get Chasm. No
   crates.io release.
