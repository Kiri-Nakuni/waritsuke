//! ページ参照・位置に依存する文言の解決と、インライン要素をたどる関数。

use super::*;

/// 組んだ結果 `layout` のアンカーから、ページ参照の番号の字と位置に依存する文言を決めて `doc` に入れる。前と
/// 違うものがあれば `true`。参照先のないものは `missing` に（種類、名前）を足す。
pub fn resolve_refs(doc: &mut Document, layout: &Layout, missing: &mut Vec<(crate::ReferenceKind, String)>) -> bool {
    let find = |name: &str| layout.anchors.iter().find(|a| a.name == name);
    let spread = |page: usize| layout.pages.get(page).and_then(|p| p.place).map_or(page, |p| p.number as usize / 2);
    let mut changed = false;
    visit_inlines(doc, &mut |k, _| {
        let text = match k {
            InlineKind::PageRef(r) => match find(&r.name) {
                Some(a) => match (&r.format, a.folio) {
                    (Some(format), folio) => {
                        let (before, number, after) =
                            crate::format_number(format, folio.map_or(a.page as u32 + 1, |f| f.number));
                        format!("{before}{number}{after}")
                    }
                    (None, Some(f)) => f.label(),
                    (None, None) => (a.page + 1).to_string(),
                },
                None => {
                    missing.push((crate::ReferenceKind::Page, r.name.clone()));
                    "??".into()
                }
            },
            InlineKind::PlaceRef(r) => match (find(&r.name), find(&r.target)) {
                (Some(at), Some(t)) => {
                    let ahead = (t.page, t.offset) < (at.page, at.offset);
                    let pick = |near: &Option<String>, far: &Option<String>, page: &String| {
                        near.as_ref().or(far.as_ref()).unwrap_or(page).clone()
                    };
                    if t.page == at.page {
                        if t.offset < at.offset { r.before.clone() } else { r.after.clone() }
                    } else if spread(t.page) == spread(at.page) {
                        if ahead {
                            pick(&r.spread_before, &r.earlier, &r.before)
                        } else {
                            pick(&r.spread_after, &r.later, &r.after)
                        }
                    } else if ahead {
                        pick(&r.earlier, &None, &r.before)
                    } else {
                        pick(&r.later, &None, &r.after)
                    }
                }
                (_, None) => {
                    missing.push((crate::ReferenceKind::Place, r.target.clone()));
                    r.after.clone()
                }
                (None, Some(_)) => r.after.clone(),
            },
            InlineKind::PageList(r) => page_list(r, &find, missing),
            _ => return,
        };
        let slot = match k {
            InlineKind::PageRef(r) => &mut r.text,
            InlineKind::PlaceRef(r) => &mut r.text,
            InlineKind::PageList(r) => &mut r.text,
            _ => return,
        };
        if slot.as_ref() != Some(&text) {
            changed = true;
            *slot = Some(text);
        }
    });
    changed
}

/// ページ番号の並び（[`crate::PageList`]）の字：同じページは一つにまとめてページの順に並べ、三つ以上続くページを範囲に
/// する。ノンブルを数え直す所（[`crate::Block::Folio`]）は、ページが続いていても範囲をまたがせない。
fn page_list<'l>(
    r: &crate::PageList,
    find: &dyn Fn(&str) -> Option<&'l crate::AnchorPlace>,
    missing: &mut Vec<(crate::ReferenceKind, String)>,
) -> String {
    let mut pages: Vec<(usize, Option<crate::Folio>)> = Vec::new();
    for name in &r.names {
        match find(name) {
            Some(a) => pages.push((a.page, a.folio)),
            None => missing.push((crate::ReferenceKind::Page, name.clone())),
        }
    }
    pages.sort_by_key(|p| p.0);
    pages.dedup_by_key(|p| p.0);
    let label = |(page, folio): (usize, Option<crate::Folio>)| folio.map_or((page + 1).to_string(), |f| f.label());
    // 隣のページとのノンブルの差。書き方が違えば続かない。
    let step = |a: (usize, Option<crate::Folio>), b: (usize, Option<crate::Folio>)| {
        (b.0 == a.0 + 1).then_some(())?;
        match (a.1, b.1) {
            (Some(x), Some(y)) if x.style == y.style => {
                Some(i64::from(y.number) - i64::from(x.number)).filter(|d| d.abs() == 1)
            }
            (None, None) => Some(1),
            _ => None,
        }
    };
    let mut parts = Vec::new();
    let mut k = 0;
    while k < pages.len() {
        let mut j = k;
        if let Some(d) = pages.get(k + 1).and_then(|&next| step(pages[k], next)) {
            while j + 1 < pages.len() && step(pages[j], pages[j + 1]) == Some(d) {
                j += 1;
            }
        }
        if j >= k + 2 {
            parts.push(format!("{}{}{}", label(pages[k]), r.range, label(pages[j])));
        } else {
            parts.extend(pages[k..=j].iter().copied().map(label));
        }
        k = j + 1;
    }
    if parts.is_empty() { "??".into() } else { parts.join(&r.separator) }
}

