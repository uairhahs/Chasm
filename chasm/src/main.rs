//! chasm boot manager: a UEFI application. Firmware access lives here;
//! everything that can be tested on the host lives in `chasm-core`.
#![no_std]
#![no_main]

extern crate alloc;

mod boot_count;
mod clock;
mod console;
mod disks;
mod files;
mod firmware_boot;
mod hardware;
mod keyboard;
mod loader_interface;
mod panic;
mod pci;
mod recovery;
mod scanning;
mod screen;
mod shared;
mod snapshot;
mod textmenu;
mod theme;
mod watchdog;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use chasm_core::bli;
use chasm_core::builtin;
use chasm_core::config::{self, Config, Tool};
use chasm_core::layout::{Layout, layout};
use chasm_core::menu::{
    self, AbsoluteRange, Event, Item, Key, Menu, Motion, Outcome, PointerReport, Rect,
    previous_boot,
};
use chasm_core::recovery::{self as recover, BadDrivers, DriverFile, Drivers, Plan, Start};
use chasm_core::render::{self, Image, Scene};
use chasm_core::tools::{self, Action};
use chasm_core::volumes;
use clock::ticks;
use console::println;
use files::Files;
use uefi::boot::ScopedProtocol;
use uefi::boot::{self, LoadImageSource};
use uefi::prelude::*;
use uefi::proto::console::pointer::{AbsolutePointer, Pointer};
use uefi::proto::console::text::{Key as UefiKey, ScanCode};
use uefi::proto::device_path::build::{self, DevicePathBuilder};
use uefi::proto::device_path::{DevicePath, DeviceSubType, DeviceType, LoadedImageDevicePath};
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::runtime::{self, ResetType, VariableAttributes, VariableVendor};
use uefi::{CString16, cstr16, system};

/// How often input is polled; also the countdown's tick.
const POLL_MS: u32 = 10;
const POLL: Duration = Duration::from_millis(POLL_MS as u64);
/// Pointer input is ignored this long after the menu appears: the laptop's
/// firmware mouse driver hands over a click from before the menu existed.
const SETTLE_MS: u32 = 300;
/// The file in `vars` with the drivers Chasm stopped in.
const BAD_DRIVERS: &str = "BadDrivers";
/// How long the screenshot notice stays up, in polls.
const NOTICE_POLLS: u32 = 150;

/// SBAT metadata (<https://github.com/rhboot/shim/blob/main/SBAT.md>): shim
/// refuses to start a second stage without it, and its revocations are by
/// these generation numbers. Raise Chasm's generation (the `1` after
/// `chasm,`) only when a security fix must revoke older builds.
const SBAT_CSV: &str = concat!(
    "sbat,1,SBAT Version,sbat,1,https://github.com/rhboot/shim/blob/main/SBAT.md\n",
    "chasm,1,Chasm,chasm,",
    env!("CARGO_PKG_VERSION"),
    ",https://github.com/uairhahs/chasm\n",
);

// SAFETY: `.sbat` is a section of its own that nothing else names; the
// firmware maps it as read-only data and only shim reads it.
#[allow(unsafe_code)]
#[used]
#[unsafe(link_section = ".sbat")]
static SBAT: [u8; SBAT_CSV.len()] = *SBAT_CSV.as_bytes().first_chunk().unwrap();

#[entry]
fn main() -> Status {
    // Read first: the time the firmware took to get here.
    let entered = ticks();
    panic::stage("start");
    uefi::helpers::init().unwrap();
    let plan = recovery::begin();
    if let Some(failure) = &plan.note {
        println!("chasm: {failure}");
    }
    if plan.start == Start::HandBack {
        println!("chasm: handing back to the firmware");
        boot::stall(Duration::from_secs(3));
        return Status::ABORTED;
    }
    panic::test_trigger();
    clock::calibrate();
    loader_interface::time("LoaderTimeInitUSec", entered);
    let ended = run(plan);
    recovery::finished();
    match ended {
        Ok(()) => Status::SUCCESS,
        Err(e) => {
            println!("chasm: {e}");
            boot::stall(Duration::from_secs(10));
            Status::ABORTED
        }
    }
}

fn run(plan: Plan) -> Result<(), String> {
    panic::stage("files");
    let dir = own_dir().ok_or("cannot find Chasm's own directory")?;
    let volume = firmware_boot::own_volume().ok_or("cannot find Chasm's own volume")?;
    let mut fs = Files::open(volume).map_err(|e| e.to_string())?;
    keep_previous_log(&mut fs, &dir);
    let mut config = load_config(&mut fs, &dir)?;
    let mut scan_notes = Vec::from_iter(plan.note);
    let left_out = load_drivers(&mut fs, &dir, &plan.drivers, &mut scan_notes);
    panic::stage("scan");
    recovery::reached("scan");
    config.entries = scanning::entries(&mut fs, &config, &dir, &mut scan_notes);
    let tools = find_tools(&mut fs, &config.showtools);
    panic::stage("loader interface");
    // systemd's Boot Loader Interface: say what Chasm offers, then honour
    // what the OS asked for (bootctl, systemctl reboot --boot-loader-entry=).
    let shown: Vec<Tool> = tools.iter().map(|(t, _)| *t).collect();
    let ids = bli::ids(&config.entries, &shown);
    let own_partition = firmware_boot::own_volume().and_then(disks::part_guid);
    loader_interface::publish(&ids, own_partition.as_deref());
    let mut requests = loader_interface::read_requests();
    scan_notes.extend(loader_interface::describe(&requests));
    // systemd-boot's loader.conf (NixOS writes the current generation as
    // `default`); the OS's variables take precedence over it.
    if let Some(conf) = read_text(&mut fs, "\\loader\\loader.conf").map(|t| bli::loader_conf(&t)) {
        scan_notes.push(format!("loader.conf: {conf:?}"));
        requests.default = requests.default.or(conf.default);
        requests.timeout = requests.timeout.or(conf.timeout);
    }
    if let Some(timeout) = requests.timeout {
        (config.timeout, config.direct_boot) = timeout.settings();
    }
    // An older generation as the default: its entry starts it instead.
    // A generation that used up its boot tries gives way to an older one.
    let requested = requests
        .default
        .as_deref()
        .and_then(|d| bli::find(&ids, d))
        .map(|item| bli::usable_default(&config.entries, item));
    let requested = match requested {
        Some(Item::Sub(i, s)) => {
            bli::promote(&mut config.entries[i], s);
            Some(i)
        }
        Some(Item::Entry(i)) => Some(i),
        _ => None,
    };
    let titles: Vec<&str> = config.entries.iter().map(|e| e.title.as_str()).collect();
    let vars = join(&dir, "vars");
    let previous = previous_entry(&mut fs, &config, &vars);
    let configured = menu::find_default(&titles, &config.default_selection, previous.as_deref());
    let default = requested.or(configured).unwrap_or(0);
    if left_out {
        // The default may be on a disk only that driver reads. What the OS or loader.conf asks for comes first, so it counts as
        // missing even if `default_selection` is there.
        let found = match requests.default {
            Some(_) => requested.is_some(),
            None => configured.is_some(),
        };
        if !found {
            scan_notes.push("safe start: the default entry is missing; waiting".into());
            (config.timeout, config.direct_boot) = (None, false);
        }
    }
    let mut startup_notes = startup_notes(&mut fs, &config, &vars);
    startup_notes.append(&mut scan_notes);
    panic::stage("direct start");

    // A one-shot entry starts without the menu (a held key still shows it).
    if let Some(item) = requests.oneshot.as_deref().and_then(|o| bli::find(&ids, o)) {
        let direct = Direct {
            fs: &mut fs,
            dir: &dir,
            vars: &vars,
            config: &config,
            tools: &tools,
            titles: &titles,
        };
        if direct.try_start(item, &mut startup_notes) {
            return Ok(());
        }
    }

    if config.direct_boot {
        let direct = Direct {
            fs: &mut fs,
            dir: &dir,
            vars: &vars,
            config: &config,
            tools: &tools,
            titles: &titles,
        };
        if direct.try_start(Item::Entry(default), &mut startup_notes) {
            return Ok(());
        }
    }

    show_menu(
        &mut fs,
        &Paths {
            dir: &dir,
            vars: &vars,
        },
        &config,
        &tools,
        default,
        startup_notes,
    )
}

