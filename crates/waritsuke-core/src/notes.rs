//! 注（JLReq §4.2）：組版の前に、注の番号を振り、後注の本文を置くブロックを作る。
//!
//! 番号は文書の順と見出しだけで決まり、ページ分割に依存しない（ページ・見開きごとの番号は、行の中の合印の幅が
//! 番号で変わり、ページ分割と循環するので、文書全体最適化の版まで扱わない）。そのため段落の中間表現を作る前に
//! 決められ、合印は普通の字と同じに段落の中で組める。
//!
//! 注の本文は、別行の引用（[`Quote`]）にして組む：後注は [`Block::Endnotes`] ごとにまとめ、脚注は一つずつ
//! （ページ組版が脚注の領域に行を割り付ける）。

use std::collections::HashMap;

use crate::display::{Diagnostic, DiagnosticKind};
use crate::doc::{Block, Document, Inline, InlineKind, Note, NoteKind, Paragraph, ParagraphStyle, Quote};
use crate::length::{Length, Scaled, Sp};
use crate::settings::{NoteReset, NoteStyle, PageMode};

/// 組版の前に決めた注の情報。
pub(crate) struct Prepared<'a> {
    /// focus の段落番号を保つため、キャプションの注情報は本文の後に並べる。
    pub caption_start: usize,
    /// 文書の段落ごと（[`prepare`] の順）の、その段落の注の番号と、脚注の領域に置く脚注ならその番号
    /// （[`Prepared::footnote`] の添え字）。注の出てくる順。
    numbers: Vec<Vec<u32>>,
    footnote_ids: Vec<Vec<Option<usize>>>,
    /// [`Block::Endnotes`] ごと（出てくる順）と、最後に文書の末尾に置く後注。置く後注がなければ `None`。
    endnotes: Vec<Option<Quote>>,
    /// 注の領域に置く注（横組の脚注・縦組の傍注）と並列注（§4.2.7）。ページありのモード。どちらかは種類で
    /// 分かる（[`placement`]）。
    footnotes: Vec<(NoteKind, Quote)>,
    /// ページなしのモードの、注の領域に置く種類の注：文書の末尾に、後注の後ろにまとめて置く。
    trailing_footnotes: Option<Quote>,
    /// 注の本文から作った段落（番地で引く）の元：注の本文の段落と、インライン要素ごとのその中の番号（番号の字
    /// など、元のない要素は `None`）。構造の節を引き継ぐのに使う。
    origins: HashMap<*const Paragraph, (&'a Paragraph, Vec<Option<usize>>)>,
}

impl<'a> Prepared<'a> {
    /// `k` 番目の段落の注の番号。
    pub fn numbers(&self, k: usize) -> &[u32] {
        self.numbers.get(k).map_or(&[], Vec::as_slice)
    }

    /// 段落 `from` の注を段落 `to` の注の前に移す（同行見出しを後ろの段落と一つに組むとき）。
    pub fn join(&mut self, from: usize, to: usize) {
        fn join<T>(v: &mut [Vec<T>], from: usize, to: usize) {
            if to < v.len() {
                let mut head = std::mem::take(&mut v[from]);
                head.append(&mut v[to]);
                v[to] = head;
            }
        }
        join(&mut self.numbers, from, to);
        join(&mut self.footnote_ids, from, to);
    }

    /// `k` 番目の段落の注の、脚注の領域に置く脚注の番号（注の出てくる順。ほかの注は `None`）。
    pub fn footnote_ids(&self, k: usize) -> &[Option<usize>] {
        self.footnote_ids.get(k).map_or(&[], Vec::as_slice)
    }

    pub fn footnotes(&self) -> &[(NoteKind, Quote)] {
        &self.footnotes
    }

    pub fn trailing_footnotes(&self) -> Option<&Quote> {
        self.trailing_footnotes.as_ref()
    }

    /// 注の本文から作った段落と、その元（[`Prepared::origins`] の欄）。
    pub fn origins(&self) -> impl Iterator<Item = (&Paragraph, &'a Paragraph, &[Option<usize>])> {
        let quotes =
            self.endnotes.iter().flatten().chain(self.footnotes.iter().map(|f| &f.1)).chain(&self.trailing_footnotes);
        quotes.flat_map(|q| q.paragraphs()).filter_map(|p| {
            let (body, map) = self.origins.get(&(p as *const Paragraph))?;
            Some((p, *body, map.as_slice()))
        })
    }

