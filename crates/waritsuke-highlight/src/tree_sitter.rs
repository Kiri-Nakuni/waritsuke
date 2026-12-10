//! Tree-sitter（tree-sitter-highlight）で色分けする [`Highlighter`]。

use std::collections::HashMap;

use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent};

use crate::{Highlight, Highlighter};

/// Tree-sitter で色分けする。文法は同梱しない：使う側が言語の名前ごとに [`HighlightConfiguration`] を登録する
/// （[`TreeSitter::register`]）。埋め込まれた別の言語（注入）は、その名前で登録した設定で色分けする。捕捉の名前は、文法の色分けの問い合わせ（`highlights.scm`）の名前をそのまま使う。
#[derive(Default)]
pub struct TreeSitter {
    configs: HashMap<String, HighlightConfiguration>,
    /// 登録したすべての設定の捕捉の名前（色分けの番号は、どの言語でもこの並びの番号）。
    names: Vec<String>,
}

impl TreeSitter {
    pub fn new() -> TreeSitter {
        TreeSitter::default()
    }

    /// 言語 `lang` の色分けの設定を登録する。設定の捕捉の名前は、すべて色分けに使う（注入した言語の番号と
    /// そろえるため、登録した設定をすべて同じ名前の並びで `configure` し直す）。
    pub fn register(&mut self, lang: impl Into<String>, config: HighlightConfiguration) -> &mut TreeSitter {
        for n in config.names() {
            if !self.names.iter().any(|m| m == n) {
                self.names.push((*n).to_owned());
            }
        }
        self.configs.insert(lang.into(), config);
        for c in self.configs.values_mut() {
            c.configure(&self.names);
        }
        self
    }
}

impl Highlighter for TreeSitter {
    fn highlight(&self, lang: &str, source: &str) -> Vec<Highlight> {
        let Some(config) = self.configs.get(lang) else { return Vec::new() };
        let mut h = tree_sitter_highlight::Highlighter::new();
        let Ok(events) = h.highlight(config, source.as_bytes(), None, None, |name| self.configs.get(name)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        for e in events {
            match e {
                Ok(HighlightEvent::HighlightStart(k)) => stack.push(k.0),
                Ok(HighlightEvent::HighlightEnd) => {
                    stack.pop();
                }
                Ok(HighlightEvent::Source { start, end }) => {
                    if let Some(&k) = stack.last() {
                        out.push(Highlight { range: start..end, name: self.names[k].clone() });
                    }
                }
                Err(_) => return Vec::new(),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_keywords() {
        let config = HighlightConfiguration::new(
            tree_sitter_rust::LANGUAGE.into(),
            "rust",
            tree_sitter_rust::HIGHLIGHTS_QUERY,
            tree_sitter_rust::INJECTIONS_QUERY,
            "",
        )
        .expect("rust の設定");
        let mut ts = TreeSitter::new();
        ts.register("rust", config);
        let h = ts.highlight("rust", "fn main() { let x = 1; }");
        assert!(h.iter().any(|h| h.range == (0..2) && h.name.starts_with("keyword")), "{h:?}");
        assert!(ts.highlight("python", "x").is_empty());
    }
}
