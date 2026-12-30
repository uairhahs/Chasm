//! `chasm-install`: the command line for the `chasm_install` library.

use std::path::PathBuf;
use std::process::ExitCode;

use chasm_install::platform::{self, Obstacle, Variables};
use chasm_install::session::{Session, serve};
use chasm_install::sign::Signer;
use chasm_install::{Error, Esp, Plan, Result, apply, install, rollback, status, uninstall};

const USAGE: &str = "\
usage: chasm-install <command> [options]

  status                 what is installed on this PC
  install <chasm.efi>    install Chasm, or update it to this build
  rollback               put back the build the last update replaced
  serve                  answer the Chasm Flash window (session.rs)
  uninstall              remove Chasm (its config and themes stay)

  --dry-run              show what would be done, and do nothing
  --first                put an existing Chasm entry first in the boot order
  --esp <folder>         where the EFI system partition is mounted
  --key <db.key>         sign the build for Secure Boot with this key
  --cert <db.pem>        the key's certificate, if it isn't next to the key
  --recovery-key-ready   go on although BitLocker is on
";

#[derive(Default)]
struct Args {
    words: Vec<String>,
    esp: Option<PathBuf>,
    dry_run: bool,
    first: bool,
    key_ready: bool,
    sign: Vec<PathBuf>,
}

fn parse(mut args: impl Iterator<Item = String>) -> Option<Args> {
    let mut parsed = Args::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dry-run" => parsed.dry_run = true,
            "--first" => parsed.first = true,
            "--recovery-key-ready" => parsed.key_ready = true,
            "--esp" => parsed.esp = Some(args.next()?.into()),
            "--key" | "--cert" => parsed.sign.push(args.next()?.into()),
            option if option.starts_with('-') => return None,
            _ => parsed.words.push(arg),
        }
    }
    Some(parsed)
}

fn show_status(esp: &Esp, firmware: &Variables) -> Result<()> {
    let s = status(esp, firmware)?;
    let on = |b| if b { "on" } else { "off" };
    println!("EFI system partition: {}", esp.root.display());
    println!("Secure Boot: {}", on(s.secure_boot));
    println!(
        "Chasm: {}",
        s.installed.as_deref().unwrap_or("not installed")
    );
    match s.trusted {
        Some(Ok(())) => println!("Signature: trusted by this PC's firmware"),
        Some(Err(e)) => println!("Signature: refused by this PC's firmware: {e}"),
        None => {}
    }
    println!("Earlier build: {}", s.backup.as_deref().unwrap_or("none"));
    match s.entry {
        Some(n) if s.first => println!("Firmware entry: Boot{n:04X}, first in the boot order"),
        Some(n) => println!("Firmware entry: Boot{n:04X}, not first in the boot order"),
        None => println!("Firmware entry: none"),
    }
    Ok(())
}

fn check_obstacles(args: &Args) -> Result<()> {
    for obstacle in platform::obstacles() {
        match obstacle {
            Obstacle::Managed(why) => return Err(Error(why)),
            Obstacle::Encryption(why) if args.key_ready || args.dry_run => println!("note: {why}"),
            Obstacle::Encryption(why) => {
                return Err(Error(format!("{why}, then add --recovery-key-ready")));
            }
        }
    }
    Ok(())
}

fn carry_out(esp: &Esp, firmware: &mut Variables, plan: &Plan, dry_run: bool) -> Result<()> {
    if let Some(warning) = &plan.warning {
        println!("warning: {warning}");
    }
    for note in &plan.notes {
        println!("note: {note}");
    }
    for step in &plan.steps {
        println!("{}{step}", if dry_run { "would " } else { "" });
        if !dry_run {
            apply(esp, firmware, step)?;
        }
    }
    println!(
        "{}",
        match (plan.steps.is_empty(), dry_run) {
            (true, _) => "nothing to do",
            (_, true) => "dry run: nothing was changed",
            _ => "done",
        }
    );
    Ok(())
}

fn run(args: &Args) -> Result<()> {
    let words: Vec<&str> = args.words.iter().map(String::as_str).collect();
    let (["status" | "rollback" | "uninstall" | "serve"] | ["install", _]) = words[..] else {
        return Err(Error(USAGE.into()));
    };
    if words[0] == "serve" {
        let session = Session::open(args.esp.as_deref());
        return serve(session, std::io::stdin().lock(), std::io::stdout())
            .map_err(|e| Error(e.to_string()));
    }
    let mut firmware = Variables::open()?;
    let esp = platform::find_esp(args.esp.as_deref())?;
    if words[0] == "status" {
        return show_status(&esp, &firmware);
    }
    check_obstacles(args)?;
    let plan = match words[..] {
        ["install", file] => {
            let mut build = std::fs::read(file).map_err(|e| Error(format!("{file}: {e}")))?;
            if !args.sign.is_empty() {
                let signer = Signer::read(&args.sign)?;
                build = signer.sign(&build)?;
                println!("note: signed by {}", signer.name());
            }
            install(&esp, &firmware, &build, args.first)?
        }
        ["rollback"] => rollback(&esp, &firmware)?,
        _ => uninstall(&esp, &firmware)?,
    };
    carry_out(&esp, &mut firmware, &plan, args.dry_run)
}

fn main() -> ExitCode {
    let Some(args) = parse(std::env::args().skip(1)) else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("chasm-install: {e}");
            ExitCode::FAILURE
        }
    }
}
