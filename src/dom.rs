//! Document Object Model.
//!
//! A lightweight DOM tree used as the intermediate representation
//! between the HTML parser and the renderer.  Intentionally simple —
//! we model only what we can render today and grow the tree as
//! capabilities are added.

use std::collections::HashMap;
use std::fmt;

// ── Node ────────────────────────────────────────────────────────────

/// A single node in the DOM tree.
#[derive(Debug, Clone)]
pub struct Node {
    pub kind: NodeKind,
    pub children: Vec<Node>,
}

/// Discriminant for the three node flavours we support.
#[derive(Debug, Clone)]
pub enum NodeKind {
    /// Root of the document.
    Document,
    /// An HTML element (`<p>`, `<a>`, `<div>`, …).
    Element(ElementData),
    /// Raw character data between tags.
    Text(String),
}

/// Tag name + attribute map for an element node.
#[derive(Debug, Clone)]
pub struct ElementData {
    pub tag: String,
    pub attrs: AttrMap,
}

/// Attribute storage — preserves insertion order is not required,
/// so a plain `HashMap` is fine.
pub type AttrMap = HashMap<String, String>;

// ── Constructors ────────────────────────────────────────────────────

impl Node {
    /// Create a `Document` root.
    pub fn document(children: Vec<Node>) -> Self {
        Self { kind: NodeKind::Document, children }
    }

    /// Create an `Element` node.
    pub fn elem(tag: impl Into<String>, attrs: AttrMap, children: Vec<Node>) -> Self {
        Self {
            kind: NodeKind::Element(ElementData { tag: tag.into(), attrs }),
            children,
        }
    }

    /// Create a `Text` node.
    pub fn text(content: impl Into<String>) -> Self {
        Self { kind: NodeKind::Text(content.into()), children: Vec::new() }
    }
}

// ── Accessors ───────────────────────────────────────────────────────

impl Node {
    /// Returns the tag name if this is an element, `None` otherwise.
    pub fn tag(&self) -> Option<&str> {
        match &self.kind {
            NodeKind::Element(e) => Some(&e.tag),
            _ => None,
        }
    }

    /// Look up an attribute value.
    pub fn attr(&self, key: &str) -> Option<&str> {
        match &self.kind {
            NodeKind::Element(e) => e.attrs.get(key).map(String::as_str),
            _ => None,
        }
    }

    /// Recursively concatenate all descendant text content.
    pub fn text_content(&self) -> String {
        let mut buf = String::new();
        self.collect_text(&mut buf);
        buf
    }

    fn collect_text(&self, buf: &mut String) {
        match &self.kind {
            NodeKind::Text(t) => buf.push_str(t),
            _ => {
                for child in &self.children {
                    child.collect_text(buf);
                }
            }
        }
    }

    /// Returns `true` when the tag name matches (case-insensitive).
    pub fn is_tag(&self, name: &str) -> bool {
        self.tag().map_or(false, |t| t.eq_ignore_ascii_case(name))
    }

    /// Depth-first iterator over this node and all descendants.
    pub fn walk(&self) -> Walker<'_> {
        Walker { stack: vec![self] }
    }
}

// ── Display ─────────────────────────────────────────────────────────

impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        pretty_print(self, f, 0)
    }
}

fn pretty_print(node: &Node, f: &mut fmt::Formatter<'_>, depth: usize) -> fmt::Result {
    let indent = "  ".repeat(depth);
    match &node.kind {
        NodeKind::Document => {
            writeln!(f, "{indent}#document")?;
        }
        NodeKind::Element(e) => {
            write!(f, "{indent}<{}", e.tag)?;
            for (k, v) in &e.attrs {
                write!(f, " {k}=\"{v}\"")?;
            }
            writeln!(f, ">")?;
        }
        NodeKind::Text(t) => {
            let trimmed = t.trim();
            if !trimmed.is_empty() {
                writeln!(f, "{indent}\"{trimmed}\"")?;
            }
        }
    }
    for child in &node.children {
        pretty_print(child, f, depth + 1)?;
    }
    Ok(())
}

// ── Walker (depth-first iterator) ───────────────────────────────────

/// Depth-first pre-order iterator over a DOM subtree.
pub struct Walker<'a> {
    stack: Vec<&'a Node>,
}

impl<'a> Iterator for Walker<'a> {
    type Item = &'a Node;

    fn next(&mut self) -> Option<Self::Item> {
        let node = self.stack.pop()?;
        // Push children in reverse so the first child is visited first.
        for child in node.children.iter().rev() {
            self.stack.push(child);
        }
        Some(node)
    }
}

// ── Tests ───────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_content_concatenates_descendants() {
        let tree = Node::elem(
            "p",
            AttrMap::new(),
            vec![
                Node::text("Hello, "),
                Node::elem("strong", AttrMap::new(), vec![Node::text("world")]),
                Node::text("!"),
            ],
        );
        assert_eq!(tree.text_content(), "Hello, world!");
    }

    #[test]
    fn walker_visits_all_nodes() {
        let tree = Node::elem(
            "div",
            AttrMap::new(),
            vec![
                Node::text("a"),
                Node::elem("span", AttrMap::new(), vec![Node::text("b")]),
            ],
        );
        let tags: Vec<_> = tree.walk().filter_map(|n| n.tag()).collect();
        assert_eq!(tags, vec!["div", "span"]);
    }
}
