//! The main menu as an event-driven state machine: countdown, selection,
//! keyboard and pointer. Rendering and firmware access live elsewhere.

use alloc::vec::Vec;

/// A screen rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// The overlap of two rectangles; `None` if they do not overlap.
    #[must_use]
    pub fn intersect(self, other: Rect) -> Option<Rect> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = (self.x + self.w).min(other.x + other.w);
        let y1 = (self.y + self.h).min(other.y + other.h);
        (x1 > x0 && y1 > y0).then_some(Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        })
    }

    /// Whether (`x`, `y`) is inside.
    #[must_use]
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// Something the menu can select and start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// A boot entry, by index.
    Entry(usize),
    /// A tool from the tools row, by index.
    Tool(usize),
    /// A `submenuentry` of a boot entry: (entry, submenu entry), by index.
    Sub(usize, usize),
}

/// One report from a relative pointer (mouse, touchpad in mouse mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerReport {
    pub dx: i32,
    pub dy: i32,
    pub left: bool,
}

/// Keys the menu reacts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Enter,
    /// Open the selected entry's submenu (Tab, `+`, Insert, F2).
    Details,
    /// Go back (Esc, Backspace, Space): close a submenu.
    Back,
    /// A printable key, for shortcuts.
    Char(char),
    /// Take a screenshot (F10): stops the countdown, nothing else here.
    Screenshot,
    /// Any other key: stops the countdown, nothing else.
    Other,
}

/// Input to the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// Time passed.
    Tick { ms: u32 },
    /// A key was pressed.
    Key(Key),
    /// A relative pointer device reported its state.
    Pointer(PointerReport),
    /// An absolute pointer (touchscreen, tablet) reported a screen position.
    Touch { x: i32, y: i32, down: bool },
}

/// Whether input closes the About screen: any key but F10 (which takes a
/// screenshot of it), or a click or touch that starts after the screen
/// opened (the button or finger that chose About may still be down).
#[derive(Debug, Default)]
pub struct AboutClose {
    released: bool,
}

impl AboutClose {
    /// `true` when `event` closes the screen.
    pub fn on(&mut self, event: &Event) -> bool {
        match *event {
            Event::Tick { .. } | Event::Key(Key::Screenshot) => false,
            Event::Key(_) => true,
            Event::Pointer(PointerReport { left: down, .. }) | Event::Touch { down, .. } => {
                if !down {
                    self.released = true;
                }
                down && self.released
            }
        }
    }
}

/// What the caller should do after an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing changed on screen.
    Wait,
    /// Repaint the menu.
    Redraw,
    /// Start this item.
    Start(Item),
    /// The countdown ran out with `shutdown_after_timeout`: shut down.
    Shutdown,
}

/// Menu state.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct Menu {
    selected: Item,
    /// Milliseconds left before the selected item starts; `None` once cancelled.
    remaining_ms: Option<u32>,
    /// Left button state from the last pointer report.
    left_held: bool,
    /// Last absolute report; `None` until the first one, which is only a baseline.
    last_touch: Option<(i32, i32, bool)>,
    targets: Vec<(Rect, Item)>,
    screen: (i32, i32),
    cursor: (i32, i32),
    /// A pointer has moved or clicked at least once.
    pointer_used: bool,
    /// Milliseconds left during which pointer input is ignored.
    settle_ms: u32,
    /// The countdown shuts down instead of starting the selection.
    shutdown_on_timeout: bool,
    /// Distance (|dx| + |dy|, pixels) a hidden pointer must move to wake.
    wake_distance: i32,
    /// Distance moved while hidden.
    drifted: i32,
    /// Number of `submenuentry` blocks per entry.
    submenus: Vec<usize>,
    /// Keys that start an item straight away.
    shortcuts: Vec<(char, Item)>,
    /// The open submenu, if any.
    open: Option<Open>,
    /// Clickable rows of the open submenu, as the caller laid them out.
    sub_rows: Vec<Rect>,
    /// Entries and tools show as one list: see [`Menu::as_list`].
    list: bool,
}

