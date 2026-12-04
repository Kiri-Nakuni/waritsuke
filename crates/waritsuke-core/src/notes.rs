//! 注（JLReq §4.2）：組版の前に、注の番号を振り、後注の本文を置くブロックを作る。
//!
//! 番号は文書の順と見出しだけで決まり、ページ分割に依存しない（ページ・見開きごとの番号は、行の中の合印の幅が
//! 番号で変わり、ページ分割と循環するので、文書全体最適化の版まで扱わない）。そのため段落の中間表現を作る前に
//! 決められ、合印は普通の字と同じに段落の中で組める。
//!
//! 注の本文は、別行の引用（[`Quote`]）にして組む：後注は [`Block::Endnotes`] ごとにまとめ、脚注は一つずつ
//! （ページ組版が脚注の領域に行を割り付ける）。

use crate::display::{Diagnostic, DiagnosticKind};
use crate::doc::{Block, Document, Inline, InlineKind, Note, NoteKind, Paragraph, ParagraphStyle, Quote};
use crate::length::{Length, Scaled, Sp};
use crate::settings::{NoteReset, NoteStyle, PageMode};

/// 組版の前に決めた注の情報。
pub(crate) struct Prepared {
    /// 文書の段落ごと（[`prepare`] の順）の、その段落の注の番号と、脚注の領域に置く脚注ならその番号
    /// （[`Prepared::footnote`] の添え字）。注の出てくる順。
    numbers: Vec<Vec<u32>>,
    footnote_ids: Vec<Vec<Option<usize>>>,
    /// [`Block::Endnotes`] ごと（出てくる順）と、最後に文書の末尾に置く後注。置く後注がなければ `None`。
    endnotes: Vec<Option<Quote>>,
    /// 注の領域に置く注（横組の脚注・縦組の傍注。ページありのモード）。
    footnotes: Vec<Quote>,
    /// ページなしのモードの、注の領域に置く種類の注：文書の末尾に、後注の後ろにまとめて置く。
    trailing_footnotes: Option<Quote>,
}

impl Prepared {
    /// `k` 番目の段落の注の番号。
    pub fn numbers(&self, k: usize) -> &[u32] {
        self.numbers.get(k).map_or(&[], Vec::as_slice)
    }

    /// `k` 番目の段落の注の、脚注の領域に置く脚注の番号（注の出てくる順。ほかの注は `None`）。
    pub fn footnote_ids(&self, k: usize) -> &[Option<usize>] {
        self.footnote_ids.get(k).map_or(&[], Vec::as_slice)
    }

    pub fn footnotes(&self) -> &[Quote] {
        &self.footnotes
    }

    pub fn trailing_footnotes(&self) -> Option<&Quote> {
        self.trailing_footnotes.as_ref()
    }

    /// `k` 番目の `Endnotes` に置く後注（`k` が `Endnotes` の数なら、文書の末尾の分）。
    pub fn endnotes(&self, k: usize) -> Option<&Quote> {
        self.endnotes.get(k).and_then(Option::as_ref)
    }
}

/// 番号を振り、後注のブロックを作る。段落は組む順（ブロックの順。見出しの文字列、引用の段落を含み、後注の本文は
/// 含まない）に数える。`measure` は基本版面の行長、`ja_size` は本文の和文の字の大きさ、`resolve` は本文の字の
/// 大きさで長さを解決する。
pub(crate) fn prepare(
    doc: &Document,
    measure: Sp,
    ja_size: Sp,
    resolve: impl Fn(Length) -> Sp,
    diagnostics: &mut Vec<Diagnostic>,
) -> Prepared {
    let notes = &doc.settings.notes;
    // 注の領域に置くのは、横組の脚注（§4.2.5）と縦組の傍注（§4.2.6）。縦組の脚注・横組の傍注（§4.2.7）は
    // v0.8.0 の作業中。
    let paged = matches!(doc.settings.page.mode, PageMode::Paged { .. });
    let area = area_kind(doc.settings.direction);
    let area_style = notes.style(area);
    let block = |style: &NoteStyle, items: &mut Vec<(u32, &Inline, &Note)>| {
        note_block(doc, style, items, measure, ja_size, &resolve)
    };
    let mut st = State::default();
    let mut endnotes = Vec::new();
    let mut footnotes = Vec::new();
    for b in &doc.blocks {
        let paragraphs: &[Paragraph] = match b {
            Block::Paragraph(p) => std::slice::from_ref(p),
            Block::Heading(h) => {
                for (k, kind) in KINDS.iter().enumerate() {
                    if let NoteReset::Heading(at) = notes.style(*kind).numbering.reset
                        && h.level <= at
                    {
                        st.counters[k] = 0;
                    }
                }
                std::slice::from_ref(&h.paragraph)
            }
            Block::Quote(q) => &q.paragraphs,
            Block::Endnotes => {
                endnotes.push(block(&notes.endnote, &mut st.endnotes));
                continue;
            }
            Block::BlankLines(_) | Block::PageBreak(_) => continue,
        };
        for p in paragraphs {
            let mut nums = Vec::new();
            let mut ids = Vec::new();
            for inline in &p.inlines {
                let InlineKind::Note(note) = &inline.kind else { continue };
                let c = &mut st.counters[KINDS.iter().position(|&k| k == note.kind).expect("三つの種類")];
                *c += 1;
                nums.push(*c);
                let mut id = None;
                match note.kind {
                    NoteKind::Endnote => st.endnotes.push((*c, inline, note)),
                    k if k == area && paged => {
                        id = Some(footnotes.len());
                        footnotes.extend(block(area_style, &mut vec![(*c, inline, note)]));
                    }
                    k if k == area => st.footnotes.push((*c, inline, note)),
                    NoteKind::Footnote | NoteKind::Sidenote => diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Input,
                        source: inline.source,
                        message: "縦組の脚注と横組の傍注の本文はまだ置けない（合印だけを置く）".into(),
                    }),
                }
                ids.push(id);
                if note.body.iter().any(|b| b.inlines.iter().any(|i| matches!(i.kind, InlineKind::Note(_)))) {
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Input,
                        source: inline.source,
                        message: "注の本文の中の注は無視する".into(),
                    });
                }
            }
            st.numbers.push(nums);
            st.ids.push(ids);
        }
    }
    endnotes.push(block(&notes.endnote, &mut st.endnotes));
    let trailing_footnotes = block(area_style, &mut st.footnotes);
    Prepared { numbers: st.numbers, footnote_ids: st.ids, endnotes, footnotes, trailing_footnotes }
}