/// Where Chasm keeps its files: its own directory and its variables.
struct Paths<'a> {
    dir: &'a str,
    vars: &'a str,
}

/// Where everything goes on `screen`, with the rows moved as configured.
fn place_rows(config: &Config, tools: usize, screen: (i32, i32)) -> Layout {
    let height = u32::try_from(screen.1).unwrap_or(0);
    let line = i32::try_from(builtin::font_height(height)).unwrap_or(0) + 4;
    layout(screen, config.entries.len(), tools, config.mouse_size).moved(
        screen.1,
        line,
        config.rows,
    )
}

/// Show the menu until something starts.
fn show_menu(
    fs: &mut Files,
    paths: &Paths,
    config: &Config,
    tools: &[(Tool, Option<String>)],
    default: usize,
    startup_notes: Vec<String>,
) -> Result<(), String> {
    let (dir, vars) = (paths.dir, paths.vars);
    let titles: Vec<&str> = config.entries.iter().map(|e| e.title.as_str()).collect();
    let mut display = open_screen(config);
    let size = display.as_ref().map_or((1024, 768), screen::Screen::size);
    let screen = (
        i32::try_from(size.0).unwrap_or(1024),
        i32::try_from(size.1).unwrap_or(768),
    );
    let geometry = place_rows(config, tools.len(), screen);
    let shown: Vec<Tool> = tools.iter().map(|(t, _)| *t).collect();
    let assets = theme::load(config, &shown, &geometry, size, &mut |path| {
        recovery::theme().then(|| read_bytes(fs, &join(dir, path)))?
    });
    let mut menu = new_menu(config, &geometry, default, screen, &shown);
    let (mut mice, mut touch) = open_pointers(config, screen);
    announce(config, tools.len(), &mice, &touch, size);
    let mut keys = KeyLog::new(config, startup_notes);
    let tool_titles: Vec<&str> = tools.iter().map(|(tool, _)| tool.title()).collect();
    let submenus = Submenus::new(config);
    let sub_rows = submenus.rows();
    let look = Look {
        titles: &titles,
        tool_titles: &tool_titles,
        assets: &assets,
        geometry: &geometry,
        submenus: &submenus,
        sub_rows: &sub_rows,
        hints: !config.hide_hints,
        countdown_label: countdown_label(config),
    };
    let (mut redraw, mut painter) = (true, Painter::new(size));
    keys.notes.extend(watchdog::rewind());
    loop {
        if redraw {
            redraw = painter.refresh(&mut display, &mut menu, config, &mut keys, &look);
        }
        let mut events = Vec::new();
        let began = ticks();
        read_keys(fs, dir, display.as_mut(), &mut keys, &mut events);
        if display.is_none() {
            read_waiting_keys(fs, dir, &mut keys, &mut events);
        }
        mice.poll(&mut events);
        touch.poll(&mut events);
        keys.timing.polled(began);
        wait();
        match keys.poll(&mut menu, &events) {
            Outcome::Start(item) => {
                // A submenu entry remembers its entry, so `+` selects it.
                if let (Item::Entry(i) | Item::Sub(i, _), false) = (item, config.use_nvram) {
                    remember(fs, vars, titles[i]);
                }
                match item {
                    Item::Tool(t) if tools[t].0 == Tool::Exit => return Ok(()),
                    Item::Tool(t) if matches!(tools[t].0, Tool::About | Tool::MakeDefault) => {
                        let input = (&mut keys, &mut mice, &mut touch);
                        let shown = (tools[t].0, display.as_mut());
                        tool_screen(shown, &mut painter, &look, (fs, dir), input);
                        redraw = true;
                        continue;
                    }
                    _ => {}
                }
                let through_firmware = match item {
                    Item::Entry(i) if config.sync_trust.applies_to(&config.entries[i]) => {
                        set_boot_next(fs, vars, config, i, &mut keys.notes)
                    }
                    _ => false,
                };
                let log = diagnostics(display.as_ref(), &mice, &touch, &keys);
                write_log(fs, dir, &log);
                painter.show_starting(display.as_mut(), &menu, &look);
                if through_firmware {
                    painter.fade_out(display.as_mut());
                    let _ = reset(ResetType::COLD);
                    firmware_boot::cancel();
                    keys.notes
                        .push("the firmware did not reset; starting directly".into());
                }
                let mut fade_out = || painter.fade_out(display.as_mut());
                let notes = &mut keys.notes;
                if let Err(e) = start(fs, config, tools, item, &mut fade_out, notes) {
                    println!("chasm: {e}");
                    painter.text.failed(&e);
                }
                painter.text.forget();
                redraw = true;
            }
            Outcome::Shutdown => {
                keys.notes.push("countdown ended: shutting down".into());
                let log = diagnostics(display.as_ref(), &mice, &touch, &keys);
                write_log(fs, dir, &log);
                painter.fade_out(display.as_mut());
                return reset(ResetType::SHUTDOWN);
            }
            Outcome::Redraw => redraw = true,
            Outcome::Wait => {}
        }
    }
}

/// What the countdown leads to (RefindPlus `TimeoutText`).
fn countdown_label(config: &Config) -> &'static str {
    if config.shutdown_after_timeout {
        "Shutdown"
    } else {
        "Automatic Boot"
    }
}

/// The About screen's lines for a screen of `size`, with this machine's
/// firmware.
fn about_text(size: Option<(u32, u32)>) -> Vec<String> {
    let firmware = hardware::firmware();
    let uefi = format!("{}", system::uefi_revision());
    builtin::about_lines(env!("CARGO_PKG_VERSION"), &firmware, &uefi, size)
}

/// The About tool's screen, or `make_default`'s: run it, log the result
/// (also to the serial line the VM tests wait for) and show it. Either
/// stays until input closes it (F10 still saves a screenshot of it).
fn tool_screen(
    (tool, display): (Tool, Option<&mut screen::Screen>),
    painter: &mut Painter,
    look: &Look,
    (fs, dir): (&mut Files, &str),
    (keys, mice, touch): (&mut KeyLog, &mut Mice, &mut Touch),
) {
    let text = if tool == Tool::MakeDefault {
        let report = firmware_boot::make_default();
        println!("chasm: make_default: {}", report.log);
        keys.notes.push(format!("make_default: {}", report.log));
        write_log(fs, dir, &diagnostics(display.as_deref(), mice, touch, keys));
        report.screen
    } else {
        about_text(display.as_deref().map(screen::Screen::size))
    };
    let mut display = display;
    if let Some(display) = display.as_deref_mut() {
        painter.show_text(display, look, &text);
    } else {
        painter.text.read(tool.title(), &text);
    }
    let mut close = menu::AboutClose::default();
    loop {
        let mut events = Vec::new();
        read_keys(fs, dir, display.as_deref_mut(), keys, &mut events);
        mice.poll(&mut events);
        touch.poll(&mut events);
        wait();
        if events.iter().any(|e| close.on(e)) {
            return;
        }
    }
}

/// After a first key, read those that wait behind it as well. Text can be
/// slow to draw, and the menu then goes straight to where the keys lead.
fn read_waiting_keys(fs: &mut Files, dir: &str, keys: &mut KeyLog, events: &mut Vec<Event>) {
    const MOST: usize = 32;
    let mut before = 0;
    while events.len() > before && events.len() < MOST {
        before = events.len();
        read_keys(fs, dir, None, keys, events);
    }
}

/// The pause between two polls of the input devices.
fn wait() {
    watchdog::waiting();
    boot::stall(POLL);
}

/// The key held down at start-up, if any. RefindPlus reads the buffer
/// once, but firmware may clear it just before starting Chasm, so a held
/// key (repeating every 30 ms or so) is easily missed: watch for 100 ms.
fn held_key() -> Option<Key> {
    const WINDOW_MS: u32 = 100;
    for _ in 0..WINDOW_MS / POLL_MS {
        if let Some((key, _)) = read_key() {
            return Some(key);
        }
        boot::stall(POLL);
    }
    None
}

