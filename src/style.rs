//! Minimal style / CSS property types.
//!
//! For now we hard-code a user-agent stylesheet via tag-name look-ups.
//! This module defines the property types that the renderer consults;
//! a full cascade / specificity engine can slot in later without
//! changing the renderer interface.

use egui::{Color32, FontId, Stroke};

// ── Resolved style for a single element ─────────────────────────────

/// Style properties the renderer needs for a given DOM node.
#[derive(Debug, Clone)]
pub struct ResolvedStyle {
    pub color: Color32,
    pub font: FontId,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub block: bool,
    pub margin_top: f32,
    pub margin_bottom: f32,
    pub list_marker: Option<String>,
    pub hidden: bool,
}

impl Default for ResolvedStyle {
    fn default() -> Self {
        Self {
            color: Color32::from_gray(220),
            font: FontId::proportional(16.0),
            bold: false,
            italic: false,
            underline: false,
            block: false,
            margin_top: 0.0,
            margin_bottom: 0.0,
            list_marker: None,
            hidden: false,
        }
    }
}

// ── User-agent stylesheet (tag → style) ─────────────────────────────

/// Resolve the style for an element based on its tag name.
/// This is a stand-in for a proper CSS cascade.
pub fn resolve(tag: &str, base_size: f32, dark: bool) -> ResolvedStyle {
    let fg = if dark { Color32::from_gray(220) } else { Color32::from_gray(30) };

    let mut s = ResolvedStyle {
        color: fg,
        font: FontId::proportional(base_size),
        ..Default::default()
    };

    match tag.to_ascii_lowercase().as_str() {
        // ── Headings ────────────────────────────────────────────
        "h1" => {
            s.font = FontId::proportional(base_size * 2.0);
            s.bold = true;
            s.block = true;
            s.margin_top = base_size;
            s.margin_bottom = base_size * 0.5;
        }
        "h2" => {
            s.font = FontId::proportional(base_size * 1.6);
            s.bold = true;
            s.block = true;
            s.margin_top = base_size * 0.8;
            s.margin_bottom = base_size * 0.4;
        }
        "h3" => {
            s.font = FontId::proportional(base_size * 1.3);
            s.bold = true;
            s.block = true;
            s.margin_top = base_size * 0.6;
            s.margin_bottom = base_size * 0.3;
        }
        "h4" | "h5" | "h6" => {
            s.font = FontId::proportional(base_size * 1.1);
            s.bold = true;
            s.block = true;
            s.margin_top = base_size * 0.4;
            s.margin_bottom = base_size * 0.2;
        }

        // ── Block elements ──────────────────────────────────────
        "p" => {
            s.block = true;
            s.margin_top = base_size * 0.5;
            s.margin_bottom = base_size * 0.5;
        }
        "div" | "section" | "article" | "main" | "header" | "footer" | "nav" | "aside" => {
            s.block = true;
        }
        "blockquote" => {
            s.block = true;
            s.italic = true;
            s.margin_top = base_size * 0.5;
            s.margin_bottom = base_size * 0.5;
            s.color = if dark { Color32::from_gray(160) } else { Color32::from_gray(100) };
        }
        "pre" => {
            s.block = true;
            s.font = FontId::monospace(base_size * 0.9);
            s.margin_top = base_size * 0.5;
            s.margin_bottom = base_size * 0.5;
        }
        "hr" => {
            s.block = true;
            s.margin_top = base_size;
            s.margin_bottom = base_size;
        }
        "br" => {
            s.block = true;
        }

        // ── Lists ───────────────────────────────────────────────
        "ul" | "ol" => {
            s.block = true;
            s.margin_top = base_size * 0.3;
            s.margin_bottom = base_size * 0.3;
        }
        "li" => {
            s.block = true;
            s.list_marker = Some("• ".into());
        }

        // ── Table elements ───────────────────────────────────────
        "table" | "thead" | "tbody" | "tfoot" => {
            s.block = true;
            s.margin_top = base_size * 0.3;
            s.margin_bottom = base_size * 0.3;
        }
        "tr" => {
            s.block = true;
        }
        "td" | "th" => {
            s.block = false; // inline-ish inside a row
            if tag.eq_ignore_ascii_case("th") {
                s.bold = true;
            }
        }
        "caption" => {
            s.block = true;
            s.italic = true;
            s.margin_bottom = base_size * 0.2;
        }

        // ── Form elements ───────────────────────────────────────
        "form" | "fieldset" => {
            s.block = true;
            s.margin_top = base_size * 0.3;
            s.margin_bottom = base_size * 0.3;
        }

        // ── Figures ─────────────────────────────────────────────
        "figure" => {
            s.block = true;
            s.margin_top = base_size * 0.5;
            s.margin_bottom = base_size * 0.5;
        }
        "figcaption" => {
            s.block = true;
            s.italic = true;
            s.color = if dark { Color32::from_gray(160) } else { Color32::from_gray(100) };
        }

        // ── Definition lists ────────────────────────────────────
        "dl" => {
            s.block = true;
            s.margin_top = base_size * 0.3;
            s.margin_bottom = base_size * 0.3;
        }
        "dt" => {
            s.block = true;
            s.bold = true;
        }
        "dd" => {
            s.block = true;
            // Indent (margin left simulated by padding in rendering)
        }

        // ── Inline elements ─────────────────────────────────────
        "strong" | "b" => s.bold = true,
        "em" | "i" | "cite" | "dfn" => s.italic = true,
        "u" | "ins" => s.underline = true,
        "s" | "del" | "strike" => {
            s.color = if dark { Color32::from_gray(130) } else { Color32::from_gray(140) };
        }
        "mark" => {
            s.color = Color32::from_rgb(30, 30, 30);
        }
        "code" | "samp" | "kbd" | "var" => {
            s.font = FontId::monospace(base_size * 0.9);
            s.color = if dark {
                Color32::from_rgb(180, 230, 180)
            } else {
                Color32::from_rgb(30, 100, 30)
            };
        }
        "a" => {
            s.color = Color32::from_rgb(100, 149, 237); // cornflower blue
            s.underline = true;
        }
        // ── Misc block ──────────────────────────────────────────
        "details" => {
            s.block = true;
            s.margin_top = base_size * 0.3;
            s.margin_bottom = base_size * 0.3;
        }
        "summary" => {
            s.block = true;
            s.bold = true;
        }
        "address" => {
            s.block = true;
            s.italic = true;
        }

        // ── Hidden elements ─────────────────────────────────────
        "head" | "script" | "style" | "meta" | "link" | "title" | "noscript"
        | "template" | "iframe" | "object" | "embed" | "param" | "source"
        | "track" | "area" | "map" | "svg" | "math" | "canvas" => {
            s.hidden = true;
        }

        _ => {}
    }

    s
}

/// Return a separator stroke for `<hr>`.
pub fn hr_stroke(dark: bool) -> Stroke {
    let c = if dark { Color32::from_gray(80) } else { Color32::from_gray(180) };
    Stroke::new(1.0, c)
}
