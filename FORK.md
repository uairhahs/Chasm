# Chasm: hard fork plan

Status: **in progress** (2026-12-15). Steps 1-6 are done; 7 (downstream
repositories) and 8 (identity: theme, logo, About screen) are next. The
decisions are at the end.

Chasm started as a small patch on RefindPlus (the menu countdown never
fired while a pointer device sent idle reports) and grew into a test-first
Rust rewrite in `rust/`. The rewrite is now the boot manager in use. It has
features RefindPlus doesn't (TPM-clean Windows boots, legacy-BIOS machines,
Boot Loader Specification entries, systemd's Boot Loader Interface, a NixOS
module), and it differs from RefindPlus on purpose in a number of places.
Following RefindPlus releases no longer makes sense: the two share no code.

This plan turns the repository into Chasm's own project: Rust only, its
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

| Where | Now | After the fork |
|---|---|---|
| Binary | `chasm_x64.efi` | unchanged |
| Firmware boot entry | "Chasm" | unchanged |
| Log | `chasm.log`, `chasm.previous.log` | unchanged |
| Version | `0.1.0` in Cargo, `-chasmN` for the C build | Chasm's own SemVer from `0.2.0`; the `-chasmN` scheme ends with the C build |
| Default theme | none (a theme is required) | a built-in Chasm theme: banner, wordmark, icons, font (also closes the parity item "built-in banner, icons and font") |
| About screen | not implemented | "Chasm <version>", the licence, and credits to rEFIt, rEFInd and RefindPlus |
| Install folder | `EFI\chasm\` (NixOS module) or next to RefindPlus in `EFI\refind\` | `EFI\chasm\` everywhere, with its own `config.conf` (Decisions 1, 2) |
| Logo | none | a wordmark and an icon (for the menu's own tool icon, the README and the repository) |

The built-in theme and the logo need design work; they are their own
slice, after the restructure.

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
├── nix/                   flake module, package, tests (paths updated)
├── flake.nix, flake.lock
└── theme/                 the built-in theme's sources (later slice)
```

Everything of RefindPlus's goes: `Main/`, `libeg/`, `EfiLib/`, `Library/`,
`include/`, `filesystems/`, `gptsync/`, `mok/`, `net/`, `keys/`, the `.dsc`,
`.dec` and `.inf` files, `BUILDING.md`, `BADRAM.md`, `README-Dev.md`, the
upstream `README.md`, the sample configs and upstream's issue-helper
workflows.

## Steps

Each step is one commit (or a short series) and leaves the tree building
and tested.

1. ✅ **Freeze the C fork.** Create branch `refindplus` at the last commit
   that builds the C Chasm, and tag it `c-chasm-final`. That branch keeps
   upstream's history and the `-chasmN` builds; it gets no new work.
2. ✅ **Cut the tests loose from the C tree.**
   - `chasm-core/tests/tokens.rs` reads `Main/config.c` with
     `include_str!` to get RefindPlus's token list. Replace it with a
     fixture, `tests/fixtures/refindplus-tokens.txt`, extracted once from
     RefindPlus `v0.14.2.AF` by a small script kept next to it (with the tag
     it was taken from), so the "every RefindPlus token is accepted" rule
     still holds.
   - `vm/tests/parity.rs` finds the stock RefindPlus binary through
     `CHASM_STOCK_EFI` or a path in the author's home folder. Replace the
     fallback path with a Nix-fetched, hash-pinned RefindPlus release, passed
     in the same variable; without it the differential tests skip, as now.
     The C Chasm binary (`CHASM_C_EFI`) goes once the C build is frozen.
3. ✅ **Move `rust/` to the top level** and delete the RefindPlus tree listed
   above. Update `nix/package.nix` (`root = ../rust`), the flake, the VM
   harness's relative paths and the docs' links.
4. ✅ **Rename the docs.** `CHASM.md` becomes `README.md` with the identity
   text above (and without its claim that the UEFI binary has no `unsafe`:
   `main.rs` and `pci.rs` have three blocks, for load options and PCI I/O); `rust/PARITY.md` becomes `COMPATIBILITY.md` (next section);
   `CREDITS.txt` becomes `CREDITS.md`.
5. ✅ **CI.** Remove upstream's workflows. Add one that runs `cargo fmt
   --check`, `cargo clippy`, `cargo test` and the UEFI build, and
   `nix flake check` for the VM and NixOS tests.
6. ✅ **Names in metadata.** Repository description and topics, flake
   `description`, crate `description`s, Cargo `version` 0.2.0 for the first
   version after the fork (a git tag only; see Decisions 4). Drop the `upstream` remote.
   Still to do when the fork is pushed: the GitHub repository description
   and topics, and the `v0.2.0` tag.
7. **Downstream repositories** (the author's own): move installs that sit
   in `EFI\refind\` to `EFI\chasm\` (copy `config.conf` and the theme,
   fix absolute `/EFI/refind/...` paths in it, repoint the firmware entry),
   keeping RefindPlus in `EFI\refind\` as the fallback; point anything that
   installs the C build (signed `-chasmN` builds, `--restore` to stock
   RefindPlus) at the Rust build or at the `refindplus` branch; follow the
   flake's new layout. The flake input URL (`github:uairhahs/chasm`) and
   the module name (`boot.loader.chasm`) stay as they are.
8. **Identity work** (separate slices): the built-in theme, the logo, the
   About screen.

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
   RefindPlus in `EFI\refind\` move (step 7). Chasm and RefindPlus then
   keep separate last-booted entries.
2. **Config file: `config.conf`.** Same name, same format as rEFInd and
   RefindPlus, for as much interoperability as possible: switching is
   copying `config.conf` and the theme into `EFI\chasm\`. No `chasm.conf`.
   Settings only Chasm knows go in `config.conf` too; RefindPlus ignores
   tokens it doesn't know, so a config stays usable by both.
3. **History: kept.** The default branch keeps upstream's history, so
   `git blame` still reaches RefindPlus for ported behaviour, and the
   `refindplus` branch and `c-chasm-final` tag mark where the C fork ends.
4. **Publishing: not yet.** No crates.io release and no release binaries
   until Chasm has a longer record on real hardware. The repository and
   its Nix flake are the only way to get it for now.
