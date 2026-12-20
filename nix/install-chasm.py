"""Install Chasm on the ESP and write a Boot Loader Specification entry per
NixOS generation, as boot.loader.chasm's install hook.

Called by switch-to-configuration (through boot.loader.external) with the
new system's toplevel path. Reads its settings from a JSON file given as
the first argument. Writes atomically: every file goes to a temporary name
first and is renamed into place, so a failure leaves the previous state.
"""

import datetime
import hashlib
import json
import os
import re
import shutil
import socket
import subprocess
import sys
from pathlib import Path

PROFILES = Path("/nix/var/nix/profiles")
BOOTSPEC = "org.nixos.bootspec.v1"
SPECIALISATIONS = ("org.nixos.specialisation.v1", "org.nixos.specialisation.v0")


def atomic_write(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f".{path.name}.tmp")
    with open(tmp, "wb") as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)


def atomic_copy(src: Path, dest: Path) -> None:
    """Copy unless `dest` already holds the same bytes."""
    if dest.exists() and dest.stat().st_size == src.stat().st_size:
        if dest.read_bytes() == src.read_bytes():
            return
    atomic_write(dest, src.read_bytes())


def generations(limit):
    """Generation numbers of the system profile, newest first."""
    found = []
    for link in PROFILES.glob("system-*-link"):
        m = re.fullmatch(r"system-(\d+)-link", link.name)
        if m and (link / "boot.json").exists():
            found.append(int(m.group(1)))
    found.sort(reverse=True)
    return found[:limit] if limit else found


def store_file_name(path: str) -> str:
    """/nix/store/<hash>-linux-6.12/bzImage -> <hash>-linux-6.12-bzImage.efi
    (the names NixOS's systemd-boot builder uses)."""
    p = Path(path)
    return f"{p.parent.name}-{p.name}.efi"


def initrd_name(initrd: str, secrets) -> str:
    """The initrd's name on the ESP. With initrd secrets appended it is a
    file of its own, named from the initrd and the script that appends
    them (as NixOS's systemd-boot builder names it)."""
    if not secrets:
        return store_file_name(initrd)
    combined = f"{store_file_name(initrd)}\n{secrets}"
    return hashlib.sha256(combined.encode()).hexdigest() + "-initrd.efi"


def write_initrd_with_secrets(source: Path, secrets: str, dest: Path, critical: bool) -> None:
    """Copy the initrd and run `secrets` (boot.initrd.secrets' appender) on
    the copy. Secrets can change between switches, so this runs every time.
    If it fails for the generation being switched to, stop; for an older
    one, keep what is there (or a plain initrd) and warn."""
    tmp = dest.with_name(f".{dest.name}.tmp")
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, tmp)
    try:
        subprocess.run([secrets, str(tmp)], check=True)
        with open(tmp, "rb+") as f:
            os.fsync(f.fileno())
    except subprocess.CalledProcessError:
        tmp.unlink(missing_ok=True)
        if critical:
            sys.exit("install-chasm: failed to add the initrd secrets")
        if not dest.exists():
            atomic_copy(source, dest)
        print(
            f"install-chasm: warning: initrd secrets for an older generation not updated ({dest.name}); "
            "it keeps the secrets it had",
            file=sys.stderr,
        )
        return
    os.replace(tmp, dest)


COUNTER = r"(\+\d+(-\d+)?)?"


def entry_file(entries_dir: Path, base: str, tries) -> str:
    """The entry's file name: the one it has on the ESP, boot counter and
    all (so a switch doesn't reset the count, or undo systemd-bless-boot),
    else `base` with a counter of `tries` when boot counting is on."""
    pattern = re.compile(re.escape(base) + COUNTER + r"\.conf")
    for f in entries_dir.glob(f"{base}*.conf"):
        if pattern.fullmatch(f.name):
            return f.name
    return base + (f"+{tries}" if tries else "") + ".conf"


