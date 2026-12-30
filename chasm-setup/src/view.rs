//! The window: this PC, then the plan, then what was done.

use std::sync::{Arc, Mutex, PoisonError};

use chasm_install::session::{Action, Build, Overview, Reply, Request};
use gpui::{
    AnyElement, App, Context, Div, FocusHandle, FontWeight, KeyBinding, PathPromptOptions, Role,
    SharedString, Toggled, Window, actions, div, prelude::*, px, rgb,
};

use crate::helper::Helper;

actions!(chasm_setup, [Next, Previous]);

const BACKGROUND: u32 = 0x0012_1417;
const PANEL: u32 = 0x001b_1e23;
const LINE: u32 = 0x0032_3840;
const TEXT: u32 = 0x00e8_eaed;
const DIM: u32 = 0x00a0_a7b0;
const ACCENT: u32 = 0x008a_b8ff;
const GOOD: u32 = 0x0081_c995;
const WARNING: u32 = 0x00fd_d663;
const BAD: u32 = 0x00f2_8b82;

/// Tab moves between the controls.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", Next, None),
        KeyBinding::new("shift-tab", Previous, None),
    ]);
}

/// What the window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Working(&'static str),
    Overview,
    Plan {
        action: Action,
        steps: Vec<String>,
        notes: Vec<String>,
    },
    Done {
        steps: Vec<String>,
        failed: Option<String>,
    },
    Failed(String),
}

pub struct Setup {
    helper: Arc<Mutex<Box<dyn Helper>>>,
    pub build: Option<Build>,
    pub overview: Overview,
    pub page: Page,
    pub recovery_key_ready: bool,
    focus: FocusHandle,
}

impl Setup {
    pub fn new(
        helper: Box<dyn Helper>,
        build: Option<Build>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let mut setup = Self {
            helper: Arc::new(Mutex::new(helper)),
            build,
            overview: Overview::default(),
            page: Page::Working(""),
            recovery_key_ready: false,
            focus,
        };
        setup.refresh(window, cx);
        setup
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
                if let Reply::Planned { steps, notes } = reply {
                    this.page = Page::Plan {
                        action,
                        steps,
                        notes,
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

    fn choose(cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = chosen.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(Some(paths))) => this.build = paths.into_iter().next().map(Build::File),
                    Ok(Err(e)) => this.page = Page::Failed(format!("choosing a file: {e}")),
                    // Cancelled.
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn overview_page(&self, cx: &mut Context<Self>) -> Div {
        let o = &self.overview;
        let (signature, colour) = match (&o.installed, &o.refused, o.secure_boot) {
            (Some(_), Some(why), _) => (format!("On, and would refuse this Chasm: {why}"), BAD),
            (Some(_), None, true) => ("On, and trusts the installed Chasm".into(), GOOD),
            (_, _, true) => ("On".into(), TEXT),
            _ => ("Off".into(), TEXT),
        };
        let entry = match o.entry {
            Some(n) if o.first => format!("Boot{n:04X}, starts first"),
            Some(n) => format!("Boot{n:04X}, does not start first"),
            None => "None".into(),
        };
        let or_none = |v: &Option<String>, none: &str| v.clone().unwrap_or_else(|| none.into());
        let page = div().flex().flex_col().gap_4().child(
            panel("This PC")
                .child(row("Chasm", or_none(&o.installed, "Not installed"), TEXT))
                .child(row("Earlier build", or_none(&o.backup, "None"), TEXT))
                .child(row("Boot entry", entry, TEXT))
                .child(row("Secure Boot", signature, colour)),
        );
        if let Some(why) = &o.managed {
            return page.child(notice(why.clone(), WARNING));
        }
        let build = match &self.build {
            Some(Build::File(path)) => path.display().to_string(),
            Some(Build::Included(bytes)) => format!(
                "Chasm {}, included in this program",
                chasm_install::version(bytes).unwrap_or_default()
            ),
            None => "No build chosen".to_owned(),
        };
        let install = if o.installed.is_some() {
            "Update"
        } else {
            "Install"
        };
        page.child(
            panel("Build to install")
                .child(div().text_color(rgb(DIM)).child(build))
                .child(
                    div().flex().child(
                        button("choose", "Choose a file", false)
                            .on_click(cx.listener(|_, _, _, cx| Self::choose(cx))),
                    ),
                ),
        )
        .child(
            div()
                .flex()
                .gap_3()
                .when_some(self.build.clone(), |this, build| {
                    this.child(button("install", install, true).on_click(cx.listener(
                        move |this, _, window, cx| {
                            let build = build.clone();
                            this.plan(
                                Action::Install {
                                    build,
                                    first: false,
                                },
                                window,
                                cx,
                            );
                        },
                    )))
                })
                .when(o.backup.is_some(), |this| {
                    this.child(
                        button("rollback", "Go back to the earlier build", false).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.plan(Action::Rollback, window, cx);
                            }),
                        ),
                    )
                })
                .when(o.installed.is_some(), |this| {
                    this.child(button("uninstall", "Uninstall", false).on_click(
                        cx.listener(|this, _, window, cx| this.plan(Action::Uninstall, window, cx)),
                    ))
                }),
        )
    }

