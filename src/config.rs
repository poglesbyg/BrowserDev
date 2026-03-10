//! XDG-compliant configuration.
//!
//! Reads `$XDG_CONFIG_HOME/rwb/config.toml` (falls back to
//! `~/.config/rwb/config.toml`).  Missing keys silently take their
//! defaults — the browser should always launch, even with an empty
//! or absent config file.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

// ── Top-level config ────────────────────────────────────────────────

/// Root configuration object.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: GeneralConfig,
    pub appearance: AppearanceConfig,
    pub network: NetworkConfig,
    pub keybindings: KeybindingsConfig,
}

impl Config {
    /// Load from the default XDG path; return defaults if the file
    /// does not exist.
    pub fn load() -> Result<Self> {
        let path = Self::default_path();
        if path.exists() {
            Self::from_file(&path)
        } else {
            log::debug!("no config at {}, using defaults", path.display());
            Ok(Self::default())
        }
    }

    /// Load from an explicit file path.
    pub fn from_file(path: &Path) -> Result<Self> {
        let contents = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read config: {}", path.display()))?;
        let cfg: Self =
            toml::from_str(&contents).with_context(|| format!("failed to parse config: {}", path.display()))?;
        log::info!("loaded config from {}", path.display());
        Ok(cfg)
    }

    /// `$XDG_CONFIG_HOME/rwb/config.toml`
    pub fn default_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("~/.config"))
            .join("rwb")
            .join("config.toml")
    }
}

// ── Section: general ────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub homepage: String,
    pub search_engine: String,
    pub download_dir: String,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            homepage: "https://example.com".into(),
            search_engine: "https://duckduckgo.com/?q={}".into(),
            download_dir: "~/Downloads".into(),
        }
    }
}

// ── Section: appearance ─────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub font_size: f32,
    pub monospace: bool,
    pub dark_mode: bool,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            font_size: 16.0,
            monospace: false,
            dark_mode: true,
        }
    }
}

// ── Section: network ────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    pub timeout_secs: u64,
    pub max_redirects: usize,
    pub user_agent: String,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            timeout_secs: 30,
            max_redirects: 10,
            user_agent: format!("rwb/{}", env!("CARGO_PKG_VERSION")),
        }
    }
}

// ── Section: keybindings ────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct KeybindingsConfig {
    pub scroll_down: String,
    pub scroll_up: String,
    pub half_page_down: String,
    pub half_page_up: String,
    pub top: String,
    pub bottom: String,
    pub back: String,
    pub forward: String,
    pub reload: String,
    pub new_tab: String,
    pub close_tab: String,
    pub next_tab: String,
    pub prev_tab: String,
    pub open_url: String,
    pub command_mode: String,
    pub quit: String,
}

impl Default for KeybindingsConfig {
    fn default() -> Self {
        Self {
            scroll_down: "j".into(),
            scroll_up: "k".into(),
            half_page_down: "d".into(),
            half_page_up: "u".into(),
            top: "gg".into(),
            bottom: "G".into(),
            back: "H".into(),
            forward: "L".into(),
            reload: "r".into(),
            new_tab: "t".into(),
            close_tab: "x".into(),
            next_tab: "J".into(),
            prev_tab: "K".into(),
            open_url: "o".into(),
            command_mode: ":".into(),
            quit: "q".into(),
        }
    }
}

// ── Keybinding parsing ─────────────────────────────────────────────

#[cfg(feature = "gui")]
mod keybind_parse {
    use egui::Key;

    use super::KeybindingsConfig;

    /// A parsed keybinding: one or more key chords in sequence.
    ///
    /// Single-key bindings (`"j"`, `"G"`) are by far the most common.
    /// Multi-key sequences (`"gg"`) are supported via prefix matching.
    #[derive(Debug, Clone)]
    pub struct Keybind {
        pub steps: Vec<KeyChord>,
    }

