#!/usr/bin/env bash
# Guest side, as root, on a fresh Arch cloud image (run.sh copies it in).
# Turns the image into the layout the CachyOS machines use:
#   - root in a btrfs `@` subvolume, snapper's snapshots in a top-level
#     `@snapshots` subvolume mounted at /.snapshots;
#   - kernel-install building a unified kernel image (dracut, then ukify)
#     into the ESP at /efi, with the command line built in.
# Then reboot: the next boot uses `@` as its root.
set -euo pipefail

pacman -Syu --noconfirm --needed base-devel git rust snapper dracut systemd-ukify efibootmgr

# kernel-install makes a UKI with dracut and ukify, as on the real machines.
mkdir -p /etc/kernel /etc/dracut.conf.d
cat >/etc/kernel/install.conf <<'EOF'
layout=uki
initrd_generator=dracut
uki_generator=ukify
EOF
echo 'hostonly="yes"' >/etc/dracut.conf.d/10-hostonly.conf

# The root moves into `@`: a snapshot of the top level, the nested
# subvolumes (portables, machines, swap) left out.
uuid="$(findmnt -no UUID /)"
if ! btrfs subvolume show /@ >/dev/null 2>&1; then
	btrfs subvolume snapshot / /@
fi
btrfs subvolume create /@snapshots 2>/dev/null || true
echo "root=UUID=${uuid} rw rootflags=subvol=@ net.ifnames=0 console=ttyS0,115200 console=tty0" >/etc/kernel/cmdline
cp /etc/kernel/cmdline /@/etc/kernel/cmdline
cat >>/@/etc/fstab <<EOF
UUID=${uuid} / btrfs subvol=@,compress=zstd:1 0 0
UUID=${uuid} /.snapshots btrfs subvol=@snapshots,compress=zstd:1 0 0
EOF
# The swap file lives at the top level, which `@` no longer shows.
sed -i '/swapfile/d' /@/etc/fstab
mkdir -p /@/.snapshots

# Build the UKI from inside `@`, so its initrd and modules are the ones
# the next boot sees.
for d in dev proc sys sys/firmware/efi/efivars run efi; do
	mount --bind "/${d}" "/@/${d}" 2>/dev/null || mount --bind "/${d}" "/@/${d}"
done
kvers=(/@/usr/lib/modules/*)
kver="${kvers[0]##*/}"
chroot /@ kernel-install add "${kver}" "/usr/lib/modules/${kver}/vmlinuz"
for d in efi run sys/firmware/efi/efivars sys proc dev; do umount "/@/${d}"; done
ls -l /efi/EFI/Linux/
