//! The window: this PC, then the plan, then what was done.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use chasm_install::session::{Action, Build, Overview, Reply, Request};
use gpui::{
    AnyElement, App, Context, Div, FocusHandle, FontWeight, Image, ImageFormat, KeyBinding,
    ObjectFit, PathPromptOptions, Role, SharedString, Toggled, Window, actions, div, img,
    prelude::*, px, rgb, rgba,
};

use crate::helper::Helper;

actions!(chasm_flash, [Next, Previous]);

// The brand's palette (the built-in theme's).
const ABYSS: u32 = 0x0015_1217;
const BASALT: u32 = 0x002a_2433;
const HAZE: u32 = 0x008f_86a0;
const MIST: u32 = 0x00d9_d3e3;
const RIFT: u32 = 0x00a8_8bfa;

/// Tab moves between the controls.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", Next, None),
        KeyBinding::new("shift-tab", Previous, None),
    ]);
}

const SECURE_BOOT_ON: &str = "Secure Boot is on, and Chasm isn't signed by Microsoft. This PC \
    won't start a build unless it is signed with a key the firmware trusts, or goes through shim \
    with its key enrolled (MOK). Choose your own key to sign it here.";
const SECURE_BOOT_OFF: &str = "Secure Boot is off. If you turn it on later, this PC won't start \
    Chasm unless the build is signed with a key its firmware trusts.";

/// What the window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Working(&'static str),
    Overview,
    Plan {
        action: Action,
        steps: Vec<String>,
        notes: Vec<String>,
        warning: Option<String>,
    },
    Done {
        steps: Vec<String>,
        failed: Option<String>,
    },
    Failed(String),
}

pub struct Flasher {
    helper: Arc<Mutex<Box<dyn Helper>>>,
    pub build: Option<Build>,
    /// The version of `build`, if it says.
    version: Option<String>,
    /// The key to sign the build with, and its certificate.
    pub key: Vec<PathBuf>,
    pub overview: Overview,
    pub page: Page,
    pub recovery_key_ready: bool,
    focus: FocusHandle,
    art: Art,
}

impl Flasher {
    pub fn new(
        helper: Box<dyn Helper>,
        build: Option<Build>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let version = build.as_ref().and_then(version_of);
        let mut flasher = Self {
            version,
            key: Vec::new(),
            helper: Arc::new(Mutex::new(helper)),
            build,
            overview: Overview::default(),
            page: Page::Working(""),
            recovery_key_ready: false,
            focus,
            art: Art::load(),
        };
        flasher.refresh(window, cx);
        flasher
    }

