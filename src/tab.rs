//! Tab — per-tab state machine.
//!
//! Each tab independently cycles through states:
//!
//! ```text
//!   Blank ──▶ Loading ──▶ Ready
//!                │            │
//!                ▼            ▼
//!              Error        Loading (reload / navigate)
//! ```
//!
//! Navigation history is kept as a simple `Vec<String>` with an
//! index cursor, exactly like a real browser's back/forward stack.

use std::sync::mpsc;

use crate::config::NetworkConfig;
use crate::dom::Node;
use crate::network::{self, FetchError, FetchResult};
use crate::parser;

// ── Tab state ───────────────────────────────────────────────────────

/// A single browser tab.
pub struct Tab {
    /// Display title (from `<title>` or URL).
    pub title: String,
    /// Current URL shown in the address bar.
    pub url: String,
    /// Finite-state page status.
    pub state: PageState,
    /// Back/forward history.
    history: Vec<String>,
    /// Cursor into `history`.
    history_idx: usize,
    /// Current scroll offset (in logical pixels).
    pub scroll_y: f32,
    /// Receiver for the in-flight fetch, if any.
    rx: Option<mpsc::Receiver<Result<FetchResult, FetchError>>>,
    /// Network config for spawning fetches.
    net_cfg: NetworkConfig,
}

/// What the tab is currently showing.
pub enum PageState {
    /// No page loaded yet.
    Blank,
    /// A fetch is in progress.
    Loading,
    /// Page successfully loaded and parsed.
    Ready {
        dom: Node,
        raw_html: String,
    },
    /// Something went wrong.
    Error(String),
}

// ── Construction ────────────────────────────────────────────────────

impl Tab {
    /// Create a blank tab.
    pub fn blank(net_cfg: NetworkConfig) -> Self {
        Self {
            title: "New Tab".into(),
            url: String::new(),
            state: PageState::Blank,
            history: Vec::new(),
            history_idx: 0,
            scroll_y: 0.0,
            rx: None,
            net_cfg,
        }
    }

    /// Create a tab and immediately start loading `url`.
    pub fn navigate_to(url: &str, net_cfg: NetworkConfig) -> Self {
        let mut tab = Self::blank(net_cfg);
        tab.navigate(url);
        tab
    }
}

// ── Navigation ──────────────────────────────────────────────────────

impl Tab {
    /// Navigate to a new URL — pushes onto history.
    pub fn navigate(&mut self, url: &str) {
        let url = url.to_string();
        self.url.clone_from(&url);
        self.scroll_y = 0.0;

        // Truncate forward history, then push.
        self.history.truncate(self.history_idx + 1);
        self.history.push(url.clone());
        self.history_idx = self.history.len() - 1;

        self.start_fetch(&url);
    }

    /// Reload the current page.
    pub fn reload(&mut self) {
        let url = self.url.clone();
        if !url.is_empty() {
            self.start_fetch(&url);
        }
    }

    /// Go back in history. Returns `true` if we moved.
    pub fn back(&mut self) -> bool {
        if self.history_idx > 0 {
            self.history_idx -= 1;
            let url = self.history[self.history_idx].clone();
            self.url.clone_from(&url);
            self.scroll_y = 0.0;
            self.start_fetch(&url);
            true
        } else {
            false
        }
    }

    /// Go forward in history. Returns `true` if we moved.
    pub fn forward(&mut self) -> bool {
        if self.history_idx + 1 < self.history.len() {
            self.history_idx += 1;
            let url = self.history[self.history_idx].clone();
            self.url.clone_from(&url);
            self.scroll_y = 0.0;
            self.start_fetch(&url);
            true
        } else {
            false
        }
    }

    /// Start a background fetch.
    fn start_fetch(&mut self, url: &str) {
        self.state = PageState::Loading;
        let (tx, rx) = mpsc::channel();
        network::fetch_url(url.to_string(), self.net_cfg.clone(), tx);
        self.rx = Some(rx);
    }
}

// ── Polling (called every frame) ────────────────────────────────────

impl Tab {
    /// Check whether the background fetch has completed.  Call this
    /// once per frame from the app's `update()`.
    pub fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };

        match rx.try_recv() {
            Ok(Ok(result)) => {
                log::info!("loaded {} ({} bytes)", result.url, result.body.len());
                let dom = parser::parse_html(&result.body);

                // Extract <title>.
                self.title = extract_title(&dom)
                    .unwrap_or_else(|| result.url.clone());

                self.url = result.url;
                self.state = PageState::Ready {
                    dom,
                    raw_html: result.body,
                };
                self.rx = None;
            }
            Ok(Err(err)) => {
                log::error!("fetch failed: {err}");
                self.state = PageState::Error(err.to_string());
                self.rx = None;
            }
            Err(mpsc::TryRecvError::Empty) => {
                // Still loading — nothing to do.
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.state = PageState::Error("fetch thread died".into());
                self.rx = None;
            }
        }
    }
}

// ── Helpers ─────────────────────────────────────────────────────────

/// Walk the DOM to find `<title>` and return its text content.
fn extract_title(root: &Node) -> Option<String> {
    root.walk()
        .find(|n| n.is_tag("title"))
        .map(|n| n.text_content().trim().to_string())
        .filter(|s| !s.is_empty())
}
