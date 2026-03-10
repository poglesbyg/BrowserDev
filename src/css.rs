//! Minimal CSS parser.
//!
//! Parses CSS text (from `<style>` blocks or inline `style` attributes)
//! into a set of property declarations that can override the
//! user-agent defaults in [`crate::style`].
//!
//! Only a small subset of CSS properties is supported — enough to
//! meaningfully improve rendering of real-world pages.

use std::collections::HashMap;

use cssparser::{
    ParseError, Parser, ParserInput, Token,
};

// ── Parsed declarations ────────────────────────────────────────────

/// A bag of CSS property values extracted from a declaration block.
#[derive(Debug, Clone, Default)]
pub struct CssProperties {
    pub color: Option<CssColor>,
    pub background_color: Option<CssColor>,
    pub font_size: Option<f32>,
    pub font_weight: Option<FontWeight>,
    pub font_style: Option<FontStyle>,
    pub text_decoration: Option<TextDecoration>,
    pub display: Option<Display>,
    pub margin_top: Option<f32>,
    pub margin_bottom: Option<f32>,
}

#[derive(Debug, Clone, Copy)]
pub struct CssColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontWeight {
    Normal,
    Bold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontStyle {
    Normal,
    Italic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextDecoration {
    None,
    Underline,
    LineThrough,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display {
    Block,
    Inline,
    None,
}

// ── Stylesheet: selector → properties ──────────────────────────────

/// A very simple parsed stylesheet: maps CSS selectors to properties.
///
/// Only tag-name selectors, class selectors (`.foo`), and id selectors
/// (`#foo`) are supported. No combinators, pseudo-classes, or
/// media queries.
#[derive(Debug, Clone, Default)]
pub struct Stylesheet {
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub selector: Selector,
    pub properties: CssProperties,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selector {
    /// Tag name selector, e.g. `p`, `h1`.
    Tag(String),
    /// Class selector, e.g. `.highlight`.
    Class(String),
    /// ID selector, e.g. `#main`.
    Id(String),
    /// Universal `*`.
    Universal,
}

impl Selector {
    /// Does this selector match the given element?
    pub fn matches(
        &self,
        tag: &str,
        attrs: &HashMap<String, String>,
    ) -> bool {
        match self {
            Selector::Tag(t) => t.eq_ignore_ascii_case(tag),
            Selector::Class(c) => {
                attrs.get("class").map_or(false, |classes| {
                    classes.split_ascii_whitespace().any(|cls| cls == c.as_str())
                })
            }
            Selector::Id(id) => {
                attrs.get("id").map_or(false, |eid| eid == id.as_str())
            }
            Selector::Universal => true,
        }
    }

    /// Rough specificity: id > class > tag > universal.
    pub fn specificity(&self) -> u32 {
        match self {
            Selector::Id(_) => 100,
            Selector::Class(_) => 10,
            Selector::Tag(_) => 1,
            Selector::Universal => 0,
        }
    }
}

// ── Parse a `<style>` block ────────────────────────────────────────

/// Parse a CSS stylesheet string into a [`Stylesheet`].
pub fn parse_stylesheet(css: &str) -> Stylesheet {
    let mut rules = Vec::new();
    let mut input = ParserInput::new(css);
    let mut parser = Parser::new(&mut input);

    loop {
        parser.skip_whitespace();
        if parser.is_exhausted() {
            break;
        }

        // Try to parse a rule: selector { declarations }
        if let Ok(rule) = parse_rule(&mut parser) {
            rules.push(rule);
        } else {
            // Skip the rest of this rule on error.
            let _ = skip_until_after_block(&mut parser);
        }
    }

    Stylesheet { rules }
}

fn parse_rule<'i>(parser: &mut Parser<'i, '_>) -> Result<Rule, ParseError<'i, ()>> {
    let selector = parse_selector(parser)?;
    let properties = parse_declaration_block(parser)?;
    Ok(Rule { selector, properties })
}

fn parse_selector<'i>(parser: &mut Parser<'i, '_>) -> Result<Selector, ParseError<'i, ()>> {
    parser.skip_whitespace();
    let token = parser.next()?.clone();
    match &token {
        Token::Ident(name) => Ok(Selector::Tag(name.to_string())),
        Token::IDHash(name) => Ok(Selector::Id(name.to_string())),
        Token::Delim('.') => {
            let name = parser.expect_ident()?.to_string();
            Ok(Selector::Class(name))
        }
        Token::Delim('*') => Ok(Selector::Universal),
        _ => Err(parser.new_basic_unexpected_token_error(token).into()),
    }
}

fn parse_declaration_block<'i>(
    parser: &mut Parser<'i, '_>,
) -> Result<CssProperties, ParseError<'i, ()>> {
    let mut props = CssProperties::default();

    parser.expect_curly_bracket_block()?;

    // Parse inside the curly braces.
    let _ = parser.parse_nested_block(|parser| -> Result<(), ParseError<'i, ()>> {
        loop {
            parser.skip_whitespace();
            if parser.is_exhausted() {
                break;
            }

            // Try to consume a declaration.
            let result: Result<(), ParseError<'i, ()>> = parser.try_parse(|parser| {
                let name = parser.expect_ident()?.to_string();
                parser.expect_colon()?;
                parse_value(parser, &name, &mut props);
                // Consume optional semicolon.
                let _ = parser.try_parse(Parser::expect_semicolon);
                Ok(())
            });

            if result.is_err() {
                // Skip to next semicolon or end of block.
                while let Ok(token) = parser.next() {
                    if matches!(token, Token::Semicolon) {
                        break;
                    }
                }
            }
        }
        Ok(())
    });

    Ok(props)
}