    /// Ask the helper, off the window's thread, then show its answer.
    fn ask(
        &mut self,
        working: &'static str,
        request: Request,
        window: &mut Window,
        cx: &mut Context<Self>,
        show: impl FnOnce(&mut Self, Reply) + 'static,
    ) {
        self.page = Page::Working(working);
        // The focused button goes with its page; without this, Tab would
        // have nowhere to start from.
        window.focus(&self.focus, cx);
        cx.notify();
        let helper = self.helper.clone();
        let answer = cx.background_spawn(async move {
            helper
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .ask(&request)
        });
        cx.spawn(async move |this, cx| {
            let reply = answer.await;
            // An error only means the window is gone.
            let _ = this.update(cx, |this, cx| {
                match reply {
                    Reply::Failed(why) => this.page = Page::Failed(why),
                    reply => show(this, reply),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recovery_key_ready = false;
        self.ask(
            "Looking at this PC",
            Request::Status,
            window,
            cx,
            |this, reply| {
                if let Reply::Status(overview) = reply {
                    this.overview = overview;
                    this.page = Page::Overview;
                }
            },
        );
    }

    pub fn plan(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let request = Request::Plan(action.clone());
        self.ask(
            "Working out the steps",
            request,
            window,
            cx,
            |this, reply| {
                if let Reply::Planned {
                    steps,
                    notes,
                    warning,
                } = reply
                {
                    this.page = Page::Plan {
                        action,
                        steps,
                        notes,
                        warning,
                    };
                }
            },
        );
    }

    pub fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = Request::Apply {
            recovery_key_ready: self.recovery_key_ready,
        };
        self.ask("Making the changes", request, window, cx, |this, reply| {
            if let Reply::Applied { done, failed } = reply {
                this.page = Page::Done {
                    steps: done,
                    failed,
                };
            }
        });
    }

    fn choose_build(cx: &mut Context<Self>) {
        Self::choose(cx, false, |this, paths| {
            this.build = paths.into_iter().next().map(Build::File);
            this.version = this.build.as_ref().and_then(version_of);
        });
    }

    fn choose_key(cx: &mut Context<Self>) {
        Self::choose(cx, true, |this, paths| this.key = paths);
    }

    fn choose(
        cx: &mut Context<Self>,
        multiple: bool,
        chosen_paths: impl FnOnce(&mut Self, Vec<PathBuf>) + 'static,
    ) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = chosen.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(Some(paths))) => chosen_paths(this, paths),
                    Ok(Err(e)) => this.page = Page::Failed(format!("choosing a file: {e}")),
                    // Cancelled.
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether the build to use is the version that is installed.
    #[must_use]
    pub fn same_version(&self) -> bool {
        self.version.is_some() && self.version == self.overview.installed
    }

    fn overview_page(&self, cx: &mut Context<Self>) -> Div {
        let o = &self.overview;
        let secure_boot = match (&o.installed, &o.refused, o.secure_boot) {
            (Some(_), Some(why), _) => format!("On, and would refuse this Chasm: {why}"),
            (Some(_), None, true) => "On, and trusts the installed Chasm".into(),
            (_, _, true) => "On".into(),
            _ => "Off".into(),
        };
        let entry = match o.entry {
            Some(n) if o.first => format!("Boot{n:04X}, starts first"),
            Some(n) => format!("Boot{n:04X}, does not start first"),
            None => "None".into(),
        };
        let or_none = |v: &Option<String>, none: &str| v.clone().unwrap_or_else(|| none.into());
        let facts = panel("This PC")
            .child(row("Installed", or_none(&o.installed, "Not installed")))
            .child(row("Earlier build", or_none(&o.backup, "None")))
            .child(row("Boot entry", entry))
            .child(row("Secure Boot", secure_boot))
            .children(
                self.key
                    .first()
                    .map(|k| row("Sign with", k.display().to_string())),
            );
        if let Some(why) = &o.managed {
            return page().child(facts).child(notice(why.clone()));
        }
        let build = match &self.build {
            Some(Build::File(path)) => path.display().to_string(),
            Some(Build::Included(bytes)) => format!(
                "Chasm {}, included in this program",
                chasm_install::version(bytes).unwrap_or_default()
            ),
            None => "None chosen".to_owned(),
        };
        let install = match &o.installed {
            None => "Install",
            Some(_) if self.same_version() => "Re-flash",
            Some(_) => "Update",
        };
        page()
            .child(facts.child(row("Build to use", build)))
            .when(o.secure_boot, |this| {
                this.child(
                    notice(SECURE_BOOT_ON.to_owned())
                        .debug_selector(|| "secure-boot-on".to_owned()),
                )
            })
            .child(
                tiles()
                    .when_some(self.build.clone(), |this, build| {
                        this.child(tile("install", INSTALL, install).on_click(cx.listener(
                            move |this, _, window, cx| {
                                let build = build.clone();
                                let sign = this.key.clone();
                                let action = Action::Install {
                                    build,
                                    first: false,
                                    sign,
                                };
                                this.plan(action, window, cx);
                            },
                        )))
                    })
                    .child(
                        tile("choose", CHOOSE, "Choose a build")
                            .on_click(cx.listener(|_, _, _, cx| Self::choose_build(cx))),
                    )
                    .child(
                        tile("choose-key", KEY, "Choose a key")
                            .on_click(cx.listener(|_, _, _, cx| Self::choose_key(cx))),
                    )
                    .when(o.backup.is_some(), |this| {
                        this.child(tile("rollback", ROLLBACK, "Go back").on_click(cx.listener(
                            |this, _, window, cx| this.plan(Action::Rollback, window, cx),
                        )))
                    })
                    .when(o.installed.is_some(), |this| {
                        this.child(
                            tile("uninstall", UNINSTALL, "Uninstall").on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.plan(Action::Uninstall, window, cx);
                                },
                            )),
                        )
                    }),
            )
    }

