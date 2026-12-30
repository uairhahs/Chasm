//! `chasm-install serve`: a program without the rights to change the boot
//! setup (the GUI) asks one that has them, a line of JSON each way.
//!
//! The helper plans, keeps the plan, and carries out only that one, so
//! what is done is what was shown.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::firmware::Firmware;
use crate::platform::{self, Obstacle, Variables};
use crate::sign::Signer;
use crate::{Error, Esp, Plan, Result, apply, flash, rollback, status, uninstall};

/// Where the Chasm to install comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Build {
    File(PathBuf),
    /// The program itself, from a caller that has one built in.
    Included(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Install {
        build: Build,
        first: bool,
        /// A key and its certificate to sign the build with ([`Signer::read`]).
        sign: Vec<PathBuf>,
    },
    Rollback,
    Uninstall,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    Status,
    Plan(Action),
    /// Carry out the last plan.
    Apply {
        recovery_key_ready: bool,
    },
}

/// [`crate::Status`] and what stands in the way, for showing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overview {
    pub secure_boot: bool,
    pub installed: Option<String>,
    /// Why the firmware would refuse the installed build.
    pub refused: Option<String>,
    pub backup: Option<String>,
    pub entry: Option<u16>,
    pub first: bool,
    /// Why Chasm can't be managed here.
    pub managed: Option<String>,
    /// What to have ready because the drive is encrypted.
    pub encryption: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    Status(Overview),
    Planned {
        steps: Vec<String>,
        notes: Vec<String>,
        /// Why the PC may not start Chasm afterwards.
        warning: Option<String>,
    },
    /// The steps that were done, and what stopped the rest.
    Applied {
        done: Vec<String>,
        failed: Option<String>,
    },
    Failed(String),
}

/// The privileged side.
pub struct Session<F> {
    pub esp: Esp,
    pub firmware: F,
    pub obstacles: Vec<Obstacle>,
    plan: Option<Plan>,
}

impl<F: Firmware> Session<F> {
    pub fn new(esp: Esp, firmware: F, obstacles: Vec<Obstacle>) -> Self {
        Self {
            esp,
            firmware,
            obstacles,
            plan: None,
        }
    }

    fn managed(&self) -> Option<String> {
        self.obstacles.iter().find_map(|o| match o {
            Obstacle::Managed(why) => Some(why.clone()),
            Obstacle::Encryption(_) => None,
        })
    }

    fn encryption(&self) -> Option<String> {
        self.obstacles.iter().find_map(|o| match o {
            Obstacle::Encryption(why) => Some(why.clone()),
            Obstacle::Managed(_) => None,
        })
    }

    pub fn answer(&mut self, request: Request) -> Reply {
        let reply = match request {
            Request::Status => self.overview().map(Reply::Status),
            Request::Plan(action) => self.plan(action),
            Request::Apply { recovery_key_ready } => self.apply(recovery_key_ready),
        };
        reply.unwrap_or_else(|e| Reply::Failed(e.0))
    }

    fn overview(&self) -> Result<Overview> {
        let s = status(&self.esp, &self.firmware)?;
        Ok(Overview {
            secure_boot: s.secure_boot,
            installed: s.installed,
            refused: s.trusted.and_then(Result::err).map(|e| e.0),
            backup: s.backup,
            entry: s.entry,
            first: s.first,
            managed: self.managed(),
            encryption: self.encryption(),
        })
    }

    fn plan(&mut self, action: Action) -> Result<Reply> {
        self.plan = None;
        if let Some(why) = self.managed() {
            return Err(Error(why));
        }
        let plan = match action {
            Action::Install { build, first, sign } => {
                let mut bytes = match build {
                    Build::Included(bytes) => bytes,
                    Build::File(path) => std::fs::read(&path)
                        .map_err(|e| Error(format!("{}: {e}", path.display())))?,
                };
                let mut signed_by = None;
                if !sign.is_empty() {
                    let signer = Signer::read(&sign)?;
                    bytes = signer.sign(&bytes)?;
                    signed_by = Some(format!("signed by {}", signer.name()));
                }
                let mut plan = flash(&self.esp, &self.firmware, &bytes, first)?;
                plan.notes.extend(signed_by);
                plan
            }
            Action::Rollback => rollback(&self.esp, &self.firmware)?,
            Action::Uninstall => uninstall(&self.esp, &self.firmware)?,
        };
        let reply = Reply::Planned {
            steps: plan.steps.iter().map(ToString::to_string).collect(),
            notes: plan.notes.clone(),
            warning: plan.warning.clone(),
        };
        self.plan = Some(plan);
        Ok(reply)
    }

    fn apply(&mut self, recovery_key_ready: bool) -> Result<Reply> {
        if let Some(why) = self.encryption().filter(|_| !recovery_key_ready) {
            return Err(Error(why));
        }
        let Some(plan) = self.plan.take() else {
            return Err(Error("there is no plan to carry out".into()));
        };
        let mut done = Vec::new();
        for step in &plan.steps {
            if let Err(e) = apply(&self.esp, &mut self.firmware, step) {
                return Ok(Reply::Applied {
                    done,
                    failed: Some(e.0),
                });
            }
            done.push(step.to_string());
        }
        Ok(Reply::Applied { done, failed: None })
    }
}

impl Session<Variables> {
    /// A session on this PC.
    ///
    /// # Errors
    /// If this program lacks the rights, or the machine can't be read.
    pub fn open(esp: Option<&Path>) -> Result<Self> {
        let firmware = Variables::open()?;
        let esp = platform::find_esp(esp)?;
        Ok(Self::new(esp, firmware, platform::obstacles()))
    }
}

/// Answer each line of `input` on `output` until it ends. `session` is an
/// error when the machine couldn't be read, which is then every answer.
///
/// # Errors
/// If the other side is gone.
pub fn serve<F: Firmware>(
    mut session: Result<Session<F>>,
    input: impl BufRead,
    mut output: impl Write,
) -> std::io::Result<()> {
    for line in input.lines() {
        let reply = match (&mut session, serde_json::from_str(&line?)) {
            (Err(e), _) => Reply::Failed(e.0.clone()),
            (_, Err(e)) => Reply::Failed(format!("not a request: {e}")),
            (Ok(session), Ok(request)) => session.answer(request),
        };
        serde_json::to_writer(&mut output, &reply)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}