def entry_text(generation, spec, title, machine_id, built, esp_names):
    lines = [
        f"title {title}",
        f"version Generation {generation} {spec['label']}, built on {built}",
        f"linux /EFI/nixos/{esp_names[spec['kernel']]}",
        f"initrd /EFI/nixos/{esp_names[spec['initrd']]}",
        "options " + " ".join([f"init={spec['init']}"] + spec.get("kernelParams", [])),
    ]
    if machine_id:
        lines.append(f"machine-id {machine_id}")
    lines.append("sort-key nixos")
    return "\n".join(lines) + "\n"


class Signer:
    """Secure Boot through shim: signs EFI programs with the machine's
    Machine Owner Key (made on first use in `key_dir`, for the owner to
    enroll with mokutil). sbsign stamps the time, so a file is signed again
    only when its source or the key changed (recorded in `manifest`)."""

    def __init__(self, esp: Path, key_dir: Path, manifest: Path):
        self.esp = esp
        self.key = key_dir / "mok.key"
        self.crt = key_dir / "mok.crt"
        self.der = key_dir / "mok.der"
        make_mok(key_dir, self.key, self.crt, self.der)
        self.fingerprint = hashlib.sha256(self.der.read_bytes()).hexdigest()
        self.manifest = manifest
        self.signed = json.loads(manifest.read_text()) if manifest.exists() else {}
        self.kept = {}

    def install(self, src: Path, dest: Path) -> None:
        name = str(dest.relative_to(self.esp))
        record = [str(src), self.fingerprint]
        if not (dest.exists() and self.signed.get(name) == record and self.verifies(dest)):
            dest.parent.mkdir(parents=True, exist_ok=True)
            tmp = dest.with_name(f".{dest.name}.tmp")
            subprocess.run(
                ["sbsign", "--key", str(self.key), "--cert", str(self.crt),
                 "--output", str(tmp), str(src)],
                check=True, capture_output=True,
            )
            with open(tmp, "rb+") as f:
                os.fsync(f.fileno())
            os.replace(tmp, dest)
        self.kept[name] = record

    def verifies(self, path: Path) -> bool:
        """`path` carries a signature by the MOK (a file replaced since it
        was signed, or damaged, is signed again)."""
        return subprocess.run(
            ["sbverify", "--cert", str(self.crt), str(path)], capture_output=True,
        ).returncode == 0

    def save(self) -> None:
        atomic_write(self.manifest, json.dumps(self.kept, indent=1, sort_keys=True).encode())


def make_mok(key_dir: Path, key: Path, crt: Path, der: Path) -> None:
    """A Machine Owner Key for this machine, unless there is one: an RSA
    key (root only) and its certificate, PEM and DER (for mokutil)."""
    if der.exists() and key.exists():
        return
    key_dir.mkdir(parents=True, exist_ok=True)
    os.chmod(key_dir, 0o700)
    old = os.umask(0o077)
    try:
        subprocess.run(
            ["openssl", "req", "-new", "-x509", "-newkey", "rsa:2048", "-nodes",
             "-sha256", "-days", "36500",
             "-subj", f"/CN=Chasm MOK for {socket.gethostname()}/",
             "-keyout", str(key), "-out", str(crt)],
            check=True, capture_output=True,
        )
        subprocess.run(
            ["openssl", "x509", "-in", str(crt), "-outform", "DER", "-out", str(der)],
            check=True, capture_output=True,
        )
    finally:
        os.umask(old)
    print(
        f"install-chasm: made a Machine Owner Key. Enroll it before turning Secure Boot on: "
        f"mokutil --import {der}, then confirm it in MokManager at the next boot",
        file=sys.stderr,
    )


def esp_device(esp: Path):
    """(disk, partition number) holding the ESP, for efibootmgr."""
    source = subprocess.run(
        ["findmnt", "--noheadings", "--output", "SOURCE", "--target", str(esp)],
        check=True, capture_output=True, text=True,
    ).stdout.strip()
    part = Path(os.path.realpath(source)).name
    number = Path(f"/sys/class/block/{part}/partition").read_text().strip()
    disk = Path(os.path.realpath(f"/sys/class/block/{part}/..")).name
    return f"/dev/{disk}", number


