//! Application shell — eframe/egui main loop.
//!
//! Implements the browser chrome:
//! - Tab bar
//! - Address bar with back / forward / reload
//! - Status bar (mode indicator + page info)
//! - Vi-style modal input (Normal / Insert / Command)
//! - Keyboard-first navigation

use egui::{
    Align, CentralPanel, Color32, Context, Frame, Key, Layout, Margin,
    RichText, ScrollArea, TopBottomPanel, Vec2,
};

use crate::config::Config;
use crate::network;
use crate::renderer::{self, RenderCtx};
use crate::tab::{PageState, Tab};

// ── Input mode ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Normal browsing — keys are shortcuts.
    Normal,
    /// Address bar is focused.
    Insert,
    /// Command-line mode (`:` prefix).
    Command,
}

// ── Application state ───────────────────────────────────────────────

pub struct BrowserApp {
    cfg: Config,
    tabs: Vec<Tab>,
    active_tab: usize,
    mode: Mode,
    url_input: String,
    command_input: String,
    status_message: String,
}

impl BrowserApp {
    pub fn new(_cc: &eframe::CreationContext<'_>, cfg: Config, start_url: String) -> Self {
        let first_tab = if start_url.is_empty() {
            Tab::blank(cfg.network.clone())
        } else {
            Tab::navigate_to(&start_url, cfg.network.clone())
        };

        Self {
            cfg,
            tabs: vec![first_tab],
            active_tab: 0,
            mode: Mode::Normal,
            url_input: start_url,
            command_input: String::new(),
            status_message: String::new(),
        }
    }

    // ── Accessors ───────────────────────────────────────────────

    fn tab(&self) -> &Tab {
        &self.tabs[self.active_tab]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active_tab]
    }

    // ── Tab management ──────────────────────────────────────────

    fn new_tab(&mut self) {
        let tab = Tab::blank(self.cfg.network.clone());
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.url_input.clear();
        self.mode = Mode::Insert;
    }

    fn close_tab(&mut self) {
        if self.tabs.len() > 1 {
            self.tabs.remove(self.active_tab);
            if self.active_tab >= self.tabs.len() {
                self.active_tab = self.tabs.len() - 1;
            }
            let url = self.tab().url.clone();
            self.url_input = url;
        }
    }

    fn next_tab(&mut self) {
        self.active_tab = (self.active_tab + 1) % self.tabs.len();
        let url = self.tab().url.clone();
        self.url_input = url;
    }

    fn prev_tab(&mut self) {
        self.active_tab = if self.active_tab == 0 {
            self.tabs.len() - 1
        } else {
            self.active_tab - 1
        };
        let url = self.tab().url.clone();
        self.url_input = url;
    }

    // ── Navigate ────────────────────────────────────────────────

    fn go(&mut self, url: &str) {
        let url = url.to_string();
        self.tab_mut().navigate(&url);
        self.url_input = url;
        self.mode = Mode::Normal;
    }

    // ── Command execution ───────────────────────────────────────

    fn execute_command(&mut self, cmd: &str) {
        let parts: Vec<&str> = cmd.trim().splitn(2, ' ').collect();
        match parts.first().copied() {
            Some("q" | "quit") => {
                std::process::exit(0);
            }
            Some("o" | "open") => {
                if let Some(url) = parts.get(1) {
                    self.go(url);
                } else {
                    self.status_message = "usage: open <url>".into();
                }
            }
            Some("reload" | "r") => {
                self.tab_mut().reload();
            }
            Some("back") => {
                self.tab_mut().back();
            }
            Some("forward") => {
                self.tab_mut().forward();
            }
            Some("newtab" | "tabnew") => {
                self.new_tab();
            }
            Some("tabclose" | "tabcl") => {
                self.close_tab();
            }
            Some(other) => {
                self.status_message = format!("unknown command: {other}");
            }
            None => {}
        }
    }
}