fn skip_until_after_block<'i>(parser: &mut Parser<'i, '_>) -> Result<(), ParseError<'i, ()>> {
    // Skip tokens until we find a block, then skip inside it.
    loop {
        let token = parser.next()?.clone();
        if matches!(token, Token::CurlyBracketBlock) {
            let _ = parser.parse_nested_block(|parser| -> Result<(), ParseError<'i, ()>> {
                while parser.next().is_ok() {}
                Ok(())
            });
            return Ok(());
        }
    }
}

// ── Parse inline `style` attribute ─────────────────────────────────

/// Parse an inline `style="..."` attribute value.
pub fn parse_inline_style(style_attr: &str) -> CssProperties {
    let mut props = CssProperties::default();
    let mut input = ParserInput::new(style_attr);
    let mut parser = Parser::new(&mut input);

    loop {
        parser.skip_whitespace();
        if parser.is_exhausted() {
            break;
        }

        let result: Result<(), ParseError<'_, ()>> = parser.try_parse(|parser| {
            let name = parser.expect_ident()?.to_string();
            parser.expect_colon()?;
            parse_value(parser, &name, &mut props);
            let _ = parser.try_parse(Parser::expect_semicolon);
            Ok(())
        });

        if result.is_err() {
            // Skip to next semicolon.
            while let Ok(token) = parser.next() {
                if matches!(token, Token::Semicolon) {
                    break;
                }
            }
        }
    }

    props
}

// ── Property value parsing ─────────────────────────────────────────

