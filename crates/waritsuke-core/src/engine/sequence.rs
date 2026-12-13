//! 文書のブロックを、組む段落の並び（[`Source`]）と行の並びの元（[`Slot`]）にする。
//!
//! 段落の番号（`Source` の添え字）は、行の並びの元・行の並び（[`super::flow::Row`]）・組んだ段落
//! （[`super::Entry`]）が共通に使う。

use std::ops::Range;

use super::heading::{CutIn, cut_in, run_in_paragraphs};
use super::table::{CellBlock, CellSeq, TablePrep, TableSeq};
use super::*;

/// 段落の種類。
#[derive(Clone, Copy)]
pub enum Kind<'a> {
    Body,
    Caption(&'a crate::BlockObject, usize),
    Heading(&'a Heading),
    /// 見出しの副題。
    Subtitle(&'a Heading),
    Quote(&'a Quote),
    /// 表の中の段落（こまの中身・隅の見出し・キャプション・表の注）。
    Cell(InTable<'a>),
}

/// 表の中の段落の組み方：字の大きさ（本文に対する比）、組方向、そろえの上書き、包む引用、注の番号（表ごと）。
#[derive(Clone, Copy)]
pub struct InTable<'a> {
    pub scale: Scaled,
    pub direction: Direction,
    pub align: Option<crate::Align>,
    pub quote: Option<&'a Quote>,
    pub numbers: &'a [u32],
}

impl Kind<'_> {
    /// 段抜きの見出し・引用か（段組のときだけ）。
    pub fn spans(self, geometry: &Geometry<'_>) -> bool {
        let span = match self {
            Kind::Heading(h) | Kind::Subtitle(h) => h.span == HeadingSpan::All,
            Kind::Quote(q) => q.span,
            _ => false,
        };
        span && geometry.columns() > 1
    }

    /// 本文に対する字の大きさの比（0 以下の指定は本文と同じ）。
    pub fn scale(self) -> Scaled {
        let size = match self {
            Kind::Body | Kind::Caption(..) => return Scaled::ONE,
            Kind::Heading(h) => h.size,
            Kind::Subtitle(h) => h.subtitle.as_ref().map_or(h.size, |s| s.size),
            Kind::Quote(q) => q.size,
            Kind::Cell(c) => c.scale,
        };
        if size.0 > 0 { size } else { Scaled::ONE }
    }
}

/// 組む段落の一つ。
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub paragraph: &'a Paragraph,
    pub kind: Kind<'a>,
    /// 文書の段落の番号（`Mode::Preview::focus` と注の番号の添え字）。エンジンが作った段落（後注・脚注の本文、
    /// コードの行、キャプション）は `None`。
    pub doc_para: Option<usize>,
    /// コードブロックの行なら、そのコードブロック。
    pub code: Option<&'a crate::CodeBlock>,
    /// 引用の中のブロックなら、包む引用の置き方。
    pub nest: Option<&'a Nest<'a>>,
}

impl<'a> Source<'a> {
    fn new(paragraph: &'a Paragraph, kind: Kind<'a>, doc_para: Option<usize>) -> Self {
        Source { paragraph, kind, doc_para, code: None, nest: None }
    }

    /// 行長と行頭の字下げ（字下げ・字上げ、JLReq §3.5.2。見出し・引用も本文の字の大きさで解決する。引用の段落は
    /// 引用の全体の字下げ・字上げを足す）。段抜きの見出しは、すべての段にわたる行長。
    pub fn shape(&self, s: &Settings, geometry: &Geometry<'_>, resolve: impl Fn(Length) -> Sp) -> (Sp, Sp) {
        let p = self.paragraph;
        let (mut start, mut end) = (resolve(p.style.start_indent), resolve(p.style.end_indent));
        if let Some(l) = p.label() {
            start += resolve(l.width) + resolve(l.gap);
        }
        if let Kind::Quote(q) = self.kind {
            start += resolve(q.start_indent);
            end += resolve(q.end_indent);
        }
        let nested = self.nest.map_or(Sp::ZERO, |n| n.start + n.end);
        let measure = match self.kind {
            // 引用の中の図版のキャプション：図版と同じに、引用の字下げ・字上げの間に置く（行頭の位置は図版が決める）。
            Kind::Caption(o, _) => {
                let wide = o.float.is_some_and(|f| matches!(f.area, crate::FloatArea::Page | crate::FloatArea::Spread));
                let wrap = !wide && o.float.is_some_and(|f| f.wrap.is_some() || s.direction == Direction::Tate);
                let measure = match (o.float.map(|f| f.area), geometry.spread_block()) {
                    (Some(crate::FloatArea::Spread), Some(rect)) => match s.direction {
                        Direction::Yoko => rect.width,
                        Direction::Tate => rect.height,
                    },
                    _ if wide => geometry.span_measure(),
                    _ => geometry.measure(),
                };
                let measure = measure - nested;
                o.length.map_or(if wrap { measure.half() } else { measure }, resolve).min(measure)
            }
            kind if kind.spans(geometry) => geometry.span_measure(),
            _ => geometry.measure(),
        };
        (measure - start - end, start)
    }
}

/// 行の並びの元。
pub enum Slot<'a> {
    /// 段落（[`Source`] の番号）。
    Para(usize),
    /// 中扉の中身の始まりと終わり。
    TitleStart,
    TitleEnd(&'a crate::TitlePage),
    /// 次の要素のページにノンブルを置かない。
    NoFolio,
    /// 次の要素のページからノンブルを数え直す。
    Folio(crate::Numbering),
    PageColor(Option<&'a crate::Fill>),
    /// 浮動体の強制排出（次の要素の前）。
    FloatBarrier,
    /// 分割禁止のまとまりの始まりと終わり。
    /// 組版のエンジンが足したもの（短いコードブロック）なら真。入れ子でも診断を返さない。
    KeepStart(bool),
    KeepEnd,
    /// 後ろの全ページに描く重ねて描くものの終わり（名前）。
    OverlayEnd(&'a str),
    /// 重ねて描くもの（次の要素のページ）。
    Overlay(&'a crate::Overlay),
    /// ブロックの外部オブジェクトと、キャプションの段落の番号と、包む引用（引用の中に置くもの）。
    Object(&'a crate::BlockObject, Option<usize>, Option<&'a Nest<'a>>),
    /// 表（[`Sequence::tables`] の番号）。
    Table(usize),
    /// 空き行の数と、包む引用。
    Blank(u32, Option<&'a Nest<'a>>),
    /// 区切りと、包む引用。
    Separator(&'a crate::Separator, Option<&'a Nest<'a>>),
    /// 改ページ。
    Break(PageBreak),
}

/// 組版のエンジンが文書から作るもの：注の番号と後注・脚注の本文、窓見出し、同行見出し・窓見出しと一つにした
/// 段落、コードブロックの引用（どれもブロックの番号ごと）。[`Sequence`] はここから段落を借りる。
pub struct Derived<'d> {
    pub notes: crate::notes::Prepared<'d>,
    cut_ins: HashMap<usize, CutIn>,
    run_ins: HashMap<usize, (Paragraph, bool)>,
    /// コードブロックごとの、行の段落の引用（引用の中なら、包む引用の大きさと字下げを重ねたもの）と、文書の
    /// いちばん外のブロックの番号。
    codes: HashMap<*const crate::CodeBlock, (Quote, usize)>,
    /// 表ごとの組み方と、いちばん外のブロックの番号。
    tables: HashMap<*const crate::Table, (TablePrep<'d>, usize)>,
    /// 引用ごとの、中の段落の組み方（外側の引用の大きさ・字下げを重ねた、中身のない引用）と置き方。
    nests: HashMap<*const Quote, (Quote, Nest<'d>)>,
}

/// 引用の中のブロックの置き方：外側から重ねた字下げ・字上げと、囲み（字の大きさは引用の組み方が持つ）。
#[derive(Clone, Debug)]
pub struct Nest<'a> {
    /// 行長の始め・終わりからの、中身の下げ（外側の引用の字下げ・字上げと囲みの罫と空きの和）。
    pub start: Sp,
    pub end: Sp,
    /// 囲み（外側から順）。
    pub frames: Vec<FrameBox<'a>>,
}

/// 囲みの一つ：罫の外側の、行長の始め・終わりからの距離と、罫の太さ・罫と中身の間。
#[derive(Clone, Copy, Debug)]
pub struct FrameBox<'a> {
    pub frame: &'a crate::Frame,
    pub start: Sp,
    pub end: Sp,
    pub rule: Sp,
    pub padding: Sp,
}

impl FrameBox<'_> {
    /// 罫の外側から中身までの距離（罫の太さと空き）。
    pub fn inset(&self) -> Sp {
        self.rule + self.padding
    }
}

/// [`Derived::new`] がブロックをたどるときの持ち物。
struct Walk<'d, 'f, 'g, R> {
    s: &'d Settings,
    faces: &'f Fonts<'g>,
    resolve: R,
    diagnostics: &'f mut Vec<Diagnostic>,
    codes: HashMap<*const crate::CodeBlock, (Quote, usize)>,
    tables: HashMap<*const crate::Table, (TablePrep<'d>, usize)>,
    nests: HashMap<*const Quote, (Quote, Nest<'d>)>,
}

impl<'d, R: Fn(Length) -> Sp> Walk<'d, '_, '_, R> {
    /// ブロック `b`（いちばん外のブロックの番号 `bi`）の、コードブロック・表・引用の組み方を作る。`outer` は包む
    /// 引用の組み方と置き方。
    fn block(&mut self, b: &'d Block, bi: usize, outer: Option<&(Quote, Nest<'d>)>) {
        match b {
            Block::Code(c) => {
                let mut q = crate::code::quote(c, self.faces);
                if let Some((oq, on)) = outer {
                    q.size = scale_of(oq.size).scale_by(scale_of(q.size));
                    q.start_indent = Length::Abs(on.start + (self.resolve)(q.start_indent));
                    q.end_indent = Length::Abs(on.end + (self.resolve)(q.end_indent));
                    q.span = oq.span;
                }
                self.codes.insert(c as *const crate::CodeBlock, (q, bi));
            }
            Block::Table(t) => {
                let d = t.style.direction.unwrap_or(self.s.direction);
                let prep = TablePrep::new(t, d, self.s, self.faces, self.diagnostics);
                self.tables.insert(&**t as *const crate::Table, (prep, bi));
            }
            Block::Quote(q) => {
                let (start, end) = outer.map_or((Sp::ZERO, Sp::ZERO), |(_, n)| (n.start, n.end));
                let (start, end) = (start + (self.resolve)(q.start_indent), end + (self.resolve)(q.end_indent));
                let mut frames = outer.map_or_else(Vec::new, |(_, n)| n.frames.clone());
                if let Some(f) = &q.frame {
                    let rule = f.rule.as_ref().map_or(Sp::ZERO, |r| (self.resolve)(r.width));
                    frames.push(FrameBox { frame: f, start, end, rule, padding: (self.resolve)(f.padding) });
                }
                let inset = q.frame.as_ref().map_or(Sp::ZERO, |_| frames.last().expect("足した").inset());
                let scale = outer.map_or(Scaled::ONE, |(o, _)| scale_of(o.size)).scale_by(scale_of(q.size));
                let nest = Nest { start: start + inset, end: end + inset, frames };
                let flat = Quote {
                    size: scale,
                    leading: q.leading,
                    start_indent: Length::Abs(nest.start),
                    end_indent: Length::Abs(nest.end),
                    span: q.span || outer.is_some_and(|(o, _)| o.span),
                    ..Quote::default()
                };
                let here = (flat, nest);
                for inner in &q.blocks {
                    match inner {
                        Block::Paragraph(_)
                        | Block::Quote(_)
                        | Block::Code(_)
                        | Block::Table(_)
                        | Block::Object(_)
                        | Block::Separator(_)
                        | Block::BlankLines(_) => {}
                        // 見出しは見出しの段落を引用の段落として組む。
                        _ => self.diagnostics.push(Diagnostic {
                            kind: DiagnosticKind::Input,
                            source: SourceSpan::default(),
                            message: crate::Message::BlockInQuote,
                        }),
                    }
                    self.block(inner, bi, Some(&here));
                }
                self.nests.insert(q as *const Quote, here);
            }
            _ => {}
        }
    }
}

/// 字の大きさの比（0 以下は本文と同じ）。
fn scale_of(s: Scaled) -> Scaled {
    if s.0 > 0 { s } else { Scaled::ONE }
}

impl<'d> Derived<'d> {
    /// 作り、構造の節（エンジンが作った段落の節は元の段落から）を決める。一つにする段落の注は後ろの段落に
    /// まとめる。
    pub fn new(
        doc: &'d Document,
        faces: &Fonts<'_>,
        formulas: Option<&dyn crate::Formulas>,
        measure: Sp,
        resolve: impl Fn(Length) -> Sp + Copy,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> (Derived<'d>, crate::special::SpecialPlan) {
        let s = &doc.settings;
        let notes = crate::notes::prepare(doc, measure, s.ja_font_size(), resolve, diagnostics);
        // 窓見出し（JLReq §4.1.10）の見出しの行と領域。
        let cut_ins: HashMap<usize, CutIn> = doc
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(bi, b)| match b {
                Block::Heading(h) if h.form == HeadingForm::CutIn => Some((bi, cut_in(h, s, faces, formulas))),
                _ => None,
            })
            .collect();
        // 同行見出し（JLReq §4.1.9）と窓見出しは、すぐ後ろの段落と一つの段落にして組む。
        let run_ins = run_in_paragraphs(doc, &cut_ins);
        // コードブロックは元の行ごとの段落の引用にして組む。表と引用（入れ子も）の組み方も作る。
        let mut walk = Walk {
            s,
            faces,
            resolve,
            diagnostics: &mut *diagnostics,
            codes: HashMap::new(),
            tables: HashMap::new(),
            nests: HashMap::new(),
        };
        for (bi, b) in doc.blocks.iter().enumerate() {
            walk.block(b, bi, None);
        }
        let Walk { codes, tables, nests, .. } = walk;
        let mut derived = Derived { notes, cut_ins, run_ins, codes, tables, nests };
        let specials = derived.specials(doc, diagnostics);
        derived.join_notes(doc);
        (derived, specials)
    }

    /// 構造の節。エンジンが作った段落（窓見出し・同行見出し・注の本文）の節は、元の段落から作る。
    fn specials(&self, doc: &Document, diagnostics: &mut Vec<Diagnostic>) -> crate::special::SpecialPlan {
        let mut specials = crate::special::SpecialPlan::new(doc, diagnostics);
        for (q, bi) in self.codes.values() {
            for p in q.paragraphs() {
                specials.adopt(p, *bi);
            }
        }
        for (t, _) in self.tables.values() {
            t.specials(&mut specials);
        }
        for (bi, (p, with_next)) in &self.run_ins {
            let Block::Heading(h) = &doc.blocks[*bi] else { continue };
            let next = match (with_next, doc.blocks.get(bi + 1)) {
                (true, Some(Block::Paragraph(n))) => Some(Ok(n)),
                _ => None,
            };
            let from: Vec<Result<&Paragraph, usize>> = if self.cut_ins.contains_key(bi) {
                std::iter::once(Err(1)).chain(next).collect()
            } else {
                std::iter::once(Ok(&h.paragraph)).chain(next.map(|n| [Err(1), n]).into_iter().flatten()).collect()
            };
            specials.derive(p, origins(&from));
        }
        for (bi, c) in &self.cut_ins {
            if let Block::Heading(h) = &doc.blocks[*bi] {
                specials.derive(c.paragraph(), origins(&[Ok(&h.paragraph)]));
            }
        }
        for (made, body, map) in self.notes.origins() {
            specials.derive(made, map.iter().map(|m| m.map(|i| (body, i))));
        }
        specials
    }

    /// 一つにする段落の注を、後ろの段落にまとめる（文書の段落の番号は [`Sequence::new`] と同じに数える）。
    fn join_notes(&mut self, doc: &Document) {
        let mut k = 0;
        for (bi, b) in doc.blocks.iter().enumerate() {
            if let (Some((_, true)), Block::Heading(h)) = (self.run_ins.get(&bi), b) {
                self.notes.join(k, k + h.paragraphs().count());
            }
            k += match b {
                Block::Paragraph(_) => 1,
                Block::Heading(h) => h.paragraphs().count(),
                Block::Quote(q) => q.paragraphs().count(),
                Block::TitlePage(t) => t.paragraphs().count(),
                _ => 0,
            };
        }
    }
}

/// 段落の並び `from`（インライン要素を順につないだもの。`Err` は元のない要素の数）の、要素ごとの元。
fn origins<'p>(from: &[Result<&'p Paragraph, usize>]) -> Vec<Option<(&'p Paragraph, usize)>> {
    from.iter()
        .flat_map(|f| match f {
            Ok(p) => (0..p.inlines.len()).map(|i| Some((*p, i))).collect::<Vec<_>>(),
            Err(n) => vec![None; *n],
        })
        .collect()
}

/// 組む段落の並びと、行の並びの元。
pub struct Sequence<'a> {
    pub sources: Vec<Source<'a>>,
    pub order: Vec<Slot<'a>>,
    /// 同行見出しの段落（[`Source`] の番号）の見出し。
    pub run_in_marks: HashMap<usize, &'a Heading>,
    /// 窓見出しと一つにした段落（[`Source`] の番号）の窓見出し。
    pub cut_in_of: HashMap<usize, &'a CutIn>,
    /// 脚注の領域に置く脚注ごとの段落の範囲（行の並びには入れず、ページ組版が脚注の領域に置く）。
    pub foot_paras: Vec<Range<usize>>,
    /// 表（[`Slot::Table`] の番号）。
    pub tables: Vec<TableSeq<'a>>,
}

impl<'a> Sequence<'a> {
    /// 文書のブロックを並べる。ページなしのモード（`unpaged`）では、ブロックごとに区画を改める
    /// （[`crate::Page`]）。
    pub fn new(doc: &'a Document, derived: &'a Derived<'_>, unpaged: bool) -> Self {
        let notes = &derived.notes;
        let mut seq = Sequence {
            sources: Vec::new(),
            order: Vec::with_capacity(doc.blocks.len()),
            run_in_marks: HashMap::new(),
            cut_in_of: HashMap::new(),
            foot_paras: Vec::new(),
            tables: Vec::new(),
        };
        let mut doc_para = 0;
        let mut caption_note = notes.caption_start;
        let mut endnotes = 0;
        // 同行見出しと一つにした段落のブロックの番号。
        let mut joined: Vec<usize> = Vec::new();
        let section = |order: &mut Vec<Slot<'_>>| {
            if unpaged {
                order.push(Slot::Break(PageBreak::Page));
            }
        };
        for (bi, b) in doc.blocks.iter().enumerate() {
            match b {
                Block::Paragraph(_) if joined.contains(&bi) => doc_para += 1,
                // 目次・索引は組む前に置き換えるので、ここには来ない（一番外にないものは組まない）。
                Block::Contents(_) | Block::Index(_) => {}
                Block::Paragraph(p) => {
                    section(&mut seq.order);
                    seq.para(Source::new(p, Kind::Body, Some(doc_para)));
                    doc_para += 1;
                }
                Block::Heading(h) if matches!(h.form, HeadingForm::RunIn | HeadingForm::CutIn) => {
                    section(&mut seq.order);
                    // 段落の番号は、見出しと後ろの段落の二つ分を数える（後ろの段落の番号で組む）。
                    let (p, with_next) = &derived.run_ins[&bi];
                    // 副題は使わない（段落の番号だけ数える）。
                    doc_para += h.paragraphs().count();
                    let k = if *with_next {
                        joined.push(bi + 1);
                        doc_para
                    } else {
                        doc_para - h.paragraphs().count()
                    };
                    seq.run_in_marks.insert(seq.sources.len(), h);
                    if let Some(c) = derived.cut_ins.get(&bi) {
                        seq.cut_in_of.insert(seq.sources.len(), c);
                    }
                    seq.para(Source::new(p, Kind::Body, Some(k)));
                }
                Block::Heading(h) => {
                    section(&mut seq.order);
                    seq.heading(h, &mut doc_para);
                }
                Block::Quote(q) => {
                    section(&mut seq.order);
                    seq.nested(q, doc, derived, &mut doc_para, &mut caption_note);
                }
                Block::Code(c) => {
                    section(&mut seq.order);
                    seq.code(c, derived, None);
                }
                Block::Separator(sep) => {
                    section(&mut seq.order);
                    seq.order.push(Slot::Separator(sep, None));
                }
                Block::Endnotes => {
                    section(&mut seq.order);
                    if let Some(q) = notes.endnotes(endnotes) {
                        seq.quote(q);
                    }
                    endnotes += 1;
                }
                Block::BlankLines(n) => {
                    section(&mut seq.order);
                    seq.order.push(Slot::Blank(*n, None))
                }
                Block::PageBreak(b) => seq.order.push(Slot::Break(*b)),
                Block::NoFolio => seq.order.push(Slot::NoFolio),
                Block::Folio(n) => seq.order.push(Slot::Folio(*n)),
                Block::PageColor(c) => seq.order.push(Slot::PageColor(c.as_ref())),
                Block::FloatBarrier => seq.order.push(Slot::FloatBarrier),
                Block::KeepStart => seq.order.push(Slot::KeepStart(false)),
                Block::KeepEnd => seq.order.push(Slot::KeepEnd),
                Block::Overlay(o) => seq.order.push(Slot::Overlay(o)),
                Block::OverlayEnd(name) => seq.order.push(Slot::OverlayEnd(name)),
                Block::Object(o) => {
                    section(&mut seq.order);
                    seq.object(o, &mut caption_note, None);
                }
                Block::Table(t) => {
                    section(&mut seq.order);
                    seq.table(t, &derived.tables[&(&**t as *const crate::Table)].0, &doc.settings, None);
                }
                Block::TitlePage(t) => {
                    seq.order.push(Slot::Break(PageBreak::Recto));
                    seq.order.push(Slot::TitleStart);
                    for item in &t.content {
                        match item {
                            crate::TitleItem::Heading(h) => seq.heading(h, &mut doc_para),
                            crate::TitleItem::Paragraph(p) => {
                                seq.para(Source::new(p, Kind::Body, Some(doc_para)));
                                doc_para += 1;
                            }
                            crate::TitleItem::BlankLines(n) => seq.order.push(Slot::Blank(*n, None)),
                            crate::TitleItem::Object(o) => seq.object(o, &mut caption_note, None),
                            crate::TitleItem::Overlay(o) => seq.order.push(Slot::Overlay(o)),
                        }
                    }
                    seq.order.push(Slot::TitleEnd(t));
                }
            }
        }
        // 文書の末尾の後注（ページなしのモードの脚注も）は、まとめて一つのブロックとして扱う。
        for q in notes.endnotes(endnotes).into_iter().chain(notes.trailing_footnotes()) {
            section(&mut seq.order);
            seq.quote(q);
        }
        seq.foot_paras = notes
            .footnotes()
            .iter()
            .map(|(_, q)| {
                let from = seq.sources.len();
                seq.sources.extend(q.paragraphs().map(|p| Source::new(p, Kind::Quote(q), None)));
                from..seq.sources.len()
            })
            .collect();
        seq
    }

    /// 段落を足し、行の並びに入れる。
    fn para(&mut self, source: Source<'a>) {
        self.order.push(Slot::Para(self.sources.len()));
        self.sources.push(source);
    }

    /// 注の本文（エンジンが作った引用）の段落を足す。
    fn quote(&mut self, q: &'a Quote) {
        for p in q.paragraphs() {
            self.para(Source::new(p, Kind::Quote(q), None));
        }
    }

    /// 文書の引用 `q` の中のブロックを、入れ子も順に足す（[`Derived`] の組み方で）。
    fn nested(
        &mut self,
        q: &'a Quote,
        doc: &'a Document,
        derived: &'a Derived<'_>,
        doc_para: &mut usize,
        caption_note: &mut usize,
    ) {
        let (flat, nest) = &derived.nests[&(q as *const Quote)];
        let para = |seq: &mut Self, p: &'a Paragraph, doc_para: &mut usize| {
            seq.para(Source { nest: Some(nest), ..Source::new(p, Kind::Quote(flat), Some(*doc_para)) });
            *doc_para += 1;
        };
        for b in &q.blocks {
            match b {
                Block::Paragraph(p) => para(self, p, doc_para),
                Block::Heading(h) => h.paragraphs().for_each(|p| para(self, p, doc_para)),
                Block::Quote(inner) => self.nested(inner, doc, derived, doc_para, caption_note),
                Block::Code(c) => self.code(c, derived, Some(nest)),
                Block::Table(t) => {
                    let prep = &derived.tables[&(&**t as *const crate::Table)].0;
                    // 浮動体の表は引用の外の浮動体として置く。
                    let nest = (!matches!(t.placement, crate::TablePlacement::Float(_))).then_some(nest);
                    self.table(t, prep, &doc.settings, nest);
                }
                Block::Object(o) => self.object(o, caption_note, o.float.is_none().then_some(nest)),
                Block::Separator(sep) => self.order.push(Slot::Separator(sep, Some(nest))),
                Block::BlankLines(n) => self.order.push(Slot::Blank(*n, Some(nest))),
                _ => {}
            }
        }
    }

    /// コードブロックの行を足す（文書の段落に数えない。注・焦点の番号を持たない）。短いものは分割禁止のまとまりにする。
    fn code(&mut self, c: &'a crate::CodeBlock, derived: &'a Derived<'_>, nest: Option<&'a Nest<'a>>) {
        let (q, _) = &derived.codes[&(c as *const crate::CodeBlock)];
        let keep = c.lines.len() > 1 && c.lines.len() <= c.style.keep_lines as usize;
        if keep {
            self.order.push(Slot::KeepStart(true));
        }
        for p in q.paragraphs() {
            self.para(Source { code: Some(c), nest, ..Source::new(p, Kind::Quote(q), None) });
        }
        if keep {
            self.order.push(Slot::KeepEnd);
        }
    }

    /// 見出しを足す。副題は見出しのすぐ後ろの段落（行の並びには入れず、見出しの行取りの中に置く）。
    fn heading(&mut self, h: &'a Heading, doc_para: &mut usize) {
        self.para(Source::new(&h.paragraph, Kind::Heading(h), Some(*doc_para)));
        *doc_para += 1;
        if let Some(sub) = &h.subtitle {
            self.sources.push(Source::new(&sub.paragraph, Kind::Subtitle(h), Some(*doc_para)));
            *doc_para += 1;
        }
    }

    /// 表を足す：こまの中身・隅の見出し・キャプション・表の注の段落は、行の並びには入れず、表と一緒に置く。
    fn table(&mut self, t: &'a crate::Table, prep: &'a TablePrep<'a>, s: &Settings, nest: Option<&'a Nest<'a>>) {
        let k = self.table_seq(t, prep, prep, t.style.direction.unwrap_or(s.direction));
        self.tables[k].nest = nest;
        self.order.push(Slot::Table(k));
    }

    /// 表（組方向 `direction`）の段落を足して [`Sequence::tables`] に入れ、その番号を返す。入れ子の表を先に入れる
    /// （行の並びには入れず、包む表と一緒に置く）。`root` はいちばん外の表のもの（注の番号を持つ）。
    fn table_seq(
        &mut self,
        t: &'a crate::Table,
        prep: &'a TablePrep<'a>,
        root: &'a TablePrep<'a>,
        direction: Direction,
    ) -> usize {
        let size = if t.style.size.0 > 0 { t.style.size } else { Scaled::ONE };
        let note_size = if t.style.note_size.0 > 0 { t.style.note_size } else { size };
        let plain = InTable { scale: size, direction, align: None, quote: None, numbers: &[] };
        let add = |sources: &mut Vec<Source<'a>>, p: &'a Paragraph, cell: InTable<'a>| {
            sources.push(Source::new(p, Kind::Cell(InTable { numbers: root.numbers(p), ..cell }), None));
            sources.len() - 1
        };
        let caption = t.caption.as_ref().map(|c| add(&mut self.sources, &c.paragraph, plain));
        let mut cells = Vec::with_capacity(prep.grid.cells.len());
        for g in &prep.grid.cells {
            let tc: &'a crate::TableCell = g.cell;
            let direction = tc.direction.unwrap_or(direction);
            let align = match g.align(t) {
                crate::CellAlign::Start => None,
                crate::CellAlign::Center => Some(crate::Align::Center),
                crate::CellAlign::End => Some(crate::Align::End),
                crate::CellAlign::Distribute => Some(crate::Align::Distribute),
                _ => Some(crate::Align::Start),
            };
            let cell = InTable { direction, align, ..plain };
            let mut blocks = Vec::new();
            for b in &tc.blocks {
                match b {
                    Block::Paragraph(p) => blocks.push(CellBlock::Para(add(&mut self.sources, p, cell))),
                    Block::Quote(q) => {
                        let scale = if q.size.0 > 0 { size.scale_by(q.size) } else { size };
                        for p in q.paragraphs() {
                            let i = add(&mut self.sources, p, InTable { scale, quote: Some(q), ..cell });
                            blocks.push(CellBlock::Para(i));
                        }
                    }
                    Block::Code(c) => {
                        let q = prep.code(c);
                        let scale = if q.size.0 > 0 { size.scale_by(q.size) } else { size };
                        for p in q.paragraphs() {
                            let i = add(&mut self.sources, p, InTable { scale, align: None, quote: Some(q), ..cell });
                            self.sources[i].code = Some(c);
                            blocks.push(CellBlock::Para(i));
                        }
                    }
                    // キャプションは、こまの段落として図版の前か後ろに置く（こまの行長で組む）。
                    Block::Object(o) if o.float.is_none() => {
                        let caption = o.caption.as_ref().map(|c| (c.side, add(&mut self.sources, &c.paragraph, cell)));
                        if let Some((crate::CaptionSide::Before, i)) = caption {
                            blocks.push(CellBlock::Para(i));
                        }
                        blocks.push(CellBlock::Object(o));
                        if let Some((crate::CaptionSide::After, i)) = caption {
                            blocks.push(CellBlock::Para(i));
                        }
                    }
                    Block::Table(inner) => {
                        if let Some(p) = prep.nested(inner) {
                            blocks.push(CellBlock::Table(self.table_seq(inner, p, root, direction)));
                        }
                    }
                    _ => {}
                }
            }
            let corner = tc.corner.as_ref().map(|k| {
                let label = InTable { align: Some(crate::Align::Start), ..cell };
                [add(&mut self.sources, &k.columns, label), add(&mut self.sources, &k.rows, label)]
            });
            cells.push(CellSeq { direction, blocks, corner });
        }
        let note = InTable { scale: note_size, ..plain };
        let notes = t.notes.iter().chain(prep.notes()).map(|p| add(&mut self.sources, p, note)).collect();
        self.tables.push(TableSeq { table: t, prep, direction, cells, caption, notes, nest: None });
        self.tables.len() - 1
    }

    /// ブロックの外部オブジェクトと、キャプションの段落（行の並びには入れず、図版と一緒に置く）を足す。
    fn object(&mut self, o: &'a crate::BlockObject, next_note: &mut usize, nest: Option<&'a Nest<'a>>) {
        let caption = o.caption.as_ref().map(|c| {
            let i = self.sources.len();
            self.sources.push(Source { nest, ..Source::new(&c.paragraph, Kind::Caption(o, *next_note), None) });
            *next_note += 1;
            i
        });
        self.order.push(Slot::Object(o, caption, nest));
    }
}