/// Starting an item with `timeout -1`, before anything is drawn: no menu,
/// no start screen, no fade, so the firmware's own screen stays up.
struct Direct<'a> {
    fs: &'a mut Files,
    dir: &'a str,
    vars: &'a str,
    config: &'a Config,
    tools: &'a [(Tool, Option<String>)],
    titles: &'a [&'a str],
}

impl Direct<'_> {
    /// Read the key held at start-up and start what `timeout -1` says to;
    /// `false` (with a note) when the menu should show instead.
    fn try_start(self, default: Item, notes: &mut Vec<String>) -> bool {
        let shown: Vec<Tool> = self.tools.iter().map(|(t, _)| *t).collect();
        let key = held_key();
        let shortcuts = menu::shortcuts(self.config.entries.len(), &shown);
        let Some(item) = menu::direct_boot(key, &shortcuts, default) else {
            notes.push(format!("timeout -1: {key:?} pressed; showing the menu"));
            return false;
        };
        match self.launch(item, notes) {
            Ok(()) => true,
            Err(e) => {
                notes.push(format!("timeout -1: {e}; showing the menu"));
                false
            }
        }
    }

    fn launch(self, item: Item, notes: &mut Vec<String>) -> Result<(), String> {
        let Direct {
            fs,
            dir,
            vars,
            config,
            tools,
            titles,
        } = self;
        notes.push(format!("timeout -1: starting {item:?} without the menu"));
        if let (Item::Entry(i) | Item::Sub(i, _), false) = (item, config.use_nvram) {
            remember(fs, vars, titles[i]);
        }
        let through_firmware = match item {
            Item::Entry(i) if config.sync_trust.applies_to(&config.entries[i]) => {
                set_boot_next(fs, vars, config, i, notes)
            }
            _ => false,
        };
        let keys = KeyLog {
            notes: notes.clone(),
            ..KeyLog::default()
        };
        write_log(
            fs,
            dir,
            &diagnostics(None, &Mice::default(), &Touch::default(), &keys),
        );
        if through_firmware {
            let _ = reset(ResetType::COLD);
            firmware_boot::cancel();
            notes.push("the firmware did not reset; starting directly".into());
        }
        start(fs, config, tools, item, &mut || {}, notes)
    }
}

/// Relative pointer devices (USB mice, touchpads in mouse mode).
#[derive(Default)]
struct Mice {
    devices: Vec<Mouse>,
    motion: Motion,
    speed: u32,
}

struct Mouse {
    device: ScopedProtocol<Pointer>,
    /// Left button after the last poll.
    held: bool,
    stats: ReadStats,
}

/// How a device's reports arrived, for `chasm.log`.
#[derive(Default)]
struct ReadStats {
    polls: u64,
    reads: u64,
    most_in_a_poll: usize,
    polls_at_cap: u64,
}

/// Most reports read from one device in one poll. Firmware drivers may
/// queue every report (an 8 kHz receiver queues 80 per 10 ms poll) or
/// answer every read; this drains a queue without spinning forever.
const MAX_READS: usize = 512;

impl Mice {
    fn open(speed: u32) -> Self {
        let devices = real_devices::<Pointer>()
            .into_iter()
            .filter_map(|h| boot::open_protocol_exclusive::<Pointer>(h).ok())
            .map(|mut device| {
                // Drop whatever the driver collected before the menu.
                let _ = device.reset(false);
                device
            })
            .map(|device| Mouse {
                device,
                held: false,
                stats: ReadStats::default(),
            })
            .collect();
        Self {
            devices,
            motion: Motion::default(),
            speed,
        }
    }

    /// Every report each device has queued, merged, as menu events.
    fn poll(&mut self, events: &mut Vec<Event>) {
        for mouse in &mut self.devices {
            let mut reads = Vec::new();
            while reads.len() < MAX_READS {
                let Ok(Some(state)) = mouse.device.read_state() else {
                    break;
                };
                reads.push(PointerReport {
                    dx: state.relative_movement_x,
                    dy: state.relative_movement_y,
                    left: bool::from(state.left_button),
                });
            }
            let stats = &mut mouse.stats;
            stats.polls += 1;
            stats.reads += reads.len() as u64;
            stats.most_in_a_poll = stats.most_in_a_poll.max(reads.len());
            stats.polls_at_cap += u64::from(reads.len() == MAX_READS);
            let mode = mouse.device.mode();
            let resolution = (mode.resolution_x, mode.resolution_y);
            for report in menu::coalesce(&reads, mouse.held) {
                mouse.held = report.left;
                let (dx, dy) = self
                    .motion
                    .scale((report.dx, report.dy), self.speed, resolution);
                events.push(Event::Pointer(PointerReport {
                    dx,
                    dy,
                    left: report.left,
                }));
            }
        }
    }
}

/// What real hardware did this run, written to `chasm.log` next to
/// chasm before an entry starts (the firmware gives no other way to see it).
fn diagnostics(
    display: Option<&screen::Screen>,
    mice: &Mice,
    touch: &Touch,
    keys: &KeyLog,
) -> String {
    use core::fmt::Write;
    let mut out = String::new();
    let _ = writeln!(out, "chasm {}", env!("CARGO_PKG_VERSION"));
    for line in hardware::report() {
        let _ = writeln!(out, "{line}");
    }
    match display {
        Some(d) => {
            let (w, h) = d.size();
            let last = d
                .last_error
                .map_or_else(String::new, |e| format!(" (last: {e:?})"));
            let _ = writeln!(
                out,
                "screen {w}x{h}, {} graphics outputs, {} modes on the one used, {} mirrored",
                d.outputs,
                d.modes,
                d.mirrored()
            );
            let _ = writeln!(out, "modes: {}", d.sizes);
            let _ = writeln!(out, "blits {}, failed {}{last}", d.blits, d.failed);
        }
        None => out.push_str("no graphics output\n"),
    }
    for (i, mouse) in mice.devices.iter().enumerate() {
        let s = &mouse.stats;
        let _ = writeln!(
            out,
            "mouse {i}: {} polls, {} reports, at most {} in a poll, {} polls at the {MAX_READS} cap",
            s.polls, s.reads, s.most_in_a_poll, s.polls_at_cap
        );
    }
    let _ = writeln!(out, "touch devices: {}", touch.devices.len());
    if keyboard::fell_back() {
        out.push_str("the console gave no keys; read from the keyboards themselves\n");
    }
    let codes: Vec<String> = keys.special.iter().map(|c| format!("{c:#06x}")).collect();
    let _ = writeln!(out, "special keys (F10 is 0x0014): {}", codes.join(" "));
    let _ = writeln!(
        out,
        "{}",
        keys.stopped
            .as_deref()
            .unwrap_or("countdown not stopped by input")
    );
    if let Some(line) = clock::startup() {
        let _ = writeln!(out, "{line}");
    }
    if let Some(line) = keys.timing.line(keys.polls) {
        let _ = writeln!(out, "{line}");
    }
    if let Some(line) = &keys.text {
        let _ = writeln!(out, "{line}");
    }
    for note in &keys.notes {
        let _ = writeln!(out, "note: {note}");
    }
    for outcome in &keys.screenshots {
        let _ = writeln!(out, "screenshot: {outcome}");
    }
    out
}

/// The slowest steps of the menu loop this run, for `chasm.log`: how long
/// a repaint and an input poll took, timed with [`ticks`].
#[derive(Default)]
struct Timing {
    ticks_per_us: u64,
    /// When the menu loop started.
    began: u64,
    paints: u32,
    slowest_paint_us: u64,
    /// Without the first, which draws everything.
    slowest_change_us: u64,
    slowest_poll_us: u64,
}

impl Timing {
    /// Start, with the rate measured at start-up; all zero without a
    /// counter.
    fn start() -> Self {
        Self {
            ticks_per_us: clock::ticks_per_us(),
            began: ticks().unwrap_or(0),
            ..Self::default()
        }
    }

    fn us_since(&self, began: Option<u64>) -> Option<u64> {
        let (now, began) = (ticks()?, began?);
        (self.ticks_per_us > 0).then(|| now.saturating_sub(began) / self.ticks_per_us)
    }