    /// `k` 番目の `Endnotes` に置く後注（`k` が `Endnotes` の数なら、文書の末尾の分）。
    pub fn endnotes(&self, k: usize) -> Option<&Quote> {
        self.endnotes.get(k).and_then(Option::as_ref)
    }
}

/// 番号を振り、後注のブロックを作る。段落は組む順（ブロックの順。見出しの文字列、引用の段落を含み、後注の本文は
/// 含まない）に数える。`measure` は基本版面の行長、`ja_size` は本文の和文の字の大きさ、`resolve` は本文の字の
/// 大きさで長さを解決する。
pub(crate) fn prepare<'a>(
    doc: &'a Document,
    measure: Sp,
    ja_size: Sp,
    resolve: impl Fn(Length) -> Sp,
    diagnostics: &mut Vec<Diagnostic>,
) -> Prepared<'a> {
    let notes = &doc.settings.notes;
    // 注の領域に置くのは、横組の脚注（§4.2.5）と縦組の傍注（§4.2.6）。縦組の脚注・横組の傍注（§4.2.7）は
    // v0.8.0 の作業中。
    let paged = matches!(doc.settings.page.mode, PageMode::Paged { .. });
    let dir = doc.settings.direction;
    let parallel_chars = notes.parallel.chars;
    let mut origins = HashMap::new();
    let mut block = |kind: NoteKind, items: &mut Vec<(u32, &'a Inline, &'a Note)>| {
        let chars = (placement(dir, kind) == Some(Placement::Parallel)).then_some(parallel_chars);
        note_block(doc, notes.style(kind), chars, items, measure, ja_size, &resolve, &mut origins)
    };
    let mut st = State::default();
    let mut endnotes = Vec::new();
    let mut footnotes = Vec::new();
    let mut caption_numbers = Vec::new();
    let mut caption_ids = Vec::new();
    for b in &doc.blocks {
        if matches!(b, Block::Endnotes) {
            endnotes.push(block(NoteKind::Endnote, &mut st.endnotes));
            continue;
        }
        let level = match b {
            Block::Heading(h) => Some(h.level),
            Block::TitlePage(t) => t
                .content
                .iter()
                .filter_map(|i| match i {
                    crate::TitleItem::Heading(h) => Some(h.level),
                    _ => None,
                })
                .min(),
            _ => None,
        };
        if let Some(level) = level {
            for (k, kind) in KINDS.iter().enumerate() {
                if let NoteReset::Heading(at) = notes.style(*kind).numbering.reset
                    && level <= at
                {
                    st.counters[k] = 0;
                }
            }
        }
        for (p, caption) in note_paragraphs(b) {
            let mut nums = Vec::new();
            let mut ids = Vec::new();
            for inline in &p.inlines {
                let InlineKind::Note(note) = &inline.kind else { continue };
                let c = &mut st.counters[KINDS.iter().position(|&k| k == note.kind).expect("四つの種類")];
                *c += 1;
                nums.push(*c);
                let mut id = None;
                match note.kind {
                    NoteKind::Endnote => st.endnotes.push((*c, inline, note)),
                    k => match placement(dir, k) {
                        Some(_) if paged => {
                            id = Some(footnotes.len());
                            footnotes.extend(block(k, &mut vec![(*c, inline, note)]).map(|q| (k, q)));
                        }
                        Some(_) => st.footnotes.push((*c, inline, note)),
                        None => diagnostics.push(Diagnostic {
                            kind: DiagnosticKind::Input,
                            source: inline.source,
                            message: crate::Message::HeadnoteInYoko,
                        }),
                    },
                }
                ids.push(id);
                if note.body.iter().any(|b| b.inlines.iter().any(|i| matches!(i.kind, InlineKind::Note(_)))) {
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Input,
                        source: inline.source,
                        message: crate::Message::NestedNote,
                    });
                }
            }
            if caption {
                caption_numbers.push(nums);
                caption_ids.push(ids);
            } else {
                st.numbers.push(nums);
                st.ids.push(ids);
            }
        }
    }
    endnotes.push(block(NoteKind::Endnote, &mut st.endnotes));
    // ページなしのモード：注の領域・並列注に置く注は、後注と同じ形で文書の末尾にまとめる。
    let trailing_footnotes = block(NoteKind::Endnote, &mut st.footnotes);
    let caption_start = st.numbers.len();
    st.numbers.extend(caption_numbers);
    st.ids.extend(caption_ids);
    Prepared {
        caption_start,
        numbers: st.numbers,
        footnote_ids: st.ids,
        endnotes,
        footnotes,
        trailing_footnotes,
        origins,
    }
}

