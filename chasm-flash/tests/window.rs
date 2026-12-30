//! Seam: the window, clicked in GPUI's test platform, with a helper that
//! answers from memory.

use std::sync::{Arc, Mutex};

use chasm_flash::helper::Helper;
use chasm_flash::view::{Flasher, Page, bind_keys};
use chasm_install::session::{Action, Build, Overview, Reply, Request};
use gpui::{Entity, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext};

#[derive(Clone, Default)]
struct Fake {
    overview: Overview,
    asked: Arc<Mutex<Vec<Request>>>,
    broken: bool,
}

impl Helper for Fake {
    fn ask(&mut self, request: &Request) -> Reply {
        self.asked.lock().unwrap().push(request.clone());
        if self.broken {
            return Reply::Failed("no rights".into());
        }
        match request {
            Request::Status => Reply::Status(self.overview.clone()),
            Request::Plan(_) => Reply::Planned {
                steps: vec!["write Chasm".into()],
                notes: Vec::new(),
                warning: self.overview.secure_boot.then(|| "not signed".into()),
            },
            Request::Apply { .. } => Reply::Applied {
                done: vec!["write Chasm".into()],
                failed: None,
            },
        }
    }
}

fn open<'a>(
    fake: &Fake,
    build: Option<&str>,
    cx: &'a mut TestAppContext,
) -> (Entity<Flasher>, &'a mut VisualTestContext) {
    let (fake, build) = (fake.clone(), build.map(|b| Build::File(b.into())));
    let (view, cx) =
        cx.add_window_view(|window, cx| Flasher::new(Box::new(fake), build, window, cx));
    cx.run_until_parked();
    (view, cx)
}

fn click(name: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(name).expect(name).center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

/// Press and release each of `keys`; GPUI clicks when Enter is released.
fn press(keys: &'static str, cx: &mut VisualTestContext) {
    for key in keys.split(' ') {
        cx.simulate_keystrokes(key);
        cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse(key).unwrap(),
        });
    }
    cx.run_until_parked();
}

fn page(view: &Entity<Flasher>, cx: &mut VisualTestContext) -> Page {
    view.read_with(cx, |v, _| v.page.clone())
}

#[gpui::test]
fn installing_shows_the_plan_before_anything_is_done(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let (view, cx) = open(&fake, Some("/chasm.efi"), cx);
    assert_eq!(page(&view, cx), Page::Overview);
    assert!(cx.debug_bounds("uninstall").is_none());
    click("install", cx);
    assert!(matches!(page(&view, cx), Page::Plan { .. }));
    let plan = Request::Plan(Action::Install {
        build: Build::File("/chasm.efi".into()),
        first: false,
        sign: Vec::new(),
    });
    assert_eq!(*fake.asked.lock().unwrap(), [Request::Status, plan]);
    click("apply", cx);
    assert!(matches!(page(&view, cx), Page::Done { failed: None, .. }));
    click("back", cx);
    assert_eq!(page(&view, cx), Page::Overview);
}

#[gpui::test]
fn an_encrypted_drive_needs_the_recovery_key_first(cx: &mut TestAppContext) {
    let fake = Fake {
        overview: Overview {
            installed: Some("0.3.0".into()),
            encryption: Some("BitLocker is on".into()),
            ..Overview::default()
        },
        ..Fake::default()
    };
    let (view, cx) = open(&fake, None, cx);
    assert!(cx.debug_bounds("install").is_none(), "no build is chosen");
    click("uninstall", cx);
    assert!(cx.debug_bounds("apply").is_none());
    click("key-ready", cx);
    click("apply", cx);
    assert!(matches!(page(&view, cx), Page::Done { .. }));
    assert_eq!(
        fake.asked.lock().unwrap().last(),
        Some(&Request::Apply {
            recovery_key_ready: true
        })
    );
}

#[gpui::test]
fn secure_boot_is_explained_before_installing(cx: &mut TestAppContext) {
    for secure_boot in [true, false] {
        let fake = Fake {
            overview: Overview {
                secure_boot,
                ..Overview::default()
            },
            ..Fake::default()
        };
        let (_, cx) = open(&fake, Some("/chasm.efi"), cx);
        assert_eq!(cx.debug_bounds("secure-boot-on").is_some(), secure_boot);
        click("install", cx);
        assert_eq!(cx.debug_bounds("secure-boot-off").is_some(), !secure_boot);
        // A build this PC won't start is a warning, not a refusal.
        assert_eq!(cx.debug_bounds("warning").is_some(), secure_boot);
        assert!(cx.debug_bounds("apply").is_some());
    }
}

#[gpui::test]
fn a_managed_pc_offers_no_changes(cx: &mut TestAppContext) {
    let fake = Fake {
        overview: Overview {
            installed: Some("0.3.0".into()),
            managed: Some("this is NixOS".into()),
            ..Overview::default()
        },
        ..Fake::default()
    };
    let (_, cx) = open(&fake, Some("/chasm.efi"), cx);
    for name in ["install", "uninstall", "rollback"] {
        assert!(cx.debug_bounds(name).is_none(), "{name}");
    }
}

#[gpui::test]
fn a_refused_password_can_be_tried_again(cx: &mut TestAppContext) {
    let fake = Fake {
        broken: true,
        ..Fake::default()
    };
    let (view, cx) = open(&fake, None, cx);
    assert_eq!(page(&view, cx), Page::Failed("no rights".into()));
    click("back", cx);
    assert_eq!(fake.asked.lock().unwrap().len(), 2);
}

#[gpui::test]
fn the_keyboard_is_enough(cx: &mut TestAppContext) {
    cx.update(bind_keys);
    let (view, cx) = open(&Fake::default(), Some("/chasm.efi"), cx);
    // The first tile is Install.
    press("tab enter", cx);
    assert!(matches!(page(&view, cx), Page::Plan { .. }));
    press("tab enter", cx);
    assert!(matches!(page(&view, cx), Page::Done { .. }));
}

#[gpui::test]
fn the_installed_version_is_offered_as_a_re_flash(cx: &mut TestAppContext) {
    let fake = Fake {
        overview: Overview {
            installed: Some("0.3.0".into()),
            ..Overview::default()
        },
        ..Fake::default()
    };
    for (version, same) in [("0.3.0", true), ("0.4.0", false)] {
        let build = Build::Included(format!("Chasm {version}\n").into_bytes());
        let fake = fake.clone();
        let (view, cx) =
            cx.add_window_view(|window, cx| Flasher::new(Box::new(fake), Some(build), window, cx));
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.same_version()), same);
    }
}

#[gpui::test]
fn the_chosen_key_signs_the_build(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let (view, cx) = open(&fake, Some("/chasm.efi"), cx);
    view.update(cx, |v, _| v.key = vec!["/db.key".into()]);
    click("install", cx);
    let asked = fake.asked.lock().unwrap();
    let Some(Request::Plan(Action::Install { sign, .. })) = asked.last() else {
        panic!("no plan asked for");
    };
    assert_eq!(*sign, [std::path::PathBuf::from("/db.key")]);
}