    /// A single key press, possibly with modifiers.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct KeyChord {
        pub key: Key,
        pub shift: bool,
    }

    impl KeyChord {
        /// Does this chord match a given key press + shift state?
        pub fn matches(&self, key: Key, shift: bool) -> bool {
            self.key == key && self.shift == shift
        }
    }

    /// Parse a keybinding string into a sequence of `KeyChord`s.
    ///
    /// Conventions:
    /// - A lowercase letter → the key, no shift.
    /// - An uppercase letter → the key, shift held.
    /// - `":"` → `Key::Semicolon` + shift (standard US layout).
    /// - Multi-character strings like `"gg"` → two consecutive chords.
    pub fn parse_keybind(s: &str) -> Option<Keybind> {
        if s.is_empty() {
            return None;
        }

        let mut steps = Vec::with_capacity(s.len());
        for ch in s.chars() {
            let chord = parse_char(ch)?;
            steps.push(chord);
        }

        Some(Keybind { steps })
    }

    fn parse_char(ch: char) -> Option<KeyChord> {
        match ch {
            ':' => Some(KeyChord { key: Key::Semicolon, shift: true }),
            'a'..='z' => {
                let key = letter_to_key(ch)?;
                Some(KeyChord { key, shift: false })
            }
            'A'..='Z' => {
                let key = letter_to_key(ch.to_ascii_lowercase())?;
                Some(KeyChord { key, shift: true })
            }
            _ => None,
        }
    }

    fn letter_to_key(ch: char) -> Option<Key> {
        match ch {
            'a' => Some(Key::A),
            'b' => Some(Key::B),
            'c' => Some(Key::C),
            'd' => Some(Key::D),
            'e' => Some(Key::E),
            'f' => Some(Key::F),
            'g' => Some(Key::G),
            'h' => Some(Key::H),
            'i' => Some(Key::I),
            'j' => Some(Key::J),
            'k' => Some(Key::K),
            'l' => Some(Key::L),
            'm' => Some(Key::M),
            'n' => Some(Key::N),
            'o' => Some(Key::O),
            'p' => Some(Key::P),
            'q' => Some(Key::Q),
            'r' => Some(Key::R),
            's' => Some(Key::S),
            't' => Some(Key::T),
            'u' => Some(Key::U),
            'v' => Some(Key::V),
            'w' => Some(Key::W),
            'x' => Some(Key::X),
            'y' => Some(Key::Y),
            'z' => Some(Key::Z),
            _ => None,
        }
    }

    /// All parsed keybindings, ready for matching at runtime.
    #[derive(Debug, Clone)]
    pub struct ParsedKeybindings {
        pub scroll_down: Option<Keybind>,
        pub scroll_up: Option<Keybind>,
        pub half_page_down: Option<Keybind>,
        pub half_page_up: Option<Keybind>,
        pub top: Option<Keybind>,
        pub bottom: Option<Keybind>,
        pub back: Option<Keybind>,
        pub forward: Option<Keybind>,
        pub reload: Option<Keybind>,
        pub new_tab: Option<Keybind>,
        pub close_tab: Option<Keybind>,
        pub next_tab: Option<Keybind>,
        pub prev_tab: Option<Keybind>,
        pub open_url: Option<Keybind>,
        pub command_mode: Option<Keybind>,
        pub quit: Option<Keybind>,
    }

    impl ParsedKeybindings {
        pub fn from_config(kb: &KeybindingsConfig) -> Self {
            Self {
                scroll_down: parse_keybind(&kb.scroll_down),
                scroll_up: parse_keybind(&kb.scroll_up),
                half_page_down: parse_keybind(&kb.half_page_down),
                half_page_up: parse_keybind(&kb.half_page_up),
                top: parse_keybind(&kb.top),
                bottom: parse_keybind(&kb.bottom),
                back: parse_keybind(&kb.back),
                forward: parse_keybind(&kb.forward),
                reload: parse_keybind(&kb.reload),
                new_tab: parse_keybind(&kb.new_tab),
                close_tab: parse_keybind(&kb.close_tab),
                next_tab: parse_keybind(&kb.next_tab),
                prev_tab: parse_keybind(&kb.prev_tab),
                open_url: parse_keybind(&kb.open_url),
                command_mode: parse_keybind(&kb.command_mode),
                quit: parse_keybind(&kb.quit),
            }
        }

        /// Return an iterator over `(action, keybind)` pairs.
        pub fn iter(&self) -> impl Iterator<Item = (Action, &Keybind)> {
            [
                (Action::ScrollDown, &self.scroll_down),
                (Action::ScrollUp, &self.scroll_up),
                (Action::HalfPageDown, &self.half_page_down),
                (Action::HalfPageUp, &self.half_page_up),
                (Action::Top, &self.top),
                (Action::Bottom, &self.bottom),
                (Action::Back, &self.back),
                (Action::Forward, &self.forward),
                (Action::Reload, &self.reload),
                (Action::NewTab, &self.new_tab),
                (Action::CloseTab, &self.close_tab),
                (Action::NextTab, &self.next_tab),
                (Action::PrevTab, &self.prev_tab),
                (Action::OpenUrl, &self.open_url),
                (Action::CommandMode, &self.command_mode),
                (Action::Quit, &self.quit),
            ]
            .into_iter()
            .filter_map(|(a, kb)| kb.as_ref().map(|kb| (a, kb)))
        }

        /// Returns `true` if any binding has a multi-step prefix that
        /// starts with the given chord sequence.
        pub fn has_prefix(&self, prefix: &[KeyChord]) -> bool {
            if prefix.is_empty() {
                return false;
            }
            self.iter().any(|(_, kb)| {
                kb.steps.len() > prefix.len()
                    && kb.steps[..prefix.len()] == *prefix
            })
        }
    }

    /// All possible actions that keybindings can trigger.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Action {
        ScrollDown,
        ScrollUp,
        HalfPageDown,
        HalfPageUp,
        Top,
        Bottom,
        Back,
        Forward,
        Reload,
        NewTab,
        CloseTab,
        NextTab,
        PrevTab,
        OpenUrl,
        CommandMode,
        Quit,
    }
}

#[cfg(feature = "gui")]
pub use keybind_parse::{Action, Keybind, KeyChord, ParsedKeybindings, parse_keybind};
