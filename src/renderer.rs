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

use crate::css::{self, Stylesheet};
use crate::dom::{Node, NodeKind};
use crate::style::{self, ResolvedStyle};

// ── Configuration passed in by the app ──────────────────────────────

/// Knobs the caller can tweak per-frame.
#[derive(Debug, Clone)]
pub struct RenderCtx {
    pub base_font_size: f32,
    pub dark_mode: bool,
    /// Base URL of the current page, used for resolving relative image URLs.
    pub base_url: String,
}

impl Default for RenderCtx {
    fn default() -> Self {
        Self { base_font_size: 16.0, dark_mode: true, base_url: String::new() }
    }
}

// ── Public entry point ──────────────────────────────────────────────

/// Render a DOM tree into the provided `Ui`.
///
/// Returns a list of link URLs that the user clicked this frame.
pub fn render(ui: &mut Ui, root: &Node, ctx: &RenderCtx) -> Vec<String> {
    let stylesheet = extract_stylesheets(root);
    render_node(ui, root, ctx, &ResolvedStyle::default(), &stylesheet, None)
}

/// Walk the DOM to find all `<style>` elements and parse their content.
fn extract_stylesheets(root: &Node) -> Stylesheet {
    let mut combined = String::new();
    for node in root.walk() {
        if node.is_tag("style") {
            combined.push_str(&node.text_content());
            combined.push('\n');
        }
    }
    if combined.is_empty() {
        Stylesheet::default()
    } else {
        css::parse_stylesheet(&combined)
    }
}

// ── Block-level rendering ───────────────────────────────────────────

/// Render a single DOM node at block level.
///
/// `link_href` is `Some(url)` when this node is inside an `<a>` tag,
/// so that all rendered content becomes clickable.
fn render_node(
    ui: &mut Ui,
    node: &Node,
    ctx: &RenderCtx,
    parent_style: &ResolvedStyle,
    sheet: &Stylesheet,
    link_href: Option<&str>,
) -> Vec<String> {
    let mut clicks = Vec::new();

    match &node.kind {
        NodeKind::Document => {
            for child in &node.children {
                clicks.extend(render_node(ui, child, ctx, parent_style, sheet, link_href));
            }
        }

        NodeKind::Text(text) => {
            // Bare text at block level — wrap in a one-off flow.
            let collapsed = collapse_whitespace(text);
            if !collapsed.trim().is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if let Some(href) = link_href {
                        let rt = make_link_text(&collapsed, parent_style);
                        if ui.link(rt).clicked() {
                            clicks.push(href.to_string());
                        }
                    } else {
                        ui.label(make_rich_text(&collapsed, parent_style));
                    }
                });
            }
        }

        NodeKind::Element(elem) => {
            let s = resolve_with_css(&elem.tag, &elem.attrs, ctx, sheet);
            if s.hidden {
                return clicks;
            }

            let tag_lower = elem.tag.to_ascii_lowercase();

            // ── <a> tag: set link context ────────────────────────
            if tag_lower == "a" {
                let href = elem.attrs.get("href")
                    .map(String::as_str)
                    .filter(|h| is_navigable_href(h));
                // Render children with the link context.
                // If `<a>` has block children, they get block layout
                // but remain clickable.
                if has_block_descendant(node, ctx, sheet) {
                    for child in &node.children {
                        clicks.extend(render_node(ui, child, ctx, &s, sheet, href));
                    }
                } else {
                    // Pure inline link — render in a horizontal flow.
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for child in &node.children {
                            clicks.extend(render_inline(ui, child, ctx, &s, sheet, href));
                        }
                    });
                }
                return clicks;
            }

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
                    render_image_block(ui, elem, ctx, parent_style, link_href, &mut clicks);
                    return clicks;
                }
                "table" => {
                    ui.add_space(s.margin_top);
                    clicks.extend(render_table(ui, node, ctx, &s, sheet));
                    ui.add_space(s.margin_bottom);
                    return clicks;
                }
                "form" => {
                    // Render form children and handle submit.
                    ui.add_space(s.margin_top);
                    clicks.extend(render_form(ui, node, ctx, &s, sheet));
                    ui.add_space(s.margin_bottom);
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
                        if let Some(href) = link_href {
                            let rt = RichText::new(&text)
                                .font(s.font.clone())
                                .color(s.color)
                                .underline();
                            if ui.link(rt).clicked() {
                                clicks.push(href.to_string());
                            }
                        } else {
                            ui.label(
                                RichText::new(&text)
                                    .font(s.font.clone())
                                    .color(s.color),
                            );
                        }
                    });
                ui.add_space(s.margin_bottom);
                return clicks;
            }

            // ── Block vs inline ─────────────────────────────────
            if s.block {
                ui.add_space(s.margin_top);
                clicks.extend(render_block_children(ui, node, ctx, &s, sheet, link_href));
                ui.add_space(s.margin_bottom);
            } else {
                // Inline element at block level (edge case) —
                // wrap in a one-off horizontal flow.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    clicks.extend(render_inline(ui, node, ctx, &s, sheet, link_href));
                });
            }
        }
    }

    clicks
}

