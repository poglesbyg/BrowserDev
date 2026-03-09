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