/// An open submenu: its entry and the selected row. Rows are the entry with
/// its default options, each submenu entry, then "Return to Main Menu".
#[derive(Debug, Clone, Copy)]
struct Open {
    entry: usize,
    row: usize,
}

/// What the pointer is over.
#[derive(Debug, Clone, Copy)]
enum Target {
    Item(Item),
    Row(usize),
}

impl Menu {
    /// `targets` are the clickable areas; `timeout_secs` below 1 means no countdown.
    #[must_use]
    pub fn new(
        targets: Vec<(Rect, Item)>,
        default: Item,
        timeout_secs: u32,
        screen: (i32, i32),
    ) -> Self {
        Self {
            selected: default,
            remaining_ms: (timeout_secs > 0).then(|| timeout_secs * 1000),
            left_held: false,
            last_touch: None,
            targets,
            screen,
            cursor: (screen.0 / 2, screen.1 / 2),
            pointer_used: false,
            settle_ms: 0,
            wake_distance: 0,
            drifted: 0,
            shutdown_on_timeout: false,
            submenus: Vec::new(),
            shortcuts: Vec::new(),
            open: None,
            sub_rows: Vec::new(),
            list: false,
        }
    }

    /// When the countdown runs out, shut down instead of starting the
    /// selection (`shutdown_after_timeout`).
    #[must_use]
    pub fn shutdown_on_timeout(mut self) -> Self {
        self.shutdown_on_timeout = true;
        self
    }

    /// Keep a hidden pointer hidden until it has moved `px` (|dx| + |dy|)
    /// in total: some mice report a small movement nobody made (the
    /// laptop's did, about 0.6 s after the menu appeared). A click always
    /// wakes it.
    #[must_use]
    pub fn waking_after(mut self, px: i32) -> Self {
        self.wake_distance = px;
        self
    }

    /// How many `submenuentry` blocks each entry has, by entry index.
    #[must_use]
    pub fn with_submenus(mut self, counts: Vec<usize>) -> Self {
        self.submenus = counts;
        self
    }

    /// Keys that start an item straight away (see [`shortcuts`]).
    #[must_use]
    pub fn with_shortcuts(mut self, keys: Vec<(char, Item)>) -> Self {
        self.shortcuts = keys;
        self
    }

    /// The menu shows as one list, entries first, then tools: the arrow keys
    /// go through it row by row.
    pub fn as_list(&mut self) {
        self.list = true;
    }

    /// The open submenu: (entry, selected row). Row 0 is the entry with its
    /// default options, rows 1..=n its submenu entries, then Return.
    #[must_use]
    pub fn submenu(&self) -> Option<(usize, usize)> {
        self.open.map(|o| (o.entry, o.row))
    }

    /// Where the open submenu's rows are on screen, for the pointer.
    pub fn set_submenu_rows(&mut self, rows: Vec<Rect>) {
        self.sub_rows = rows;
    }

    /// Ignore pointer input for the first `ms`: firmware mouse drivers can
    /// hand over a click from before the menu existed (the laptop's did).
    #[must_use]
    pub fn settling(mut self, ms: u32) -> Self {
        self.settle_ms = ms;
        self
    }

    /// The highlighted item.
    #[must_use]
    pub fn selected(&self) -> Item {
        self.selected
    }

    /// Seconds left to show, rounded up; `None` when there is no countdown.
    #[must_use]
    pub fn countdown(&self) -> Option<u32> {
        self.remaining_ms.map(|ms| ms.div_ceil(1000))
    }

    /// Whether to draw the pointer: only once a pointer has really been used.
    #[must_use]
    pub fn pointer_visible(&self) -> bool {
        self.pointer_used
    }

    /// Pointer position in screen pixels.
    #[must_use]
    pub fn pointer(&self) -> (i32, i32) {
        self.cursor
    }