def entry_number(listing: str, label: str, loader: str):
    """The number of the firmware boot entry named `label` that starts
    `loader`, or None."""
    for line in listing.splitlines():
        m = re.match(r"Boot([0-9A-Fa-f]{4})\*?\s+([^\t]*)\t?", line)
        if not m or m.group(2).strip() != label:
            continue
        if loader.lower() in line.lower().replace("/", "\\"):
            return m.group(1).upper()
    return None


def register(esp: Path, label: str, loader: str, keep_first: bool) -> None:
    """Add a firmware boot entry for Chasm unless one exists. efibootmgr
    puts a new entry at the front of BootOrder; with `keep_first`, an
    existing entry that something else has moved back (firmware after a
    hardware change, another boot loader's installer) goes to the front
    again."""
    listing = subprocess.run(
        ["efibootmgr", "--verbose"], check=True, capture_output=True, text=True
    ).stdout
    number = entry_number(listing, label, loader)
    if number is None:
        disk, part = esp_device(esp)
        subprocess.run(
            ["efibootmgr", "--quiet", "--create", "--disk", disk, "--part", part,
             "--loader", loader, "--label", label],
            check=True,
        )
        return
    if not keep_first:
        return
    m = re.search(r"^BootOrder: *(\S*)", listing, re.MULTILINE)
    order = [n.upper() for n in m.group(1).split(",") if n] if m else []
    if order[:1] == [number]:
        return
    rest = [n for n in order if n != number]
    subprocess.run(
        ["efibootmgr", "--quiet", "--bootorder", ",".join([number] + rest)], check=True
    )
    print(
        f"install-chasm: moved Boot{number} ({label}) to the front of BootOrder",
        file=sys.stderr,
    )


def unregister(label: str, loader: str) -> None:
    """Remove firmware boot entries named `label` that start `loader` (the
    loader Chasm no longer uses, when Secure Boot is turned on or off)."""
    listing = subprocess.run(
        ["efibootmgr", "--verbose"], check=True, capture_output=True, text=True
    ).stdout
    for line in listing.splitlines():
        m = re.match(r"Boot([0-9A-Fa-f]{4})\*?\s+([^\t]*)\t?", line)
        if not m or m.group(2).strip() != label:
            continue
        if loader.lower() in line.lower().replace("/", "\\"):
            subprocess.run(
                ["efibootmgr", "--quiet", "--bootnum", m.group(1), "--delete-bootnum"],
                check=True,
            )


def esp_path(esp: Path, relative: str) -> Path:
    """`relative` under the ESP; refuses absolute paths and `..`."""
    parts = Path(relative).parts
    if not parts or Path(relative).is_absolute() or ".." in parts:
        sys.exit(f"install-chasm: extraFiles path {relative!r} is not inside the ESP")
    return esp.joinpath(*parts)


def install_extra_files(esp: Path, files: dict, manifest: Path) -> None:
    """Copy extraFiles to the ESP and remove the ones an earlier install
    copied that are no longer listed (recorded in `manifest`)."""
    for relative, source in files.items():
        atomic_copy(Path(source), esp_path(esp, relative))
    previous = json.loads(manifest.read_text()) if manifest.exists() else []
    for relative in previous:
        if relative not in files:
            esp_path(esp, relative).unlink(missing_ok=True)
    atomic_write(manifest, json.dumps(sorted(files), indent=1).encode())


# GPT type of a BIOS boot partition, as GRUB and gdisk (EF02) use it: the
# bytes spell "Hah!IdontNeedEFI".
BIOS_BOOT_TYPE = "21686148-6449-6E6F-744E-656564454649"


def write_at(device: str, offset: int, data: bytes) -> None:
    """Write `data` at `offset` in `device` unless it is already there."""
    with open(device, "r+b") as f:
        f.seek(offset)
        if f.read(len(data)) == data:
            return
        f.seek(offset)
        f.write(data)
        f.flush()
        os.fsync(f.fileno())