    fn painted(&mut self, began: Option<u64>) {
        self.paints += 1;
        if let Some(us) = self.us_since(began) {
            self.slowest_paint_us = self.slowest_paint_us.max(us);
            if self.paints > 1 {
                self.slowest_change_us = self.slowest_change_us.max(us);
            }
        }
    }

    fn polled(&mut self, began: Option<u64>) {
        if let Some(us) = self.us_since(began) {
            self.slowest_poll_us = self.slowest_poll_us.max(us);
        }
    }

    /// The line for `chasm.log`, after `passes` passes of the loop.
    fn line(&self, passes: u64) -> Option<String> {
        let total = self.us_since(Some(self.began))?;
        let ms = clock::ms;
        Some(format!(
            "timing: slowest repaint {} (of {}), after the first {}, slowest input poll {}, a pass averages {} ({POLL_MS} ms wait)",
            ms(self.slowest_paint_us),
            self.paints,
            ms(self.slowest_change_us),
            ms(self.slowest_poll_us),
            ms(total / passes.max(1)),
        ))
    }
}

/// Save what is on screen (read back from the firmware, so it shows
/// anything else drawn there too) as the next free `screenshot_NNN.png`
/// next to chasm.
fn screenshot(fs: &mut Files, dir: &str, display: &mut screen::Screen) -> String {
    let Some(image) = display.capture() else {
        return "cannot read the screen back".into();
    };
    let Some(name) = chasm_core::screenshot::next_name(|n| exists(fs, &join(dir, n))) else {
        return "no free screenshot name".into();
    };
    let saved = CString16::try_from(join(dir, &name).as_str())
        .map_err(|_| String::from("bad path"))
        .and_then(|path| {
            fs.write(path.as_ref(), chasm_core::screenshot::encode_png(&image))
                .map_err(|e| e.to_string())
        });
    match saved {
        Ok(()) => format!("saved {name}"),
        Err(e) => format!("cannot save {name}: {e}"),
    }
}

/// Keys and countdown this run, for `chasm.log`.
#[derive(Default)]
struct KeyLog {
    /// Scan codes of special keys, in order.
    special: Vec<u16>,
    /// What each screenshot attempt did.
    screenshots: Vec<String>,
    polls: u64,
    /// When the countdown was stopped by input, and by what.
    stopped: Option<String>,
    /// Polls left showing the screenshot notice, and whether it is shown.
    notice_polls: u32,
    notice_shown: bool,
    /// Messages that would otherwise be console text over chasm's screen.
    notes: Vec<String>,
    /// How long the menu loop's steps took.
    timing: Timing,
    /// The same for each kind of call that draws text.
    text: Option<String>,
}

impl KeyLog {
    /// A log that starts with the config's ignored lines and `notes` from
    /// start-up.
    fn new(config: &Config, mut notes: Vec<String>) -> Self {
        let mut log = Self {
            timing: Timing::start(),
            ..Self::default()
        };
        log.notes.extend(config.ignored_lines());
        log.notes.append(&mut notes);
        log
    }

    /// Hand one poll's `events` to the menu; if they stopped the countdown
    /// without starting anything, remember which input did it.
    fn poll(&mut self, menu: &mut Menu, events: &[Event]) -> Outcome {
        let counting = menu.countdown().is_some();
        let outcome = menu.poll(events, POLL_MS);
        let ended = counting && menu.countdown().is_none();
        self.polls += 1;
        if ended && !matches!(outcome, Outcome::Start(_)) && self.stopped.is_none() {
            self.stopped = Some(format!(
                "countdown stopped at poll {} by {events:?}",
                self.polls
            ));
        }
        self.notice_polls = self.notice_polls.saturating_sub(1);
        let shown = self.notice_polls > 0;
        if shown != self.notice_shown {
            self.notice_shown = shown;
            if outcome == Outcome::Wait {
                return Outcome::Redraw;
            }
        }
        outcome
    }
}

/// Copy the last start's `chasm.log` to `chasm.previous.log`, so a start
/// whose log is overwritten by the next one (Windows, then back to Linux
/// through chasm) can still be read.
fn keep_previous_log(fs: &mut Files, dir: &str) {
    let Some(last) = read_bytes(fs, &join(dir, "chasm.log")) else {
        return;
    };
    if let Ok(path) = CString16::try_from(join(dir, "chasm.previous.log").as_str()) {
        let _ = fs.write(path.as_ref(), &last);
    }
}

fn write_log(fs: &mut Files, dir: &str, text: &str) {
    if let Ok(path) = CString16::try_from(join(dir, "chasm.log").as_str()) {
        let _ = fs.write(path.as_ref(), text.as_bytes());
    }
}

/// Notes for `chasm.log` from before the menu: clean-up of the last
/// start's boot entry, settings read but not acted on.
fn startup_notes(fs: &mut Files, config: &Config, vars: &str) -> Vec<String> {
    let mut notes = remove_created_entry(fs, vars);
    notes.extend(panic::take_last());
    if config.sync_trust.verify {
        notes.push("sync_trust verify is not supported yet; rebooting without asking".into());
    }
    notes
}

/// The menu for `config` laid out as `geometry`, `default` selected.
fn new_menu(
    config: &Config,
    geometry: &Layout,
    default: usize,
    screen: (i32, i32),
    tools: &[Tool],
) -> Menu {
    let menu = Menu::new(
        geometry.targets(),
        Item::Entry(default),
        config.timeout.unwrap_or(0),
        screen,
    )
    .settling(SETTLE_MS)
    .waking_after((screen.0 / 80).max(32))
    .with_submenus(config.entries.iter().map(|e| e.submenus.len()).collect())
    .with_shortcuts(menu::shortcuts(config.entries.len(), tools));
    if config.shutdown_after_timeout {
        menu.shutdown_on_timeout()
    } else {
        menu
    }
}

/// The entry an item belongs to (0 for tools, which have none).
fn entry_of(item: Item) -> usize {
    match item {
        Item::Entry(i) | Item::Sub(i, _) => i,
        Item::Tool(_) => 0,
    }
}

/// Each entry's submenu screen text: its title and rows (RefindPlus
/// `InitializeSubScreen`, `AddSubmenu`, `GetMenuEntryReturn`).
struct Submenus {
    titles: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Submenus {
    fn new(config: &Config) -> Self {
        let titles = config
            .entries
            .iter()
            .map(|e| format!("Boot Options for {}", e.title))
            .collect();
        let rows = config
            .entries
            .iter()
            .map(|e| {
                core::iter::once(format!("Load {} with Default Options", e.title))
                    .chain(e.submenus.iter().map(|s| s.title.clone()))
                    .chain(core::iter::once("Return to Main Menu".to_string()))
                    .collect()
            })
            .collect();
        Self { titles, rows }
    }

    /// The rows as string slices, per entry.
    fn rows(&self) -> Vec<Vec<&str>> {
        self.rows
            .iter()
            .map(|r| r.iter().map(String::as_str).collect())
            .collect()
    }
}

/// What the menu shows, fixed for the whole run.
#[derive(Clone, Copy)]
struct Look<'a> {
    titles: &'a [&'a str],
    tool_titles: &'a [&'a str],
    assets: &'a theme::Assets,
    geometry: &'a Layout,
    submenus: &'a Submenus,
    sub_rows: &'a [Vec<&'a str>],
    hints: bool,
    countdown_label: &'a str,
}

impl<'a> Look<'a> {
    /// Entry `entry`'s submenu screen with row `selected` highlighted.
    fn submenu(&self, (entry, selected): (usize, usize)) -> Option<render::Submenu<'a>> {
        Some(render::Submenu {
            title: self.submenus.titles.get(entry)?,
            rows: self.sub_rows.get(entry)?,
            selected,
            icon: self.assets.icons.get(entry)?.as_ref(),
            hints: self.hints,
        })
    }

    /// Where the open submenu's rows are, for the pointer.
    fn submenu_rows(&self, menu: &Menu, size: (u32, u32)) -> Option<Vec<Rect>> {
        let sub = self.submenu(menu.submenu()?)?;
        let theme = &self.assets.theme;
        render::submenu_layout(size, self.geometry, theme, &sub).map(|l| l.rows)
    }
}

