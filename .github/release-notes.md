| File | For |
| --- | --- |
| `chasm-flash.exe` | Windows: installs or updates Chasm on this PC. One portable program with Chasm in it. |
| `chasm-flash-linux-x86_64.tar.gz` | Linux: the same in a window (`chasm-flash`) and on the command line (`chasm-install`). Keep its files in one folder. |
| `chasm-usb.img.xz` | Tries Chasm from a USB stick without installing it. Writing it erases the stick. |
| `chasm_x64.efi` | Chasm alone, to install by hand. |

- **Secure Boot:** Chasm isn't signed. With Secure Boot on, sign it with a key your PC's firmware trusts ("Choose a key" in `chasm-flash`), or it won't start.
- **BitLocker:** have the recovery key ready; Windows may ask for it after the boot order changes.
- **Windows** says the publisher is unknown, because `chasm-flash.exe` isn't code-signed.
- **Linux:** `chasm-flash` needs glibc 2.35 or newer, a Vulkan driver and `libxkbcommon-x11` (`libxkbcommon-x11-0` on Ubuntu and Debian). `chasm-install` needs only glibc.
- **NixOS:** use the module in the flake instead.

`sha256sum --ignore-missing -c SHA256SUMS` checks the downloads, and `gh attestation verify <file> --repo uairhahs/chasm` checks that this repository's workflow built them.
