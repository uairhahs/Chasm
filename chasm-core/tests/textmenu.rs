//! Seam: text menu. A page and the console's size in; lines and where they
//! go out.

use chasm_core::textmenu::{Block, Page, changed, layout};

const ROWS: [&str; 5] = [
    "CachyOS",
    "Windows 11",
    "Arch Repair",
    "UEFI Shell",
    "System Restart",
];

fn page(selected: usize, status: &'static str) -> Page<'static> {
    Page {
        title: "Chasm",
        note: Some("Safe start: the last one didn't finish"),
        rows: &ROWS,
        selected: Some(selected),
        group: Some(3),
        status,
        hint: "Up/Down: select   Enter: start",
    }
}

fn text(block: &Block) -> Vec<&str> {
    block.lines.iter().map(|l| l.text.trim_end()).collect()
}

#[test]
fn the_page_is_one_list_in_the_middle_with_the_tools_apart() {
    let block = layout(&page(1, "Automatic Boot in 3 seconds"), (100, 31));
    assert_eq!(
        text(&block),
        [
            "Chasm",
            "Safe start: the last one didn't finish",
            "",
            "  CachyOS",
            "> Windows 11",
            "  Arch Repair",
            "",
            "  UEFI Shell",
            "  System Restart",
            "",
            "Automatic Boot in 3 seconds",
            "Up/Down: select   Enter: start",
        ]
    );
    let width = block.lines[0].text.chars().count();
    assert!(block.lines.iter().all(|l| l.text.chars().count() == width));
    assert!(block.left.abs_diff(100 - width - block.left) <= 1);
    assert!(block.top.abs_diff(31 - block.lines.len() - block.top) <= 1);
    let marked: Vec<bool> = block.lines.iter().map(|l| l.selected).collect();
    assert_eq!(marked.iter().filter(|m| **m).count(), 1);
    assert!(marked[4]);
}

#[test]
fn moving_the_selection_rewrites_two_lines() {
    let console = (100, 31);
    let old = layout(&page(0, "Automatic Boot in 3 seconds"), console);
    let tick = layout(&page(0, "Automatic Boot in 2 seconds"), console);
    assert_eq!(changed(Some(&old), &tick), Some(vec![10]));
    let moved = layout(&page(1, ""), console);
    let next = layout(&page(2, ""), console);
    assert_eq!(changed(Some(&moved), &next), Some(vec![4, 5]));
    assert_eq!(changed(Some(&old), &old), Some(vec![]));
    assert_eq!(changed(None, &old), None);
}

#[test]
fn another_page_clears_the_console() {
    let console = (100, 31);
    let menu = layout(&page(0, ""), console);
    let about = layout(
        &Page {
            title: "About",
            rows: &["Chasm 0.2.0"],
            ..Page::default()
        },
        console,
    );
    assert_eq!(changed(Some(&menu), &about), None);
    assert_eq!(text(&about)[2], "Chasm 0.2.0");
}

#[test]
fn more_entries_than_rows_scroll_with_the_selection() {
    let names: Vec<String> = (0..60).map(|i| format!("Entry {i}")).collect();
    let rows: Vec<&str> = names.iter().map(String::as_str).collect();
    for selected in 0..60 {
        let block = layout(
            &Page {
                rows: &rows,
                selected: Some(selected),
                ..page(0, "")
            },
            (80, 25),
        );
        assert!(block.top + block.lines.len() < 25);
        let line = block.lines.iter().find(|l| l.selected).expect("in view");
        assert_eq!(line.text.trim_end(), format!("> Entry {selected}"));
    }
}

#[test]
fn any_console_size_and_title_is_safe() {
    let long = "x".repeat(300);
    let rows = [long.as_str(), "Ünïcode 日本 🦀"];
    for columns in 0..90 {
        for height in 0..30 {
            let page = Page {
                rows: &rows,
                ..page(1, "")
            };
            let block = layout(&page, (columns, height));
            for line in &block.lines {
                assert!(block.left + line.text.chars().count() < columns.max(1));
            }
            assert!(block.top + block.lines.len() < height.max(1));
        }
    }
    let wide = layout(
        &Page {
            rows: &rows,
            ..page(1, "")
        },
        (100, 31),
    );
    assert!(
        wide.lines
            .iter()
            .any(|l| l.text.starts_with("> Ünïcode ?? ?"))
    );
}