    /// Move the pointer to `to` (clamped to the screen) with the button
    /// `down`. Firmware mouse drivers and wireless receivers report even when
    /// nothing happened: only movement or a button change counts as input.
    fn pointer_to(&mut self, to: (i32, i32), down: bool) -> Outcome {
        let to = (
            to.0.clamp(0, self.screen.0 - 1),
            to.1.clamp(0, self.screen.1 - 1),
        );
        let released = self.left_held && !down;
        let moved = to != self.cursor;
        if !moved && down == self.left_held {
            return Outcome::Wait;
        }
        self.left_held = down;
        // Stopping the countdown changes the screen: its line goes.
        let stopped = self.remaining_ms.take().is_some();
        self.pointer_used = true;
        self.cursor = to;
        let under = self.hit(to);
        if released && let Some(target) = under {
            return match target {
                Target::Item(item) => Outcome::Start(item),
                Target::Row(row) => self.activate_row(row),
            };
        }
        match (under, self.open.as_mut()) {
            (Some(Target::Row(row)), Some(open)) => open.row = row,
            (Some(Target::Item(item)), _) => self.selected = item,
            _ => {}
        }
        if moved || stopped {
            Outcome::Redraw
        } else {
            Outcome::Wait
        }
    }

    /// Number of items in the row `item` belongs to.
    fn row_len(&self, entries: bool) -> usize {
        self.targets
            .iter()
            .filter(|(_, i)| matches!(i, Item::Entry(_)) == entries)
            .count()
    }

    fn key(&mut self, key: Key) -> Outcome {
        self.remaining_ms = None;
        if let Some(open) = self.open {
            return self.submenu_key(open, key);
        }
        let entries = self.row_len(true);
        let tools = self.row_len(false);
        let (in_entries, index) = match self.selected {
            Item::Entry(i) | Item::Sub(i, _) => (true, i),
            Item::Tool(i) => (false, i),
        };
        let row = |entries: bool, i: usize| {
            if entries {
                Item::Entry(i)
            } else {
                Item::Tool(i)
            }
        };
        let last = self.row_len(in_entries).saturating_sub(1);
        let first_item = if entries > 0 {
            Item::Entry(0)
        } else {
            Item::Tool(0)
        };
        let last_item = if tools > 0 {
            Item::Tool(tools - 1)
        } else {
            Item::Entry(entries.saturating_sub(1))
        };
        let key = match key {
            Key::Up | Key::Left if self.list && !in_entries && index == 0 && entries > 0 => {
                self.selected = Item::Entry(entries - 1);
                return Outcome::Redraw;
            }
            Key::Down | Key::Right
                if self.list && in_entries && index + 1 >= entries && tools > 0 =>
            {
                self.selected = Item::Tool(0);
                return Outcome::Redraw;
            }
            Key::Up if self.list => Key::Left,
            Key::Down if self.list => Key::Right,
            key => key,
        };
        self.selected = match key {
            Key::Enter => return Outcome::Start(self.selected),
            Key::Char(c) => {
                let c = c.to_ascii_uppercase();
                if let Some(&(_, item)) = self.shortcuts.iter().find(|(k, _)| *k == c) {
                    return Outcome::Start(item);
                }
                self.selected
            }
            Key::Details => {
                if in_entries && self.submenus.get(index).copied().unwrap_or(0) > 0 {
                    self.open = Some(Open {
                        entry: index,
                        row: 0,
                    });
                }
                self.selected
            }
            Key::Left => row(in_entries, index.saturating_sub(1)),
            Key::Right => row(in_entries, (index + 1).min(last)),
            Key::Home => first_item,
            Key::End => last_item,
            // RefindPlus `UpdateScroll`: a page is the whole entry row.
            Key::PageUp => match self.selected {
                Item::Tool(0) if entries > 0 => Item::Entry(entries - 1),
                Item::Tool(_) => Item::Tool(0),
                _ => first_item,
            },
            Key::PageDown => match self.selected {
                Item::Entry(i) if i + 1 >= entries && tools > 0 => Item::Tool(0),
                Item::Tool(_) => last_item,
                _ => Item::Entry(entries.saturating_sub(1)),
            },
            Key::Up | Key::Down => {
                let other = !in_entries;
                match self.row_len(other) {
                    0 => self.selected,
                    n => row(other, index.min(n - 1)),
                }
            }
            Key::Back | Key::Other | Key::Screenshot => self.selected,
        };
        Outcome::Redraw
    }

