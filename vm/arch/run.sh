#!/usr/bin/env bash
# End-to-end test of booting a btrfs snapshot (SNAPSHOTS.md) on a real Arch
# system in QEMU + OVMF, laid out like the CachyOS machines Chasm runs on:
# root in `@`, snapper, a dracut + ukify UKI on the ESP.
#
# It builds and installs the chasm-snapshots Arch package from the current
# commit (so commit first), puts Chasm on the ESP, takes a snapshot, picks
# it from Chasm's submenu, and checks the system came up on a writable
# overlay of the snapshot; then that the next boot is the normal system.
#
# Not part of `cargo test` or CI: it downloads the Arch cloud image and
# packages, and takes about ten minutes. Needs KVM and Nix.
#   vm/arch/run.sh
# Work files (image cache, disk, logs) are in target/vm/arch/.
# Checks are written `check || fail "..."` on purpose: a failed check
# reports what went wrong instead of stopping silently under set -e.
# shellcheck disable=SC2310,SC2311,SC2312
set -euo pipefail

repo="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
if [[ -z ${CHASM_ARCH_IN_NIX-} ]]; then
	CHASM_ARCH_IN_NIX=1 exec nix shell "${repo}#vm-qemu" nixpkgs#qemu-utils nixpkgs#mtools \
		nixpkgs#dosfstools nixpkgs#socat nixpkgs#openssh -c "$0" "$@"
fi

work="${repo}/target/vm/arch"
here="${repo}/vm/arch"
image_url=https://geo.mirror.pkgbuild.com/images/latest/Arch-Linux-x86_64-cloudimg.qcow2
port=2223
mkdir -p "${work}"
cd "${work}"

log() { printf '\n== %s\n' "$*"; }
fail() {
	printf '\nFAIL: %s\n' "$*" >&2
	exit 1
}

if [[ -n "$(git -C "${repo}" status --porcelain)" ]]; then
	echo "note: uncommitted changes are not in the package; it is built from HEAD" >&2
fi
commit="$(git -C "${repo}" rev-parse HEAD)"

log "Arch cloud image"
curl -fsSL -o image.SHA256 "${image_url}.SHA256"
if ! sha256sum -c --status image.SHA256 2>/dev/null; then
	curl -fL -o Arch-Linux-x86_64-cloudimg.qcow2 "${image_url}"
	sha256sum -c image.SHA256
fi

log "Fresh disk, firmware variables and cloud-init seed"
rm -f disk.qcow2 vars.fd seed.img key key.pub serial.log
ssh-keygen -q -t ed25519 -N "" -f key
cat >user-data <<EOF
#cloud-config
users:
  - name: arch
    sudo: ALL=(ALL) NOPASSWD:ALL
    ssh_authorized_keys:
      - $(cat key.pub)
EOF
printf 'instance-id: chasm-arch\nlocal-hostname: chasm-arch\n' >meta-data
mkfs.fat -C -n CIDATA seed.img 2048 >/dev/null
mcopy -i seed.img user-data meta-data ::
ovmf="$(nix build --no-link --print-out-paths nixpkgs#OVMF.fd)/FV"
cp "${ovmf}/OVMF_VARS.fd" vars.fd
chmod u+w vars.fd
qemu-img create -q -f qcow2 -b Arch-Linux-x86_64-cloudimg.qcow2 -F qcow2 disk.qcow2 20G

ssh_opts=(-q -i key -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=5)
guest() { ssh "${ssh_opts[@]}" -p "${port}" arch@127.0.0.1 "$@"; }
put() { scp "${ssh_opts[@]}" -P "${port}" "$@" arch@127.0.0.1:; }
monitor() { echo "$1" | socat - "UNIX-CONNECT:${work}/monitor.sock" >/dev/null; }

qemu_pid=""
cleanup() { [[ -n ${qemu_pid} ]] && kill "${qemu_pid}" 2>/dev/null || true; }
trap cleanup EXIT

