//! The URL rewrites of a taxonomy package, in a compressed trie of their start
//! strings: finding the longest start string that begins a URL takes time linear in
//! the URL, however many start strings there are and however long.
//!
//! The nodes live in one vector and point to their children by index, so building,
//! cloning and dropping the trie never recurse, whatever its depth: start strings
//! that are prefixes of each other nest one level per string.

use std::collections::HashMap;

/// URL start strings and the folder of the archive each maps to.
#[derive(Debug, Clone)]
pub(super) struct Rewrites {
    /// The start strings and their folders; the edges of the trie point into them.
    rewrites: Vec<(String, String)>,
    /// The nodes of the trie; the first is the root.
    nodes: Vec<Node>,
}

/// A node of the trie, reached from its parent through the bytes of its label.
#[derive(Debug, Clone, Default)]
struct Node {
    label: Label,
    /// The indexes of its children in the nodes, sorted by the first byte of their
    /// labels, which differ.
    children: Vec<usize>,
    /// The rewrite whose start string ends at this node.
    rewrite: Option<usize>,
}

/// A slice of a start string, held as a range so that splitting an edge copies no
/// bytes.
#[derive(Debug, Clone, Copy, Default)]
struct Label {
    rewrite: usize,
    start: usize,
    end: usize,
}

impl Default for Rewrites {
    fn default() -> Self {
        Self {
            rewrites: Vec::new(),
            nodes: vec![Node::default()],
        }
    }
}

impl Rewrites {
    pub(super) fn new(folders: HashMap<String, String>) -> Self {
        let mut trie = Self {
            rewrites: folders.into_iter().collect(),
            ..Self::default()
        };
        for rewrite in 0..trie.rewrites.len() {
            trie.insert(rewrite);
        }
        trie
    }

    /// The longest start string that begins `url`, as a slice of it, and its folder.
    pub(super) fn longest_prefix<'u>(&self, url: &'u str) -> Option<(&'u str, &str)> {
        let bytes = url.as_bytes();
        let mut node = 0;
        let mut depth = 0;
        let mut longest = None;
        loop {
            let current = self.nodes.get(node)?;
            if let Some(rewrite) = current.rewrite {
                longest = Some((depth, rewrite));
            }
            let rest = bytes.get(depth..).unwrap_or_default();
            let Some(child) = rest.first().and_then(|byte| self.child(node, *byte)) else {
                break;
            };
            let label = self.label(child);
            if !rest.starts_with(label) {
                break;
            }
            depth = depth.saturating_add(label.len());
            node = child;
        }
        let (length, rewrite) = longest?;
        let (_, folder) = self.rewrites.get(rewrite)?;
        Some((url.get(..length)?, folder.as_str()))
    }

    fn insert(&mut self, rewrite: usize) {
        let length = self.start_string(rewrite).len();
        let mut node = 0;
        let mut depth = 0;
        while depth < length {
            let Some(&byte) = self.start_string(rewrite).get(depth) else {
                return;
            };
            let Some(child) = self.child(node, byte) else {
                self.add_child(
                    node,
                    Label {
                        rewrite,
                        start: depth,
                        end: length,
                    },
                );
                return;
            };
            let rest = self.start_string(rewrite).get(depth..).unwrap_or_default();
            let common = common_length(self.label(child), rest);
            node = if common < self.label(child).len() {
                self.split(node, child, common)
            } else {
                child
            };
            depth = depth.saturating_add(common);
        }
        if let Some(node) = self.nodes.get_mut(node) {
            node.rewrite = Some(rewrite);
        }
    }

    /// Splits the edge to `child` of `parent` after its first `at` bytes, which
    /// leaves a new node between them, and returns it.
    fn split(&mut self, parent: usize, child: usize, at: usize) -> usize {
        let middle = self.nodes.len();
        let Some(node) = self.nodes.get_mut(child) else {
            return child;
        };
        let label = node.label;
        let cut = label.start.saturating_add(at);
        node.label.start = cut;
        self.nodes.push(Node {
            label: Label { end: cut, ..label },
            children: vec![child],
            rewrite: None,
        });
        // The middle node starts with the same byte as the child it replaces, so the
        // children of the parent stay sorted.
        if let Some(slot) = self
            .nodes
            .get_mut(parent)
            .and_then(|parent| parent.children.iter_mut().find(|slot| **slot == child))
        {
            *slot = middle;
        }
        middle
    }

    fn add_child(&mut self, parent: usize, label: Label) {
        let child = self.nodes.len();
        self.nodes.push(Node {
            label,
            children: Vec::new(),
            rewrite: Some(label.rewrite),
        });
        let first = self.label(child).first().copied();
        let position = self.nodes.get(parent).map_or(0, |node| {
            node.children
                .partition_point(|other| self.label(*other).first().copied() < first)
        });
        if let Some(node) = self.nodes.get_mut(parent) {
            node.children.insert(position, child);
        }
    }

    /// The child of `node` whose label starts with `byte`.
    fn child(&self, node: usize, byte: u8) -> Option<usize> {
        let children = &self.nodes.get(node)?.children;
        let position = children
            .binary_search_by_key(&Some(byte), |child| self.label(*child).first().copied())
            .ok()?;
        children.get(position).copied()
    }

    fn label(&self, node: usize) -> &[u8] {
        self.nodes.get(node).map_or(&[], |node| {
            let label = node.label;
            self.start_string(label.rewrite)
                .get(label.start..label.end)
                .unwrap_or_default()
        })
    }

    fn start_string(&self, rewrite: usize) -> &[u8] {
        self.rewrites
            .get(rewrite)
            .map_or(&[], |(start, _)| start.as_bytes())
    }
}