    /// A key while a submenu is open.
    fn submenu_key(&mut self, open: Open, key: Key) -> Outcome {
        let last = self.submenus.get(open.entry).copied().unwrap_or(0) + 1;
        let row = match key {
            Key::Enter => return self.activate_row(open.row),
            Key::Back => return self.close(),
            Key::Up | Key::Left => open.row.saturating_sub(1),
            Key::Down | Key::Right => (open.row + 1).min(last),
            Key::Home | Key::PageUp => 0,
            Key::End | Key::PageDown => last,
            Key::Char(_) | Key::Details | Key::Other | Key::Screenshot => return Outcome::Wait,
        };
        self.open = Some(Open { row, ..open });
        Outcome::Redraw
    }

    /// Choose row `row` of the open submenu.
    fn activate_row(&mut self, row: usize) -> Outcome {
        let Some(open) = self.open else {
            return Outcome::Wait;
        };
        let subs = self.submenus.get(open.entry).copied().unwrap_or(0);
        match row {
            0 => Outcome::Start(Item::Entry(open.entry)),
            r if r <= subs => Outcome::Start(Item::Sub(open.entry, r - 1)),
            _ => self.close(),
        }
    }

    fn close(&mut self) -> Outcome {
        self.open = None;
        self.sub_rows.clear();
        Outcome::Redraw
    }

    /// What is under (`x`, `y`): submenu rows while one is open, otherwise
    /// the menu's tiles.
    fn hit(&self, at: (i32, i32)) -> Option<Target> {
        if self.open.is_some() {
            return self
                .sub_rows
                .iter()
                .position(|r| r.contains(at.0, at.1))
                .map(Target::Row);
        }
        self.item_at(at).map(Target::Item)
    }

