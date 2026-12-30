//! What reads and changes the boot setup for the window: on Linux
//! `chasm-install serve`, started with administrator rights; on Windows
//! this program itself, which has them, so that it is a single file.

use std::path::Path;

use chasm_install::session::{Reply, Request};

/// What answers the window's requests; it may block.
pub trait Helper: Send {
    fn ask(&mut self, request: &Request) -> Reply;
}

#[cfg(windows)]
pub use own::ThisPc;
#[cfg(unix)]
pub use program::ThisPc;

/// On Windows, start this program again as administrator (Windows asks)
/// and say whether it did; elsewhere only the helper needs the rights.
#[must_use]
pub fn restart_elevated(build: Option<&Path>) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // Reading the boot order takes the rights this is about.
        if chasm_install::platform::Variables::open().is_ok() {
            return false;
        }
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        // Passed as variables, so no quoting can change the command.
        let build = build.map(|b| format!(" \"{}\"", b.display()));
        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(
                "$ErrorActionPreference = 'Stop'; Start-Process -Verb RunAs \
                 -FilePath $env:CHASM_SETUP_EXE -ArgumentList $env:CHASM_SETUP_ARGS",
            )
            .env("CHASM_SETUP_EXE", exe)
            .env(
                "CHASM_SETUP_ARGS",
                format!("--elevated{}", build.unwrap_or_default()),
            )
            .creation_flags(0x0800_0000)
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(not(windows))]
    {
        let _ = build;
        false
    }
}

/// This program, which has the rights.
#[cfg(windows)]
mod own {
    use chasm_install::platform::Variables;
    use chasm_install::session::{Reply, Request, Session};

    #[derive(Default)]
    pub struct ThisPc(Option<Session<Variables>>);

    impl super::Helper for ThisPc {
        fn ask(&mut self, request: &Request) -> Reply {
            let session = match self.0.take() {
                Some(session) => session,
                None => match Session::open(None) {
                    Ok(session) => session,
                    Err(e) => return Reply::Failed(e.0),
                },
            };
            self.0.insert(session).answer(request.clone())
        }
    }
}

#[cfg(unix)]
mod program {
    use std::io::{BufRead, BufReader, Read as _, Write};
    use std::path::{Path, PathBuf};
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

    use chasm_install::session::{Reply, Request};

    use super::Helper;

    /// The `chasm-install` next to this program, started at the first request.
    #[derive(Default)]
    pub struct ThisPc(Option<Running>);

    struct Running {
        child: Child,
        input: ChildStdin,
        output: BufReader<ChildStdout>,
    }

    fn program() -> Result<PathBuf, String> {
        let name = "chasm-install";
        std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join(name)))
            .filter(|p| p.is_file())
            .ok_or_else(|| format!("{name} is missing: keep it in the same folder as this program"))
    }

    /// The command for `program`, asking for the administrator's password where
    /// this program runs without their rights.
    fn command(program: &Path) -> Command {
        use std::os::unix::fs::MetadataExt as _;
        let root = std::fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0);
        if root {
            return Command::new(program);
        }
        let mut command = Command::new("pkexec");
        command.arg(program);
        command
    }

    impl ThisPc {
        fn start() -> Result<Running, String> {
            let mut child = command(&program()?)
                .arg("serve")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| match e.kind() {
                    std::io::ErrorKind::NotFound => {
                        "pkexec is missing: start this program as root instead".to_owned()
                    }
                    _ => format!("starting chasm-install: {e}"),
                })?;
            let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
                return Err("starting chasm-install: no pipes".into());
            };
            Ok(Running {
                child,
                input,
                output: BufReader::new(output),
            })
        }

        fn try_ask(&mut self, request: &Request) -> Result<Reply, String> {
            let mut running = match self.0.take() {
                Some(running) => running,
                None => Self::start()?,
            };
            let mut line = serde_json::to_string(request).map_err(|e| e.to_string())?;
            line.push('\n');
            let mut reply = String::new();
            let sent = running
                .input
                .write_all(line.as_bytes())
                .and_then(|()| running.input.flush())
                .and_then(|()| running.output.read_line(&mut reply));
            if !matches!(sent, Ok(n) if n > 0) {
                drop(running.input);
                let code = running.child.wait().ok().and_then(|s| s.code());
                let mut said = String::new();
                if let Some(mut errors) = running.child.stderr.take() {
                    let _ = errors.read_to_string(&mut said);
                }
                // pkexec's answer when its password window is closed.
                if code == Some(126) {
                    return Err("administrator rights are needed, and were not given".into());
                }
                let said = said.trim();
                return Err(if said.is_empty() {
                    "chasm-install stopped unexpectedly".into()
                } else {
                    format!("couldn't start chasm-install as administrator: {said}")
                });
            }
            let reply = serde_json::from_str(&reply).map_err(|e| format!("chasm-install: {e}"))?;
            self.0 = Some(running);
            Ok(reply)
        }
    }

    impl Helper for ThisPc {
        fn ask(&mut self, request: &Request) -> Reply {
            self.try_ask(request).unwrap_or_else(Reply::Failed)
        }
    }
}
