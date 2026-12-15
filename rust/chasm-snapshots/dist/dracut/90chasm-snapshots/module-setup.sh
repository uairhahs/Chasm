#!/bin/bash
# dracut module: lets Chasm boot a btrfs snapshot (rust/SNAPSHOTS.md).
# The generator does nothing unless Chasm handed over a snapshot.

check() {
    require_binaries /usr/bin/chasm-snapshots || return 1
    return 0
}

depends() {
    echo systemd
}

installkernel() {
    instmods btrfs overlay
}

install() {
    inst_binary /usr/bin/chasm-snapshots
    # shellcheck disable=SC2154 # systemdutildir is set by dracut
    ln_r /usr/bin/chasm-snapshots "$systemdutildir/system-generators/chasm-snapshots-generator"
}
