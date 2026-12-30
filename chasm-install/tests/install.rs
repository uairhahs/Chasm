//! Seam: the plans and their effect, on a folder standing in for the ESP
//! and firmware variables held in memory. Signatures are tested in
//! `vm/tests/install.rs`, which has signing tools.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chasm_core::bootnext::{LoadOption, encode_order, parse_order};
use chasm_install::firmware::{Firmware, GLOBAL};
use chasm_install::platform::Obstacle;
use chasm_install::session::{Action, Build, Reply, Request, Session, serve};
use chasm_install::{
    Error, Esp, LOADER, Partition, Plan, Result, Step, apply, install, rollback, status, uninstall,
};

const GUID: &str = "cc8ced51-0102-4304-8506-0708090a0b0c";

#[derive(Default)]
struct Fake {
    variables: BTreeMap<String, Vec<u8>>,
    drops_writes: bool,
}

impl Firmware for Fake {
    fn get(&self, name: &str, vendor: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.variables.get(&format!("{name}-{vendor}")).cloned())
    }
    fn set(&mut self, name: &str, data: &[u8]) -> Result<()> {
        if !self.drops_writes {
            self.variables
                .insert(format!("{name}-{GLOBAL}"), data.to_vec());
        }
        Ok(())
    }
    fn delete(&mut self, name: &str) -> Result<()> {
        self.variables
            .remove(&format!("{name}-{GLOBAL}"))
            .map(|_| ())
            .ok_or_else(|| Error("no such variable".into()))
    }
}

impl Fake {
    /// A PC that starts Windows from Boot0000.
    fn with_windows() -> Self {
        let mut fake = Self::default();
        // File(\w.efi), end.
        let mut path = vec![4, 4, 18, 0];
        path.extend(
            "\\w.efi"
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes),
        );
        path.extend([0x7f, 0xff, 4, 0]);
        let windows = LoadOption::new("Windows Boot Manager", path).encode();
        fake.set("Boot0000", &windows).unwrap();
        fake.set("BootOrder", &encode_order(&[0])).unwrap();
        fake
    }
    fn order(&self) -> Vec<u16> {
        parse_order(&self.get("BootOrder", GLOBAL).unwrap().unwrap())
    }
}

struct Pc {
    esp: Esp,
    firmware: Fake,
}

impl Pc {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("chasm-install-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let partition = Partition {
            number: 1,
            start: 2048,
            size: 532_480,
            guid: GUID.into(),
        };
        Self {
            esp: Esp { root, partition },
            firmware: Fake::with_windows(),
        }
    }
    fn file(&self, name: &str) -> PathBuf {
        self.esp.root.join("EFI/chasm").join(name)
    }
    fn carry_out(&mut self, plan: &Plan) {
        for step in &plan.steps {
            apply(&self.esp, &mut self.firmware, step).unwrap();
        }
    }
    fn install(&mut self, build: &[u8]) {
        let plan = install(&self.esp, &self.firmware, build, false).unwrap();
        self.carry_out(&plan);
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.esp.root);
    }
}

/// The least an x86-64 EFI program can be, with Chasm's marks in it.
fn build(version: &str) -> Vec<u8> {
    let mut b = vec![0u8; 0x200];
    b[..2].copy_from_slice(b"MZ");
    b[0x3c] = 0x40;
    b[0x40..0x44].copy_from_slice(b"PE\0\0");
    b[0x44..0x46].copy_from_slice(&0x8664u16.to_le_bytes());
    b[0x54..0x56].copy_from_slice(&240u16.to_le_bytes()); // optional header's size
    b[0x58..0x5a].copy_from_slice(&0x20bu16.to_le_bytes()); // PE32+
    b[0x58 + 68] = 10; // EFI application
    b[0x58 + 108] = 16; // data directories
    b.extend(format!("chasm.previous.log Chasm {version}\n").bytes());
    b
}

#[test]
fn a_first_install_writes_chasm_a_config_and_a_first_boot_entry() {
    let mut pc = Pc::new("first");
    pc.install(&build("0.3.0"));
    assert_eq!(
        std::fs::read(pc.file("chasm_x64.efi")).unwrap(),
        build("0.3.0")
    );
    let config = std::fs::read_to_string(pc.file("config.conf")).unwrap();
    assert!(config.contains("scanfor"), "{config}");
    // Windows stays, second.
    assert_eq!(pc.firmware.order(), [1, 0]);
    let entry = pc.firmware.get("Boot0001", GLOBAL).unwrap().unwrap();
    let entry = LoadOption::decode(&entry).unwrap();
    assert!(entry.is_active());
    assert_eq!(entry.description, "Chasm");
    assert_eq!(entry.file_path().as_deref(), Some(LOADER));
    assert_eq!(entry.partition_guid().as_deref(), Some(GUID));

    let s = status(&pc.esp, &pc.firmware).unwrap();
    assert_eq!(s.installed.as_deref(), Some("0.3.0"));
    assert_eq!((s.entry, s.first, s.backup), (Some(1), true, None));
}