/// [`prepare`] の途中の状態。
#[derive(Default)]
struct State<'a> {
    counters: [u32; 4],
    numbers: Vec<Vec<u32>>,
    ids: Vec<Vec<Option<usize>>>,
    /// まだ置いていない後注と、ページなしのモードの脚注（番号、合印、注）。
    endnotes: Vec<(u32, &'a Inline, &'a Note)>,
    footnotes: Vec<(u32, &'a Inline, &'a Note)>,
}

/// 後注のほかの注の置き場所。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placement {
    /// 段の末尾の注の領域（横組の脚注 §4.2.5、縦組の傍注 §4.2.6）。
    Area,
    /// 本文と並ぶ並列注の領域（縦組の頭注・脚注、横組の傍注。§4.2.7）。
    Parallel,
}

/// 種類 `kind` の注の置き場所。後注と、横組の頭注（ない）は `None`。
pub(crate) fn placement(direction: crate::Direction, kind: NoteKind) -> Option<Placement> {
    use crate::Direction::{Tate, Yoko};
    match (direction, kind) {
        (_, NoteKind::Endnote) | (Yoko, NoteKind::Headnote) => None,
        (Yoko, NoteKind::Footnote) | (Tate, NoteKind::Sidenote) => Some(Placement::Area),
        (Yoko, NoteKind::Sidenote) | (Tate, NoteKind::Footnote | NoteKind::Headnote) => Some(Placement::Parallel),
    }
}

/// 注を集める段落を原稿順に並べる。二つ目の値はキャプションかどうか。
fn note_paragraphs(b: &Block) -> Vec<(&Paragraph, bool)> {
    let mut out = Vec::new();
    match b {
        Block::Paragraph(p) => out.push((p, false)),
        Block::Heading(h) => out.extend(h.paragraphs().map(|p| (p, false))),
        Block::Quote(q) => q.blocks.iter().for_each(|b| out.extend(note_paragraphs(b))),
        Block::Object(o) => out.extend(o.caption.iter().map(|c| (&c.paragraph, true))),
        Block::TitlePage(t) => {
            for i in &t.content {
                match i {
                    crate::TitleItem::Heading(h) => out.extend(h.paragraphs().map(|p| (p, false))),
                    crate::TitleItem::Paragraph(p) => out.push((p, false)),
                    crate::TitleItem::Object(o) => out.extend(o.caption.iter().map(|c| (&c.paragraph, true))),
                    _ => {}
                }
            }
        }
        _ => {}
    }
    out
}

/// 文書にある並列注の種類（並列注の領域を取るかどうか。文書の全体で決める）。
pub(crate) fn parallel_kinds(doc: &Document) -> Vec<NoteKind> {
    let mut kinds = Vec::new();
    for b in &doc.blocks {
        for i in note_paragraphs(b).iter().flat_map(|(p, _)| &p.inlines) {
            if let InlineKind::Note(n) = &i.kind
                && placement(doc.settings.direction, n.kind) == Some(Placement::Parallel)
                && !kinds.contains(&n.kind)
            {
                kinds.push(n.kind);
            }
        }
    }
    kinds
}

const KINDS: [NoteKind; 4] = [NoteKind::Footnote, NoteKind::Endnote, NoteKind::Sidenote, NoteKind::Headnote];

