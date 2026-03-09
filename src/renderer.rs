//! Renderer — DOM tree → egui draw commands.
//!
//! The renderer walks the DOM depth-first, resolves a [`ResolvedStyle`]
//! for each element, and emits `egui` layout widgets.
//!
//! ## Layout model
//!
//! Block elements (p, div, h1–h6, …) stack vertically.  Their inline
//! children (text, `<a>`, `<strong>`, …) are grouped into runs and
//! rendered inside `horizontal_wrapped` layouts so that text flows
//! naturally left-to-right with word-wrapping.

use egui::{Color32, RichText, Ui};

use crate::dom::{Node, NodeKind};
use crate::style::{self, ResolvedStyle};

// ── Configuration passed in by the app ──────────────────────────────

/// Knobs the caller can tweak per-frame.
#[derive(Debug, Clone)]
pub struct RenderCtx {
    pub base_font_size: f32,
    pub dark_mode: bool,
}

impl Default for RenderCtx {
    fn default() -> Self {
        Self { base_font_size: 16.0, dark_mode: true }
    }
}

// ── Public entry point ──────────────────────────────────────────────

/// Render a DOM tree into the provided `Ui`.
///
/// Returns a list of link URLs that the user clicked this frame.
pub fn render(ui: &mut Ui, root: &Node, ctx: &RenderCtx) -> Vec<String> {
    render_node(ui, root, ctx, &ResolvedStyle::default())
}

// ── Block-level rendering ───────────────────────────────────────────

/// Render a single DOM node at block level.
fn render_node(
    ui: &mut Ui,
    node: &Node,
    ctx: &RenderCtx,
    parent_style: &ResolvedStyle,
) -> Vec<String> {
    let mut clicks = Vec::new();

    match &node.kind {
        NodeKind::Document => {
            for child in &node.children {
                clicks.extend(render_node(ui, child, ctx, parent_style));
            }
        }

        NodeKind::Text(text) => {
            // Bare text at block level — wrap in a one-off flow.
            let collapsed = collapse_whitespace(text);
            if !collapsed.trim().is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.label(make_rich_text(&collapsed, parent_style));
                });
            }
        }

        NodeKind::Element(elem) => {
            let s = style::resolve(&elem.tag, ctx.base_font_size, ctx.dark_mode);
            if s.hidden {
                return clicks;
            }

            let tag_lower = elem.tag.to_ascii_lowercase();

            // ── Special elements ────────────────────────────────
            match tag_lower.as_str() {
                "hr" => {
                    ui.add_space(s.margin_top);
                    ui.separator();
                    ui.add_space(s.margin_bottom);
                    return clicks;
                }
                "br" => {
                    ui.add_space(4.0);
                    return clicks;
                }
                "img" => {
                    let alt = elem.attrs.get("alt").map_or("image", String::as_str);
                    ui.label(
                        RichText::new(format!("🖼 {alt}"))
                            .color(Color32::from_gray(150))
                            .font(parent_style.font.clone()),
                    );
                    return clicks;
                }
                _ => {}
            }

            // ── <pre>: preserve whitespace ──────────────────────
            if tag_lower == "pre" {
                ui.add_space(s.margin_top);
                let text = node.text_content();
                egui::Frame::dark_canvas(ui.style())
                    .inner_margin(8.0)
                    .corner_radius(4.0)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(&text)
                                .font(s.font.clone())
                                .color(s.color),
                        );
                    });
                ui.add_space(s.margin_bottom);
                return clicks;
            }

            // ── Block vs inline ─────────────────────────────────
            if s.block {
                ui.add_space(s.margin_top);
                clicks.extend(render_block_children(ui, node, ctx, &s));
                ui.add_space(s.margin_bottom);
            } else {
                // Inline element at block level (edge case) —
                // wrap in a one-off horizontal flow.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    clicks.extend(render_inline(ui, node, ctx, &s));
                });
            }
        }
    }

    clicks
}

