//! OpenCC s2tw dictionaries, evaluated natively with longest-prefix tries and segmentation.
use std::collections::HashMap;
#[derive(Default)]
struct Node {
    next: HashMap<char, usize>,
    value: Option<String>,
}
struct Trie(Vec<Node>);
impl Trie {
    fn group(group: &serde_json::Value) -> Self {
        let mut trie = Self(vec![Node::default()]);
        for dict in group.as_array().unwrap().iter().rev() {
            for entry in dict.as_str().unwrap().split('|') {
                let mut parts = entry.split(' ');
                let from = parts.next().unwrap();
                let Some(to) = parts.next() else {
                    continue;
                };
                let mut at = 0;
                for c in from.chars() {
                    at = if let Some(next) = trie.0[at].next.get(&c) {
                        *next
                    } else {
                        let next = trie.0.len();
                        trie.0.push(Node::default());
                        trie.0[at].next.insert(c, next);
                        next
                    };
                }
                trie.0[at].value = Some(to.into());
            }
        }
        trie
    }
    fn prefix<'a>(&'a self, text: &str) -> Option<(usize, &'a str)> {
        let mut at = 0;
        let mut found = None;
        for (offset, c) in text.char_indices() {
            let Some(next) = self.0[at].next.get(&c) else {
                break;
            };
            at = *next;
            if let Some(value) = &self.0[at].value {
                found = Some((offset + c.len_utf8(), value.as_str()));
            }
        }
        found
    }
    fn convert(&self, text: &str) -> String {
        let mut out = String::new();
        let mut at = 0;
        while at < text.len() {
            if let Some((length, value)) = self.prefix(&text[at..]) {
                out += value;
                at += length;
            } else {
                let c = text[at..].chars().next().unwrap();
                out.push(c);
                at += c.len_utf8();
            }
        }
        out
    }
    fn segments<'a>(&self, text: &'a str) -> Vec<&'a str> {
        let mut out = vec![];
        let mut at = 0;
        let mut pending = 0;
        while at < text.len() {
            if let Some((length, _)) = self.prefix(&text[at..]) {
                if pending < at {
                    out.push(&text[pending..at]);
                }
                out.push(&text[at..at + length]);
                at += length;
                pending = at;
            } else {
                at += text[at..].chars().next().unwrap().len_utf8();
            }
        }
        if pending < at {
            out.push(&text[pending..at]);
        }
        out
    }
}
struct Converter {
    normal: Vec<Trie>,
    segmentation: Trie,
    chain: Vec<Trie>,
}
pub fn convert(text: &str) -> String {
    static CONVERTER: std::sync::OnceLock<Converter> = std::sync::OnceLock::new();
    let converter = CONVERTER.get_or_init(|| {
        let v: serde_json::Value =
            serde_json::from_slice(include_bytes!("../assets/opencc/s2tw.json")).unwrap();
        Converter {
            normal: v["normalizationChain"]
                .as_array()
                .unwrap()
                .iter()
                .map(Trie::group)
                .collect(),
            segmentation: Trie::group(&v["segmentation"]),
            chain: v["conversionChain"]
                .as_array()
                .unwrap()
                .iter()
                .map(Trie::group)
                .collect(),
        }
    });
    let normalized = converter
        .normal
        .iter()
        .fold(text.to_string(), |s, t| t.convert(&s));
    converter
        .segmentation
        .segments(&normalized)
        .into_iter()
        .map(|s| {
            converter
                .chain
                .iter()
                .fold(s.to_string(), |s, t| t.convert(&s))
        })
        .collect()
}