/// Selection, countdown, start screen, notice and open submenu (entry,
/// row) that a frame shows.
type Drawn = (Item, Option<u32>, bool, bool, Option<(usize, usize)>);

/// Draws the menu. The frame is kept without the pointer; a change repaints
/// only the areas that differ (tiles, text lines, pointer squares) and shows
/// each with the pointer composited in, so the pointer never flickers and a
/// hover at 3200x2000 does not resend the whole screen.
struct Painter {
    frame: Image,
    /// What the frame shows: see [`Drawn`].
    drawn: Option<Drawn>,
    shown_pointer: Option<(i32, i32)>,
    /// The menu where there is no display.
    text: textmenu::TextMenu,
}

impl Painter {
    /// Show the menu as it is now: drawn, or as text without a display. A
    /// display that takes nothing is given up; `true` then asks for another
    /// go. Once the menu shows, Chasm has started.
    fn refresh(
        &mut self,
        display: &mut Option<screen::Screen>,
        menu: &mut Menu,
        config: &Config,
        keys: &mut KeyLog,
        look: &Look,
    ) -> bool {
        let Some(shown) = display else {
            menu.as_list();
            watchdog::patient();
            let began = ticks();
            self.text.menu(menu, look);
            keys.timing.painted(began);
            keys.text = Some(self.text.timing());
            recovery::finished();
            clock::shown();
            return false;
        };
        let cursor = (config.enable_mouse && menu.pointer_visible()).then(|| menu.pointer());
        let began = ticks();
        self.paint(shown, menu, cursor, (false, keys.notice_shown), look);
        keys.timing.painted(began);
        if let Some(rows) = look.submenu_rows(menu, shown.size()) {
            menu.set_submenu_rows(rows);
        }
        if let Some(dead) = display.take_if(|d| d.rejects_everything()) {
            keys.notes.push(format!(
                "the screen rejects every image ({:?}); using text",
                dead.last_error
            ));
            dead.release();
            return true;
        }
        recovery::finished();
        clock::shown();
        false
    }

    /// The start screen: feedback that the choice registered, and what
    /// stays up while the loader loads, instead of the menu.
    fn show_starting(&mut self, display: Option<&mut screen::Screen>, menu: &Menu, look: &Look) {
        if let Some(display) = display {
            self.paint(display, menu, None, (true, false), look);
        } else {
            self.text.starting(menu, look);
        }
    }

    fn new(size: (u32, u32)) -> Self {
        Self {
            frame: Image::solid(size.0, size.1, [0, 0, 0, 255]),
            drawn: None,
            shown_pointer: None,
            text: textmenu::TextMenu::default(),
        }
    }

    /// The About screen's layout with `text`, over the whole display. The
    /// menu is repainted in full afterwards.
    fn show_text(&mut self, display: &mut screen::Screen, look: &Look, text: &[String]) {
        let lines: Vec<&str> = text.iter().map(String::as_str).collect();
        let about = render::About {
            emblem: look.assets.emblem.as_ref(),
            lines: &lines,
            hint: builtin::ABOUT_HINT,
        };
        render::render_about(&mut self.frame, &look.assets.theme, &about);
        display.show_at(&self.frame, 0, 0);
        display.mirror(&self.frame, &[whole(&self.frame)]);
        self.drawn = None;
        self.shown_pointer = None;
    }

    /// Fade what is on screen to black, so a graphics hand-over shows black
    /// rather than chasm's last frame.
    fn fade_out(&mut self, display: Option<&mut screen::Screen>) {
        const STEPS: u32 = 6;
        let Some(display) = display else {
            return;
        };
        for step in (0..STEPS).rev() {
            display.show_faded(&self.frame, 0, 0, step * 256 / STEPS);
        }
        display.blank_mirrors();
        self.drawn = None;
        self.shown_pointer = None;
    }

    fn paint(
        &mut self,
        display: &mut screen::Screen,
        menu: &Menu,
        pointer: Option<(i32, i32)>,
        (starting, notice): (bool, bool),
        look: &Look,
    ) {
        let Look {
            titles,
            tool_titles,
            assets,
            geometry,
            ..
        } = *look;
        let scene = |(selected, countdown, starting, notice, sub): Drawn| Scene {
            titles,
            tool_titles,
            icons: &assets.icons,
            tool_icons: &assets.tool_icons,
            selected,
            countdown,
            countdown_label: look.countdown_label,
            pointer: None,
            starting,
            notice,
            submenu: sub.and_then(|open| look.submenu(open)),
        };
        // The start screen shows the chosen entry, not its submenu.
        let sub = menu.submenu().filter(|_| !starting);
        let key = (menu.selected(), menu.countdown(), starting, notice, sub);
        let theme = &assets.theme;
        let mut areas = match self.drawn {
            None => vec![whole(&self.frame)],
            Some(old) if old != key => render::changed_areas(
                (self.frame.width(), self.frame.height()),
                geometry,
                theme,
                &scene(old),
                &scene(key),
            ),
            Some(_) => Vec::new(),
        };
        for &area in &areas {
            render::render_area(&mut self.frame, geometry, theme, &scene(key), area);
        }
        self.drawn = Some(key);
        if pointer != self.shown_pointer {
            let side = i32::try_from(geometry.pointer).unwrap_or(0);
            let square = |(x, y)| Rect {
                x,
                y,
                w: side,
                h: side,
            };
            areas.extend(self.shown_pointer.map(square));
            areas.extend(pointer.map(square));
            self.shown_pointer = pointer;
        }
        let shown = pointer
            .zip(theme.pointer.as_ref())
            .map(|(at, image)| (image, at, geometry.pointer));
        for area in areas.iter().copied().flat_map(screen::strips) {
            if let Some((x, y, image)) = render::compose(&self.frame, area, shown) {
                display.show_at(&image, x, y);
            }
        }
        // After the screen itself, which must not wait for its copies.
        self.mirror(display, &areas, shown);
    }

    /// Copy `areas` to the other screens, with the pointer, which is only
    /// in the frame meanwhile.
    fn mirror(
        &mut self,
        display: &mut screen::Screen,
        areas: &[Rect],
        pointer: Option<(&Image, (i32, i32), u32)>,
    ) {
        if areas.is_empty() || display.mirrored() == 0 {
            return;
        }
        let under = pointer.and_then(|(image, (x, y), size)| {
            let under = self.frame.region(x, y, size, size)?;
            self.frame.draw_fit(image, x, y, size, size);
            Some((x, y, under))
        });
        display.mirror(&self.frame, areas);
        if let Some((x, y, under)) = under {
            let (w, h) = (under.width(), under.height());
            self.frame.draw_fit(&under, x, y, w, h);
        }
    }
}

/// All of `frame`.
fn whole(frame: &Image) -> Rect {
    Rect {
        x: 0,
        y: 0,
        w: i32::try_from(frame.width()).unwrap_or(0),
        h: i32::try_from(frame.height()).unwrap_or(0),
    }
}

/// The pointer devices `config` asks for.
fn open_pointers(config: &Config, screen: (i32, i32)) -> (Mice, Touch) {
    panic::stage("pointers");
    if !recovery::pointers() {
        return (Mice::default(), Touch::default());
    }
    if config.enable_mouse || config.enable_touch {
        connect_usb();
    }
    let mice = if config.enable_mouse {
        Mice::open(config.mouse_speed.unwrap_or(4))
    } else {
        Mice::default()
    };
    let touch = if config.enable_touch {
        Touch::open(screen)
    } else {
        Touch::default()
    };
    for (_, range) in &touch.devices {
        println!(
            "chasm: touch device {}..{} x {}..{}",
            range.min.0, range.max.0, range.min.1, range.max.1
        );
    }
    (mice, touch)
}

/// Firmware often leaves USB pointers without a driver. Bind drivers to USB
/// devices only, not everything (RefindPlus connects all controllers, which
/// is slow with a dock full of devices).
fn connect_usb() {
    for usb in boot::find_handles::<uefi::proto::usb::io::UsbIo>().unwrap_or_default() {
        let _ = boot::connect_controller(usb, &[], None, false);
    }
}

