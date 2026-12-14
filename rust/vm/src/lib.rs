//! QEMU + OVMF harness for chasm's end-to-end tests.
//!
//! Each test builds a FAT ESP image (mtools), boots it headless with KVM,
//! reads the serial console, and can inject input through QMP.
#![allow(clippy::missing_panics_doc, reason = "test harness: panicking is how it fails")]

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Workspace root (`rust/`).
fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// Build an EFI binary of this workspace and return its path.
///
/// # Panics
/// If the build fails.
#[must_use]
pub fn efi(package: &str) -> PathBuf {
    let status = Command::new(env!("CARGO"))
        .args([
            "build",
            "--release",
            "--target",
            "x86_64-unknown-uefi",
            "-p",
            package,
        ])
        .current_dir(workspace())
        .status()
        .expect("run cargo");
    assert!(status.success(), "building {package} failed");
    workspace().join(format!("target/x86_64-unknown-uefi/release/{package}.efi"))
}

/// edk2's USB pointer drivers (`UsbMouseDxe.efi`, `UsbMouseAbsolutePointerDxe.efi`),
/// built from source with Nix (`vm/drivers.nix`). OVMF has no mouse driver.
///
/// # Panics
/// If `nix-build` is missing or fails.
#[must_use]
pub fn usb_pointer_drivers() -> PathBuf {
    let out = Command::new("nix-build")
        .arg(workspace().join("vm/drivers.nix"))
        .args(["-I", "nixpkgs=flake:nixpkgs", "--no-out-link"])
        .output()
        .expect("nix-build (the USB pointer drivers are built with Nix)");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    PathBuf::from(String::from_utf8(out.stdout).unwrap().trim())
}

/// Firmware from the QEMU package: OVMF code (plain or Secure Boot) and a vars template.
fn firmware(file: &str) -> PathBuf {
    let qemu = which("qemu-system-x86_64");
    let share = qemu.parent().unwrap().parent().unwrap().join("share/qemu");
    share.join(file)
}

fn which(program: &str) -> PathBuf {
    std::env::var_os("PATH")
        .and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|d| d.join(program))
                .find(|p| p.exists())
        })
        .unwrap_or_else(|| panic!("{program} not on PATH"))
        .canonicalize()
        .unwrap()
}

/// A scratch directory for one test, removed on drop.
pub struct Scratch(PathBuf);