/// Render an `<img>` at block level, optionally clickable.
fn render_image_block(
    ui: &mut Ui,
    elem: &crate::dom::ElementData,
    ctx: &RenderCtx,
    parent_style: &ResolvedStyle,
    link_href: Option<&str>,
    clicks: &mut Vec<String>,
) {
    let alt = elem.attrs.get("alt").map_or("image", String::as_str);
    if let Some(src) = elem.attrs.get("src") {
        let resolved = crate::network::resolve_url(&ctx.base_url, src);
        let max_width = ui.available_width().min(600.0);
        let resp = ui.add(
            egui::Image::from_uri(&resolved)
                .max_width(max_width)
                .alt_text(alt)
                .sense(if link_href.is_some() {
                    egui::Sense::click()
                } else {
                    egui::Sense::hover()
                }),
        );
        if let Some(href) = link_href {
            if resp.clicked() {
                clicks.push(href.to_string());
            }
        }
    } else {
        let label_text = format!("[img: {alt}]");
        if let Some(href) = link_href {
            if ui.link(RichText::new(&label_text).color(Color32::from_gray(150))).clicked() {
                clicks.push(href.to_string());
            }
        } else {
            ui.label(
                RichText::new(label_text)
                    .color(Color32::from_gray(150))
                    .font(parent_style.font.clone()),
            );
        }
    }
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
    sheet: &Stylesheet,
    link_href: Option<&str>,
) -> Vec<String> {
    let mut clicks = Vec::new();
    let children = &node.children;

    let mut i = 0;
    let mut first_inline_run = true;

    while i < children.len() {
        if is_block_child(&children[i], ctx, sheet) {
            // Block child gets its own vertical slot.
            clicks.extend(render_node(ui, &children[i], ctx, style, sheet, link_href));
            i += 1;
        } else {
            // Collect a run of consecutive inline children.
            let start = i;
            while i < children.len() && !is_block_child(&children[i], ctx, sheet) {
                i += 1;
            }
            let run = &children[start..i];

            // Skip runs that are pure whitespace.
            if run.iter().all(|n| is_whitespace_only(n, sheet)) {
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
                    clicks.extend(render_inline(ui, child, ctx, style, sheet, link_href));
                }
            });

            first_inline_run = false;
        }
    }

    clicks
}

// ── Inline rendering ────────────────────────────────────────────────