/// Render the children of a block element.
///
/// Groups consecutive inline children into `horizontal_wrapped`
/// runs so text flows naturally.  Block children get their own
/// vertical slot.
fn render_block_children(
    ui: &mut Ui,
    node: &Node,
    ctx: &RenderCtx,
    style: &ResolvedStyle,
) -> Vec<String> {
    let mut clicks = Vec::new();
    let children = &node.children;

    let mut i = 0;
    let mut first_inline_run = true;

    while i < children.len() {
        if is_block_child(&children[i], ctx) {
            // Block child gets its own vertical slot.
            clicks.extend(render_node(ui, &children[i], ctx, style));
            i += 1;
        } else {
            // Collect a run of consecutive inline children.
            let start = i;
            while i < children.len() && !is_block_child(&children[i], ctx) {
                i += 1;
            }
            let run = &children[start..i];

            // Skip runs that are pure whitespace.
            if run.iter().all(|n| is_whitespace_only(n)) {
                continue;
            }

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;

                // List marker goes before the first inline run.
                if first_inline_run {
                    if let Some(ref marker) = style.list_marker {
                        ui.label(
                            RichText::new(marker)
                                .color(style.color)
                                .font(style.font.clone()),
                        );
                        ui.add_space(2.0);
                    }
                }

                for child in run {
                    clicks.extend(render_inline(ui, child, ctx, style));
                }
            });

            first_inline_run = false;
        }
    }

    clicks
}

// ── Inline rendering ────────────────────────────────────────────────

/// Render a node as inline content (inside a `horizontal_wrapped`).
fn render_inline(
    ui: &mut Ui,
    node: &Node,
    ctx: &RenderCtx,
    parent_style: &ResolvedStyle,
) -> Vec<String> {
    let mut clicks = Vec::new();

    match &node.kind {
        NodeKind::Text(text) => {
            let display = collapse_whitespace(text);
            if !display.trim().is_empty() {
                ui.label(make_rich_text(&display, parent_style));
            }
        }

        NodeKind::Element(elem) => {
            let s = style::resolve(&elem.tag, ctx.base_font_size, ctx.dark_mode);
            if s.hidden {
                return clicks;
            }

            let tag_lower = elem.tag.to_ascii_lowercase();

            match tag_lower.as_str() {
                "br" => {
                    ui.end_row();
                }
                "img" => {
                    let alt = elem.attrs.get("alt").map_or("image", String::as_str);
                    ui.label(
                        RichText::new(format!("🖼 {alt}"))
                            .color(Color32::from_gray(150))
                            .font(parent_style.font.clone()),
                    );
                }
                "a" => {
                    // Clickable link.
                    let href = elem.attrs.get("href").cloned().unwrap_or_default();
                    let text = node.text_content();
                    let display = collapse_whitespace(&text);
                    let trimmed = display.trim();
                    if !trimmed.is_empty() {
                        let rt = RichText::new(trimmed)
                            .color(s.color)
                            .underline()
                            .font(parent_style.font.clone());
                        if ui.link(rt).clicked() {
                            clicks.push(href);
                        }
                    }
                }
                _ => {
                    // Other inline elements (strong, em, code, span, …)
                    for child in &node.children {
                        clicks.extend(render_inline(ui, child, ctx, &s));
                    }
                }
            }
        }

        NodeKind::Document => {
            for child in &node.children {
                clicks.extend(render_inline(ui, child, ctx, parent_style));
            }
        }
    }

    clicks
}

// ── Helpers ─────────────────────────────────────────────────────────

/// Build a [`RichText`] from a string and a resolved style.
fn make_rich_text(text: &str, style: &ResolvedStyle) -> RichText {
    let mut rt = RichText::new(text)
        .color(style.color)
        .font(style.font.clone());
    if style.bold {
        rt = rt.strong();
    }
    if style.italic {
        rt = rt.italics();
    }
    if style.underline {
        rt = rt.underline();
    }
    rt
}

/// Returns `true` when the node is a block-level element.
fn is_block_child(node: &Node, ctx: &RenderCtx) -> bool {
    match &node.kind {
        NodeKind::Element(elem) => {
            let s = style::resolve(&elem.tag, ctx.base_font_size, ctx.dark_mode);
            s.block
        }
        _ => false,
    }
}

/// Returns `true` when a node (and all descendants) contain only whitespace.
fn is_whitespace_only(node: &Node) -> bool {
    match &node.kind {
        NodeKind::Text(t) => t.trim().is_empty(),
        NodeKind::Element(elem) => {
            let s = style::resolve(&elem.tag, 16.0, true);
            if s.hidden {
                return true;
            }
            node.children.iter().all(is_whitespace_only)
        }
        NodeKind::Document => node.children.iter().all(is_whitespace_only),
    }
}

/// Collapse runs of whitespace into single spaces (like a real browser).
fn collapse_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

// ── Tests ───────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_collapse() {
        assert_eq!(collapse_whitespace("  hello   world  "), " hello world ");
        assert_eq!(collapse_whitespace("no\nnewlines\there"), "no newlines here");
    }
}