impl Scratch {
    /// # Panics
    /// If the directory cannot be created.
    #[must_use]
    pub fn new(name: &str) -> Self {
        let dir = workspace()
            .join("target/vm")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if std::env::var_os("CHASM_VM_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// Files to put on the ESP, by their path on it (`EFI/BOOT/BOOTX64.EFI`).
#[derive(Default)]
pub struct Esp {
    files: Vec<(String, Vec<u8>)>,
}

impl Esp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a file.
    #[must_use]
    pub fn file(mut self, path: &str, contents: impl Into<Vec<u8>>) -> Self {
        self.files
            .push((path.trim_start_matches('/').to_owned(), contents.into()));
        self
    }

    /// Add a file copied from the host.
    ///
    /// # Panics
    /// If the file cannot be read.
    #[must_use]
    pub fn copy(self, path: &str, from: &Path) -> Self {
        let bytes = std::fs::read(from).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
        self.file(path, bytes)
    }

    /// Write a 64 MiB FAT image holding the files.
    fn image(&self, scratch: &Scratch) -> PathBuf {
        let img = scratch.path().join("esp.img");
        let staged = scratch.path().join("staged");
        run(Command::new("truncate").args(["-s", "64M"]).arg(&img));
        run(Command::new("mformat")
            .arg("-i")
            .arg(&img)
            .args(["-F", "::"]));
        let mut dirs = std::collections::BTreeSet::new();
        for (path, contents) in &self.files {
            let mut parent = Path::new(path).parent();
            while let Some(p) = parent.filter(|p| !p.as_os_str().is_empty()) {
                dirs.insert(p.to_path_buf());
                parent = p.parent();
            }
            let host = staged.join(path);
            std::fs::create_dir_all(host.parent().unwrap()).unwrap();
            std::fs::write(&host, contents).unwrap();
        }
        for dir in &dirs {
            run(Command::new("mmd")
                .arg("-i")
                .arg(&img)
                .arg(format!("::/{}", dir.display())));
        }
        for (path, _) in &self.files {
            run(Command::new("mcopy")
                .arg("-i")
                .arg(&img)
                .arg(staged.join(path))
                .arg(format!("::/{path}")));
        }
        img
    }
}

fn run(cmd: &mut Command) {
    let out = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Read a file from a FAT image (mtools).
///
/// # Panics
/// If mtools fails for a reason other than a missing file.
#[must_use]
pub fn read_from_image(img: &Path, path: &str) -> Option<Vec<u8>> {
    let out = Command::new("mtype")
        .arg("-i")
        .arg(img)
        .arg(format!("::/{path}"))
        .output()
        .unwrap();
    out.status.success().then_some(out.stdout)
}

/// How to start the VM.
#[derive(Clone, Copy, Default)]
pub struct Options {
    /// Attach a USB mouse (relative pointer).
    pub usb_mouse: bool,
    /// Attach a USB tablet (absolute pointer).
    pub usb_tablet: bool,
    /// Boot with Secure Boot firmware.
    pub secure_boot: bool,
}

/// A running VM.
pub struct Vm {
    child: Child,
    serial: Arc<Mutex<String>>,
    qmp: Option<UnixStream>,
    /// The ESP image, for reading what chasm wrote.
    pub esp: PathBuf,
}

impl Vm {
    /// Boot `esp` in a fresh VM.
    ///
    /// # Panics
    /// If QEMU cannot be started.
    #[must_use]
    pub fn boot(scratch: &Scratch, esp: &Esp, options: Options) -> Self {
        let img = esp.image(scratch);
        let vars = scratch.path().join("vars.fd");
        std::fs::copy(firmware("edk2-i386-vars.fd"), &vars).unwrap();
        // Copied from the read-only Nix store: make it writable for the firmware.
        let mut perms = std::fs::metadata(&vars).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o644);
        std::fs::set_permissions(&vars, perms).unwrap();
        let code = firmware(if options.secure_boot {
            "edk2-x86_64-secure-code.fd"
        } else {
            "edk2-x86_64-code.fd"
        });
        let qmp_path = scratch.path().join("qmp.sock");
        let mut cmd = Command::new("qemu-system-x86_64");
        cmd.args([
            "-machine",
            "q35,smm=on,i8042=off",
            "-accel",
            "kvm",
            "-m",
            "512",
            "-display",
            "none",
        ])
        .args(["-global", "driver=cfi.pflash01,property=secure,value=on"])
        .arg("-drive")
        .arg(format!(
            "if=pflash,format=raw,unit=0,readonly=on,file={}",
            code.display()
        ))
        .arg("-drive")
        .arg(format!(
            "if=pflash,format=raw,unit=1,file={}",
            vars.display()
        ))
        .arg("-drive")
        .arg(format!("if=none,id=esp,format=raw,file={}", img.display()))
        .args(["-device", "virtio-blk-pci,drive=esp,bootindex=0"])
        .args([
            "-device",
            "qemu-xhci,id=xhci",
            "-device",
            "usb-kbd,bus=xhci.0",
        ])
        .args(["-nic", "none", "-no-reboot", "-serial", "stdio"])
        .arg("-qmp")
        .arg(format!("unix:{},server=on,wait=off", qmp_path.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
        if options.usb_mouse {
            cmd.args(["-device", "usb-mouse,bus=xhci.0"]);
        }
        if options.usb_tablet {
            cmd.args(["-device", "usb-tablet,bus=xhci.0"]);
        }
        let mut child = cmd.spawn().expect("start qemu");
        let serial = Arc::new(Mutex::new(String::new()));
        let mut out = child.stdout.take().unwrap();
        let sink = Arc::clone(&serial);
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = out.read(&mut buf) {
                if n == 0 {
                    break;
                }
                sink.lock()
                    .unwrap()
                    .push_str(&String::from_utf8_lossy(&buf[..n]));
            }
        });
        let qmp = connect_qmp(&qmp_path);
        Self {
            child,
            serial,
            qmp,
            esp: img,
        }
    }

    /// Wait up to `timeout` for `needle` on the serial console; return the
    /// line containing it.
    #[must_use]
    pub fn wait_for(&self, needle: &str, timeout: Duration) -> Option<String> {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if let Some(line) = self
                .serial
                .lock()
                .unwrap()
                .lines()
                .find(|l| l.contains(needle))
            {
                return Some(line.to_owned());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    /// Everything the serial console printed so far.
    #[must_use]
    pub fn serial(&self) -> String {
        self.serial.lock().unwrap().clone()
    }

    /// Send a QMP command (JSON object text) and return the reply line, or
    /// an empty string if the VM has already gone (e.g. powered off).
    ///
    /// # Panics
    /// If QMP never connected.
    pub fn qmp(&mut self, command: &str) -> String {
        let stream = self.qmp.as_mut().expect("QMP connected");
        let send = stream
            .write_all(command.as_bytes())
            .and_then(|()| stream.write_all(b"\n"));
        let Ok(clone) = send.and_then(|()| stream.try_clone()) else {
            return String::new();
        };
        let mut reader = BufReader::new(clone);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => return String::new(),
                Ok(_) if line.contains("\"return\"") || line.contains("\"error\"") => return line,
                Ok(_) => {}
            }
        }
    }

    /// Press and release a key (QEMU key name, e.g. `ret`, `right`).
    pub fn key(&mut self, key: &str) {
        let mut cmd = String::new();
        write!(
            cmd,
            r#"{{"execute":"send-key","arguments":{{"keys":[{{"type":"qcode","data":"{key}"}}]}}}}"#
        )
        .unwrap();
        self.qmp(&cmd);
    }

    /// Input events in QMP `input-send-event` form, e.g.
    /// `{"type":"rel","data":{"axis":"x","value":10}}`.
    pub fn input(&mut self, events: &[&str]) {
        let cmd = format!(
            r#"{{"execute":"input-send-event","arguments":{{"events":[{}]}}}}"#,
            events.join(",")
        );
        self.qmp(&cmd);
    }

    /// Wait for the VM to exit; kill it after `timeout`.
    pub fn wait_exit(&mut self, timeout: Duration) {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if self.child.try_wait().unwrap().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Vm {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn connect_qmp(path: &Path) -> Option<UnixStream> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if let Ok(mut stream) = UnixStream::connect(path) {
            let mut reader = BufReader::new(stream.try_clone().ok()?);
            let mut greeting = String::new();
            reader.read_line(&mut greeting).ok()?;
            stream
                .write_all(b"{\"execute\":\"qmp_capabilities\"}\n")
                .ok()?;
            let mut reply = String::new();
            reader.read_line(&mut reply).ok()?;
            return Some(stream);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}