// ── eframe::App ─────────────────────────────────────────────────────

impl eframe::App for BrowserApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        // Poll every tab for fetch completion.
        for tab in &mut self.tabs {
            tab.poll();
        }

        // Request repaint while any tab is loading.
        if self.tabs.iter().any(|t| matches!(t.state, PageState::Loading)) {
            ctx.request_repaint();
        }

        // ── Handle keyboard in Normal mode ──────────────────────
        if self.mode == Mode::Normal {
            self.handle_normal_keys(ctx);
        }

        // ── Tab bar ─────────────────────────────────────────────
        TopBottomPanel::top("tab_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (i, tab) in self.tabs.iter().enumerate() {
                    let label = if tab.title.len() > 24 {
                        format!("{}…", &tab.title[..23])
                    } else {
                        tab.title.clone()
                    };
                    let is_active = i == self.active_tab;
                    let text = if is_active {
                        RichText::new(&label).strong()
                    } else {
                        RichText::new(&label).color(Color32::GRAY)
                    };
                    if ui.selectable_label(is_active, text).clicked() {
                        self.active_tab = i;
                        let url = self.tabs[i].url.clone();
                        self.url_input = url;
                    }
                }
                if ui.small_button("+").clicked() {
                    self.new_tab();
                }
            });
        });

        // ── Address bar ─────────────────────────────────────────
        TopBottomPanel::top("address_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("←").clicked() {
                    self.tab_mut().back();
                }
                if ui.button("→").clicked() {
                    self.tab_mut().forward();
                }
                if ui.button("↻").clicked() {
                    self.tab_mut().reload();
                }

                let response = ui.add_sized(
                    Vec2::new(ui.available_width(), 22.0),
                    egui::TextEdit::singleline(&mut self.url_input)
                        .hint_text("Enter URL…")
                        .desired_width(f32::INFINITY),
                );

                // Focus address bar in Insert mode.
                if self.mode == Mode::Insert {
                    response.request_focus();
                }

                // If user clicked into the text edit, switch to insert.
                if response.gained_focus() {
                    self.mode = Mode::Insert;
                }

                // Submit on Enter.
                if response.lost_focus()
                    && ui.input(|i| i.key_pressed(Key::Enter))
                {
                    let url = self.url_input.clone();
                    self.go(&url);
                }

                // Esc → back to normal.
                if self.mode == Mode::Insert
                    && ui.input(|i| i.key_pressed(Key::Escape))
                {
                    self.mode = Mode::Normal;
                    response.surrender_focus();
                    let url = self.tab().url.clone();
                    self.url_input = url;
                }
            });
        });

        // ── Status bar ──────────────────────────────────────────
        TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                // Mode indicator
                let mode_label = match self.mode {
                    Mode::Normal => "NORMAL",
                    Mode::Insert => "INSERT",
                    Mode::Command => "COMMAND",
                };
                ui.label(
                    RichText::new(mode_label)
                        .strong()
                        .color(match self.mode {
                            Mode::Normal => Color32::from_rgb(130, 180, 130),
                            Mode::Insert => Color32::from_rgb(130, 130, 220),
                            Mode::Command => Color32::from_rgb(220, 180, 100),
                        }),
                );

                ui.separator();

                // Page status
                match &self.tab().state {
                    PageState::Blank => {
                        ui.label("Ready");
                    }
                    PageState::Loading => {
                        ui.spinner();
                        ui.label("Loading…");
                    }
                    PageState::Ready { raw_html, .. } => {
                        ui.label(format!("{} bytes", raw_html.len()));
                    }
                    PageState::Error(e) => {
                        ui.label(RichText::new(e).color(Color32::from_rgb(220, 100, 100)));
                    }
                }

                // Status message (right-aligned)
                if !self.status_message.is_empty() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(&self.status_message)
                                .color(Color32::from_rgb(200, 200, 100)),
                        );
                    });
                }

                // Command input
                if self.mode == Mode::Command {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.command_input)
                                .hint_text(":")
                                .desired_width(300.0),
                        );
                        resp.request_focus();

                        if resp.lost_focus()
                            && ui.input(|i| i.key_pressed(Key::Enter))
                        {
                            let cmd = self.command_input.clone();
                            self.command_input.clear();
                            self.mode = Mode::Normal;
                            self.execute_command(&cmd);
                        }
                        if ui.input(|i| i.key_pressed(Key::Escape)) {
                            self.command_input.clear();
                            self.mode = Mode::Normal;
                        }
                    });
                }
            });
        });

        // ── Content area ────────────────────────────────────────
        let mut link_nav: Option<String> = None;

        CentralPanel::default()
            .frame(Frame::NONE.inner_margin(Margin::same(12)))
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        match &self.tab().state {
                            PageState::Blank => {
                                ui.centered_and_justified(|ui| {
                                    ui.label(
                                        RichText::new("rwb")
                                            .size(48.0)
                                            .color(Color32::from_gray(80)),
                                    );
                                });
                            }
                            PageState::Loading => {
                                ui.centered_and_justified(|ui| {
                                    ui.spinner();
                                });
                            }
                            PageState::Ready { dom, .. } => {
                                let rctx = RenderCtx {
                                    base_font_size: self.cfg.appearance.font_size,
                                    dark_mode: self.cfg.appearance.dark_mode,
                                };
                                let clicks = renderer::render(ui, dom, &rctx);
                                if let Some(href) = clicks.into_iter().next() {
                                    let base = &self.tab().url;
                                    link_nav = Some(network::resolve_url(base, &href));
                                }
                            }
                            PageState::Error(msg) => {
                                ui.vertical_centered(|ui| {
                                    ui.add_space(40.0);
                                    ui.label(
                                        RichText::new("⚠ Error")
                                            .size(28.0)
                                            .color(Color32::from_rgb(220, 80, 80)),
                                    );
                                    ui.add_space(12.0);
                                    ui.label(msg);
                                });
                            }
                        }
                    });
            });

        // Navigate to clicked link (after panel borrow is released).
        if let Some(url) = link_nav {
            self.go(&url);
        }
    }
}

