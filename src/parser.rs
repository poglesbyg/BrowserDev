//! HTML parser.
//!
//! Wraps `html5ever` to turn a byte stream into our [`dom::Node`] tree.
//! The parser is spec-compliant (html5ever implements the WHATWG
//! parsing algorithm) while our DOM is intentionally simpler — we
//! discard things like processing instructions and comments for now.
//!
//! ## Interior mutability
//!
//! html5ever's `TreeSink` trait takes `&self` for *every* callback,
//! including ones that mutate the tree.  This is a well-known API
//! wart.  We use `UnsafeCell` — the same approach taken by `kuchiki`,
//! `scraper`, and `servo/markup5ever` — with a clear safety
//! invariant: **the `Sink` is only ever accessed from a single
//! thread, during a single synchronous `parse_document` call**.

use std::cell::UnsafeCell;

use html5ever::{
    parse_document,
    tendril::TendrilSink,
    tree_builder::TreeBuilderOpts,
    ParseOpts,
};
use markup5ever::{namespace_url, Attribute, QualName};
use markup5ever::interface::tree_builder::{ElementFlags, NodeOrText, TreeSink};

use crate::dom::{AttrMap, Node};

// ── Public entry point ──────────────────────────────────────────────

/// Parse an HTML string into a [`Node`] tree.
pub fn parse_html(html: &str) -> Node {
    let sink = Sink::new();
    let opts = ParseOpts {
        tree_builder: TreeBuilderOpts {
            drop_doctype: true,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut parser = parse_document(sink, opts);
    parser.process(html.into());
    let sink = parser.finish();

    sink.into_dom()
}

// ── Internal tree sink ──────────────────────────────────────────────

/// Flat arena of nodes built during parsing.
///
/// # Safety invariant
///
/// `data` is only accessed through `&self` during the synchronous,
/// single-threaded `parse_document` call.  No `&mut SinkData` and
/// `&SinkData` references overlap — each `TreeSink` callback runs
/// to completion before the next one is called.
struct Sink {
    data: UnsafeCell<SinkData>,
}

struct SinkData {
    nodes: Vec<SinkNode>,
    document_id: usize,
}

struct SinkNode {
    kind: SinkKind,
    children: Vec<usize>,
    /// The qualified name html5ever assigned to this node.
    /// Only meaningful for `Element` nodes.
    qual_name: QualName,
}

enum SinkKind {
    Document,
    Element { tag: String, attrs: AttrMap },
    Text(String),
}

type Handle = usize;

impl Sink {
    fn new() -> Self {
        let dummy_qn = QualName::new(None, markup5ever::ns!(), markup5ever::local_name!(""));
        let document = SinkNode {
            kind: SinkKind::Document,
            children: Vec::new(),
            qual_name: dummy_qn,
        };
        Self {
            data: UnsafeCell::new(SinkData {
                nodes: vec![document],
                document_id: 0,
            }),
        }
    }

    /// # Safety
    ///
    /// Must only be called during a `TreeSink` callback (single-
    /// threaded, non-reentrant).
    #[allow(unsafe_code)]
    fn data(&self) -> &SinkData {
        unsafe { &*self.data.get() }
    }

    /// # Safety
    ///
    /// Same as [`data`].
    #[allow(unsafe_code, clippy::mut_from_ref)]
    fn data_mut(&self) -> &mut SinkData {
        unsafe { &mut *self.data.get() }
    }

    fn alloc(&self, kind: SinkKind, qual_name: QualName) -> Handle {
        let d = self.data_mut();
        let id = d.nodes.len();
        d.nodes.push(SinkNode { kind, children: Vec::new(), qual_name });
        id
    }

    /// Convert the flat arena into a recursive `Node` tree.
    fn into_dom(self) -> Node {
        let data = self.data.into_inner();
        build_node(&data.nodes, data.document_id)
    }
}

fn dummy_qn() -> QualName {
    QualName::new(None, markup5ever::ns!(), markup5ever::local_name!(""))
}

fn build_node(nodes: &[SinkNode], id: usize) -> Node {
    let sink_node = &nodes[id];
    let children: Vec<Node> = sink_node
        .children
        .iter()
        .map(|&cid| build_node(nodes, cid))
        .collect();

    match &sink_node.kind {
        SinkKind::Document => Node::document(children),
        SinkKind::Element { tag, attrs } => Node::elem(tag.clone(), attrs.clone(), children),
        SinkKind::Text(t) => Node::text(t.clone()),
    }
}

// ── TreeSink implementation ─────────────────────────────────────────

impl TreeSink for Sink {
    type Handle = Handle;
    type Output = Self;
    type ElemName<'a> = &'a QualName where Self: 'a;

    fn finish(self) -> Self::Output {
        self
    }

    fn get_document(&self) -> Handle {
        self.data().document_id
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> &'a QualName {
        &self.data().nodes[*target].qual_name
    }

    fn parse_error(&self, msg: std::borrow::Cow<'static, str>) {
        log::trace!("parse error: {msg}");
    }

    fn create_element(
        &self,
        name: QualName,
        attrs: Vec<Attribute>,
        _flags: ElementFlags,
    ) -> Handle {
        let tag = name.local.to_string();
        let attr_map: AttrMap = attrs
            .into_iter()
            .map(|a| (a.name.local.to_string(), a.value.to_string()))
            .collect();
        self.alloc(SinkKind::Element { tag, attrs: attr_map }, name)
    }

    fn create_comment(&self, _text: html5ever::tendril::StrTendril) -> Handle {
        self.alloc(SinkKind::Text(String::new()), dummy_qn())
    }

    fn create_pi(
        &self,
        _target: html5ever::tendril::StrTendril,
        _data: html5ever::tendril::StrTendril,
    ) -> Handle {
        self.alloc(SinkKind::Text(String::new()), dummy_qn())
    }

    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        let d = self.data_mut();
        match child {
            NodeOrText::AppendNode(id) => {
                d.nodes[*parent].children.push(id);
            }
            NodeOrText::AppendText(text) => {
                let id = {
                    let nid = d.nodes.len();
                    d.nodes.push(SinkNode {
                        kind: SinkKind::Text(text.to_string()),
                        children: Vec::new(),
                        qual_name: dummy_qn(),
                    });
                    nid
                };
                d.nodes[*parent].children.push(id);
            }
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &Handle,
        _prev_element: &Handle,
        child: NodeOrText<Handle>,
    ) {
        self.append(element, child);
    }

    fn append_doctype_to_document(
        &self,
        _name: html5ever::tendril::StrTendril,
        _public_id: html5ever::tendril::StrTendril,
        _system_id: html5ever::tendril::StrTendril,
    ) {
        // Dropped.
    }

    fn get_template_contents(&self, target: &Handle) -> Handle {
        *target
    }

    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        *x == *y
    }

    fn set_quirks_mode(&self, _mode: html5ever::tree_builder::QuirksMode) {}

    fn append_before_sibling(&self, sibling: &Handle, new_node: NodeOrText<Handle>) {
        let child_id = match new_node {
            NodeOrText::AppendNode(id) => id,
            NodeOrText::AppendText(text) => self.alloc(SinkKind::Text(text.to_string()), dummy_qn()),
        };
        let d = self.data_mut();
        for node in &mut d.nodes {
            if let Some(pos) = node.children.iter().position(|&c| c == *sibling) {
                node.children.insert(pos, child_id);
                return;
            }
        }
        let doc_id = d.document_id;
        d.nodes[doc_id].children.push(child_id);
    }

    fn add_attrs_if_missing(&self, target: &Handle, attrs: Vec<Attribute>) {
        let d = self.data_mut();
        if let SinkKind::Element { attrs: ref mut map, .. } = d.nodes[*target].kind {
            for a in attrs {
                map.entry(a.name.local.to_string())
                    .or_insert_with(|| a.value.to_string());
            }
        }
    }

    fn remove_from_parent(&self, target: &Handle) {
        let d = self.data_mut();
        for node in &mut d.nodes {
            node.children.retain(|&c| c != *target);
        }
    }

    fn reparent_children(&self, node: &Handle, new_parent: &Handle) {
        let d = self.data_mut();
        let children: Vec<usize> = d.nodes[*node].children.drain(..).collect();
        d.nodes[*new_parent].children.extend(children);
    }
}

// ── Tests ───────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_trivial_html() {
        let dom = parse_html("<p>Hello</p>");
        let text = dom.text_content();
        assert!(text.contains("Hello"), "got: {text}");
    }

    #[test]
    fn parses_nested_elements() {
        let dom = parse_html("<div><span>A</span><span>B</span></div>");
        let text = dom.text_content();
        assert!(text.contains('A'));
        assert!(text.contains('B'));
    }

    #[test]
    fn preserves_attributes() {
        let dom = parse_html(r#"<a href="https://example.com">link</a>"#);
        let link = dom
            .walk()
            .find(|n| n.is_tag("a"))
            .expect("should find <a>");
        assert_eq!(link.attr("href"), Some("https://example.com"));
    }
}
