//! A small XML element tree shared by the MODS writer and reader.
//!
//! The writer builds a tree of [`Element`]s and serializes it with the
//! `mods:` prefix; the reader parses a document into the same tree, with
//! namespace prefixes removed from element and attribute names.

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::error::{MarcError, Result};

/// An XML element: a name, attributes in document order, the text directly
/// inside it, and child elements.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Element {
    pub(super) name: String,
    pub(super) attrs: Vec<(String, String)>,
    pub(super) text: String,
    pub(super) children: Vec<Element>,
}

impl Element {
    /// An element with no attributes, text, or children.
    pub(super) fn new(name: &str) -> Self {
        Element {
            name: name.to_string(),
            ..Element::default()
        }
    }

    /// An element holding `text`.
    pub(super) fn text(name: &str, text: impl Into<String>) -> Self {
        Element {
            name: name.to_string(),
            text: text.into(),
            ..Element::default()
        }
    }

    /// Add an attribute, replacing an existing one with the same name.
    pub(super) fn attr(mut self, key: &str, value: impl Into<String>) -> Self {
        self.set_attr(key, value);
        self
    }

    /// Set an attribute, replacing an existing one with the same name.
    pub(super) fn set_attr(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        if let Some(slot) = self.attrs.iter_mut().find(|(k, _)| k == key) {
            slot.1 = value;
        } else {
            self.attrs.push((key.to_string(), value));
        }
    }

    /// Add a child element.
    pub(super) fn child(mut self, child: Element) -> Self {
        self.children.push(child);
        self
    }

    /// Add a child element.
    pub(super) fn push(&mut self, child: Element) {
        self.children.push(child);
    }

    /// Add a child holding `text`, unless `text` is empty.
    pub(super) fn push_text(&mut self, name: &str, text: &str) {
        if !text.is_empty() {
            self.children.push(Element::text(name, text));
        }
    }

