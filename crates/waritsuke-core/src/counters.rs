//! カウンタの値とラベル参照を、組む前に原稿の順で決める。

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

use crate::engine::{any_inline, visit_inlines};
use crate::{CounterDef, Diagnostic, DiagnosticKind, Document, InlineKind, SourceSpan, format_number};

/// 組版のためにカウンタの値を決める必要があるか。
pub(crate) fn has_counters(doc: &Document) -> bool {
    any_inline(doc, &|k| matches!(k, InlineKind::Step { .. } | InlineKind::Counter(_) | InlineKind::CounterRef(_)))
}

fn report(out: &mut Vec<Diagnostic>, source: SourceSpan, message: crate::Message) {
    out.push(Diagnostic { kind: DiagnosticKind::Input, source, message });
}

type Children = BTreeMap<String, Vec<String>>;
type Values = BTreeMap<String, u32>;

/// 親の指定を検査し、子の一覧に直す。輪に入る前の枝は残す。
fn children(defs: &[CounterDef], stepped: &BTreeSet<&str>, diagnostics: &mut Vec<Diagnostic>) -> Children {
    let mut parents = BTreeMap::new();
    let mut warn = |msg| report(diagnostics, SourceSpan::default(), msg);
    for d in defs {
        match parents.entry(d.name.as_str()) {
            Entry::Vacant(e) => {
                e.insert(d.parent.as_deref());
            }
            Entry::Occupied(_) => warn(crate::Message::CounterDuplicate { name: d.name.clone() }),
        }
    }
    let declared: BTreeSet<_> = parents.keys().copied().collect();
    for (name, parent) in &mut parents {
        if let Some(p) = *parent
            && !declared.contains(p)
            && !stepped.contains(p)
        {
            warn(crate::Message::CounterParentMissing { name: name.to_string(), parent: p.to_string() });
            *parent = None;
        }
    }
    let mut done = BTreeSet::new();
    for name in declared {
        let mut path = Vec::new();
        let mut current = name;
        while !done.contains(current) {
            let Some(&Some(parent)) = parents.get(current) else { break };
            done.insert(current);
            path.push(current);
            current = parent;
        }
        if let Some(i) = path.iter().position(|&n| n == current) {
            for n in &path[i..] {
                warn(crate::Message::CounterCycle { name: n.to_string() });
                parents.insert(n, None);
            }
        }
    }
    let mut children = Children::new();
    for (child, parent) in parents {
        if let Some(p) = parent {
            children.entry(p.into()).or_default().push(child.into());
        }
    }
    children
}

pub(crate) fn validate_declarations(defs: &[CounterDef], diagnostics: &mut Vec<Diagnostic>) {
    children(defs, &BTreeSet::new(), diagnostics);
}

fn step(values: &mut Values, children: &Children, name: &str) {
    *values.entry(name.into()).or_default() += 1;
    let mut pending = vec![name];
    while let Some(n) = pending.pop() {
        if let Some(kids) = children.get(n) {
            for kid in kids {
                values.remove(kid);
                pending.push(kid);
            }
        }
    }
}

fn formatted(values: &Values, name: &str, format: &str) -> String {
    let (a, b, c) = format_number(format, values.get(name).copied().unwrap_or(0));
    format!("{a}{b}{c}")
}