/// The number of bytes `a` and `b` start with in common.
fn common_length(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

#[cfg(test)]
mod tests {
    use std::{process::Command, thread};

    use super::*;

    fn rewrites(pairs: &[(&str, &str)]) -> Rewrites {
        Rewrites::new(
            pairs
                .iter()
                .map(|(start, folder)| ((*start).to_owned(), (*folder).to_owned()))
                .collect(),
        )
    }

    #[test]
    fn the_longest_rewritten_prefix_wins() {
        let rewrites = rewrites(&[
            ("http://a.com/x/é", "t/e/"),
            ("http://a.com/", "t/a/"),
            ("http://a.com/x/", "t/x/"),
            ("http://a.com/y", "t/y/"),
            ("http://b.com/", "t/b/"),
        ]);
        let cases = [
            ("http://a.com/x/b.xsd", Some(("http://a.com/x/", "t/x/"))),
            ("http://a.com/b.xsd", Some(("http://a.com/", "t/a/"))),
            ("http://a.com/x/éb.xsd", Some(("http://a.com/x/é", "t/e/"))),
            // é and ü share their first byte: the edge to é is split inside ü.
            ("http://a.com/x/ü.xsd", Some(("http://a.com/x/", "t/x/"))),
            ("http://a.com/yb.xsd", Some(("http://a.com/y", "t/y/"))),
            ("http://b.com/b.xsd", Some(("http://b.com/", "t/b/"))),
            ("http://a.co", None),
            ("http://c.com/b.xsd", None),
            ("", None),
        ];
        for (url, expected) in cases {
            assert_eq!(rewrites.longest_prefix(url), expected, "{url}");
        }
    }

    #[test]
    fn an_empty_start_string_rewrites_every_url() {
        let rewrites = rewrites(&[("", "t/"), ("http://a.com/", "t/a/")]);
        assert_eq!(rewrites.longest_prefix("urn:x"), Some(("", "t/")));
        assert_eq!(
            rewrites.longest_prefix("http://a.com/b"),
            Some(("http://a.com/", "t/a/"))
        );
        assert_eq!(Rewrites::default().longest_prefix("http://a.com/"), None);
    }

    /// Set when this test binary runs again as a child to build a deep trie on a
    /// small stack, so that a stack overflow aborts the child and not the whole run.
    const DEEP_TRIE_CHILD: &str = "IXTICK_DEEP_TRIE_CHILD";

    #[test]
    fn nested_start_strings_need_little_stack() {
        const NESTED: usize = 16_000;
        if std::env::var_os(DEEP_TRIE_CHILD).is_none() {
            let child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "dts::rewrites::tests::nested_start_strings_need_little_stack",
                    "--exact",
                ])
                .env(DEEP_TRIE_CHILD, "1")
                .output()
                .unwrap();
            assert!(
                child.status.success(),
                "{}",
                String::from_utf8_lossy(&child.stderr)
            );
            return;
        }
        let longest = format!("http://e.com/{}", "a".repeat(NESTED));
        let folders: HashMap<String, String> = (1..=NESTED)
            .map(|length| {
                let start = longest.get(..13 + length).unwrap().to_owned();
                (start, "t/a/".to_owned())
            })
            .collect();
        let reader = thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(move || {
                let rewrites = Rewrites::new(folders);
                let copy = rewrites.clone();
                let found = copy
                    .longest_prefix(&longest)
                    .map(|(prefix, _)| prefix.len());
                drop(rewrites);
                drop(copy);
                found
            });
        assert_eq!(reader.unwrap().join().unwrap(), Some(13 + NESTED));
    }
}