fn parse_value(parser: &mut Parser<'_, '_>, name: &str, props: &mut CssProperties) {
    match name {
        "color" => {
            if let Some(c) = parse_color_value(parser) {
                props.color = Some(c);
            }
        }
        "background-color" => {
            if let Some(c) = parse_color_value(parser) {
                props.background_color = Some(c);
            }
        }
        "font-size" => {
            if let Some(px) = parse_px_value(parser) {
                props.font_size = Some(px);
            }
        }
        "font-weight" => {
            if let Ok(token) = parser.next() {
                match token {
                    Token::Ident(v) => {
                        let v = v.to_string();
                        match v.as_str() {
                            "bold" | "bolder" => props.font_weight = Some(FontWeight::Bold),
                            "normal" | "lighter" => props.font_weight = Some(FontWeight::Normal),
                            _ => {}
                        }
                    }
                    Token::Number { int_value: Some(n), .. } => {
                        let n = *n;
                        if n >= 700 {
                            props.font_weight = Some(FontWeight::Bold);
                        } else {
                            props.font_weight = Some(FontWeight::Normal);
                        }
                    }
                    _ => {}
                }
            }
        }
        "font-style" => {
            if let Ok(Token::Ident(v)) = parser.next() {
                let v = v.to_string();
                match v.as_str() {
                    "italic" | "oblique" => props.font_style = Some(FontStyle::Italic),
                    "normal" => props.font_style = Some(FontStyle::Normal),
                    _ => {}
                }
            }
        }
        "text-decoration" | "text-decoration-line" => {
            if let Ok(Token::Ident(v)) = parser.next() {
                let v = v.to_string();
                match v.as_str() {
                    "underline" => props.text_decoration = Some(TextDecoration::Underline),
                    "line-through" => props.text_decoration = Some(TextDecoration::LineThrough),
                    "none" => props.text_decoration = Some(TextDecoration::None),
                    _ => {}
                }
            }
        }
        "display" => {
            if let Ok(Token::Ident(v)) = parser.next() {
                let v = v.to_string();
                match v.as_str() {
                    "block" => props.display = Some(Display::Block),
                    "inline" => props.display = Some(Display::Inline),
                    "none" => props.display = Some(Display::None),
                    _ => {}
                }
            }
        }
        "margin-top" => {
            if let Some(px) = parse_px_value(parser) {
                props.margin_top = Some(px);
            }
        }
        "margin-bottom" => {
            if let Some(px) = parse_px_value(parser) {
                props.margin_bottom = Some(px);
            }
        }
        "margin" => {
            // Shorthand: just apply to top and bottom for our purposes.
            if let Some(px) = parse_px_value(parser) {
                props.margin_top = Some(px);
                props.margin_bottom = Some(px);
            }
        }
        _ => {
            // Unknown property — skip remaining tokens until semicolon.
        }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn parse_color_value(parser: &mut Parser<'_, '_>) -> Option<CssColor> {
    // Try named colors first, then hex, then rgb().
    let result: Result<CssColor, ParseError<'_, ()>> = parser.try_parse(|parser| {
        let token = parser.next()?.clone();
        match &token {
            Token::Hash(hash) | Token::IDHash(hash) => {
                let hex = hash.to_string();
                parse_hex_color(&hex)
                    .ok_or_else(|| parser.new_basic_unexpected_token_error(token).into())
            }
            Token::Ident(name) => {
                let name = name.to_string();
                named_color(&name)
                    .ok_or_else(|| parser.new_basic_unexpected_token_error(token).into())
            }
            Token::Function(name) if name.eq_ignore_ascii_case("rgb") => {
                parser.parse_nested_block(|parser| -> Result<CssColor, ParseError<'_, ()>> {
                    let r = parse_component(parser)?;
                    consume_comma_or_space(parser);
                    let g = parse_component(parser)?;
                    consume_comma_or_space(parser);
                    let b = parse_component(parser)?;
                    Ok(CssColor { r, g, b, a: 255 })
                })
            }
            Token::Function(name) if name.eq_ignore_ascii_case("rgba") => {
                parser.parse_nested_block(|parser| -> Result<CssColor, ParseError<'_, ()>> {
                    let r = parse_component(parser)?;
                    consume_comma_or_space(parser);
                    let g = parse_component(parser)?;
                    consume_comma_or_space(parser);
                    let b = parse_component(parser)?;
                    consume_comma_or_space(parser);
                    let a_tok = parser.next()?.clone();
                    let a = match &a_tok {
                        Token::Number { value, .. } => (*value * 255.0) as u8,
                        Token::Percentage { unit_value, .. } => (*unit_value * 255.0) as u8,
                        _ => 255,
                    };
                    Ok(CssColor { r, g, b, a })
                })
            }
            _ => Err(parser.new_basic_unexpected_token_error(token).into()),
        }
    });

    result.ok()
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn parse_component<'i>(parser: &mut Parser<'i, '_>) -> Result<u8, ParseError<'i, ()>> {
    parser.skip_whitespace();
    let token = parser.next()?.clone();
    match &token {
        Token::Number { value, .. } => Ok((*value).clamp(0.0, 255.0) as u8),
        Token::Percentage { unit_value, .. } => Ok((*unit_value * 255.0).clamp(0.0, 255.0) as u8),
        _ => Err(parser.new_basic_unexpected_token_error(token).into()),
    }
}

fn consume_comma_or_space(parser: &mut Parser<'_, '_>) {
    parser.skip_whitespace();
    let _ = parser.try_parse(Parser::expect_comma);
    parser.skip_whitespace();
}

fn parse_hex_color(hex: &str) -> Option<CssColor> {
    let hex = hex.trim_start_matches('#');
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some(CssColor { r, g, b, a: 255 })
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(CssColor { r, g, b, a: 255 })
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some(CssColor { r, g, b, a })
        }
        _ => None,
    }
}

fn parse_px_value(parser: &mut Parser<'_, '_>) -> Option<f32> {
    let token = parser.next().ok()?.clone();
    match &token {
        Token::Dimension { value, unit, .. } => {
            let unit = unit.to_string();
            match unit.as_str() {
                "px" => Some(*value),
                "em" | "rem" => Some(*value * 16.0),
                "pt" => Some(*value * 1.333),
                _ => Some(*value),
            }
        }
        Token::Number { value, .. } => {
            // Bare number (often 0).
            Some(*value)
        }
        _ => None,
    }
}