/// 原稿順で値を決め、組む文字列が変わったとき true を返す。
pub(crate) fn resolve_counters(doc: &mut Document, diagnostics: &mut Vec<Diagnostic>) -> bool {
    let mut steps = Vec::new();
    visit_inlines(doc, &mut |k, source| {
        if let InlineKind::Step { counter, label } = k {
            steps.push((counter.clone(), label.clone(), source));
        }
    });
    let stepped = steps.iter().map(|(n, _, _)| n.as_str()).collect();
    let children = children(&doc.counters, &stepped, diagnostics);
    let mut values = Values::new();
    let mut labels = BTreeMap::new();
    for (name, label, source) in steps {
        step(&mut values, &children, &name);
        if let Some(label) = label {
            match labels.entry(label) {
                Entry::Vacant(e) => {
                    e.insert(values.clone());
                }
                Entry::Occupied(e) => {
                    report(diagnostics, source, crate::Message::CounterLabelDuplicate { label: e.key().to_string() })
                }
            }
        }
    }
    values.clear();
    let mut changed = false;
    visit_inlines(doc, &mut |k, source| {
        let (slot, text) = match k {
            InlineKind::Step { counter, .. } => {
                step(&mut values, &children, counter);
                return;
            }
            InlineKind::Counter(r) => (&mut r.text, formatted(&values, &r.counter, &r.format)),
            InlineKind::CounterRef(r) => {
                let text = match labels.get(&r.label) {
                    Some(snapshot) => formatted(snapshot, &r.counter, &r.format),
                    None => {
                        report(diagnostics, source, crate::Message::CounterLabelMissing { label: r.label.clone() });
                        "??".into()
                    }
                };
                (&mut r.text, text)
            }
            _ => return,
        };
        if slot.as_ref() != Some(&text) {
            *slot = Some(text);
            changed = true;
        }
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Block, CounterRefText, CounterText, Direction, FontData, FontSet, Inline, Length, LineSpacing, PageMode,
        PageSpec, Paragraph, Settings,
    };

    fn document(kinds: Vec<InlineKind>) -> Document {
        let font = FontData::new(Vec::new());
        let page = PageSpec {
            mode: PageMode::Unpaged,
            chars_per_line: 20,
            line_spacing: LineSpacing::Pitch(Length::default()),
            color: None,
        };
        let settings = Settings::new(FontSet::new(font.clone(), font), Direction::Yoko, page);
        let inlines = kinds.into_iter().map(|k| Inline::new(k, SourceSpan::default())).collect();
        Document {
            settings,
            counters: Vec::new(),
            blocks: vec![Block::Paragraph(Paragraph { inlines, ..Default::default() })],
            script_lang: None,
            spans: Vec::new(),
        }
    }
    fn advance(counter: &str, label: Option<&str>) -> InlineKind {
        InlineKind::Step { counter: counter.into(), label: label.map(String::from) }
    }
    fn current(counter: &str, format: &str) -> InlineKind {
        InlineKind::Counter(CounterText { counter: counter.into(), format: format.into(), text: None, tcy: false })
    }
    fn reference(label: &str, counter: &str) -> InlineKind {
        InlineKind::CounterRef(CounterRefText {
            label: label.into(),
            counter: counter.into(),
            format: "1".into(),
            text: None,
            tcy: false,
        })
    }
    fn texts(doc: &mut Document) -> Vec<String> {
        let mut values = Vec::new();
        visit_inlines(doc, &mut |kind, _| match kind {
            InlineKind::Counter(c) => values.extend(c.text.clone()),
            InlineKind::CounterRef(c) => values.extend(c.text.clone()),
            _ => {}
        });
        values
    }

    #[test]
    fn counter_formats_and_initial_value() {
        let mut kinds = vec![current("x", "1")];
        kinds.extend((0..3).map(|_| advance("x", None)));
        kinds.extend(["図1", "a", "A", "i", "I", "一", "①", "図"].map(|f| current("x", f)));
        let mut doc = document(kinds);
        let mut diagnostics = vec![];
        assert!(resolve_counters(&mut doc, &mut diagnostics));
        assert!(!resolve_counters(&mut doc, &mut diagnostics));
        assert!(diagnostics.is_empty());
        assert_eq!(texts(&mut doc), ["0", "図3", "c", "C", "iii", "III", "三", "③", "図"]);
    }

    #[test]
    fn descendants_and_forward_snapshots() {
        let mut doc = document(vec![
            reference("fig", "chapter"),
            reference("fig", "figure"),
            advance("section", None),
            advance("figure", Some("fig")),
            advance("chapter", None),
            current("section", "1"),
            current("figure", "1"),
            advance("figure", Some("fig")),
            reference("missing", "figure"),
        ]);
        doc.counters =
            vec![CounterDef::new("figure", Some("section".into())), CounterDef::new("section", Some("chapter".into()))];
        let mut diagnostics = vec![];
        resolve_counters(&mut doc, &mut diagnostics);
        assert_eq!(texts(&mut doc), ["0", "1", "0", "0", "??"]);
        assert_eq!(diagnostics.len(), 2);
        assert!(
            diagnostics[0].message.to_string().contains("fig")
                && diagnostics[1].message.to_string().contains("missing")
        );
    }

    #[test]
    fn invalid_declarations_keep_valid_branches() {
        let mut doc = document(vec![
            advance("leaf", None),
            advance("b", None),
            advance("a", None),
            current("b", "1"),
            current("leaf", "1"),
        ]);
        doc.counters = [("a", "b"), ("b", "a"), ("leaf", "a"), ("leaf", "b"), ("orphan", "unknown")]
            .map(|(c, p)| CounterDef::new(c, Some(p.into())))
            .into();
        let mut diagnostics = vec![];
        resolve_counters(&mut doc, &mut diagnostics);
        assert_eq!(diagnostics.len(), 4);
        assert_eq!(texts(&mut doc), ["1", "0"]);
    }
}