    fn item_at(&self, (x, y): (i32, i32)) -> Option<Item> {
        self.targets
            .iter()
            .find(|(r, _)| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
            .map(|&(_, item)| item)
    }

    /// One poll of the main loop: the `input` read this poll, then `ms` of
    /// time passing. Time always passes, input or not: some firmware mouse
    /// drivers report on every poll even when nothing happened, and a loop
    /// that only counts time on quiet polls then never counts down.
    /// The first `Start` wins; otherwise `Redraw` if anything changed.
    pub fn poll(&mut self, input: &[Event], ms: u32) -> Outcome {
        let mut outcome = Outcome::Wait;
        for &event in input.iter().chain(&[Event::Tick { ms }]) {
            match self.handle(event) {
                end @ (Outcome::Start(_) | Outcome::Shutdown) => return end,
                Outcome::Redraw => outcome = Outcome::Redraw,
                Outcome::Wait => {}
            }
        }
        outcome
    }

    /// `ms` passed: run the countdown.
    fn tick(&mut self, ms: u32) -> Outcome {
        match self.remaining_ms {
            Some(left) if left <= ms => {
                self.remaining_ms = None;
                if self.shutdown_on_timeout {
                    Outcome::Shutdown
                } else {
                    Outcome::Start(self.selected)
                }
            }
            Some(left) => {
                let shown = self.countdown();
                self.remaining_ms = Some(left - ms);
                if self.countdown() == shown {
                    Outcome::Wait
                } else {
                    Outcome::Redraw
                }
            }
            None => Outcome::Wait,
        }
    }

    /// Handle one event.
    pub fn handle(&mut self, event: Event) -> Outcome {
        match event {
            Event::Pointer(_) | Event::Touch { .. } if self.settle_ms > 0 => Outcome::Wait,
            Event::Tick { ms } => {
                self.settle_ms = self.settle_ms.saturating_sub(ms);
                self.tick(ms)
            }
            Event::Key(key) => self.key(key),
            Event::Pointer(report) => {
                let to = (
                    self.cursor.0.saturating_add(report.dx),
                    self.cursor.1.saturating_add(report.dy),
                );
                if !self.pointer_used && !report.left && !self.left_held {
                    self.drifted = self
                        .drifted
                        .saturating_add(report.dx.saturating_abs())
                        .saturating_add(report.dy.saturating_abs());
                    if self.drifted < self.wake_distance {
                        // Hidden and still: remember where it went.
                        self.cursor = (
                            to.0.clamp(0, self.screen.0 - 1),
                            to.1.clamp(0, self.screen.1 - 1),
                        );
                        return Outcome::Wait;
                    }
                }
                self.pointer_to(to, report.left)
            }
            Event::Touch { x, y, down } => {
                let first = self.last_touch.is_none();
                let same = self.last_touch == Some((x, y, down));
                self.last_touch = Some((x, y, down));
                if same || (first && !down) {
                    return Outcome::Wait;
                }
                self.pointer_to((x, y), down)
            }
        }
    }
}

/// What `timeout -1` starts without showing the menu, given the key that
/// was already pressed at start-up: the default when there is none, a
/// shortcut key's item, otherwise nothing (show the menu, no countdown).
/// The sample config documents it so; RefindPlus's code also lets Esc and
/// Backspace through, and Chasm treats every non-shortcut key that way.
#[must_use]
pub fn direct_boot(key: Option<Key>, shortcuts: &[(char, Item)], default: Item) -> Option<Item> {
    match key {
        None => Some(default),
        Some(Key::Char(c)) => {
            let c = c.to_ascii_uppercase();
            shortcuts
                .iter()
                .find(|(k, _)| *k == c)
                .map(|&(_, item)| item)
        }
        Some(_) => None,
    }
}

/// RefindPlus `Main/scan.c` shortcut keys: digits 1-9 for the first nine
/// entries, `Z` for Shutdown and `A` for About. (RefindPlus also gives
/// letters to entries past the ninth.)
#[must_use]
pub fn shortcuts(entries: usize, tools: &[crate::config::Tool]) -> Vec<(char, Item)> {
    let digits = (0..entries.min(9)).map(|i| {
        let digit = char::from_digit(u32::try_from(i + 1).unwrap_or(0), 10).unwrap_or('0');
        (digit, Item::Entry(i))
    });
    let tool = |tool, key| {
        tools
            .iter()
            .position(|t| *t == tool)
            .map(|i| (key, Item::Tool(i)))
    };
    let tools = tool(crate::config::Tool::Shutdown, 'Z')
        .into_iter()
        .chain(tool(crate::config::Tool::About, 'A'));
    digits.chain(tools).collect()
}

/// Index of the entry to select first. `selection` is `default_selection`
/// in priority order, `+` standing for `previous` (the last-booted title).
/// Each element is tried in turn: an exact title first, then a title
/// containing it, both ignoring case. Nothing matching gives entry 0.
#[must_use]
pub fn pick_default(
    titles: &[&str],
    selection: &[alloc::string::String],
    previous: Option<&str>,
) -> usize {
    find_default(titles, selection, previous).unwrap_or(0)
}

/// The entry `default_selection` names, if it is in the menu.
#[must_use]
pub fn find_default(
    titles: &[&str],
    selection: &[alloc::string::String],
    previous: Option<&str>,
) -> Option<usize> {
    selection
        .iter()
        .filter_map(|want| match want.as_str() {
            "+" => previous.map(strip_refindplus_prefix),
            other => Some(other),
        })
        .find_map(|want| {
            let exact = titles.iter().position(|t| t.eq_ignore_ascii_case(want));
            exact.or_else(|| titles.iter().position(|t| contains_ignore_case(t, want)))
        })
}

/// RefindPlus stores the menu title, e.g. `Load Manual Stanza: CachyOS`.
fn strip_refindplus_prefix(name: &str) -> &str {
    let name = name.strip_prefix("Load ").unwrap_or(name);
    name.strip_prefix("Manual Stanza: ").unwrap_or(name)
}

fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    let needle = needle.to_lowercase();
    !needle.is_empty() && haystack.to_lowercase().contains(&needle)
}

