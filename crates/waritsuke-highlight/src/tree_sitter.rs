//! Tree-sitter（tree-sitter-highlight）で色分けする [`Highlighter`]。feature `languages` で、MIT の文法をいくつか
//! 同梱する（[`TreeSitter::bundled`]）。

use std::collections::HashMap;

use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent};

use crate::{Highlight, Highlighter};

/// Tree-sitter で色分けする。使う側が言語の名前ごとに [`HighlightConfiguration`] を登録する
/// （[`TreeSitter::register`]）。埋め込まれた別の言語（注入）は、その名前で登録した設定で色分けする。捕捉の名前は、文法の色分けの問い合わせ（`highlights.scm`）の名前をそのまま使う。
#[derive(Default)]
pub struct TreeSitter {
    configs: HashMap<String, HighlightConfiguration>,
    /// 登録したすべての設定の捕捉の名前（色分けの番号は、どの言語でもこの並びの番号）。
    names: Vec<String>,
    /// 言語の別名から登録した名前へ（`js` → `javascript` など）。
    aliases: HashMap<String, String>,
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

    /// 言語の名前 `alias` を、登録した名前 `lang` として扱う。
    pub fn alias(&mut self, alias: impl Into<String>, lang: impl Into<String>) -> &mut TreeSitter {
        self.aliases.insert(alias.into(), lang.into());
        self
    }

    /// 言語の名前（大文字・小文字を区別しない。別名もたどる）の設定。
    fn config(&self, lang: &str) -> Option<&HighlightConfiguration> {
        let lang = lang.to_ascii_lowercase();
        let lang = self.aliases.get(&lang).unwrap_or(&lang);
        self.configs.get(lang)
    }

    /// 同梱の文法（どれも MIT）を登録したもの：`rust`（`rs`）・`c`（`h`）・`cpp`（`c++`・`cxx`・`hpp`）・
    /// `python`（`py`）・`javascript`（`js`）・`bash`（`sh`・`shell`）・`json`。
    #[cfg(feature = "languages")]
    pub fn bundled() -> TreeSitter {
        macro_rules! config {
            ($lang:expr, $name:expr, $highlights:expr, $injections:expr, $locals:expr $(,)?) => {
                HighlightConfiguration::new($lang.into(), $name, $highlights, $injections, $locals)
                    .expect("同梱の文法の問い合わせ")
            };
        }
        let mut ts = TreeSitter::new();
        ts.register(
            "rust",
            config!(
                tree_sitter_rust::LANGUAGE,
                "rust",
                tree_sitter_rust::HIGHLIGHTS_QUERY,
                tree_sitter_rust::INJECTIONS_QUERY,
                ""
            ),
        );
        ts.register("c", config!(tree_sitter_c::LANGUAGE, "c", tree_sitter_c::HIGHLIGHT_QUERY, "", ""));
        // C++ の問い合わせは C の問い合わせに足す形で書かれている。
        let cpp = format!("{}\n{}", tree_sitter_cpp::HIGHLIGHT_QUERY, tree_sitter_c::HIGHLIGHT_QUERY);
        ts.register("cpp", config!(tree_sitter_cpp::LANGUAGE, "cpp", &cpp, "", ""));
        ts.register(
            "python",
            config!(tree_sitter_python::LANGUAGE, "python", tree_sitter_python::HIGHLIGHTS_QUERY, "", ""),
        );
        ts.register(
            "javascript",
            config!(
                tree_sitter_javascript::LANGUAGE,
                "javascript",
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                tree_sitter_javascript::INJECTIONS_QUERY,
                tree_sitter_javascript::LOCALS_QUERY,
            ),
        );
        ts.register("bash", config!(tree_sitter_bash::LANGUAGE, "bash", tree_sitter_bash::HIGHLIGHT_QUERY, "", ""));
        ts.register("json", config!(tree_sitter_json::LANGUAGE, "json", tree_sitter_json::HIGHLIGHTS_QUERY, "", ""));
        for (alias, lang) in [
            ("rs", "rust"),
            ("h", "c"),
            ("c++", "cpp"),
            ("cxx", "cpp"),
            ("hpp", "cpp"),
            ("py", "python"),
            ("js", "javascript"),
            ("sh", "bash"),
            ("shell", "bash"),
        ] {
            ts.alias(alias, lang);
        }
        ts
    }
}

impl Highlighter for TreeSitter {
    fn highlight(&self, lang: &str, source: &str) -> Vec<Highlight> {
        let Some(config) = self.config(lang) else { return Vec::new() };
        let mut h = tree_sitter_highlight::Highlighter::new();
        let Ok(events) = h.highlight(config, source.as_bytes(), None, None, |name| self.config(name)) else {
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

    /// 同梱の文法：どの言語も色分けし、別名と大文字の名前でも引ける。
    #[cfg(feature = "languages")]
    #[test]
    fn bundled_languages() {
        let ts = TreeSitter::bundled();
        for (lang, src, word) in [
            ("Rust", "fn main() {}", "fn"),
            ("c", "int main(void) { return 0; }", "return"),
            ("c++", "class A { public: int x; };", "class"),
            ("py", "def f():\n    return 1", "def"),
            ("js", "const x = 1;", "const"),
            ("sh", "if true; then echo a; fi", "if"),
            ("json", "{\"a\": true}", "true"),
        ] {
            let h = ts.highlight(lang, src);
            let at = src.find(word).unwrap();
            assert!(h.iter().any(|h| h.range.start == at), "{lang}: {h:?}");
        }
    }
}