#[test]
fn an_update_changes_only_the_binary_and_keeps_the_old_one() {
    let mut pc = Pc::new("update");
    pc.install(&build("0.3.0"));
    std::fs::write(pc.file("config.conf"), "timeout 3\n").unwrap();
    // The user has since put Windows first.
    pc.firmware
        .set("BootOrder", &encode_order(&[0, 1]))
        .unwrap();
    let before = pc.firmware.variables.clone();
    pc.install(&build("0.4.0"));
    assert_eq!(
        std::fs::read(pc.file("chasm_x64.efi")).unwrap(),
        build("0.4.0")
    );
    assert_eq!(
        std::fs::read(pc.file("chasm_x64.efi.previous")).unwrap(),
        build("0.3.0")
    );
    assert_eq!(
        std::fs::read_to_string(pc.file("config.conf")).unwrap(),
        "timeout 3\n"
    );
    assert_eq!(pc.firmware.variables, before);
    let left: Vec<_> = std::fs::read_dir(pc.file(""))
        .unwrap()
        .map(|f| f.unwrap().file_name())
        .filter(|f| f.to_string_lossy().ends_with(".new"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn the_same_build_again_is_nothing_to_do() {
    let mut pc = Pc::new("again");
    pc.install(&build("0.3.0"));
    let plan = install(&pc.esp, &pc.firmware, &build("0.3.0"), false).unwrap();
    assert_eq!(plan.steps, []);
}

#[test]
fn first_puts_an_existing_entry_back_in_front() {
    let mut pc = Pc::new("reorder");
    pc.install(&build("0.3.0"));
    pc.firmware
        .set("BootOrder", &encode_order(&[0, 1]))
        .unwrap();
    let plan = install(&pc.esp, &pc.firmware, &build("0.3.0"), true).unwrap();
    assert_eq!(plan.steps, [Step::SetOrder(vec![1, 0])]);
}

#[test]
fn rollback_swaps_the_two_builds() {
    let mut pc = Pc::new("rollback");
    assert!(rollback(&pc.esp, &pc.firmware).is_err());
    pc.install(&build("0.3.0"));
    pc.install(&build("0.4.0"));
    let plan = rollback(&pc.esp, &pc.firmware).unwrap();
    pc.carry_out(&plan);
    let s = status(&pc.esp, &pc.firmware).unwrap();
    assert_eq!(s.installed.as_deref(), Some("0.3.0"));
    assert_eq!(s.backup.as_deref(), Some("0.4.0"));
}

#[test]
fn uninstall_leaves_the_config_and_the_other_entries() {
    let mut pc = Pc::new("uninstall");
    let before = pc.firmware.variables.clone();
    pc.install(&build("0.3.0"));
    let plan = uninstall(&pc.esp, &pc.firmware).unwrap();
    pc.carry_out(&plan);
    assert_eq!(pc.firmware.variables, before);
    assert!(!pc.file("chasm_x64.efi").exists());
    assert!(pc.file("config.conf").exists());
}

#[test]
fn uninstall_refuses_to_leave_nothing_to_boot() {
    let mut pc = Pc::new("last");
    pc.install(&build("0.3.0"));
    pc.firmware.set("BootOrder", &encode_order(&[1])).unwrap();
    let e = uninstall(&pc.esp, &pc.firmware).unwrap_err();
    assert!(e.0.contains("only boot loader"), "{e}");
}

#[test]
fn other_files_are_refused() {
    let pc = Pc::new("other");
    let e = install(&pc.esp, &pc.firmware, b"not a program", false).unwrap_err();
    assert!(e.0.contains("not an x86-64 EFI program"), "{e}");
    let mut other = build("0.3.0");
    other.truncate(0x200);
    let e = install(&pc.esp, &pc.firmware, &other, false).unwrap_err();
    assert!(e.0.contains("not Chasm"), "{e}");
}

#[test]
fn hidden_boot_variables_are_left_alone() {
    let mut pc = Pc::new("hidden");
    pc.firmware = Fake::default();
    let plan = install(&pc.esp, &pc.firmware, &build("0.3.0"), false).unwrap();
    assert!(plan.steps.iter().all(|s| matches!(s, Step::Write { .. })));
    assert!(plan.notes.iter().any(|n| n.contains("no BootOrder")));
}

#[test]
fn firmware_that_drops_a_write_is_noticed() {
    let mut pc = Pc::new("drops");
    pc.firmware.drops_writes = true;
    let step = Step::SetOrder(vec![3]);
    let e = apply(&pc.esp, &mut pc.firmware, &step).unwrap_err();
    assert!(e.0.contains("did not keep"), "{e}");
}

#[test]
fn an_entry_number_the_order_still_names_is_not_reused() {
    let mut pc = Pc::new("dangling");
    pc.firmware
        .set("BootOrder", &encode_order(&[0, 1]))
        .unwrap();
    pc.install(&build("0.3.0"));
    assert_eq!(pc.firmware.order(), [2, 0, 1]);
}

fn session(name: &str, obstacles: Vec<Obstacle>) -> (Pc, Session<Fake>, PathBuf) {
    let pc = Pc::new(name);
    let build_file = pc.esp.root.join("new.efi");
    std::fs::write(&build_file, build("0.3.0")).unwrap();
    let session = Session::new(pc.esp.clone(), Fake::with_windows(), obstacles);
    (pc, session, build_file)
}

fn install_request(build: PathBuf) -> Request {
    Request::Plan(Action::Install {
        build: Build::File(build),
        first: false,
        sign: Vec::new(),
    })
}

#[test]
fn a_session_does_what_it_planned_once() {
    let (pc, mut session, file) = session("session", Vec::new());
    let Reply::Planned { steps, .. } = session.answer(install_request(file.clone())) else {
        panic!("no plan");
    };
    // Swapping the file after the plan was shown changes nothing.
    std::fs::write(&file, build("6.6.6")).unwrap();
    let apply = Request::Apply {
        recovery_key_ready: false,
    };
    let applied = Reply::Applied {
        done: steps,
        failed: None,
    };
    assert_eq!(session.answer(apply.clone()), applied);
    assert_eq!(
        std::fs::read(pc.file("chasm_x64.efi")).unwrap(),
        build("0.3.0")
    );
    assert!(matches!(session.answer(apply), Reply::Failed(_)));
}

#[test]
fn a_session_minds_what_stands_in_the_way() {
    let (_pc, mut managed, file) = session("managed", vec![Obstacle::Managed("NixOS".into())]);
    assert_eq!(
        managed.answer(install_request(file)),
        Reply::Failed("NixOS".into())
    );

    let (_pc, mut encrypted, file) = session("encrypted", vec![Obstacle::Encryption("key".into())]);
    encrypted.answer(install_request(file));
    let apply = |recovery_key_ready| Request::Apply { recovery_key_ready };
    assert_eq!(encrypted.answer(apply(false)), Reply::Failed("key".into()));
    assert!(matches!(
        encrypted.answer(apply(true)),
        Reply::Applied { failed: None, .. }
    ));
}

#[test]
fn a_build_can_come_with_the_request() {
    let (pc, mut session, _) = session("included", Vec::new());
    let request = Request::Plan(Action::Install {
        build: Build::Included(build("0.4.0")),
        first: false,
        sign: Vec::new(),
    });
    assert!(matches!(session.answer(request), Reply::Planned { .. }));
    session.answer(Request::Apply {
        recovery_key_ready: false,
    });
    assert_eq!(
        std::fs::read(pc.file("chasm_x64.efi")).unwrap(),
        build("0.4.0")
    );
}

#[test]
fn serve_answers_every_line() {
    let (_pc, session, _) = session("serve", Vec::new());
    let input = format!(
        "{}\nnonsense\n",
        serde_json::to_string(&Request::Status).unwrap()
    );
    let mut output = Vec::new();
    serve(Ok(session), input.as_bytes(), &mut output).unwrap();
    let replies: Vec<Reply> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(matches!(replies[..], [Reply::Status(_), Reply::Failed(_)]));
}

#[test]
fn a_session_flashes_the_same_build_again_and_keeps_the_backup() {
    let (pc, mut session, file) = session("reflash", Vec::new());
    let apply = Request::Apply {
        recovery_key_ready: false,
    };
    for version in ["0.2.0", "0.3.0", "0.3.0"] {
        std::fs::write(&file, build(version)).unwrap();
        let Reply::Planned { steps, notes, .. } = session.answer(install_request(file.clone()))
        else {
            panic!("no plan");
        };
        assert!(!steps.is_empty() && notes.is_empty(), "{steps:?} {notes:?}");
        assert!(matches!(
            session.answer(apply.clone()),
            Reply::Applied { failed: None, .. }
        ));
    }
    let Reply::Status(o) = session.answer(Request::Status) else {
        panic!("no status");
    };
    assert_eq!(o.installed.as_deref(), Some("0.3.0"));
    assert_eq!(o.backup.as_deref(), Some("0.2.0"));
    drop(pc);
}