/// Render a node as inline content (inside a `horizontal_wrapped`).
///
/// `link_href` is `Some(url)` when we are inside an `<a>` tag.
fn render_inline(
    ui: &mut Ui,
    node: &Node,
    ctx: &RenderCtx,
    parent_style: &ResolvedStyle,
    sheet: &Stylesheet,
    link_href: Option<&str>,
) -> Vec<String> {
    let mut clicks = Vec::new();

    match &node.kind {
        NodeKind::Text(text) => {
            let display = collapse_whitespace(text);
            if !display.trim().is_empty() {
                if let Some(href) = link_href {
                    let rt = make_link_text(&display, parent_style);
                    if ui.link(rt).clicked() {
                        clicks.push(href.to_string());
                    }
                } else {
                    ui.label(make_rich_text(&display, parent_style));
                }
            }
        }

        NodeKind::Element(elem) => {
            let s = resolve_with_css(&elem.tag, &elem.attrs, ctx, sheet);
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
                    if let Some(src) = elem.attrs.get("src") {
                        let resolved = crate::network::resolve_url(&ctx.base_url, src);
                        let resp = ui.add(
                            egui::Image::from_uri(&resolved)
                                .max_width(400.0)
                                .alt_text(alt)
                                .sense(if link_href.is_some() {
                                    egui::Sense::click()
                                } else {
                                    egui::Sense::hover()
                                }),
                        );
                        if let Some(href) = link_href {
                            if resp.clicked() {
                                clicks.push(href.to_string());
                            }
                        }
                    } else {
                        let label_text = format!("[img: {alt}]");
                        if let Some(href) = link_href {
                            if ui.link(RichText::new(&label_text).color(Color32::from_gray(150))).clicked() {
                                clicks.push(href.to_string());
                            }
                        } else {
                            ui.label(
                                RichText::new(label_text)
                                    .color(Color32::from_gray(150))
                                    .font(parent_style.font.clone()),
                            );
                        }
                    }
                }
                "a" => {
                    // Nested or first-encounter <a> — set href context.
                    let href = elem.attrs.get("href")
                        .map(String::as_str)
                        .filter(|h| is_navigable_href(h));
                    for child in &node.children {
                        clicks.extend(render_inline(ui, child, ctx, &s, sheet, href));
                    }
                }
                "input" => {
                    render_input(ui, &elem.attrs, node);
                }
                "button" => {
                    let label = node.text_content();
                    let text = collapse_whitespace(&label);
                    let text = text.trim();
                    let label = if text.is_empty() { "Button" } else { text };
                    let _ = ui.button(label);
                }
                "textarea" => {
                    let id = element_id(node, &elem.attrs);
                    let mut val = ui.data_mut(|d| {
                        d.get_temp_mut_or_insert_with(id, || {
                            node.text_content()
                        }).clone()
                    });
                    let cols = elem.attrs.get("cols")
                        .and_then(|v| v.parse::<f32>().ok())
                        .unwrap_or(40.0);
                    let rows = elem.attrs.get("rows")
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(4);
                    ui.add(
                        egui::TextEdit::multiline(&mut val)
                            .desired_width(cols * 7.5)
                            .desired_rows(rows),
                    );
                    ui.data_mut(|d| d.insert_temp(id, val));
                }
                "select" => {
                    render_select(ui, node, &elem.attrs);
                }
                _ => {
                    // Other inline elements (strong, em, code, span, …)
                    for child in &node.children {
                        clicks.extend(render_inline(ui, child, ctx, &s, sheet, link_href));
                    }
                }
            }
        }

        NodeKind::Document => {
            for child in &node.children {
                clicks.extend(render_inline(ui, child, ctx, parent_style, sheet, link_href));
            }
        }
    }

    clicks
}

// ── Form control rendering ─────────────────────────────────────────

/// Generate a stable `egui::Id` for a form element.
fn element_id(node: &Node, attrs: &std::collections::HashMap<String, String>) -> egui::Id {
    // Prefer name or id attributes for stability across re-renders.
    if let Some(name) = attrs.get("name") {
        egui::Id::new(("form_field", name.as_str()))
    } else if let Some(id) = attrs.get("id") {
        egui::Id::new(("form_field", id.as_str()))
    } else {
        egui::Id::new(std::ptr::from_ref(node) as usize)
    }
}

