//! `config.conf` parsing.

use alloc::string::String;
use alloc::vec::Vec;

/// Loads an included file by its path relative to the config's directory.
pub type IncludeLoader<'a> = &'a mut dyn FnMut(&str) -> Option<String>;

/// Settings and menu entries read from `config.conf` and its includes.
#[allow(
    clippy::struct_excessive_bools,
    reason = "mirrors the config file's flags"
)]
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Config {
    /// Seconds before the default entry boots; `None` when not set.
    pub timeout: Option<u32>,
    /// Manual boot entries (`menuentry` stanzas), in file order.
    pub entries: Vec<MenuEntry>,
    /// PNG font strip, relative to the config's directory or absolute.
    pub font: Option<String>,
    /// Selection highlight behind the big (OS) icons.
    pub selection_big: Option<String>,
    /// Selection highlight behind the small (tool) icons.
    pub selection_small: Option<String>,
    /// `default_selection` entries in priority order; `+` is the last-booted entry.
    pub default_selection: Vec<String>,
    pub enable_mouse: bool,
    /// Screen mode; `None` means the largest, as in RefindPlus.
    pub resolution: Option<Resolution>,
    /// Read absolute pointers (touchscreens); turns `enable_mouse` off.
    pub enable_touch: bool,
    /// Pointer size in pixels; values under 16 are ignored, as in RefindPlus.
    pub mouse_size: Option<u32>,
    /// Pointer speed, clamped to 1..=32.
    pub mouse_speed: Option<u32>,
    /// The tools row, in order, without repeats.
    pub showtools: Vec<Tool>,
    /// Background colour behind the banner.
    pub screen_rgb: Option<[u8; 3]>,
    /// Background image.
    pub banner: Option<String>,
    pub banner_scale: BannerScale,
    /// Directory icons are looked up in.
    pub icons_dir: Option<String>,
    /// `hideui hints`: no key hints under the menu.
    pub hide_hints: bool,
    pub decline_help_text: bool,
    /// Keep chasm's variables in NVRAM instead of files under `EFI/refind/vars`.
    pub use_nvram: bool,
}

/// How the banner image is sized.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum BannerScale {
    #[default]
    NoScale,
    FillScreen,
}

/// The `resolution` setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    /// The mode with the largest width + height.
    Max,
    /// The mode with exactly this width and height.
    Size(u32, u32),
    /// GOP mode number.
    Mode(u32),
}

fn resolution(tokens: &[String]) -> Option<Resolution> {
    let first = tokens.get(1)?;
    if first.eq_ignore_ascii_case("max") {
        return Some(Resolution::Max);
    }
    let width = first.parse().ok()?;
    match tokens.get(2).and_then(|h| h.parse().ok()) {
        Some(height) => Some(Resolution::Size(width, height)),
        None => Some(Resolution::Mode(width)),
    }
}

/// Entries the tools row can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Shell,
    Gdisk,
    Memtest,
    Reboot,
    Shutdown,
    Firmware,
    About,
    Exit,
}

impl Tool {
    /// The title shown when the tool is selected (RefindPlus `LABEL_*`).
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Shell => "UEFI Shell",
            Self::Gdisk => "GDisk Tool",
            Self::Memtest => "MemTest Tool",
            Self::Reboot => "System Restart",
            Self::Shutdown => "System Shutdown",
            Self::Firmware => "Firmware Reboot",
            Self::About => "About chasm",
            Self::Exit => "Exit chasm",
        }
    }

    /// The icon RefindPlus uses for this tool, without directory or extension.
    #[must_use]
    pub fn icon_name(self) -> &'static str {
        match self {
            Self::Shell => "tool_shell",
            Self::Gdisk => "tool_part",
            Self::Memtest => "tool_memtest",
            Self::Reboot => "func_reset",
            Self::Shutdown => "func_shutdown",
            Self::Firmware => "func_firmware",
            Self::About => "func_about",
            Self::Exit => "func_exit",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "shell" => Self::Shell,
            "gdisk" => Self::Gdisk,
            "memtest" => Self::Memtest,
            "reboot" => Self::Reboot,
            "shutdown" => Self::Shutdown,
            "firmware" => Self::Firmware,
            "about" => Self::About,
            "exit" => Self::Exit,
            _ => return None,
        })
    }
}

/// One `menuentry "Title" { ... }` stanza.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub title: String,
    /// EFI path of the binary to start, e.g. `\EFI\Linux\cachyos.efi`.
    pub loader: Option<String>,
    /// EFI path of the entry's icon.
    pub icon: Option<String>,
    /// Arguments of the `volume` line, unresolved.
    pub volume: Vec<String>,
    /// First letter of `ostype`, upper-cased (`L` for Linux, `W` for Windows).
    pub ostype: Option<char>,
}

/// Parse `text`; `include` returns the contents of a file named by an
/// `include` directive (path relative to the config's directory), or `None`.
pub fn parse(text: &str, include: IncludeLoader) -> Config {
    let mut config = Config::default();
    read(&mut config, text, Some(include));
    if config.enable_touch {
        config.enable_mouse = false;
    }
    config
}