start_vm() {
	qemu-system-x86_64 -enable-kvm -machine q35 -cpu host -m 4096 -smp 4 \
		-drive "if=pflash,format=raw,readonly=on,file=${ovmf}/OVMF_CODE.fd" \
		-drive if=pflash,format=raw,file=vars.fd \
		-drive file=disk.qcow2,if=virtio -drive file=seed.img,if=virtio,format=raw \
		-nic "user,model=virtio,hostfwd=tcp:127.0.0.1:${port}-:22" \
		-display none -serial file:serial.log \
		-monitor "unix:${work}/monitor.sock,server,nowait" &
	qemu_pid=$!
}

wait_ssh() {
	for _ in $(seq 1 100); do
		guest true 2>/dev/null && return 0
		sleep 3
	done
	fail "no ssh into the guest (serial log: ${work}/serial.log)"
}

# Reboot the guest and wait until it is back.
reboot_guest() {
	guest 'sudo systemctl reboot' || true
	sleep 10
	wait_ssh
}

menus() { grep -ac 'chasm: menu' serial.log || true; }

log "First boot (the image's GRUB)"
start_vm
wait_ssh

log "Root in @, kernel-install with dracut + ukify"
put "${here}/setup-system.sh"
guest 'sudo bash setup-system.sh'

log "Chasm on the ESP"
(cd "${repo}" && cargo build --release --target x86_64-unknown-uefi -p chasm)
put "${repo}/target/x86_64-unknown-uefi/release/chasm.efi" "${here}/install-chasm.sh"
guest 'sudo bash install-chasm.sh'
reboot_guest
[[ "$(menus)" -ge 1 ]] || fail "Chasm's menu never showed"
[[ "$(guest 'findmnt -no FSROOT /')" == "/@" ]] || fail "the root is not @"

log "chasm-snapshots package, snapper, a snapshot"
git -C "${repo}" bundle create "${work}/chasm.bundle" HEAD
put chasm.bundle "${repo}/chasm-snapshots/packaging/arch/PKGBUILD" "${here}/setup-snapshots.sh"
guest "bash setup-snapshots.sh ${commit}"

log "Boot the snapshot from Chasm's submenu"
before="$(menus)"
# Show the menu without a countdown for this one boot.
guest 'sudo bootctl set-timeout-oneshot menu-force'
guest 'sudo systemctl reboot' || true
for _ in $(seq 1 60); do
	[[ "$(menus)" -gt ${before} ]] && break
	sleep 1
done
[[ "$(menus)" -gt ${before} ]] || fail "Chasm's menu never showed"
sleep 2
# Tab opens the entry's submenu: the entry itself, then the snapshot.
for key in tab down ret; do
	monitor "sendkey ${key}"
	sleep 0.5
done
sleep 10
wait_ssh
root="$(guest 'findmnt -no FSTYPE /')"
marker="$(guest 'cat /etc/chasm-marker')"
echo "root: ${root}, marker: ${marker}"
[[ ${root} == overlay ]] || fail "the snapshot boot's root is ${root}, not an overlay"
[[ ${marker} == before ]] || fail "the snapshot boot shows the marker '${marker}', not the snapshot's"
guest 'sudo touch /etc/chasm-written' || fail "the snapshot's overlay is not writable"
guest 'findmnt -no SOURCE /run/chasm/lower' || true

log "The next boot is the normal system again"
reboot_guest
root="$(guest 'findmnt -no FSTYPE,FSROOT /')"
marker="$(guest 'cat /etc/chasm-marker')"
echo "root: ${root}, marker: ${marker}"
[[ ${root} == "btrfs /@" ]] || fail "the normal boot's root is ${root}"
[[ ${marker} == after ]] || fail "the normal boot shows the marker '${marker}'"
guest 'test ! -e /etc/chasm-written' || fail "a write to the snapshot's overlay survived"

printf '\nPASS: a snapshot booted from Chasm on Arch, and the next boot was normal\n'