/// Render an `<input>` element based on its `type` attribute.
fn render_input(ui: &mut Ui, attrs: &std::collections::HashMap<String, String>, node: &Node) {
    let input_type = attrs.get("type").map_or("text", String::as_str);
    let id = element_id(node, attrs);

    match input_type {
        "text" | "email" | "url" | "search" | "tel" | "password" => {
            let placeholder = attrs.get("placeholder").map_or("", String::as_str);
            let mut val = ui.data_mut(|d| {
                d.get_temp_mut_or_insert_with(id, || {
                    attrs.get("value").cloned().unwrap_or_default()
                }).clone()
            });
            let width = attrs.get("size")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(20.0) * 7.5;
            ui.add(
                egui::TextEdit::singleline(&mut val)
                    .hint_text(placeholder)
                    .desired_width(width),
            );
            ui.data_mut(|d| d.insert_temp(id, val));
        }
        "checkbox" => {
            let mut checked = ui.data_mut(|d| {
                *d.get_temp_mut_or_insert_with(id, || {
                    attrs.contains_key("checked")
                })
            });
            ui.checkbox(&mut checked, "");
            ui.data_mut(|d| d.insert_temp(id, checked));
        }
        "radio" => {
            let group_id = attrs.get("name").map_or_else(
                || egui::Id::new(std::ptr::from_ref(node) as usize),
                |name| egui::Id::new(("radio_group", name.as_str())),
            );
            let value = attrs.get("value").map_or("", String::as_str);
            let mut selected = ui.data_mut(|d| {
                d.get_temp_mut_or_insert_with::<String>(group_id, String::new).clone()
            });
            if ui.radio(selected == value, "").clicked() {
                selected = value.to_string();
            }
            ui.data_mut(|d| d.insert_temp(group_id, selected));
        }
        "submit" | "button" | "reset" => {
            let label = attrs.get("value").map_or(
                match input_type {
                    "submit" => "Submit",
                    "reset" => "Reset",
                    _ => "Button",
                },
                String::as_str,
            );
            let _ = ui.button(label);
        }
        "hidden" => {
            // Don't render hidden inputs.
        }
        _ => {
            // Fallback: render as text input.
            let mut val = ui.data_mut(|d| {
                d.get_temp_mut_or_insert_with(id, || {
                    attrs.get("value").cloned().unwrap_or_default()
                }).clone()
            });
            ui.add(egui::TextEdit::singleline(&mut val).desired_width(150.0));
            ui.data_mut(|d| d.insert_temp(id, val));
        }
    }
}

/// Render a `<select>` element as a drop-down combo box.
fn render_select(ui: &mut Ui, node: &Node, attrs: &std::collections::HashMap<String, String>) {
    let id = element_id(node, attrs);

    // Collect options.
    let options: Vec<(String, String)> = node.children.iter()
        .filter(|n| n.is_tag("option"))
        .map(|n| {
            let value = n.attr("value")
                .unwrap_or_else(|| n.text_content().trim().to_owned().leak())
                .to_string();
            let label = collapse_whitespace(&n.text_content());
            let label = label.trim().to_string();
            (value, label)
        })
        .collect();

    // Find initial selection: first option with `selected`, or the first option.
    let initial = node.children.iter()
        .filter(|n| n.is_tag("option"))
        .find(|n| n.attr("selected").is_some())
        .or_else(|| node.children.iter().find(|n| n.is_tag("option")))
        .map(|n| {
            let text = collapse_whitespace(&n.text_content());
            text.trim().to_string()
        })
        .unwrap_or_default();

    let mut selected = ui.data_mut(|d| {
        d.get_temp_mut_or_insert_with(id, || initial).clone()
    });

    egui::ComboBox::from_id_salt(id)
        .selected_text(&selected)
        .show_ui(ui, |ui| {
            for (_value, label) in &options {
                ui.selectable_value(&mut selected, label.clone(), label);
            }
        });

    ui.data_mut(|d| d.insert_temp(id, selected));
}

// ── Table rendering ────────────────────────────────────────────────

/// Render a `<table>` element using `egui::Grid` for column alignment.
fn render_table(
    ui: &mut Ui,
    table_node: &Node,
    ctx: &RenderCtx,
    _style: &ResolvedStyle,
    sheet: &Stylesheet,
) -> Vec<String> {
    let mut clicks = Vec::new();

    // Collect rows from <table> → <thead>/<tbody>/<tfoot>/<tr>.
    let rows = collect_rows(table_node);

    // Render caption if present.
    for child in &table_node.children {
        if child.is_tag("caption") {
            let s = resolve_with_css_node(child, ctx, sheet);
            let text = child.text_content();
            let trimmed = collapse_whitespace(&text);
            if !trimmed.trim().is_empty() {
                ui.label(make_rich_text(trimmed.trim(), &s));
            }
        }
    }

    if rows.is_empty() {
        return clicks;
    }

    // Use a unique grid id based on the pointer to avoid collisions.
    let grid_id = egui::Id::new(std::ptr::from_ref(table_node) as usize);

    egui::Grid::new(grid_id)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for row in &rows {
                let cells = collect_cells(row);
                for cell in &cells {
                    let s = resolve_with_css_node(cell, ctx, sheet);
                    // Render cell content inline.
                    for child in &cell.children {
                        clicks.extend(render_inline(ui, child, ctx, &s, sheet, None));
                    }
                    // Could add spacing between cells here if needed.
                }
                ui.end_row();
            }
        });

    clicks
}

