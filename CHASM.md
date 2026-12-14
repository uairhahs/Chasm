# chasm

**A personal fork of [RefindPlus](https://github.com/RefindPlusRepo/RefindPlus), built for my own
machines. Its changes were developed with AI assistance (Claude, Anthropic) and reviewed by me.**

- Not affiliated with, endorsed by or supported by the RefindPlus or rEFInd projects. Please don't
  report problems with chasm builds to them.
- No support, no release schedule, no warranty (see the GPL). If you're not me, use upstream
  RefindPlus.
- Licence: GPL-3.0-or-later, as upstream (see `LICENSE.txt`, `COPYING.txt`). Upstream copyright
  notices are kept; changed files are listed below.

## Versioning

Branch `chasm` is upstream's release tag plus the changes below. Versions are the upstream version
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