    fn plan_page(
        &self,
        action: &Action,
        steps: &[String],
        notes: &[String],
        warning: Option<&String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let (icon, go) = match action {
            Action::Install { .. } if self.same_version() => (INSTALL, "Re-flash now"),
            Action::Install { .. } if self.overview.installed.is_some() => (INSTALL, "Update now"),
            Action::Install { .. } => (INSTALL, "Install now"),
            Action::Rollback => (ROLLBACK, "Go back now"),
            Action::Uninstall => (UNINSTALL, "Uninstall now"),
        };
        let title = if steps.is_empty() {
            "Nothing to change"
        } else {
            "What will change"
        };
        let installs = matches!(action, Action::Install { .. }) && !steps.is_empty();
        let ready = self.recovery_key_ready;
        let encryption = self
            .overview
            .encryption
            .clone()
            .filter(|_| !steps.is_empty());
        let blocked = encryption.is_some() && !ready;
        page()
            .child(panel(title).children(steps.iter().map(|s| step(s, "–"))))
            .children(notes.iter().map(|n| caption(n.clone())))
            .children(warning.map(|w| notice(w.clone()).debug_selector(|| "warning".to_owned())))
            .when(installs && !self.overview.secure_boot, |this| {
                this.child(
                    caption(SECURE_BOOT_OFF.to_owned())
                        .debug_selector(|| "secure-boot-off".to_owned()),
                )
            })
            .when_some(encryption, |this, why| {
                this.child(notice(why)).child(
                    div()
                        .id("key-ready")
                        .debug_selector(|| "key-ready".to_owned())
                        .role(Role::CheckBox)
                        .aria_label("I have the recovery key")
                        .aria_toggled(if ready { Toggled::True } else { Toggled::False })
                        .tab_index(0)
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .map(selectable)
                        .child(
                            div()
                                .size(px(16.))
                                .rounded(px(3.))
                                .border_2()
                                .border_color(rgb(MIST))
                                .when(ready, |s| s.bg(rgb(RIFT))),
                        )
                        .child("I have the recovery key")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.recovery_key_ready = !this.recovery_key_ready;
                            cx.notify();
                        })),
                )
            })
            .child(
                tiles()
                    .when(!steps.is_empty() && !blocked, |this| {
                        this.child(
                            tile("apply", icon, go).on_click(
                                cx.listener(|this, _, window, cx| this.apply(window, cx)),
                            ),
                        )
                    })
                    .child(back("Back", cx)),
            )
    }

    fn page(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.page {
            Page::Working(what) => page().child(caption(format!("{what}…"))),
            Page::Overview => self.overview_page(cx),
            Page::Plan {
                action,
                steps,
                notes,
                warning,
            } => self.plan_page(action, steps, notes, warning.as_ref(), cx),
            Page::Done { steps, failed } => {
                let title = if failed.is_some() {
                    "Done so far"
                } else {
                    "Done"
                };
                page()
                    .child(panel(title).children(steps.iter().map(|s| step(s, "✓"))))
                    .children(failed.iter().map(|e| notice(format!("Stopped: {e}"))))
                    .child(tiles().child(back("This PC", cx)))
            }
            Page::Failed(why) => page()
                .child(notice(why.clone()))
                .child(tiles().child(back("Try again", cx))),
        }
        .into_any_element()
    }
}

impl Render for Flasher {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("flasher")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Next, window, cx| window.focus_next(cx)))
            .on_action(cx.listener(|_, _: &Previous, window, cx| window.focus_prev(cx)))
            .relative()
            .size_full()
            .bg(rgb(ABYSS))
            .font_family("Saira")
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(MIST))
            .text_size(px(15.))
            .child(
                img(self.art.canyon.clone())
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            )
            .child(
                div()
                    .id("content")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_8()
                    .px_8()
                    .pt_10()
                    .pb_8()
                    .child(
                        div()
                            .id("title")
                            .role(Role::Heading)
                            .aria_level(1)
                            .aria_label("Chasm Flash")
                            .flex_none()
                            .child(img(self.art.wordmark.clone()).w(px(284.)).h(px(56.))),
                    )
                    .child(self.page(cx)),
            )
    }
}

fn version_of(build: &Build) -> Option<String> {
    match build {
        Build::Included(bytes) => chasm_install::version(bytes),
        Build::File(path) => {
            // Nothing this big is Chasm; don't hold the window up for it.
            let small = std::fs::metadata(path).is_ok_and(|m| m.len() < 64 << 20);
            small
                .then(|| std::fs::read(path).ok())
                .flatten()
                .and_then(|bytes| chasm_install::version(&bytes))
        }
    }
}