    /// The value of an attribute.
    pub(super) fn get(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// The child elements named `name`.
    pub(super) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The first child element named `name`.
    pub(super) fn first(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    /// The text of the first child element named `name`.
    pub(super) fn text_of(&self, name: &str) -> Option<&str> {
        self.first(name).map(|c| c.text.as_str())
    }

    /// Whether the element has neither text nor children.
    pub(super) fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.children.is_empty()
    }

    /// Whether the element holds content: text (whitespace counts under
    /// `xml:space="preserve"`), a child that holds content, or an
    /// `xlink:href`, which gives content by reference. Attributes such as
    /// `type` or `unit` only qualify content, so an element with nothing but
    /// those is empty.
    fn has_content(&self) -> bool {
        let attr = |name: &str| {
            self.attrs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        let text = if attr("xml:space") == Some("preserve") {
            self.text.as_str()
        } else {
            self.text.trim()
        };
        !text.is_empty()
            || attr("xlink:href").is_some_and(|href| !href.is_empty())
            || self.children.iter().any(Element::has_content)
    }

    /// Write the element, indented by `depth` levels, with the `mods:`
    /// prefix on every element name. An element without content (see
    /// [`Element::has_content`]) is not written.
    pub(super) fn write(&self, out: &mut String, depth: usize) -> Result<()> {
        use crate::xml_escape::{escape_attribute, escape_text};
        if !self.has_content() {
            return Ok(());
        }
        for _ in 0..depth {
            out.push_str("  ");
        }
        out.push_str("<mods:");
        out.push_str(&self.name);
        for (key, value) in &self.attrs {
            out.push(' ');
            out.push_str(key);
            out.push_str("=\"");
            escape_attribute(out, value)?;
            out.push('"');
        }
        if self.children.is_empty() {
            out.push('>');
            escape_text(out, &self.text)?;
        } else {
            out.push_str(">\n");
            for child in &self.children {
                child.write(out, depth + 1)?;
            }
            for _ in 0..depth {
                out.push_str("  ");
            }
        }
        out.push_str("</mods:");
        out.push_str(&self.name);
        out.push_str(">\n");
        Ok(())
    }
}

/// Remove whitespace at either end of `text` when it holds a line break.
fn trim_indentation(text: &mut String) {
    let is_ws = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r');
    let end = text.trim_end_matches(is_ws).len();
    if text[end..].contains(['\n', '\r']) {
        text.truncate(end);
    }
    let start = text.len() - text.trim_start_matches(is_ws).len();
    if text[..start].contains(['\n', '\r']) {
        text.drain(..start);
    }
}

/// The local part of an XML name: `mods:title` and `title` both give `title`.
fn local_name(name: &str) -> String {
    name.split_once(':')
        .map_or(name, |(_, local)| local)
        .to_string()
}

fn xml_error(e: impl std::fmt::Display) -> MarcError {
    MarcError::invalid_field_msg(format!("XML read: {e}"))
}

fn start_element(e: &BytesStart<'_>) -> Result<Element> {
    let mut element = Element::new(&local_name(e.name().as_ref()));
    for attr in e.attributes() {
        let attr = attr.map_err(xml_error)?;
        let key = attr.key.as_ref();
        if key == "xmlns" || key.starts_with("xmlns:") {
            continue;
        }
        let value = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(xml_error)?;
        element.attrs.push((local_name(key), value.into_owned()));
    }
    Ok(element)
}

/// The deepest element nesting the reader accepts. MODS nests a few levels
/// (`subject`, `hierarchicalGeographic`, `country`), and wrappers such as an
/// OAI-PMH response add a few more. The limit keeps a hostile document from
/// building a tree deep enough to overflow the stack.
const MAX_DEPTH: usize = 256;

/// Parse an XML document and return its `mods` elements that are not
/// inside another `mods` element, in document order.
///
/// A document whose elements nest more than [`MAX_DEPTH`] deep, or that ends
/// with elements still open, is an error.
pub(super) fn parse_mods_elements(xml: &str) -> Result<Vec<Element>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<Element> = Vec::new();
    let mut found = Vec::new();

    loop {
        match reader.read_event().map_err(xml_error)? {
            Event::Start(e) => {
                if stack.len() >= MAX_DEPTH {
                    return Err(xml_error(format!(
                        "elements nested more than {MAX_DEPTH} deep"
                    )));
                }
                stack.push(start_element(&e)?);
            },
            Event::Empty(e) => {
                let element = start_element(&e)?;
                close(element, &mut stack, &mut found);
            },
            Event::End(_) => {
                if let Some(element) = stack.pop() {
                    close(element, &mut stack, &mut found);
                }
            },
            Event::Text(e) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&e.xml_content(XmlVersion::Implicit1_0));
                }
            },
            Event::CData(e) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&e.xml_content(XmlVersion::Implicit1_0));
                }
            },
            Event::GeneralRef(e) => {
                let c = match e.resolve_char_ref().map_err(xml_error)? {
                    Some(c) => c,
                    None => match &*e {
                        "amp" => '&',
                        "lt" => '<',
                        "gt" => '>',
                        "apos" => '\'',
                        "quot" => '"',
                        other => {
                            return Err(MarcError::invalid_field_msg(format!(
                                "Unknown XML entity: &{other};"
                            )));
                        },
                    },
                };
                if let Some(top) = stack.last_mut() {
                    top.text.push(c);
                }
            },
            Event::Eof => break,
            _ => {},
        }
    }
    if let Some(open) = stack.last() {
        return Err(xml_error(format!("document ends inside <{}>", open.name)));
    }
    Ok(found)
}

/// Attach a finished element to its parent, or keep it when it is a
/// `mods` element outside any other `mods` element. A leaf element's text
/// loses whitespace at either end that holds a line break, the indentation
/// a pretty-printer adds, unless the element has `xml:space="preserve"`.
fn close(mut element: Element, stack: &mut [Element], found: &mut Vec<Element>) {
    if element.children.is_empty() && element.get("space") != Some("preserve") {
        trim_indentation(&mut element.text);
    }
    let inside_mods = stack.iter().any(|e| e.name == "mods");
    if element.name == "mods" && !inside_mods {
        found.push(element);
    } else if inside_mods && let Some(parent) = stack.last_mut() {
        parent.children.push(element);
    }
}