/// Handles with protocol `P`, without the console splitter's virtual device:
/// it merges every pointer onto the console handle, which also has the text
/// input protocol, and reading it as well would repeat each report.
fn real_devices<P: uefi::proto::ProtocolPointer + ?Sized>() -> Vec<uefi::Handle> {
    let consoles = boot::find_handles::<uefi::proto::console::text::Input>().unwrap_or_default();
    boot::find_handles::<P>()
        .unwrap_or_default()
        .into_iter()
        .filter(|h| !consoles.contains(h))
        .collect()
}

/// Absolute pointer devices (touchscreens, tablets).
#[derive(Default)]
struct Touch {
    devices: Vec<(ScopedProtocol<AbsolutePointer>, AbsoluteRange)>,
    screen: (i32, i32),
}

impl Touch {
    fn open(screen: (i32, i32)) -> Self {
        let devices = real_devices::<AbsolutePointer>()
            .into_iter()
            .filter_map(|h| boot::open_protocol_exclusive::<AbsolutePointer>(h).ok())
            .map(|device| {
                let mode = device.mode();
                let range = AbsoluteRange {
                    min: (mode.absolute_min_x, mode.absolute_min_y),
                    max: (mode.absolute_max_x, mode.absolute_max_y),
                };
                (device, range)
            })
            .collect();
        Self { devices, screen }
    }

    /// One touch event per device that has a report on the screen.
    fn poll(&mut self, events: &mut Vec<Event>) {
        for (device, range) in &mut self.devices {
            let Ok(Some(state)) = device.read_state() else {
                continue;
            };
            let at = (state.current_x, state.current_y);
            let Some((x, y)) = menu::absolute_to_screen(at, *range, self.screen) else {
                continue;
            };
            // EFI_ABSP_TouchActive
            let down = state.active_buttons & 1 != 0;
            events.push(Event::Touch { x, y, down });
        }
    }
}

/// The directory chasm was loaded from, e.g. `\EFI\BOOT`.
fn own_dir() -> Option<String> {
    let image = shared::open::<LoadedImage>(boot::image_handle()).ok()?;
    let path = chasm_core::bootnext::file_path_text(image.file_path()?.as_bytes())?;
    Some(
        path.rsplit_once('\\')
            .map_or(String::new(), |(dir, _)| dir.to_string()),
    )
}

/// `path` from the config resolved against chasm's directory; paths starting
/// with `\` are from the root of the volume.
fn join(dir: &str, path: &str) -> String {
    if path.starts_with('\\') {
        path.to_string()
    } else {
        format!("{dir}\\{path}")
    }
}

/// Store `title` as the last-booted entry, as RefindPlus does: only when it
/// changed, so the ESP is not rewritten on every boot.
fn load_config(fs: &mut Files, dir: &str) -> Result<Config, String> {
    let text = read_text(fs, &join(dir, "config.conf"))
        .or_else(|| read_text(fs, &join(dir, "refind.conf")))
        .ok_or("no config.conf next to Chasm")?;
    Ok(config::parse(&text, &mut |path| {
        read_text(fs, &join(dir, path))
    }))
}

/// The last-booted entry's title, from `vars\PreviousBoot`.
fn previous_entry(fs: &mut Files, config: &Config, vars: &str) -> Option<String> {
    if config.use_nvram {
        return None; // NVRAM storage is not implemented yet; RefindPlus's default is files
    }
    read_bytes(fs, &join(vars, "PreviousBoot")).and_then(|b| previous_boot::decode(&b))
}

fn open_screen(config: &Config) -> Option<screen::Screen> {
    if !recovery::graphics() {
        return None;
    }
    panic::stage("screen");
    recovery::reached("screen");
    // The firmware's text console draws on the same screen; with its cursor
    // on, it can leave a block over the menu (seen on the laptop). RefindPlus
    // turns it off too (Main/screenmgt.c).
    system::with_stdout(|out| {
        let _ = out.enable_cursor(false);
    });
    if recovery::safe() {
        watchdog::hurry();
    }
    screen::Screen::open(config.resolution, recovery::set_mode())
}

/// The serial line the VM tests wait for.
fn announce(config: &Config, tools: usize, mice: &Mice, touch: &Touch, size: (u32, u32)) {
    panic::stage("menu");
    println!(
        "chasm: menu ({} entries, {tools} tools, {} pointer devices, {} touch devices, screen {}x{})",
        config.entries.len(),
        mice.devices.len(),
        touch.devices.len(),
        size.0,
        size.1
    );
}

/// Point `BootNext` at entry `i`'s loader (`sync_trust`). `false`, with a
/// note, when that can't be done and chasm should start it directly.
fn set_boot_next(
    fs: &mut Files,
    vars: &str,
    config: &Config,
    i: usize,
    notes: &mut Vec<String>,
) -> bool {
    let boot = config.entries[i].boot();
    let Some(loader) = boot.loader else {
        return false;
    };
    let named = (!boot.volume.is_empty())
        .then(|| find_volume(&boot.volume))
        .flatten();
    // As when starting directly: the named volume first, then chasm's own
    // (RefindPlus falls back to its own volume when the named one lacks
    // the loader).
    let own = firmware_boot::own_volume();
    let mut tried = Vec::new();
    for volume in named.into_iter().chain(own) {
        let open = (Some(volume) == own).then_some(&mut *fs);
        match firmware_boot::prepare(volume, open, &loader, &config.entries[i].title) {
            Ok(firmware_boot::Prepared { line, created }) => {
                notes.extend(tried);
                notes.push(line);
                if let Some((number, bytes)) = created {
                    write_file(
                        fs,
                        vars,
                        firmware_boot::CREATED,
                        &firmware_boot::encode_created(number, &bytes),
                    );
                }
                return true;
            }
            Err(e) => tried.push(format!("BootNext not used on one volume: {e}")),
        }
    }
    notes.extend(tried);
    notes.push("BootNext not used; starting directly".into());
    false
}

/// Remove a `Boot####` entry the previous start created for `BootNext`.
fn remove_created_entry(fs: &mut Files, vars: &str) -> Vec<String> {
    let file = join(vars, firmware_boot::CREATED);
    let Some(stored) = read_bytes(fs, &file) else {
        return Vec::new();
    };
    let mut notes = Vec::new();
    if let Some((number, bytes)) = firmware_boot::decode_created(&stored) {
        notes.push(firmware_boot::remove_created(number, bytes));
    }
    if let Ok(path) = CString16::try_from(file.as_str()) {
        let _ = fs.remove_file(path.as_ref());
    }
    notes
}

fn write_file(fs: &mut Files, dir: &str, name: &str, bytes: &[u8]) {
    let file = join(dir, name);
    let (Ok(d), Ok(path)) = (CString16::try_from(dir), CString16::try_from(file.as_str())) else {
        return;
    };
    let written = fs
        .create_dir_all(d.as_ref())
        .and_then(|()| fs.write(path.as_ref(), bytes));
    if let Err(e) = written {
        println!("chasm: cannot write {file}: {e:?}");
    }
}

fn remember(fs: &mut Files, vars: &str, title: &str) {
    let file = join(vars, "PreviousBoot");
    let bytes = previous_boot::encode(title);
    if read_bytes(fs, &file).as_deref() == Some(bytes.as_slice()) {
        return;
    }
    let (Ok(dir), Ok(path)) = (
        CString16::try_from(vars),
        CString16::try_from(file.as_str()),
    ) else {
        return;
    };
    let written = fs
        .create_dir_all(dir.as_ref())
        .and_then(|()| fs.write(path.as_ref(), &bytes));
    if let Err(e) = written {
        println!("chasm: cannot store PreviousBoot: {e:?}");
    }
}

fn read_bytes(fs: &mut Files, path: &str) -> Option<Vec<u8>> {
    fs.read(path).ok()
}

/// A text file as UTF-8, or UTF-16LE with a byte-order mark.
fn read_text(fs: &mut Files, path: &str) -> Option<String> {
    let bytes = fs.read(path).ok()?;
    if let [0xFF, 0xFE, rest @ ..] = bytes.as_slice() {
        let units = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]));
        return Some(
            char::decode_utf16(units)
                .map(|c| c.unwrap_or('?'))
                .collect(),
        );
    }
    String::from_utf8(bytes).ok()
}

