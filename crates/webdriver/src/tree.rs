//! What is on the screen, as the XML that Appium's clients see.

use std::fmt::Write;

use serde_json::Value;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Area {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Area {
    pub fn read(sides: &Value) -> Self {
        let side = |index: usize| sides[index].as_f64().unwrap_or_default();
        Self { left: side(0), top: side(1), right: side(2), bottom: side(3) }
    }

    pub fn middle(&self) -> (f64, f64) {
        (f64::midpoint(self.left, self.right), f64::midpoint(self.top, self.bottom))
    }

    pub fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    /// What both have, which is empty if that is nothing.
    pub fn within(&self, other: &Self) -> Self {
        let (left, top) = (self.left.max(other.left), self.top.max(other.top));
        Self { left, top, right: self.right.min(other.right).max(left), bottom: self.bottom.min(other.bottom).max(top) }
    }
}

/// One element, in the order of the document.
#[derive(Debug, Clone, Default)]
pub struct Node {
    pub parent: Option<usize>,
    /// Behind the last one that is in it.
    pub end: usize,
    pub name: String,
    pub attributes: Vec<(&'static str, String)>,
    /// What the system knows it by; empty for what is only there to hold the others.
    pub key: String,
    pub area: Area,
    /// Whether it can be scrolled back and forward from where it is.
    pub goes: (bool, bool),
}

impl Node {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(known, _)| *known == name).map(|(_, value)| &**value)
    }

    pub fn is(&self, name: &str) -> bool {
        self.get(name) == Some("true")
    }
}

#[derive(Debug, Clone, Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
}

impl Tree {
    pub fn children(&self, node: usize) -> impl Iterator<Item = usize> {
        let end = self.nodes[node].end;
        let next = move |child: usize| Some(child).filter(|child| *child < end);
        std::iter::successors(next(node + 1), move |child| next(self.nodes[*child].end))
    }

    pub fn around(&self, node: usize) -> impl Iterator<Item = usize> {
        std::iter::successors(self.nodes[node].parent, |node| self.nodes[*node].parent)
    }

    pub fn by_key(&self, key: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.key == key)
    }

    /// The XML of a node and what is in it.
    pub fn source(&self, root: usize) -> String {
        let mut text = "<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>\n".to_owned();
        self.write(root, 0, &mut text);
        text
    }

    /// The source with one more element around all others.
    pub fn source_in(&self, outer: &str) -> String {
        let mut text = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<{outer}>\n");
        self.write(0, 1, &mut text);
        let _ = writeln!(text, "</{outer}>");
        text
    }

    fn write(&self, index: usize, depth: usize, text: &mut String) {
        let node = &self.nodes[index];
        let space = "  ".repeat(depth);
        let _ = write!(text, "{space}<{}", node.name);
        for (name, value) in &node.attributes {
            let _ = write!(text, " {name}=\"{}\"", escaped(value));
        }
        if node.end == index + 1 {
            text.push_str(" />\n");
            return;
        }
        text.push_str(">\n");
        self.children(index).for_each(|child| self.write(child, depth + 1, text));
        let _ = writeln!(text, "{space}</{}>", node.name);
    }
}

fn escaped(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => text.push_str("&amp;"),
            '<' => text.push_str("&lt;"),
            '>' => text.push_str("&gt;"),
            '"' => text.push_str("&quot;"),
            '\n' => text.push_str("&#10;"),
            '\r' => text.push_str("&#13;"),
            '\t' => text.push_str("&#9;"),
            // XML has no way to write these.
            character if character.is_control() || matches!(character, '\u{fffe}' | '\u{ffff}') => text.push('?'),
            character => text.push(character),
        }
    }
    text
}

/// What a class is called as an element of XML.
pub fn tag(class: &str) -> String {
    let fits = |character: char| character.is_alphanumeric() || matches!(character, '.' | '_' | '-');
    let name: String = class.chars().map(|character| if fits(character) { character } else { '.' }).collect();
    let name = name.trim_matches('.');
    if name.starts_with(|first: char| first.is_alphabetic() || first == '_') { name.to_owned() } else { format!("_{name}") }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The depth, the name and the attributes.
    type Told<'a> = (usize, &'a str, &'a [(&'static str, &'a str)]);

    pub fn tree(told: &[Told]) -> Tree {
        let mut nodes: Vec<Node> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        for (index, (depth, name, attributes)) in told.iter().enumerate() {
            open.truncate(*depth);
            nodes.push(Node {
                parent: open.last().copied(),
                end: index + 1,
                name: (*name).to_owned(),
                attributes: attributes.iter().map(|(name, value)| (*name, (*value).to_owned())).collect(),
                key: index.to_string(),
                ..Node::default()
            });
            open.iter().for_each(|outer| nodes[*outer].end = index + 1);
            open.push(index);
        }
        Tree { nodes }
    }

    #[test]
    fn writes_xml_that_can_be_read_again() {
        let tree = tree(&[(0, "a", &[]), (1, "b.C", &[("text", "1 < \"2\"\n&\u{1}")]), (1, "d", &[]), (2, "e", &[])]);
        let expected = "<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>\n<a>\n  <b.C text=\"1 &lt; &quot;2&quot;&#10;&amp;?\" />\n  \
                        <d>\n    <e />\n  </d>\n</a>\n";
        assert_eq!(tree.source(0), expected);
        assert_eq!(tree.children(0).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(tag("android.app.Dialog$1"), "android.app.Dialog.1");
    }
}