/// Collect `<tr>` nodes from a `<table>`, descending into
/// `<thead>`, `<tbody>`, `<tfoot>`.
fn collect_rows(table: &Node) -> Vec<&Node> {
    let mut rows = Vec::new();
    for child in &table.children {
        if child.is_tag("tr") {
            rows.push(child);
        } else if child.is_tag("thead") || child.is_tag("tbody") || child.is_tag("tfoot") {
            for grandchild in &child.children {
                if grandchild.is_tag("tr") {
                    rows.push(grandchild);
                }
            }
        }
    }
    rows
}

/// Collect `<td>` and `<th>` nodes from a `<tr>`.
fn collect_cells(row: &Node) -> Vec<&Node> {
    row.children
        .iter()
        .filter(|n| n.is_tag("td") || n.is_tag("th"))
        .collect()
}

/// Helper to resolve style from a node directly.
fn resolve_with_css_node(node: &Node, ctx: &RenderCtx, sheet: &Stylesheet) -> ResolvedStyle {
    match &node.kind {
        NodeKind::Element(elem) => resolve_with_css(&elem.tag, &elem.attrs, ctx, sheet),
        _ => style::resolve("span", ctx.base_font_size, ctx.dark_mode),
    }
}

// ── Helpers ─────────────────────────────────────────────────────────

/// Returns `true` if a href is one we can navigate to.
fn is_navigable_href(href: &str) -> bool {
    let h = href.trim();
    if h.is_empty() || h == "#" {
        return false;
    }
    // Skip javascript: / mailto: / tel: / data: schemes.
    if h.starts_with("javascript:")
        || h.starts_with("mailto:")
        || h.starts_with("tel:")
        || h.starts_with("data:")
    {
        return false;
    }
    true
}

/// Check if a node has any block-level descendant (not just direct child).
fn has_block_descendant(node: &Node, ctx: &RenderCtx, sheet: &Stylesheet) -> bool {
    for child in &node.children {
        if let NodeKind::Element(elem) = &child.kind {
            let s = resolve_with_css(&elem.tag, &elem.attrs, ctx, sheet);
            if s.block {
                return true;
            }
            if has_block_descendant(child, ctx, sheet) {
                return true;
            }
        }
    }
    false
}

/// Build a [`RichText`] styled as a clickable link.
fn make_link_text(text: &str, style: &ResolvedStyle) -> RichText {
    let mut rt = RichText::new(text)
        .color(Color32::from_rgb(100, 149, 237)) // Cornflower blue
        .underline()
        .font(style.font.clone());
    if style.bold {
        rt = rt.strong();
    }
    if style.italic {
        rt = rt.italics();
    }
    rt
}

/// Render a `<form>` element.  Handles GET-method form submission
/// by building a URL from the form's action and input values.
fn render_form(
    ui: &mut Ui,
    form_node: &Node,
    ctx: &RenderCtx,
    style: &ResolvedStyle,
    sheet: &Stylesheet,
) -> Vec<String> {
    let mut clicks = Vec::new();

    let form_id = egui::Id::new(std::ptr::from_ref(form_node) as usize);

    // Render children normally — they contain input fields, buttons, etc.
    clicks.extend(render_block_children(ui, form_node, ctx, style, sheet, None));

    // Check if any submit button was clicked this frame.
    let submitted = ui.data(|d| d.get_temp::<bool>(form_id).unwrap_or(false));
    if submitted {
        ui.data_mut(|d| d.remove_temp::<bool>(form_id));
    }

    // We also look for Enter key in text inputs to trigger submit.
    // For now, detect submit button clicks: walk the DOM for
    // <input type="submit"> and check if its button ID was clicked.
    // Instead, we'll handle this in a simpler way: add a hidden
    // submit handler.

    // Build the submission URL if a submit was clicked.
    // For now, check if any submit button was pressed via a form-level flag.
    if let NodeKind::Element(elem) = &form_node.kind {
        let method = elem.attrs.get("method").map_or("get", String::as_str);
        if method.eq_ignore_ascii_case("get") {
            let action = elem.attrs.get("action").map_or("", String::as_str);

            // Render a small submit button for the form.
            if ui.button("Submit").clicked() {
                let query = collect_form_values(ui, form_node);
                let base_url = if action.is_empty() {
                    ctx.base_url.clone()
                } else {
                    crate::network::resolve_url(&ctx.base_url, action)
                };
                let submit_url = if base_url.contains('?') {
                    format!("{base_url}&{query}")
                } else {
                    format!("{base_url}?{query}")
                };
                clicks.push(submit_url);
            }
        }
    }

    clicks
}