/// Read a key into `events`, noting special keys and taking a screenshot
/// on F10.
fn read_keys(
    fs: &mut Files,
    dir: &str,
    display: Option<&mut screen::Screen>,
    keys: &mut KeyLog,
    events: &mut Vec<Event>,
) {
    let Some((key, scan)) = read_key() else {
        return;
    };
    if let Some(code) = scan {
        keys.special.push(code);
    }
    if key == Key::Screenshot {
        let outcome = match display {
            Some(display) => screenshot(fs, dir, display),
            None => "no graphics output".into(),
        };
        // No console text: the laptop's firmware draws it over the menu.
        if outcome.starts_with("saved") {
            keys.notice_polls = NOTICE_POLLS;
        }
        keys.screenshots.push(outcome);
    }
    events.push(Event::Key(key));
}

/// The next key, with its firmware scan code when it is a special key
/// (logged: laptop function keys often arrive as something else).
fn read_key() -> Option<(Key, Option<u16>)> {
    let key = keyboard::read()?;
    let scan = match key {
        UefiKey::Special(code) => Some(code.0),
        UefiKey::Printable(_) => None,
    };
    let key = match key {
        UefiKey::Special(ScanCode::LEFT) => Key::Left,
        UefiKey::Special(ScanCode::RIGHT) => Key::Right,
        UefiKey::Special(ScanCode::UP) => Key::Up,
        UefiKey::Special(ScanCode::DOWN) => Key::Down,
        UefiKey::Special(ScanCode::HOME) => Key::Home,
        UefiKey::Special(ScanCode::END) => Key::End,
        UefiKey::Special(ScanCode::PAGE_UP) => Key::PageUp,
        UefiKey::Special(ScanCode::PAGE_DOWN) => Key::PageDown,
        UefiKey::Special(ScanCode::INSERT | ScanCode::FUNCTION_2) => Key::Details,
        UefiKey::Special(ScanCode::ESCAPE) => Key::Back,
        UefiKey::Special(ScanCode::FUNCTION_10) => Key::Screenshot,
        // RefindPlus `RunGenericMenu`: Space goes back like Esc and
        // Backspace; Tab and `+` open the details (submenu); `\` takes a
        // screenshot like F10.
        UefiKey::Printable(c) => match char::from(c) {
            '\r' | '\n' => Key::Enter,
            ' ' | '\u{8}' => Key::Back,
            '\t' | '+' => Key::Details,
            '\\' => Key::Screenshot,
            c if c.is_ascii_graphic() => Key::Char(c),
            _ => Key::Other,
        },
        UefiKey::Special(_) => Key::Other,
    };
    Some((key, scan))
}

/// Load and start every `.efi` driver in `dir` (RefindPlus's `drivers_x64`).
/// Connect every driver to every controller, as RefindPlus always does
/// after loading its drivers (`ConnectAllDriversToAllControllers`). A
/// firmware on its fast start-up path may have connected only the boot
/// disk; without this, other disks and the drivers chasm loaded stay idle.
fn connect_all() {
    let Ok(handles) = boot::locate_handle_buffer(boot::SearchType::AllHandles) else {
        return;
    };
    for handle in handles.iter() {
        let _ = boot::connect_controller(*handle, &[], None, true);
    }
}

/// Start every driver in `dir`, then connect drivers to controllers.
///
/// Only storage is connected: connecting every controller, as RefindPlus
/// does, also restarts display drivers, and on the laptop (two graphics
/// outputs) that wiped the screen as the menu appeared. Disks the firmware
/// never connected are found by [`find_volume`] when an entry needs them.
///
/// The firmware's own drivers are connected first, then each of `dir`'s as
/// it is loaded, so that one that hangs is known by name. Returns whether
/// any was left out: by `drivers`, or because Chasm keeps stopping in it.
fn load_drivers(fs: &mut Files, own_dir: &str, drivers: &Drivers, notes: &mut Vec<String>) -> bool {
    let (dir, vars) = (join(own_dir, "drivers_x64"), join(own_dir, "vars"));
    let record = read_text(fs, &join(&vars, BAD_DRIVERS)).unwrap_or_default();
    let mut bad = BadDrivers::parse(&record);
    let mut left_out = false;
    panic::stage("disks");
    recovery::reached("disks");
    connect_storage();
    for driver in driver_files(fs, &dir) {
        let name = &driver.name;
        let include = drivers.include(name);
        if !include && *drivers != Drivers::None {
            bad.strike(&driver);
        }
        if !include || bad.contains(&driver) {
            println!("chasm: driver {name} left out");
            if include {
                notes.push(format!(
                    "driver {name} hung or panicked twice; left out until it is replaced, \
                     or vars\\{BAD_DRIVERS} is deleted"
                ));
            }
            left_out = true;
            continue;
        }
        panic::stage("drivers");
        recovery::reached(&recover::driver_stage(name));
        let file = format!("{dir}\\{name}");
        let began = ticks();
        match load(fs, &file)
            .and_then(|image| boot::start_image(image).map_err(|e| format!("start {file}: {e}")))
        {
            Ok(()) => println!("chasm: loaded driver {name}"),
            Err(e) => println!("chasm: {e}"),
        }
        connect_storage();
        if let Some(us) = clock::us_since(began) {
            notes.push(format!("driver {name} took {}", clock::ms(us)));
        }
        bad.clear(&driver);
    }
    if bad.encode() != record {
        write_file(fs, &vars, BAD_DRIVERS, bad.encode().as_bytes());
    }
    left_out
}

/// Connect drivers (file system drivers included) to every block device
/// whose file system isn't readable yet.
fn connect_storage() {
    for handle in boot::find_handles::<uefi::proto::media::block::BlockIO>().unwrap_or_default() {
        if !matches!(
            boot::test_protocol::<SimpleFileSystem>(boot::OpenProtocolParams {
                handle,
                agent: boot::image_handle(),
                controller: None,
            }),
            Ok(true)
        ) {
            let _ = boot::connect_controller(handle, &[], None, true);
        }
    }
}

/// The volume `spec` names (label, partition name or GUID). A firmware on a
/// fast start-up path may not have connected every disk; if nothing
/// matches, connect everything (as RefindPlus always does) and look again.
fn find_volume(spec: &[String]) -> Option<Handle> {
    let pick = || {
        let disks = disks::list();
        let infos: Vec<_> = disks.iter().map(|d| d.volume.clone()).collect();
        volumes::pick_volume(spec, &infos).map(|d| disks[d].handle)
    };
    pick().or_else(|| {
        connect_all();
        pick()
    })
}

/// The `.efi` files in `dir`.
fn driver_files(fs: &mut Files, dir: &str) -> Vec<DriverFile> {
    let Ok(path) = CString16::try_from(dir) else {
        return Vec::new();
    };
    let Ok(entries) = fs.read_dir(path.as_ref()) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|info| DriverFile {
            name: info.file_name().to_string(),
            size: info.file_size(),
            modified: scanning::stamp(info.modification_time()),
        })
        .filter(|file| file.name.to_ascii_lowercase().ends_with(".efi"))
        .collect()
}

/// Load an EFI image from chasm's volume, with its device path set so the
/// image knows where it came from.
fn load(fs: &mut Files, file: &str) -> Result<uefi::Handle, String> {
    let buffer = fs.read(file)?;
    let mut storage = Vec::new();
    let path = file_device_path(&mut storage, file).ok_or("cannot build device path")?;
    boot::load_image(
        boot::image_handle(),
        LoadImageSource::FromBuffer {
            buffer: &buffer,
            file_path: Some(path),
        },
    )
    .map_err(|e| format!("load {file}: {e}"))
}