/// 注の本文を、別行の引用と同じブロックにする（後注は JLReq §4.2.4、脚注は §4.2.5）。後注では、引用の仕組み
/// （字を小さくし、行間を狭め、前後の本文との間に基本版面の行間を取り、版面の末尾に来たら末尾に接して置く）が
/// そのまま当てはまる。
///
/// 行長は注の字の大きさの整数倍にし、行末を版面の端に接するように、字下げ（`indent`）を少し増やす。番号の
/// 後ろは注の字の大きさの全角アキ、2 行目以下はさらに全角下げる。
#[allow(clippy::too_many_arguments)]
fn note_block<'a>(
    doc: &Document,
    style: &NoteStyle,
    parallel: Option<u32>,
    pending: &mut Vec<(u32, &'a Inline, &'a Note)>,
    measure: Sp,
    ja_size: Sp,
    resolve: &impl Fn(Length) -> Sp,
    origins: &mut HashMap<*const Paragraph, (&'a Paragraph, Vec<Option<usize>>)>,
) -> Option<Quote> {
    if pending.is_empty() {
        return None;
    }
    let tate = doc.settings.direction == crate::Direction::Tate;
    let size = if style.size.0 > 0 { style.size } else { Scaled::ONE };
    let zw = ja_size.scale(size);
    let indent = resolve(style.indent).max(Sp::ZERO);
    // 並列注は、行長を領域の字数にし、天付き（`indent` だけ下げる）で、番号の後ろは二分アキ、2 行目以下を
    // 下げない（§4.2.7）。ほかは番号の後ろを全角アキにし、2 行目以下を全角下げる。
    let (start, end, hang, kern) = match parallel {
        Some(n) => (Sp::ZERO, measure - Sp(zw.0 * i64::from(n)), Sp::ZERO, zw.half()),
        None => {
            let chars = if zw.0 > 0 { (measure - indent).max(Sp::ZERO).0 / zw.0 } else { 0 };
            (measure - Sp(zw.0 * chars), Sp::ZERO, zw, zw)
        }
    };
    let mut paragraphs = Vec::new();
    let mut maps = Vec::new();
    for (n, mark, note) in pending.drain(..) {
        for (k, body) in note.body.iter().enumerate() {
            let mut inlines = Vec::with_capacity(body.inlines.len() + 2);
            if k == 0 {
                // 縦組では、番号の ASCII の字の並び（アラビア数字など）を縦中横にする。
                let label = style.numbering.label(n);
                let mut rest = label.as_str();
                while let Some(c) = rest.chars().next() {
                    let ascii = tate && c.is_ascii();
                    let k = rest.find(|d: char| (tate && d.is_ascii()) != ascii).unwrap_or(rest.len());
                    let (run, tail) = rest.split_at(k);
                    let kind = if ascii {
                        InlineKind::TateChuYoko(vec![crate::TcyPart::Text(run.into())])
                    } else {
                        InlineKind::Text(run.into())
                    };
                    inlines.push(Inline { kind, source: mark.source, style: Default::default() });
                    rest = tail;
                }
                inlines.push(Inline {
                    kind: InlineKind::Kern(Length::Abs(kern)),
                    source: mark.source,
                    style: Default::default(),
                });
            }
            let mut map = vec![None; inlines.len()];
            for (i, x) in body.inlines.iter().enumerate().filter(|(_, x)| !matches!(x.kind, InlineKind::Note(_))) {
                inlines.push(x.clone());
                map.push(Some(i));
            }
            maps.push((body, map));
            let first_indent = match parallel {
                Some(_) if k == 0 => indent,
                None if k == 0 => -hang,
                _ => Sp::ZERO,
            };
            paragraphs.push(Paragraph {
                inlines,
                tabs: Vec::new(),
                spans: Vec::new(),
                style: ParagraphStyle {
                    start_indent: Length::Abs(hang),
                    end_indent: Length::Abs(Sp::ZERO),
                    first_indent: Some(Length::Abs(first_indent)),
                    ..body.style
                },
            });
        }
    }
    let q = Quote {
        size,
        leading: style.leading,
        start_indent: Length::Abs(start),
        end_indent: Length::Abs(end),
        ..Quote::of_paragraphs(paragraphs)
    };
    // 段落の場所は、引用に入れた後のもの（引用を動かしても変わらない）。
    for (p, origin) in q.paragraphs().zip(maps) {
        origins.insert(p as *const Paragraph, origin);
    }
    Some(q)
}
