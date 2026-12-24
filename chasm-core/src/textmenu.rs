//! The menu as a page of text, for the firmware's console: where each line
//! goes, given how many columns and rows there are. Chasm uses it when it
//! has no graphics to draw with.

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// What a page shows, from top to bottom.
#[derive(Debug, Clone, Default)]
pub struct Page<'a> {
    pub title: &'a str,
    /// A line under the title: why there is only text, or what went wrong.
    pub note: Option<&'a str>,
    pub rows: &'a [&'a str],
    /// The selected row; `None` on a page to read.
    pub selected: Option<usize>,
    /// The row that starts a new group, with a gap before it.
    pub group: Option<usize>,
    /// The countdown. Its line stays when it has gone, so nothing moves.
    pub status: &'a str,
    pub hint: &'a str,
}

/// One line of the page, as wide as all others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub selected: bool,
}

/// The page laid out: `lines` go at column `left` from row `top` on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub left: usize,
    pub top: usize,
    pub lines: Vec<Line>,
}

/// `text` in characters every console font has, cut to `width`.
fn fit(text: &str, width: usize) -> String {
    let shown = |c: char| {
        if matches!(c, ' '..='~' | '\u{a1}'..='\u{ff}') {
            c
        } else {
            '?'
        }
    };
    text.chars().map(shown).take(width).collect()
}

/// Lay `page` out in the middle of a console of `columns` by `rows`. The
/// last column and row stay empty: writing there can scroll the console.
/// More rows than fit scroll with the selection.
#[must_use]
pub fn layout(page: &Page, (columns, rows): (usize, usize)) -> Block {
    let room = columns.saturating_sub(1);
    let height = rows.saturating_sub(1);
    let widest = page
        .rows
        .iter()
        .map(|r| r.chars().count() + 4)
        .chain(
            [page.title, page.note.unwrap_or(""), page.status, page.hint]
                .map(|t| t.chars().count()),
        )
        .max()
        .unwrap_or(0);
    let width = widest.min(room);
    let line = |text: &str, selected: bool| {
        let mut text = fit(text, width);
        let missing = width - text.chars().count();
        text.extend(core::iter::repeat_n(' ', missing));
        Line { text, selected }
    };

    let mut head = vec![line(page.title, false)];
    if let Some(note) = page.note {
        head.push(line(note, false));
    }
    head.push(line("", false));
    let foot = [
        line("", false),
        line(page.status, false),
        line(page.hint, false),
    ];

    let mut body = Vec::new();
    let mut at = 0;
    for (i, row) in page.rows.iter().enumerate() {
        if page.group == Some(i) && i > 0 {
            body.push(line("", false));
        }
        let selected = page.selected == Some(i);
        if selected {
            at = body.len();
        }
        let mark = match page.selected {
            Some(_) if selected => "> ",
            Some(_) => "  ",
            None => "",
        };
        body.push(line(&(mark.to_string() + row), selected));
    }
    let space = height.saturating_sub(head.len() + foot.len()).max(1);
    if body.len() > space {
        let first = at.saturating_sub(space / 2).min(body.len() - space);
        body = body.split_off(first);
        body.truncate(space);
    }

    let mut lines = head;
    lines.extend(body);
    lines.extend(foot);
    lines.truncate(height);
    Block {
        left: (columns - width.min(columns)) / 2,
        top: (rows - lines.len().min(rows)) / 2,
        lines,
    }
}

/// Which lines of `new` to write over `old`; `None` if they don't line up
/// and the console has to be cleared first.
#[must_use]
pub fn changed(old: Option<&Block>, new: &Block) -> Option<Vec<usize>> {
    let old = old?;
    let width = |b: &Block| b.lines.first().map(|l| l.text.chars().count());
    let same = (old.left, old.top, old.lines.len(), width(old))
        == (new.left, new.top, new.lines.len(), width(new));
    same.then(|| {
        (0..new.lines.len())
            .filter(|&i| old.lines[i] != new.lines[i])
            .collect()
    })
}