/// 文書のページ参照の番号の字と位置に依存する文言（[`visit_inlines`] の順）。
pub fn ref_texts(doc: &mut Document) -> Vec<Option<String>> {
    let mut texts = Vec::new();
    visit_inlines(doc, &mut |k, _| match k {
        InlineKind::PageRef(r) => texts.push(r.text.clone()),
        InlineKind::PlaceRef(r) => texts.push(r.text.clone()),
        InlineKind::PageList(r) => texts.push(r.text.clone()),
        _ => {}
    });
    texts
}

/// 解決していないページ参照があるか（[`visit_inlines`] と同じ範囲を、書き換えずに調べる）。
pub fn has_unresolved_refs(doc: &Document) -> bool {
    any_inline(doc, &|k| {
        matches!(k, InlineKind::PlaceRef(_) | InlineKind::PageList(_))
            || matches!(k, InlineKind::PageRef(r) if r.text.is_none())
    })
}

pub fn any_inline(doc: &Document, test: &dyn Fn(&InlineKind) -> bool) -> bool {
    fn para(p: &Paragraph, test: &dyn Fn(&InlineKind) -> bool) -> bool {
        p.inlines
            .iter()
            .any(|i| test(&i.kind) || matches!(&i.kind, InlineKind::Note(n) if n.body.iter().any(|p| para(p,test))))
    }
    fn block(b: &Block, test: &dyn Fn(&InlineKind) -> bool) -> bool {
        let check = |p: &Paragraph| para(p, test);
        let object = |o: &crate::BlockObject| o.caption.as_ref().is_some_and(|c| check(&c.paragraph));
        match b {
            Block::Paragraph(p) => check(p),
            Block::Heading(h) => h.paragraphs().any(check),
            Block::Quote(q) => q.blocks.iter().any(|b| block(b, test)),
            Block::Object(o) => object(o),
            Block::Table(t) => t.paragraphs().any(check),
            Block::TitlePage(t) => t.content.iter().any(|item| match item {
                crate::TitleItem::Heading(h) => h.paragraphs().any(check),
                crate::TitleItem::Paragraph(p) => check(p),
                crate::TitleItem::Object(o) => object(o),
                _ => false,
            }),
            _ => false,
        }
    }
    doc.blocks.iter().any(|b| block(b, test))
}

/// 文書のすべてのインライン要素（見出し・副題・引用・扉・注の本文の中も）を `f` に渡す。
pub fn visit_inlines(doc: &mut Document, f: &mut dyn FnMut(&mut InlineKind, SourceSpan)) {
    fn para(p: &mut Paragraph, f: &mut dyn FnMut(&mut InlineKind, SourceSpan)) {
        for i in &mut p.inlines {
            if let InlineKind::Note(n) = &mut i.kind {
                for q in &mut n.body {
                    para(q, f);
                }
            }
            f(&mut i.kind, i.source);
        }
    }
    fn heading(h: &mut Heading, f: &mut dyn FnMut(&mut InlineKind, SourceSpan)) {
        para(&mut h.paragraph, f);
        if let Some(sub) = &mut h.subtitle {
            para(&mut sub.paragraph, f);
        }
    }
    fn block(b: &mut Block, f: &mut dyn FnMut(&mut InlineKind, SourceSpan)) {
        match b {
            Block::Object(o) => {
                if let Some(c) = &mut o.caption {
                    para(&mut c.paragraph, f);
                }
            }
            Block::Paragraph(p) => para(p, f),
            Block::Heading(h) => heading(h, f),
            Block::Quote(q) => q.blocks.iter_mut().for_each(|b| block(b, f)),
            Block::Table(t) => t.paragraphs_mut(&mut |p| para(p, f)),
            Block::TitlePage(t) => {
                for item in &mut t.content {
                    match item {
                        crate::TitleItem::Heading(h) => heading(h, f),
                        crate::TitleItem::Object(o) => {
                            if let Some(c) = &mut o.caption {
                                para(&mut c.paragraph, f);
                            }
                        }
                        crate::TitleItem::Paragraph(p) => para(p, f),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    for b in &mut doc.blocks {
        block(b, f);
    }
}
