#!/usr/bin/env bash
# Guest side, as root: make Chasm (~/chasm.efi, copied in by run.sh) the
# firmware's fallback loader, with one manual entry for the installed UKI
# whose submenu lists the snapshots (`snapshots arch`).
set -euo pipefail
ukis=(/efi/EFI/Linux/*.efi)
uki="${ukis[0]##*/}"
install -Dm644 "$(dirname "$0")/chasm.efi" /efi/EFI/BOOT/BOOTX64.EFI
cat >/efi/EFI/BOOT/config.conf <<EOF
timeout 3
scanfor manual
menuentry "Arch Linux" {
    loader /EFI/Linux/${uki}
    ostype Linux
    snapshots arch
}
EOF
cat /efi/EFI/BOOT/config.conf