type Icon = &'static [u8];
const INSTALL: Icon = include_bytes!("../assets/install.svg");
const CHOOSE: Icon = include_bytes!("../assets/choose.svg");
const ROLLBACK: Icon = include_bytes!("../assets/rollback.svg");
const UNINSTALL: Icon = include_bytes!("../assets/uninstall.svg");
const KEY: Icon = include_bytes!("../assets/key.svg");
const BACK: Icon = include_bytes!("../assets/back.svg");
const ALERT: Icon = include_bytes!("../assets/alert.svg");

fn svg(bytes: Icon) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.to_vec()))
}

/// The pictures behind and above every page.
struct Art {
    canyon: Arc<Image>,
    wordmark: Arc<Image>,
}

impl Art {
    fn load() -> Self {
        Self {
            canyon: svg(include_bytes!("../assets/canyon.svg")),
            wordmark: svg(include_bytes!("../assets/wordmark.svg")),
        }
    }
}

/// Saira, the built-in theme's typeface.
///
/// # Errors
/// If the system can't use it; the window then has the system's own.
pub fn load_fonts(cx: &App) -> gpui::Result<()> {
    cx.text_system().add_fonts(vec![
        include_bytes!("../assets/Saira-Medium.ttf").into(),
        include_bytes!("../assets/Saira-Bold.ttf").into(),
    ])
}

fn back(label: &'static str, cx: &mut Context<Flasher>) -> impl IntoElement {
    tile("back", BACK, label).on_click(cx.listener(|this, _, window, cx| this.refresh(window, cx)))
}

fn page() -> Div {
    div()
        .w_full()
        .max_w(px(620.))
        .flex()
        .flex_col()
        .items_center()
        .gap_6()
}

fn panel(title: &'static str) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .px_5()
        .py_4()
        .rounded(px(12.))
        .border_1()
        .border_color(rgb(BASALT))
        .bg(rgba(ABYSS << 8 | 0xd0))
        .child(div().pb_1().font_weight(FontWeight::BOLD).child(title))
}

fn row(name: &'static str, value: String) -> Div {
    div()
        .flex()
        .gap_3()
        .child(
            div()
                .w(px(116.))
                .flex_none()
                .text_color(rgb(HAZE))
                .child(name),
        )
        .child(div().flex_1().min_w_0().child(value))
}

fn step(text: &str, mark: &'static str) -> Div {
    div()
        .flex()
        .gap_3()
        .child(div().flex_none().text_color(rgb(RIFT)).child(mark))
        .child(div().flex_1().min_w_0().child(text.to_owned()))
}

fn caption(text: String) -> Div {
    div().text_color(rgb(HAZE)).text_center().child(text)
}

/// Something the user has to know, or that went wrong.
fn notice(text: String) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap_4()
        .px_5()
        .py_4()
        .rounded(px(12.))
        .border_1()
        .border_color(rgba(RIFT << 8 | 0x61))
        .bg(rgba(ABYSS << 8 | 0xd0))
        .child(img(svg(ALERT)).flex_none().size(px(32.)))
        .child(div().flex_1().min_w_0().child(text))
}

fn tiles() -> Div {
    div().flex().flex_wrap().justify_center().gap_3()
}

/// The menu's selection, on what the pointer or the keyboard is on: Rift at
/// 10 % with an outline at 38 %.
fn selectable<E: InteractiveElement + Styled>(element: E) -> E {
    let selected = |s: gpui::StyleRefinement| {
        s.bg(rgba(RIFT << 8 | 0x1a))
            .border_color(rgba(RIFT << 8 | 0x61))
    };
    element
        .rounded(px(14.))
        .border_1()
        .border_color(rgba(0))
        .cursor_pointer()
        .hover(selected)
        .focus(selected)
}

/// An action, as the boot menu shows its entries: an icon and its name.
fn tile(id: &'static str, icon: Icon, label: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .debug_selector(|| id.to_owned())
        .role(Role::Button)
        .aria_label(SharedString::from(label))
        .tab_index(0)
        .w(px(112.))
        .py_3()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .map(selectable)
        .child(img(svg(icon)).size(px(52.)))
        .child(label)
}