    fn plan_page(
        &self,
        action: &Action,
        steps: &[String],
        notes: &[String],
        cx: &mut Context<Self>,
    ) -> Div {
        let go = match action {
            Action::Install { .. } if self.overview.installed.is_some() => "Update now",
            Action::Install { .. } => "Install now",
            Action::Rollback => "Go back now",
            Action::Uninstall => "Uninstall now",
        };
        let title = if steps.is_empty() {
            "Nothing to change"
        } else {
            "What will change"
        };
        let ready = self.recovery_key_ready;
        let blocked = self.overview.encryption.is_some() && !ready;
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(panel(title).children(steps.iter().map(|s| step(s, "•", DIM))))
            .children(notes.iter().map(|n| notice(n.clone(), DIM)))
            .when_some(
                self.overview
                    .encryption
                    .clone()
                    .filter(|_| !steps.is_empty()),
                |this, why| {
                    this.child(notice(why, WARNING)).child(
                        div()
                            .id("key-ready")
                            .debug_selector(|| "key-ready".to_owned())
                            .role(Role::CheckBox)
                            .aria_label("I have the recovery key")
                            .aria_toggled(if ready { Toggled::True } else { Toggled::False })
                            .tab_index(0)
                            .flex()
                            .gap_2()
                            .cursor_pointer()
                            .border_1()
                            .border_color(rgb(BACKGROUND))
                            .focus(|s| s.border_color(rgb(ACCENT)))
                            .child(if ready { "☑" } else { "☐" })
                            .child("I have the recovery key")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.recovery_key_ready = !this.recovery_key_ready;
                                cx.notify();
                            })),
                    )
                },
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .when(!steps.is_empty() && !blocked, |this| {
                        this.child(
                            button("apply", go, true).on_click(
                                cx.listener(|this, _, window, cx| this.apply(window, cx)),
                            ),
                        )
                    })
                    .child(back("Back", cx)),
            )
    }

    fn page(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.page {
            Page::Working(what) => div()
                .text_color(rgb(DIM))
                .child(format!("{what}…"))
                .into_any_element(),
            Page::Overview => self.overview_page(cx).into_any_element(),
            Page::Plan {
                action,
                steps,
                notes,
            } => self.plan_page(action, steps, notes, cx).into_any_element(),
            Page::Done { steps, failed } => {
                let title = if failed.is_some() {
                    "Done so far"
                } else {
                    "Done"
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(panel(title).children(steps.iter().map(|s| step(s, "✓", GOOD))))
                    .children(failed.iter().map(|e| notice(format!("Stopped: {e}"), BAD)))
                    .child(div().flex().child(back("Back to this PC", cx)))
                    .into_any_element()
            }
            Page::Failed(why) => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(notice(why.clone(), BAD))
                .child(div().flex().child(back("Try again", cx)))
                .into_any_element(),
        }
    }
}

impl Render for Setup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("setup")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Next, window, cx| window.focus_next(cx)))
            .on_action(cx.listener(|_, _: &Previous, window, cx| window.focus_prev(cx)))
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_5()
            .p_6()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(TEXT))
            .text_size(px(14.))
            .child(
                div()
                    .id("title")
                    .role(Role::Heading)
                    .aria_level(1)
                    .aria_label("Chasm setup")
                    .text_size(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Chasm setup"),
            )
            .child(self.page(cx))
    }
}

fn back(label: &'static str, cx: &mut Context<Setup>) -> impl IntoElement {
    button("back", label, false)
        .on_click(cx.listener(|this, _, window, cx| this.refresh(window, cx)))
}

fn panel(title: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(PANEL))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(DIM))
                .child(title),
        )
}

fn row(name: &'static str, value: String, colour: u32) -> Div {
    div()
        .flex()
        .gap_3()
        .child(
            div()
                .w(px(120.))
                .flex_none()
                .text_color(rgb(DIM))
                .child(name),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(rgb(colour))
                .child(value),
        )
}

fn step(text: &str, mark: &'static str, colour: u32) -> Div {
    div()
        .flex()
        .gap_2()
        .child(div().flex_none().text_color(rgb(colour)).child(mark))
        .child(div().flex_1().min_w_0().child(text.to_owned()))
}

fn notice(text: String, colour: u32) -> Div {
    div()
        .pl_3()
        .border_l_2()
        .border_color(rgb(colour))
        .child(text)
}

fn button(id: &'static str, label: &'static str, primary: bool) -> gpui::Stateful<Div> {
    let (fill, text, over) = if primary {
        (ACCENT, BACKGROUND, 0x00a9_caff)
    } else {
        (PANEL, TEXT, LINE)
    };
    div()
        .id(id)
        .debug_selector(|| id.to_owned())
        .role(Role::Button)
        .aria_label(SharedString::from(label))
        .tab_index(0)
        .px_4()
        .py_2()
        .rounded_md()
        .border_2()
        .border_color(rgb(if primary { ACCENT } else { LINE }))
        .bg(rgb(fill))
        .text_color(rgb(text))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(over)))
        .focus(|s| s.border_color(rgb(TEXT)))
        .child(label)
}