// ── Normal-mode key handling ────────────────────────────────────────

impl BrowserApp {
    fn handle_normal_keys(&mut self, ctx: &Context) {
        ctx.input(|input| {
            // Scroll
            if input.key_pressed(Key::J) {
                self.tab_mut().scroll_y += 60.0;
            }
            if input.key_pressed(Key::K) {
                self.tab_mut().scroll_y -= 60.0;
            }

            // Open URL
            if input.key_pressed(Key::O) {
                self.mode = Mode::Insert;
                self.url_input.clear();
            }

            // Command mode
            if input.key_pressed(Key::Semicolon) && input.modifiers.shift {
                self.mode = Mode::Command;
                self.command_input.clear();
                self.status_message.clear();
            }

            // Reload
            if input.key_pressed(Key::R) {
                self.tab_mut().reload();
            }

            // Back / Forward (Shift+H / Shift+L)
            if input.key_pressed(Key::H) && input.modifiers.shift {
                self.tab_mut().back();
            }
            if input.key_pressed(Key::L) && input.modifiers.shift {
                self.tab_mut().forward();
            }

            // Tab management
            if input.key_pressed(Key::T) {
                self.new_tab();
            }
            if input.key_pressed(Key::X) {
                self.close_tab();
            }
            // Next / Prev tab (Shift+J / Shift+K)
            if input.key_pressed(Key::J) && input.modifiers.shift {
                self.next_tab();
            }
            if input.key_pressed(Key::K) && input.modifiers.shift {
                self.prev_tab();
            }

            // Quit
            if input.key_pressed(Key::Q) {
                std::process::exit(0);
            }
        });
    }
}
