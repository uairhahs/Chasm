# A disk image to try Chasm from a USB stick, without installing it:
# chasm-usb.img, one EFI system partition with Chasm as its fallback loader.
{
  runCommand,
  dosfstools,
  mtools,
  util-linux,
  writeText,
  chasm,
}:
let
  config = writeText "config.conf" ''
    # Chasm on a USB stick: it lists what is on this computer's disks and
    # waits. Starting something leaves chasm.log next to this file.
    timeout 0
    scanfor internal,external
    showtools about, reboot, shutdown, firmware
  '';
in
runCommand "chasm-usb-image"
  {
    nativeBuildInputs = [
      dosfstools
      mtools
      util-linux
    ];
  }
  ''
    # The same bytes every time: fixed IDs and dates.
    export MTOOLS_SKIP_CHECK=1 SOURCE_DATE_EPOCH=315532800
    truncate -s 64M esp
    mkfs.fat -F 32 -n CHASM-USB -i C4A5B007 esp
    mmd -i esp ::EFI ::EFI/BOOT
    mcopy -m -i esp ${chasm}/share/chasm/chasm_x64.efi ::EFI/BOOT/BOOTX64.EFI
    mcopy -m -i esp ${config} ::EFI/BOOT/config.conf
    mkdir $out
    truncate -s 66M $out/chasm-usb.img
    sfdisk --quiet $out/chasm-usb.img <<EOF
    label: gpt
    label-id: C4A5B007-0000-4000-8000-000000000001
    start=2048, size=131072, type=uefi, uuid=C4A5B007-0000-4000-8000-000000000002, name="Chasm USB"
    EOF
    dd if=esp of=$out/chasm-usb.img bs=1M seek=1 conv=notrunc status=none
  ''