def stage2_place(device: str, sectors: int) -> int:
    """Where stage 2 goes, as GRUB embeds its core.img: a GPT disk's BIOS
    boot partition, or an MBR disk's gap before its first partition. The
    first sector (LBA) of that space; exits if there is none or it's too
    small."""
    table = json.loads(subprocess.run(
        ["sfdisk", "--json", device], check=True, capture_output=True, text=True,
    ).stdout)["partitiontable"]
    if table.get("sectorsize", 512) != 512:
        sys.exit(f"install-chasm: {device} has {table['sectorsize']}-byte sectors; Chasm's stage 1 reads 512")
    parts = table.get("partitions", [])
    if table["label"] == "gpt":
        bios = [p for p in parts if p["type"].upper() == BIOS_BOOT_TYPE]
        if not bios:
            sys.exit(f"install-chasm: {device} has no BIOS boot partition (type {BIOS_BOOT_TYPE}) for stage 2")
        start, room = bios[0]["start"], bios[0]["size"]
    elif table["label"] == "dos":
        start = 1
        room = min((p["start"] for p in parts), default=0) - 1
    else:
        sys.exit(f"install-chasm: {device}: unknown partition table {table['label']!r}")
    if room < sectors:
        sys.exit(f"install-chasm: {device}: {room} sectors for stage 2, which needs {sectors}")
    return start


