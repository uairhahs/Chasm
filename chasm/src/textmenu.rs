//! The menu on the firmware's text console, where Chasm has no graphics: in
//! a safe start after the screen failed, or on a machine without any. Lines
//! are written in place, only those that changed. A console that can't do
//! that gets the page printed below the last one.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

use chasm_core::builtin;
use chasm_core::menu::{Item, Menu};
use chasm_core::recovery::SAFE_TITLE;
use chasm_core::textmenu::{Block, Page, changed, layout};
use uefi::proto::console::text::{Color, Output};
use uefi::system;

use crate::clock;
use crate::console::{Lenient, println};
use crate::{Look, recovery};

#[derive(Default)]
pub struct TextMenu {
    /// What the console shows.
    shown: Option<Block>,
    /// Why the last choice didn't start.
    error: Option<String>,
    spent: Spent,
}

/// Microseconds spent in each kind of call to the console, and how many
/// lines were written.
#[derive(Default)]
struct Spent {
    clear: u64,
    place: u64,
    colour: u64,
    write: u64,
    lines: u32,
}

/// Do `call`, adding the time it takes to `spent`.
fn timed<T>(spent: &mut u64, call: impl FnOnce() -> T) -> T {
    let began = clock::ticks();
    let result = call();
    *spent += clock::us_since(began).unwrap_or(0);
    result
}

impl TextMenu {
    /// Show the menu, or its open submenu, as it is now.
    pub fn menu(&mut self, menu: &Menu, look: &Look) {
        let status = menu.countdown().map_or_else(String::new, |s| {
            let unit = if s == 1 { "second" } else { "seconds" };
            format!("{} in {s} {unit}", look.countdown_label)
        });
        let error = self.error.take();
        let note = error.as_deref().or_else(|| {
            recovery::safe().then_some("The last start did not finish (see chasm.log)")
        });
        let all: Vec<&str> = look
            .titles
            .iter()
            .chain(look.tool_titles)
            .copied()
            .collect();
        let entries = look.titles.len();
        let page = if let Some((entry, selected)) = menu.submenu() {
            Page {
                title: look.submenus.titles.get(entry).map_or("", String::as_str),
                note,
                rows: look.sub_rows.get(entry).map_or(&[], Vec::as_slice),
                selected: Some(selected),
                group: None,
                status: &status,
                hint: "Up/Down: select   Enter: start   Esc: back",
            }
        } else {
            Page {
                title: if recovery::safe() {
                    SAFE_TITLE
                } else {
                    "Chasm"
                },
                note,
                rows: &all,
                selected: Some(match menu.selected() {
                    Item::Entry(i) | Item::Sub(i, _) => i,
                    Item::Tool(i) => entries + i,
                }),
                group: Some(entries),
                status: &status,
                hint: if look.sub_rows.iter().any(|rows| rows.len() > 2) {
                    "Up/Down: select   Enter: start   F2: options"
                } else {
                    "Up/Down: select   Enter: start"
                },
            }
        };
        self.show(&page);
        self.error = error;
    }

    /// The line for `chasm.log` on what drawing cost.
    pub fn timing(&self) -> String {
        let Spent {
            clear,
            place,
            colour,
            write,
            lines,
        } = self.spent;
        format!(
            "text: {lines} lines; clearing took {}, placing {}, colours {}, writing {}",
            clock::ms(clear),
            clock::ms(place),
            clock::ms(colour),
            clock::ms(write)
        )
    }

    /// A page to read, until a key closes it.
    pub fn read(&mut self, title: &str, lines: &[String]) {
        let rows: Vec<&str> = lines.iter().map(String::as_str).collect();
        self.show(&Page {
            title,
            rows: &rows,
            hint: builtin::ABOUT_HINT,
            ..Page::default()
        });
    }

    /// The selection was chosen: an empty console for what starts now.
    pub fn starting(&mut self, menu: &Menu, look: &Look) {
        self.error = None;
        self.forget();
        let title = match menu.selected() {
            Item::Entry(i) | Item::Sub(i, _) => look.titles.get(i),
            Item::Tool(i) => look.tool_titles.get(i),
        };
        system::with_stdout(|out| {
            let _ = out.set_color(Color::LightGray, Color::Black);
            let _ = out.clear();
        });
        println!("Starting {}...", title.unwrap_or(&""));
    }

    /// The choice didn't start: say why above the menu.
    pub fn failed(&mut self, error: &str) {
        self.error = Some(error.to_string());
    }

    /// Something else wrote on the console: start afresh.
    pub fn forget(&mut self) {
        self.shown = None;
    }

    fn show(&mut self, page: &Page) {
        let mut plain = None;
        system::with_stdout(|out| {
            let size = out
                .current_mode()
                .ok()
                .flatten()
                .map_or((80, 25), |m| (m.columns(), m.rows()));
            let block = layout(page, size);
            let lines = changed(self.shown.as_ref(), &block);
            if lines.as_ref().is_some_and(Vec::is_empty) {
                return;
            }
            if !draw(out, &block, lines, &mut self.spent) {
                plain = Some(block.clone());
            }
            self.shown = Some(block);
        });
        for line in plain.iter().flat_map(|block| &block.lines) {
            println!("{}", line.text.trim_end());
        }
    }
}

/// Write `lines` of `block` (all of them on a cleared console for `None`).
/// `false` if the console can't place text.
fn draw(out: &mut Output, block: &Block, lines: Option<Vec<usize>>, spent: &mut Spent) -> bool {
    let lines = lines.unwrap_or_else(|| {
        let _ = out.enable_cursor(false);
        let _ = out.set_color(Color::LightGray, Color::Black);
        let _ = timed(&mut spent.clear, || out.clear());
        (0..block.lines.len()).collect()
    });
    for i in lines {
        let line = &block.lines[i];
        let at = (block.left, block.top + i);
        if timed(&mut spent.place, || out.set_cursor_position(at.0, at.1)).is_err() {
            return false;
        }
        let (front, back) = if line.selected {
            (Color::Black, Color::LightGray)
        } else {
            (Color::LightGray, Color::Black)
        };
        let _ = timed(&mut spent.colour, || out.set_color(front, back));
        let _ = timed(&mut spent.write, || {
            Lenient(&mut *out).write_str(&line.text)
        });
        spent.lines += 1;
    }
    let _ = out.set_color(Color::LightGray, Color::Black);
    true
}
