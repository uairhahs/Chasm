"""Install Chasm on the ESP and write a Boot Loader Specification entry per
NixOS generation, as boot.loader.chasm's install hook.

Called by switch-to-configuration (through boot.loader.external) with the
new system's toplevel path. Reads its settings from a JSON file given as
the first argument. Writes atomically: every file goes to a temporary name
first and is renamed into place, so a failure leaves the previous state.
"""

import datetime
import json
import os
import re
import shutil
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


def register(esp: Path, label: str, loader: str) -> None:
    """Add a firmware boot entry for Chasm unless one exists."""
    listing = subprocess.run(
        ["efibootmgr", "--verbose"], check=True, capture_output=True, text=True
    ).stdout
    for line in listing.splitlines():
        if label in line and loader.lower() in line.lower().replace("/", "\\"):
            return
    disk, part = esp_device(esp)
    subprocess.run(
        ["efibootmgr", "--quiet", "--create", "--disk", disk, "--part", part,
         "--loader", loader, "--label", label],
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


def main() -> None:
    settings = json.loads(Path(sys.argv[1]).read_text())
    esp = Path(settings["efiSysMountPoint"])
    chasm_dir = esp / "EFI" / "chasm"
    nixos_dir = esp / "EFI" / "nixos"
    entries_dir = esp / "loader" / "entries"

    # Chasm, its config and theme.
    atomic_copy(Path(settings["efi"]), chasm_dir / "chasm_x64.efi")
    if settings["installAsRemovable"]:
        atomic_copy(Path(settings["efi"]), esp / "EFI" / "BOOT" / "BOOTX64.EFI")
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
        for name, spec in systems:
            esp_names = {}
            for path in (spec["kernel"], spec["initrd"]):
                esp_names[path] = store_file_name(path)
                atomic_copy(Path(path), nixos_dir / esp_names[path])
                kept_files.add(esp_names[path])
            title = "NixOS" + (f" ({name})" if name else "")
            file = f"nixos-generation-{generation}" + (f"-specialisation-{name}" if name else "") + ".conf"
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
    # Chasm selects it (not a specialisation, which sorts first).
    current = re.fullmatch(r"system-(\d+)-link", os.readlink(PROFILES / "system"))
    if current and settings["defaultCurrent"]:
        atomic_write(
            esp / "loader" / "loader.conf",
            f"default nixos-generation-{current.group(1)}.conf\n".encode(),
        )
    elif not settings["defaultCurrent"]:
        # default_selection decides; a loader.conf default would override it.
        (esp / "loader" / "loader.conf").unlink(missing_ok=True)

    if settings["canTouchEfiVariables"]:
        register(esp, "Chasm", "\\EFI\\chasm\\chasm_x64.efi")

    os.sync()


if __name__ == "__main__":
    main()