/// Collect name=value pairs from form input elements for GET submission.
fn collect_form_values(ui: &egui::Ui, form_node: &Node) -> String {
    let mut pairs: Vec<(String, String)> = Vec::new();

    for node in form_node.walk() {
        if let NodeKind::Element(elem) = &node.kind {
            let tag = elem.tag.to_ascii_lowercase();
            let name = match elem.attrs.get("name") {
                Some(n) if !n.is_empty() => n.clone(),
                _ => continue,
            };

            match tag.as_str() {
                "input" => {
                    let input_type = elem.attrs.get("type").map_or("text", String::as_str);
                    match input_type {
                        "text" | "email" | "url" | "search" | "tel" | "password" | "hidden" => {
                            let id = element_id(node, &elem.attrs);
                            let val = ui.data(|d| {
                                d.get_temp::<String>(id)
                                    .unwrap_or_else(|| {
                                        elem.attrs.get("value").cloned().unwrap_or_default()
                                    })
                            });
                            pairs.push((name, val));
                        }
                        "checkbox" => {
                            let id = element_id(node, &elem.attrs);
                            let checked = ui.data(|d| {
                                d.get_temp::<bool>(id).unwrap_or(false)
                            });
                            if checked {
                                let val = elem.attrs.get("value")
                                    .cloned()
                                    .unwrap_or_else(|| "on".to_string());
                                pairs.push((name, val));
                            }
                        }
                        "radio" => {
                            let group_id = egui::Id::new(("radio_group", name.as_str()));
                            let selected = ui.data(|d| {
                                d.get_temp::<String>(group_id).unwrap_or_default()
                            });
                            let value = elem.attrs.get("value").map_or("", String::as_str);
                            if selected == value {
                                pairs.push((name, selected));
                            }
                        }
                        _ => {}
                    }
                }
                "textarea" => {
                    let id = element_id(node, &elem.attrs);
                    let val = ui.data(|d| {
                        d.get_temp::<String>(id).unwrap_or_default()
                    });
                    pairs.push((name, val));
                }
                "select" => {
                    let id = element_id(node, &elem.attrs);
                    let val = ui.data(|d| {
                        d.get_temp::<String>(id).unwrap_or_default()
                    });
                    pairs.push((name, val));
                }
                _ => {}
            }
        }
    }

    pairs.iter()
        .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Resolve style for an element, layering stylesheet rules and inline
/// styles on top of the user-agent defaults.
fn resolve_with_css(
    tag: &str,
    attrs: &std::collections::HashMap<String, String>,
    ctx: &RenderCtx,
    sheet: &Stylesheet,
) -> ResolvedStyle {
    let mut s = style::resolve(tag, ctx.base_font_size, ctx.dark_mode);

    // Apply matching stylesheet rules (sorted by specificity).
    let mut matching: Vec<_> = sheet.rules.iter()
        .filter(|r| r.selector.matches(tag, attrs))
        .collect();
    matching.sort_by_key(|r| r.selector.specificity());
    for rule in matching {
        rule.properties.apply_to(&mut s);
    }

    // Inline style="" overrides everything.
    if let Some(style_attr) = attrs.get("style") {
        let inline = css::parse_inline_style(style_attr);
        inline.apply_to(&mut s);
    }

    s
}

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
fn is_block_child(node: &Node, ctx: &RenderCtx, sheet: &Stylesheet) -> bool {
    match &node.kind {
        NodeKind::Element(elem) => {
            let s = resolve_with_css(&elem.tag, &elem.attrs, ctx, sheet);
            s.block
        }
        _ => false,
    }
}

/// Returns `true` when a node (and all descendants) contain only whitespace.
fn is_whitespace_only(node: &Node, sheet: &Stylesheet) -> bool {
    match &node.kind {
        NodeKind::Text(t) => t.trim().is_empty(),
        NodeKind::Element(elem) => {
            let s = resolve_with_css(&elem.tag, &elem.attrs, &RenderCtx::default(), sheet);
            if s.hidden {
                return true;
            }
            node.children.iter().all(|n| is_whitespace_only(n, sheet))
        }
        NodeKind::Document => node.children.iter().all(|n| is_whitespace_only(n, sheet)),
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