/// A small subset of CSS named colors.
fn named_color(name: &str) -> Option<CssColor> {
    let (r, g, b) = match name.to_ascii_lowercase().as_str() {
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "cyan" | "aqua" => (0, 255, 255),
        "magenta" | "fuchsia" => (255, 0, 255),
        "gray" | "grey" => (128, 128, 128),
        "silver" => (192, 192, 192),
        "maroon" => (128, 0, 0),
        "olive" => (128, 128, 0),
        "navy" => (0, 0, 128),
        "teal" => (0, 128, 128),
        "purple" => (128, 0, 128),
        "orange" => (255, 165, 0),
        "pink" => (255, 192, 203),
        "brown" => (165, 42, 42),
        "lightgray" | "lightgrey" => (211, 211, 211),
        "darkgray" | "darkgrey" => (169, 169, 169),
        "transparent" => return Some(CssColor { r: 0, g: 0, b: 0, a: 0 }),
        "inherit" | "initial" | "unset" => return None,
        _ => return None,
    };
    Some(CssColor { r, g, b, a: 255 })
}

// ── Apply CSS overrides to a ResolvedStyle ─────────────────────────

#[cfg(feature = "gui")]
impl CssProperties {
    /// Merge these CSS properties onto a [`crate::style::ResolvedStyle`],
    /// overriding only the fields that were explicitly set.
    pub fn apply_to(&self, style: &mut crate::style::ResolvedStyle) {
        use egui::{Color32, FontId};

        if let Some(c) = &self.color {
            style.color = Color32::from_rgba_premultiplied(c.r, c.g, c.b, c.a);
        }
        if let Some(px) = self.font_size {
            style.font = FontId::proportional(px);
        }
        if let Some(fw) = self.font_weight {
            style.bold = fw == FontWeight::Bold;
        }
        if let Some(fs) = self.font_style {
            style.italic = fs == FontStyle::Italic;
        }
        if let Some(td) = self.text_decoration {
            match td {
                TextDecoration::Underline => style.underline = true,
                TextDecoration::LineThrough => style.underline = false,
                TextDecoration::None => style.underline = false,
            }
        }
        if let Some(d) = self.display {
            match d {
                Display::Block => style.block = true,
                Display::Inline => style.block = false,
                Display::None => style.hidden = true,
            }
        }
        if let Some(mt) = self.margin_top {
            style.margin_top = mt;
        }
        if let Some(mb) = self.margin_bottom {
            style.margin_bottom = mb;
        }
    }
}

// ── Tests ──────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_inline_color() {
        let props = parse_inline_style("color: red;");
        let c = props.color.unwrap();
        assert_eq!((c.r, c.g, c.b), (255, 0, 0));
    }

    #[test]
    fn parse_inline_hex_color() {
        let props = parse_inline_style("color: #ff8800;");
        let c = props.color.unwrap();
        assert_eq!((c.r, c.g, c.b), (255, 136, 0));
    }

    #[test]
    fn parse_inline_font_weight() {
        let props = parse_inline_style("font-weight: bold;");
        assert_eq!(props.font_weight, Some(FontWeight::Bold));
    }

    #[test]
    fn parse_inline_display_none() {
        let props = parse_inline_style("display: none;");
        assert_eq!(props.display, Some(Display::None));
    }

    #[test]
    fn parse_stylesheet_basic() {
        let css = "h1 { color: blue; font-weight: bold; } p { margin-top: 10px; }";
        let sheet = parse_stylesheet(css);
        assert_eq!(sheet.rules.len(), 2);
        assert_eq!(sheet.rules[0].selector, Selector::Tag("h1".into()));
        let c = sheet.rules[0].properties.color.unwrap();
        assert_eq!((c.r, c.g, c.b), (0, 0, 255));
        assert_eq!(sheet.rules[1].properties.margin_top, Some(10.0));
    }

    #[test]
    fn parse_class_selector() {
        let css = ".highlight { color: yellow; }";
        let sheet = parse_stylesheet(css);
        assert_eq!(sheet.rules.len(), 1);
        assert_eq!(sheet.rules[0].selector, Selector::Class("highlight".into()));
    }

    #[test]
    fn parse_rgb_function() {
        let props = parse_inline_style("color: rgb(100, 200, 50);");
        let c = props.color.unwrap();
        assert_eq!((c.r, c.g, c.b), (100, 200, 50));
    }

    #[test]
    fn hex_shorthand() {
        let props = parse_inline_style("color: #abc;");
        let c = props.color.unwrap();
        assert_eq!((c.r, c.g, c.b), (170, 187, 204));
    }
}