/// Apply `text` to `config`. `include` is `None` inside an included file:
/// RefindPlus only follows `include` from the main config.
fn read(config: &mut Config, text: &str, mut include: Option<IncludeLoader>) {
    let mut lines = text.lines().map(tokenize).filter(|t| !t.is_empty());
    while let Some(tokens) = lines.next() {
        let value = tokens.get(1).cloned();
        match tokens[0].to_ascii_lowercase().as_str() {
            "timeout" => config.timeout = value.and_then(|v| v.parse().ok()),
            "font" => config.font = value,
            "default_selection" => config.default_selection = list(&tokens[1..]),
            "selection_big" => config.selection_big = value,
            "selection_small" => config.selection_small = value,
            "enable_mouse" => config.enable_mouse = boolean(&tokens),
            "enable_touch" => config.enable_touch = boolean(&tokens),
            "resolution" => config.resolution = resolution(&tokens),
            "use_nvram" => config.use_nvram = boolean(&tokens),
            "decline_help_text" => config.decline_help_text = boolean(&tokens),
            "mouse_size" => {
                if let Some(n) = number(value.as_deref()).filter(|&n| n >= 16) {
                    config.mouse_size = Some(n);
                }
            }
            "mouse_speed" => {
                if let Some(n) = number(value.as_deref()) {
                    config.mouse_speed = Some(n.clamp(1, 32));
                }
            }
            "showtools" => {
                config.showtools.clear();
                for tool in list(&tokens[1..]).iter().filter_map(|t| Tool::from_name(t)) {
                    if !config.showtools.contains(&tool) {
                        config.showtools.push(tool);
                    }
                }
            }
            "screen_rgb" if tokens.len() == 4 => {
                let rgb: Option<Vec<u8>> = tokens[1..].iter().map(|t| t.parse().ok()).collect();
                if let Some(rgb) = rgb {
                    config.screen_rgb = Some([rgb[0], rgb[1], rgb[2]]);
                }
            }
            "banner" => config.banner = value,
            "banner_scale" => {
                config.banner_scale = match value.as_deref().map(str::to_ascii_lowercase).as_deref()
                {
                    Some("fillscreen") => BannerScale::FillScreen,
                    _ => BannerScale::NoScale,
                };
            }
            "icons_dir" => config.icons_dir = value,
            "hideui" => {
                config.hide_hints = list(&tokens[1..])
                    .iter()
                    .any(|f| f.eq_ignore_ascii_case("hints"));
            }
            "include" if tokens.len() == 2 => {
                if let Some(load) = include.as_deref_mut()
                    && let Some(text) = load(&tokens[1])
                {
                    read(config, &text, None);
                }
            }
            "menuentry" => config.entries.push(read_stanza(value, &mut lines)),
            _ => {}
        }
    }
}

/// RefindPlus booleans: a bare keyword is true; `false`, `off` and `0` are false.
fn boolean(tokens: &[String]) -> bool {
    !tokens.get(1).is_some_and(|v| {
        ["false", "off", "0"]
            .iter()
            .any(|f| v.eq_ignore_ascii_case(f))
    })
}

fn number(value: Option<&str>) -> Option<u32> {
    value.and_then(|v| v.parse().ok())
}

/// A comma-separated list, whether quoted (one token) or not (one token per item).
fn list(tokens: &[String]) -> Vec<String> {
    tokens
        .iter()
        .flat_map(|t| t.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

/// Read the body of a `menuentry` up to its closing `}`.
fn read_stanza(title: Option<String>, lines: &mut impl Iterator<Item = Vec<String>>) -> MenuEntry {
    let mut entry = MenuEntry {
        title: title.unwrap_or_default(),
        ..MenuEntry::default()
    };
    for tokens in lines {
        if tokens[0] == "}" {
            break;
        }
        let value = tokens.get(1).cloned();
        match tokens[0].to_ascii_lowercase().as_str() {
            "loader" => entry.loader = value,
            "icon" => entry.icon = value,
            "volume" => entry.volume = tokens[1..].to_vec(),
            "ostype" => {
                entry.ostype = value
                    .and_then(|v| v.chars().next())
                    .map(|c| c.to_ascii_uppercase());
            }
            _ => {}
        }
    }
    entry
}

/// Split one line the way RefindPlus's `ReadTokenLine` does: tokens are
/// separated by space, tab, `=` and `,`; `#` starts a comment; `"` toggles
/// quoting and `""` is a literal quote; unquoted `/` becomes `\`.
fn tokenize(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = line.chars().peekable();
    let mut quoted = false;
    loop {
        while !quoted && matches!(chars.peek(), Some(' ' | '\t' | '=' | ',')) {
            chars.next();
        }
        match chars.peek() {
            None | Some('#') => break,
            Some('"') => {
                quoted = !quoted;
                chars.next();
            }
            Some(_) => {}
        }
        let mut token = String::new();
        while let Some(&c) = chars.peek() {
            if c == '"' {
                chars.next();
                if chars.peek() == Some(&'"') {
                    chars.next();
                    token.push('"');
                    continue;
                }
                quoted = !quoted;
                break;
            }
            if !quoted && matches!(c, ' ' | '\t' | '=' | '#' | ',') {
                break;
            }
            token.push(if c == '/' && !quoted { '\\' } else { c });
            chars.next();
        }
        tokens.push(token);
    }
    tokens
}