/// Merge the reports one device gave in one poll (`reads`, oldest first;
/// `held` is the button state after the previous poll). Movement is summed;
/// each button change starts a new report, so a click inside one poll is
/// kept and movement before a press is applied before it. Reads with no
/// movement and no change give nothing.
#[must_use]
pub fn coalesce(reads: &[PointerReport], held: bool) -> Vec<PointerReport> {
    let mut out = Vec::new();
    let mut current = PointerReport {
        dx: 0,
        dy: 0,
        left: held,
    };
    let mut changed = false;
    for read in reads {
        if read.left != current.left {
            if current.dx != 0 || current.dy != 0 || changed {
                out.push(current);
            }
            current = PointerReport {
                dx: 0,
                dy: 0,
                left: read.left,
            };
            changed = true;
        }
        current.dx = current.dx.saturating_add(read.dx);
        current.dy = current.dy.saturating_add(read.dy);
    }
    if current.dx != 0 || current.dy != 0 || changed {
        out.push(current);
    }
    out
}

/// Turns relative pointer counts into screen pixels.
#[derive(Debug, Default, Clone)]
pub struct Motion {
    /// Scaled movement not yet turned into whole pixels, per axis.
    carry: (i64, i64),
}

impl Motion {
    /// Pixels to move for `counts` from a device with `resolution` counts per
    /// millimetre, at `speed` (RefindPlus `mouse_speed`). A resolution of 0
    /// means the device does not report one and is treated as 1.
    pub fn scale(&mut self, counts: (i32, i32), speed: u32, resolution: (u64, u64)) -> (i32, i32) {
        let axis = |count: i32, res: u64, carry: &mut i64| {
            let res = i64::try_from(res.max(1)).unwrap_or(i64::MAX);
            let total = i64::from(count) * i64::from(speed) + *carry;
            let pixels = total / res;
            *carry = total - pixels * res;
            i32::try_from(pixels).unwrap_or(if pixels < 0 { i32::MIN } else { i32::MAX })
        };
        let x = axis(counts.0, resolution.0, &mut self.carry.0);
        let y = axis(counts.1, resolution.1, &mut self.carry.1);
        (x, y)
    }
}

/// An absolute pointer's coordinate range (`EFI_ABSOLUTE_POINTER_MODE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbsoluteRange {
    pub min: (u64, u64),
    pub max: (u64, u64),
}

/// Map an absolute pointer position onto the screen: the device's range
/// covers the screen from its first to its last pixel, values outside are
/// clamped. `None` when an axis has an empty range (RefindPlus divides by the
/// maximum there).
#[must_use]
pub fn absolute_to_screen(
    at: (u64, u64),
    range: AbsoluteRange,
    screen: (i32, i32),
) -> Option<(i32, i32)> {
    fn axis(v: u64, min: u64, max: u64, size: i32) -> Option<i32> {
        let span = max.checked_sub(min).filter(|&s| s > 0)?;
        let last = u128::from(u32::try_from(size.max(1) - 1).unwrap_or(0));
        let offset = u128::from(v.clamp(min, max) - min);
        i32::try_from(offset * last / u128::from(span)).ok()
    }
    Some((
        axis(at.0, range.min.0, range.max.0, screen.0)?,
        axis(at.1, range.min.1, range.max.1, screen.1)?,
    ))
}

/// The `PreviousBoot` variable, stored as RefindPlus stores it (also as a file,
/// `vars\PreviousBoot`, with `use_nvram false`), so switching between chasm
/// and RefindPlus keeps the last-booted entry.
pub mod previous_boot {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    /// Bytes to store after booting the manual entry `title`: RefindPlus's
    /// menu title for it, UTF-16LE, NUL-terminated.
    #[must_use]
    pub fn encode(title: &str) -> Vec<u8> {
        format!("Load Manual Stanza: {title}")
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    /// The stored name, without the terminating NUL; `None` if the data is
    /// empty or not UTF-16.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<String> {
        if bytes.is_empty() || !bytes.len().is_multiple_of(2) {
            return None;
        }
        let units = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&u| u != 0);
        let name: String = char::decode_utf16(units).collect::<Result<_, _>>().ok()?;
        (!name.is_empty()).then_some(name)
    }
}