def install_bios(device: str, files: Path) -> None:
    """Chasm's BIOS boot code, as GRUB installs its own: stage 2 (OpenDuet)
    as raw sectors (stage2_place), then stage 1, told where stage 2 is, over
    the first 440 bytes of `device`'s MBR. The disk signature and partition
    table after them stay as they are. Stage 2 goes first, so the MBR never
    points at a stage 2 that isn't there."""
    stage2 = (files / "stage2.bin").read_bytes()
    sectors = -(-len(stage2) // 512)
    stage1 = bytearray((files / "stage1.bin").read_bytes())
    if len(stage1) != 440 or stage1[3:9] != b"CHASM1":
        sys.exit("install-chasm: stage1.bin is not Chasm's stage 1")
    lba = stage2_place(device, sectors)
    stage1[0x10:0x18] = lba.to_bytes(8, "little")
    stage1[0x18:0x1A] = sectors.to_bytes(2, "little")
    write_at(device, lba * 512, stage2)
    write_at(device, 0, bytes(stage1))


def main() -> None:
    settings = json.loads(Path(sys.argv[1]).read_text())
    esp = Path(settings["efiSysMountPoint"])
    bios = settings.get("bios")
    secure = settings.get("secureBoot")
    # OpenDuet starts only EFI/OC/OpenCore.efi.
    chasm_dir = esp / "EFI" / ("OC" if bios else "chasm")
    nixos_dir = esp / "EFI" / "nixos"
    entries_dir = esp / "loader" / "entries"
    efi = Path(settings["efi"])
    removable = esp / "EFI" / "BOOT"

    # Chasm (with Secure Boot: shim, which starts Chasm as its second
    # stage, grubx64.efi, signed with the MOK), its config and theme.
    signer = None
    if bios:
        atomic_copy(efi, chasm_dir / "OpenCore.efi")
    elif secure:
        signer = Signer(esp, Path(secure["keyDir"]), chasm_dir / "signed.json")
        shim = Path(secure["shim"])
        for d in [chasm_dir] + ([removable] if settings["installAsRemovable"] else []):
            atomic_copy(shim / "shimx64.efi", d / ("BOOTX64.EFI" if d == removable else "shimx64.efi"))
            atomic_copy(shim / "mmx64.efi", d / "mmx64.efi")
            signer.install(efi, d / "grubx64.efi")
        (chasm_dir / "chasm_x64.efi").unlink(missing_ok=True)
    else:
        atomic_copy(efi, chasm_dir / "chasm_x64.efi")
        if settings["installAsRemovable"]:
            atomic_copy(efi, removable / "BOOTX64.EFI")
        # What Secure Boot left, if it was on.
        for name in ("shimx64.efi", "mmx64.efi", "grubx64.efi", "signed.json"):
            (chasm_dir / name).unlink(missing_ok=True)
    atomic_write(chasm_dir / "config.conf", settings["config"].encode())
    if settings.get("theme"):
        theme = chasm_dir / "themes" / "nixos"
        tmp = theme.with_name(".nixos.tmp")
        shutil.rmtree(tmp, ignore_errors=True)
        shutil.copytree(settings["theme"], tmp)
        shutil.rmtree(theme, ignore_errors=True)
        os.replace(tmp, theme)

    install_extra_files(esp, settings.get("extraFiles", {}), chasm_dir / "extra-files.json")

    machine_id = None
    if Path("/etc/machine-id").exists():
        machine_id = Path("/etc/machine-id").read_text().strip() or None

    current = re.fullmatch(r"system-(\d+)-link", os.readlink(PROFILES / "system"))
    kept_files = set()
    kept_entries = set()
    for generation in generations(settings.get("configurationLimit")):
        link = PROFILES / f"system-{generation}-link"
        doc = json.loads((link / "boot.json").read_text())
        built = datetime.datetime.fromtimestamp(link.lstat().st_mtime).strftime("%F")
        systems = [(None, doc[BOOTSPEC])]
        for key in SPECIALISATIONS:
            for name, sub in sorted(doc.get(key, {}).items()):
                systems.append((name, sub[BOOTSPEC]))
        critical = current is not None and int(current.group(1)) == generation
        for name, spec in systems:
            esp_names = {
                spec["kernel"]: store_file_name(spec["kernel"]),
                spec["initrd"]: initrd_name(spec["initrd"], spec.get("initrdSecrets")),
            }
            # Under shim, the kernel must be signed with the MOK too.
            if signer:
                signer.install(Path(spec["kernel"]), nixos_dir / esp_names[spec["kernel"]])
            else:
                atomic_copy(Path(spec["kernel"]), nixos_dir / esp_names[spec["kernel"]])
            if spec.get("initrdSecrets"):
                write_initrd_with_secrets(
                    Path(spec["initrd"]), spec["initrdSecrets"],
                    nixos_dir / esp_names[spec["initrd"]], critical,
                )
            else:
                atomic_copy(Path(spec["initrd"]), nixos_dir / esp_names[spec["initrd"]])
            kept_files.update(esp_names.values())
            title = "NixOS" + (f" ({name})" if name else "")
            base = f"nixos-generation-{generation}" + (f"-specialisation-{name}" if name else "")
            file = entry_file(entries_dir, base, settings.get("bootCountingTries"))
            text = entry_text(generation, spec, title, machine_id, built, esp_names)
            atomic_write(entries_dir / file, text.encode())
            kept_entries.add(file)

    # Remove what older generations left behind.
    for f in entries_dir.glob("nixos-generation-*.conf"):
        if f.name not in kept_entries:
            f.unlink()
    for f in nixos_dir.glob("*.efi"):
        if f.name not in kept_files:
            f.unlink()

    # The current generation as systemd-boot's loader.conf names it, so
    # Chasm selects it (not a specialisation, which sorts first). With boot
    # counting, Chasm passes over it once it has no tries left.
    if current and settings["defaultCurrent"]:
        atomic_write(
            esp / "loader" / "loader.conf",
            f"default nixos-generation-{current.group(1)}.conf\n".encode(),
        )
    elif not settings["defaultCurrent"]:
        # default_selection decides; a loader.conf default would override it.
        (esp / "loader" / "loader.conf").unlink(missing_ok=True)

    if signer:
        signer.save()

    if bios:
        install_bios(bios["device"], Path(bios["files"]))
    elif settings["canTouchEfiVariables"]:
        loaders = ["\\EFI\\chasm\\chasm_x64.efi", "\\EFI\\chasm\\shimx64.efi"]
        if secure:
            loaders.reverse()
        register(esp, "Chasm", loaders[0], settings.get("keepFirst", False))
        unregister("Chasm", loaders[1])

    os.sync()


if __name__ == "__main__":
    main()