/// Load and start a menu item. Returns if the started image exits.
/// Start `item`. `ready` runs once the loader is loaded, just before it is
/// started (chasm fades the screen out there).
fn start(
    fs: &mut Files,
    config: &Config,
    tools: &[(Tool, Option<String>)],
    item: Item,
    ready: &mut dyn FnMut(),
    notes: &mut Vec<String>,
) -> Result<(), String> {
    panic::stage("starting an entry");
    let shown: Vec<Tool> = tools.iter().map(|(t, _)| *t).collect();
    loader_interface::selected(&bli::ids(&config.entries, &shown), item);
    let subvol = match item {
        Item::Sub(e, s) => config.entries[e].submenus[s].root_subvol.as_deref(),
        _ => None,
    };
    snapshot::hand_over(subvol, notes);
    let mut options = None;
    let path = match item {
        Item::Entry(_) | Item::Sub(..) => {
            let boot = match item {
                Item::Sub(e, s) => config.entries[e].submenu_boot(s),
                _ => config.entries[entry_of(item)].boot(),
            };
            let loader = boot.loader.ok_or("entry has no loader")?;
            let tries = match item {
                Item::Sub(e, s) => config.entries[e].submenus[s].tries.as_ref(),
                _ => config.entries[entry_of(item)].tries.as_ref(),
            };
            if let Some(tries) = tries {
                // The entry file is where the entry was found: the named
                // volume, else Chasm's own.
                let volume = if boot.volume.is_empty() {
                    firmware_boot::own_volume()
                } else {
                    find_volume(&boot.volume)
                };
                match volume {
                    Some(v) => boot_count::count(v, tries, notes),
                    None => notes.push("boot counting: the entry's volume is gone".into()),
                }
            }
            if !boot.volume.is_empty() {
                // RefindPlus uses its own volume when the named one does not
                // match; chasm also does when the loader is not there.
                match find_volume(&boot.volume) {
                    Some(handle) => match load_from(handle, &loader) {
                        Ok(image) => {
                            ready();
                            return start_with(image, boot.options.as_deref(), true)
                                .map_err(|e| format!("start {loader}: {e}"));
                        }
                        Err(e) => notes.push(format!("{e}; trying Chasm's own volume")),
                    },
                    None => notes.push(format!(
                        "no volume matches {:?}; using Chasm's own",
                        boot.volume
                    )),
                }
            }
            options = boot.options;
            loader
        }
        Item::Tool(t) => {
            let (tool, path) = &tools[t];
            match tools::action(*tool) {
                Action::Launch => path.clone().ok_or("tool binary missing")?,
                Action::Reboot => return reset(ResetType::COLD),
                Action::Shutdown => return reset(ResetType::SHUTDOWN),
                Action::Firmware => {
                    let current = read_u64(cstr16!("OsIndications"));
                    let value = tools::os_indications_for_firmware(current);
                    let attrs = VariableAttributes::NON_VOLATILE
                        | VariableAttributes::BOOTSERVICE_ACCESS
                        | VariableAttributes::RUNTIME_ACCESS;
                    runtime::set_variable(
                        cstr16!("OsIndications"),
                        &VariableVendor::GLOBAL_VARIABLE,
                        attrs,
                        &value.to_le_bytes(),
                    )
                    .map_err(|e| format!("cannot set OsIndications: {e}"))?;
                    return reset(ResetType::COLD);
                }
                Action::About | Action::MakeDefault => {
                    return Err("this tool runs from the menu".into());
                }
                Action::Exit | Action::Unsupported => return Ok(()),
            }
        }
    };
    let image = load(fs, &path)?;
    ready();
    let is_loader = !matches!(item, Item::Tool(_));
    start_with(image, options.as_deref(), is_loader).map_err(|e| format!("start {path}: {e}"))
}

/// Start `image` with `options` as its command line (UCS-2 with its
/// terminating null, as RefindPlus passes it). A loader (`is_loader`) runs
/// under the watchdog; a tool, which may stay open for hours, doesn't.
#[allow(unsafe_code)]
fn start_with(image: uefi::Handle, options: Option<&str>, is_loader: bool) -> Result<(), String> {
    let options = options
        .map(CString16::try_from)
        .transpose()
        .map_err(|_| "options are not UCS-2")?;
    if let Some(options) = &options {
        let bytes = options.as_bytes();
        let size = u32::try_from(bytes.len()).map_err(|_| "options too long")?;
        let mut loaded =
            shared::open::<LoadedImage>(image).map_err(|e| format!("loaded image: {e}"))?;
        // SAFETY: `options` outlives the started image's use of it: it is
        // dropped only after `start_image` returns, and a loader that never
        // returns (it took over the machine) never sees it freed.
        unsafe { loaded.set_load_options(bytes.as_ptr(), size) };
    }
    loader_interface::time("LoaderTimeExecUSec", ticks());
    if is_loader {
        watchdog::arm();
    } else {
        let _ = watchdog::disarm();
    }
    recovery::finished();
    let ended = boot::start_image(image).map_err(|e| e.to_string());
    // It gave up, and the menu may wait again.
    let _ = watchdog::disarm();
    ended
}

/// Reset the machine; only returns (with an error) if the firmware does.
fn reset(kind: ResetType) -> Result<(), String> {
    recovery::finished();
    runtime::reset(kind, Status::SUCCESS, None);
    Err("the firmware did not reset".into())
}

/// The tools from `showtools` that can run here, each with its binary (for
/// tools that need one): missing binaries and unsupported tools are dropped.
fn find_tools(fs: &mut Files, showtools: &[Tool]) -> Vec<(Tool, Option<String>)> {
    showtools
        .iter()
        .filter_map(|&tool| match tools::action(tool) {
            Action::Launch => tools::candidates(tool)
                .into_iter()
                .find(|p| exists(fs, p))
                .map(|p| (tool, Some(p))),
            Action::Firmware => {
                tools::firmware_supported(read_u64(cstr16!("OsIndicationsSupported")))
                    .then_some((tool, None))
            }
            Action::Unsupported => None,
            _ => Some((tool, None)),
        })
        .collect()
}

fn exists(fs: &mut Files, path: &str) -> bool {
    CString16::try_from(path).is_ok_and(|p| fs.try_exists(p.as_ref()).unwrap_or(false))
}

/// A 64-bit global UEFI variable, if set.
fn read_u64(name: &uefi::CStr16) -> Option<u64> {
    let mut buf = [0u8; 8];
    let (data, _) = runtime::get_variable(name, &VariableVendor::GLOBAL_VARIABLE, &mut buf).ok()?;
    Some(u64::from_le_bytes(data.try_into().ok()?))
}

/// chasm's own device path with its file node replaced by `file`.
/// Load `file` from the filesystem on `handle`.
fn load_from(handle: uefi::Handle, file: &str) -> Result<uefi::Handle, String> {
    let buffer = Files::open(handle).map_err(|e| e.to_string())?.read(file)?;
    let name = CString16::try_from(file).map_err(|_| "bad path")?;
    let mut storage = Vec::new();
    let volume = shared::open::<DevicePath>(handle).map_err(|e| e.to_string())?;
    let mut builder = DevicePathBuilder::with_vec(&mut storage);
    for node in volume.node_iter() {
        builder = builder.push(&node).map_err(|_| "device path too long")?;
    }
    let path = builder
        .push(&build::media::FilePath { path_name: &name })
        .map_err(|_| "device path too long")?
        .finalize()
        .map_err(|_| "device path too long")?;
    boot::load_image(
        boot::image_handle(),
        LoadImageSource::FromBuffer {
            buffer: &buffer,
            file_path: Some(path),
        },
    )
    .map_err(|e| format!("load {file}: {e}"))
}

fn file_device_path<'a>(
    storage: &'a mut Vec<u8>,
    file: &str,
) -> Option<&'a uefi::proto::device_path::DevicePath> {
    let own = shared::open::<LoadedImageDevicePath>(boot::image_handle()).ok()?;
    let name = CString16::try_from(file).ok()?;
    let mut builder = DevicePathBuilder::with_vec(storage);
    for node in own.node_iter() {
        if node.device_type() == DeviceType::MEDIA
            && node.sub_type() == DeviceSubType::MEDIA_FILE_PATH
        {
            break;
        }
        builder = builder.push(&node).ok()?;
    }
    builder = builder
        .push(&build::media::FilePath { path_name: &name })
        .ok()?;
    builder.finalize().ok()
}
