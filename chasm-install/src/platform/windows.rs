#![allow(
    unsafe_code,
    reason = "Windows has no safe interface to firmware variables"
)]

use std::os::windows::process::CommandExt as _;
use std::path::Path;
use std::process::Command;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ENVVAR_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_FUNCTION,
    ERROR_SUCCESS, GetLastError, HANDLE, LUID,
};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    SE_SYSTEM_ENVIRONMENT_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetCurrentProcess, OpenProcessToken,
};
use windows_sys::Win32::System::WindowsProgramming::{
    GetFirmwareEnvironmentVariableExW, SetFirmwareEnvironmentVariableExW,
};

use super::{Obstacle, field};
use crate::firmware::{ATTRIBUTES, Firmware, GLOBAL};
use crate::{Error, Esp, Partition, Result, error};

/// Firmware variables through the Windows API.
pub struct Variables(());

impl Variables {
    /// # Errors
    /// If this isn't run as administrator, or Windows wasn't started by UEFI.
    pub fn open() -> Result<Self> {
        if !enable_privilege() {
            return error("run this as administrator");
        }
        let variables = Self(());
        variables.get("BootOrder", GLOBAL)?;
        Ok(variables)
    }
}

/// Turn on the privilege firmware variables need, which administrators
/// have switched off.
fn enable_privilege() -> bool {
    let mut token: HANDLE = null_mut();
    let mut luid = LUID::default();
    // SAFETY: every pointer is to a live local or null where allowed, and
    // the token is closed once, after its last use.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &raw mut token) == 0 {
            return false;
        }
        let mut done =
            LookupPrivilegeValueW(null(), SE_SYSTEM_ENVIRONMENT_NAME, &raw mut luid) != 0;
        if done {
            let privileges = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            // It succeeds without granting anything; the last error tells.
            done =
                AdjustTokenPrivileges(token, 0, &raw const privileges, 0, null_mut(), null_mut())
                    != 0
                    && GetLastError() == ERROR_SUCCESS;
        }
        CloseHandle(token);
        done
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn last_error() -> (u32, std::io::Error) {
    // SAFETY: only reads this thread's last error.
    let code = unsafe { GetLastError() };
    (code, std::io::Error::from_raw_os_error(code.cast_signed()))
}

impl Firmware for Variables {
    fn get(&self, name: &str, vendor: &str) -> Result<Option<Vec<u8>>> {
        let (wide_name, guid) = (wide(name), wide(&format!("{{{vendor}}}")));
        let mut buffer = vec![0u8; 4096];
        loop {
            let size = u32::try_from(buffer.len()).map_err(|e| Error(e.to_string()))?;
            // SAFETY: the strings end with a NUL and `size` is the buffer's.
            let read = unsafe {
                GetFirmwareEnvironmentVariableExW(
                    wide_name.as_ptr(),
                    guid.as_ptr(),
                    buffer.as_mut_ptr().cast(),
                    size,
                    null_mut(),
                )
            };
            if read > 0 {
                buffer.truncate(read as usize);
                return Ok(Some(buffer));
            }
            match last_error() {
                (ERROR_ENVVAR_NOT_FOUND, _) => return Ok(None),
                // An empty variable.
                (ERROR_SUCCESS, _) => return Ok(Some(Vec::new())),
                (ERROR_INSUFFICIENT_BUFFER, _) if buffer.len() < 1 << 20 => {
                    buffer.resize(buffer.len() * 4, 0);
                }
                (ERROR_INVALID_FUNCTION, _) => {
                    return error("this system wasn't started through UEFI");
                }
                (_, e) => return error(format!("reading {name}: {e}")),
            }
        }
    }

    fn set(&mut self, name: &str, data: &[u8]) -> Result<()> {
        let (wide_name, guid) = (wide(name), wide(&format!("{{{GLOBAL}}}")));
        let size = u32::try_from(data.len()).map_err(|e| Error(e.to_string()))?;
        // SAFETY: the strings end with a NUL and `size` is `data`'s length.
        let done = unsafe {
            SetFirmwareEnvironmentVariableExW(
                wide_name.as_ptr(),
                guid.as_ptr(),
                data.as_ptr().cast(),
                size,
                ATTRIBUTES,
            )
        };
        if done == 0 {
            return error(format!("writing {name}: {}", last_error().1));
        }
        Ok(())
    }

    fn delete(&mut self, name: &str) -> Result<()> {
        // No data deletes the variable.
        self.set(name, &[])
    }
}

fn powershell(script: &str) -> Result<String> {
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("$ErrorActionPreference = 'Stop'; {script}"))
        // Called from a window, it would otherwise open a console of its own.
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| Error(format!("powershell: {e}")))?;
    if !out.status.success() {
        return error(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The ESP Windows started from, reached by its volume name so it needs no
/// drive letter; or the one mounted at `mount`.
///
/// # Errors
/// If there is none.
pub fn find_esp(mount: Option<&Path>) -> Result<Esp> {
    let text = powershell(
        "Get-Partition | Where-Object { $_.IsSystem -and \
         $_.GptType -eq '{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}' } | ForEach-Object { \
         $s = (Get-Disk -Number $_.DiskNumber).LogicalSectorSize; \
         $v = $_.AccessPaths | Where-Object { $_ -like '\\\\?\\Volume*' } | Select-Object -First 1; \
         $q = [char]34; \
         'N=' + $q + $_.PartitionNumber + $q + ' START=' + $q + ($_.Offset / $s) + $q + \
         ' SIZE=' + $q + ($_.Size / $s) + $q + ' GUID=' + $q + $_.Guid + $q + \
         ' ROOT=' + $q + $v + $q }",
    )?;
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let [line] = lines[..] else {
        return error("couldn't tell which EFI system partition Windows starts from");
    };
    let number = |key| field(line, key).and_then(|v| v.parse::<u64>().ok());
    let read = || {
        Some(Esp {
            root: match mount {
                Some(m) => m.into(),
                None => field(line, "ROOT").filter(|r| !r.is_empty())?.into(),
            },
            partition: Partition {
                number: u32::try_from(number("N")?).ok()?,
                start: number("START")?,
                size: number("SIZE")?,
                guid: field(line, "GUID")?.trim_matches(['{', '}']).into(),
            },
        })
    };
    read().ok_or_else(|| {
        Error(format!(
            "couldn't read the EFI system partition from {line:?}"
        ))
    })
}

/// What stands in the way of installing here.
#[must_use]
pub fn obstacles() -> Vec<Obstacle> {
    let status = powershell(
        "(Get-CimInstance -Namespace root/cimv2/Security/MicrosoftVolumeEncryption \
         -ClassName Win32_EncryptableVolume | \
         Where-Object { $_.DriveLetter -eq $env:SystemDrive }).ProtectionStatus",
    );
    match status.as_deref().map(str::trim) {
        // No answer to read: this Windows has no BitLocker for the drive.
        Ok("0" | "") => Vec::new(),
        Ok(_) => vec![Obstacle::Encryption(
            "BitLocker protects the Windows drive and may ask for its recovery key at the next \
             start: have it at hand"
                .into(),
        )],
        Err(e) => vec![Obstacle::Encryption(format!(
            "couldn't tell whether BitLocker is on ({e}): have its recovery key at hand if it is"
        ))],
    }
}
