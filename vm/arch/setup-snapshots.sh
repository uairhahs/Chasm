#!/usr/bin/env bash
# Guest side, as the `arch` user (sudo without a password), after the
# reboot into `@`: build and install the chasm-snapshots package from the
# commit run.sh bundled, set up snapper as on the CachyOS machines, build
# the UKI again (now with the dracut module) and take a snapshot.
#   setup-snapshots.sh <commit>
set -euo pipefail
commit="$1"
cd "${HOME}"

# The package, from the bundled commit, with its tests (check()).
rm -rf chasm.git pkg
git clone -q --mirror chasm.bundle chasm.git
mkdir pkg
cp PKGBUILD pkg/PKGBUILD
(cd pkg && CHASM_GIT="file://${HOME}/chasm.git" CHASM_REF="commit=${commit}" makepkg -si --noconfirm)

# snapper's root config, with its snapshots in the top-level `@snapshots`
# subvolume rather than the nested one create-config makes.
if [[ ! -e /etc/snapper/configs/root ]]; then
	sudo umount /.snapshots
	sudo rmdir /.snapshots
	sudo snapper -c root create-config /
	sudo btrfs subvolume delete /.snapshots
	sudo mkdir /.snapshots
	sudo mount /.snapshots
	sudo chmod 750 /.snapshots
fi

sudo tee /etc/chasm-snapshots.conf >/dev/null <<'EOF'
esp = /efi
snapshots_dir = /.snapshots
subvol_prefix = @snapshots
title = Arch Linux
sort_key = arch
config = root
min_free_percent = 10
EOF

# The UKI again: dracut now adds the chasm-snapshots module.
kver="$(uname -r)"
sudo kernel-install add "${kver}" "/usr/lib/modules/${kver}/vmlinuz"
uki="$(sudo find /efi/EFI/Linux -maxdepth 1 -name '*.efi' | head -n1)"
sudo objcopy -O binary --only-section=.initrd "${uki}" initrd.img
sudo lsinitrd initrd.img | grep chasm-snapshots-generator

# A marker that differs between the snapshot and the running system.
echo before | sudo tee /etc/chasm-marker >/dev/null
sudo snapper -c root create --description "chasm test"
echo after | sudo tee /etc/chasm-marker >/dev/null
sudo ls /efi/loader/entries /efi/EFI/Linux/chasm-kept
sudo cat /efi/loader/entries/chasm-snapshot-root-1.conf