/// [`prepare`] の途中の状態。
#[derive(Default)]
struct State<'a> {
    counters: [u32; 3],
    numbers: Vec<Vec<u32>>,
    ids: Vec<Vec<Option<usize>>>,
    /// まだ置いていない後注と、ページなしのモードの脚注（番号、合印、注）。
    endnotes: Vec<(u32, &'a Inline, &'a Note)>,
    footnotes: Vec<(u32, &'a Inline, &'a Note)>,
}

/// 注の領域（ページ組版が段の末尾に置く領域）に置く注の種類：横組は脚注、縦組は傍注。
pub(crate) fn area_kind(direction: crate::Direction) -> NoteKind {
    match direction {
        crate::Direction::Yoko => NoteKind::Footnote,
        crate::Direction::Tate => NoteKind::Sidenote,
    }
}

const KINDS: [NoteKind; 3] = [NoteKind::Footnote, NoteKind::Endnote, NoteKind::Sidenote];

/// 注の本文を、別行の引用と同じブロックにする（後注は JLReq §4.2.4、脚注は §4.2.5）。後注では、引用の仕組み
/// （字を小さくし、行間を狭め、前後の本文との間に基本版面の行間を取り、版面の末尾に来たら末尾に接して置く）が
/// そのまま当てはまる。
///
/// 行長は注の字の大きさの整数倍にし、行末を版面の端に接するように、字下げ（`indent`）を少し増やす。番号の
/// 後ろは注の字の大きさの全角アキ、2 行目以下はさらに全角下げる。
fn note_block(
    doc: &Document,
    style: &NoteStyle,
    pending: &mut Vec<(u32, &Inline, &Note)>,
    measure: Sp,
    ja_size: Sp,
    resolve: &impl Fn(Length) -> Sp,
) -> Option<Quote> {
    if pending.is_empty() {
        return None;
    }
    let tate = doc.settings.direction == crate::Direction::Tate;
    let size = if style.size.0 > 0 { style.size } else { Scaled::ONE };
    let zw = ja_size.scale(size);
    let indent = resolve(style.indent).max(Sp::ZERO);
    let chars = if zw.0 > 0 { (measure - indent).max(Sp::ZERO).0 / zw.0 } else { 0 };
    let start = measure - Sp(zw.0 * chars);
    let mut paragraphs = Vec::new();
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
                    inlines.push(Inline { kind, source: mark.source });
                    rest = tail;
                }
                inlines.push(Inline { kind: InlineKind::Kern(Length::Abs(zw)), source: mark.source });
            }
            inlines.extend(body.inlines.iter().filter(|i| !matches!(i.kind, InlineKind::Note(_))).cloned());
            let first_indent = if k == 0 { -zw } else { Sp::ZERO };
            paragraphs.push(Paragraph {
                inlines,
                style: ParagraphStyle {
                    start_indent: Length::Abs(zw),
                    end_indent: Length::Abs(Sp::ZERO),
                    first_indent: Some(Length::Abs(first_indent)),
                    ..body.style
                },
            });
        }
    }
    Some(Quote {
        paragraphs,
        size,
        leading: style.leading,
        start_indent: Length::Abs(start),
        end_indent: Length::Abs(Sp::ZERO),
    })
}
