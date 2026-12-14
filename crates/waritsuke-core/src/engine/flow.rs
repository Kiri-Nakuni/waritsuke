//! 段落の行を確定し、版面に積む要素の並び（[`Flow`]）を作る。
//!
//! 文書全体最適化では、一度作った並びから行分割と送りを決め（[`super::plan`]）、それで作り直す。作り方は二度とも
//! [`stack`] で、違うのは決めた改行の位置（[`Overrides`]）だけ。

use super::emit::line_discs;
use super::sequence::{Kind, Nest, Sequence, Slot};
use super::*;

/// 確定した行の並び（ページに分ける前）。
pub enum Row<'a> {
    /// 段落の行（段落の番号）。
    Line(usize, SetLine),
    /// 段落の最初の何行か（本文を回り込ませる外部オブジェクトの行）。行 `j` は要素の先頭から `j + 1` 行目に置く。
    Lines(usize, Vec<SetLine>),
    /// 空き行一行。
    Blank,
    /// 見出し：行取りの領域の中央に見出しの行（`lines`）と、副題があれば副題（段落の番号と行）を置く。
    Heading { para: usize, lines: Vec<SetLine>, sub: Option<(usize, Vec<SetLine>)> },
    /// ブロックの外部オブジェクト。
    Object(&'a crate::BlockObject, Option<CaptionLines>),
    /// 表の部分。
    Table(super::table::TablePart),
    /// 区切り：行取りの領域の中央に罫を置く。
    Separator(&'a crate::Separator),
}

/// 図版と一緒に配置するキャプションの行と、図版・キャプションの行送り方向の位置。
pub struct CaptionLines {
    pub para: usize,
    pub lines: Vec<SetLine>,
    pub caption_start: Sp,
    pub object_start: Sp,
}

/// 版面に積む要素の並び：要素ごとの行、大きさと送りの指定（[`Piece`]）、合印のある脚注（脚注の領域に置くもの。
/// [`FootArea`] の添え字）。三つの添え字はいつもそろう。
#[derive(Default)]
pub struct Flow<'a> {
    rows: Vec<Row<'a>>,
    pieces: Vec<Piece>,
    notes: Vec<Vec<usize>>,
    /// 要素ごとの、包む引用（引用の中の要素）。
    nests: Vec<Option<&'a Nest<'a>>>,
    /// 次に足す要素の、包む引用。
    nest: Option<&'a Nest<'a>>,
}

impl<'a> Flow<'a> {
    fn push(&mut self, row: Row<'a>, piece: Piece, notes: Vec<usize>) {
        self.rows.push(row);
        self.pieces.push(piece);
        self.notes.push(notes);
        self.nests.push(self.nest);
    }

    /// 要素ごとの、包む引用。
    pub fn nests(&self) -> &[Option<&'a Nest<'a>>] {
        &self.nests
    }

    /// 囲みの空き：囲みに入る要素の前と、囲みを出た後ろの要素の前に、罫と空きの分を足す。段の先頭・末尾に置いた
    /// ときに取る、開いている囲みの全部の罫と空き（`frame_inset`）も決める。
    fn frame_gaps(&mut self) {
        let chain = |nest: Option<&Nest<'a>>| nest.map_or(Vec::new(), |n| n.frames.clone());
        let mut prev = Vec::new();
        for (piece, nest) in self.pieces.iter_mut().zip(&self.nests) {
            let cur = chain(*nest);
            let common = cur
                .iter()
                .zip(&prev)
                .take_while(|(a, b): &(&super::sequence::FrameBox, &super::sequence::FrameBox)| {
                    std::ptr::eq(a.frame, b.frame)
                })
                .count();
            let exited: Sp = prev[common..].iter().map(|f: &super::sequence::FrameBox| f.inset()).sum();
            let entered: Sp = cur[common..].iter().map(|f| f.inset()).sum();
            piece.gap += exited + entered;
            piece.frame_inset = cur.iter().map(|f| f.inset()).sum();
            prev = cur;
        }
    }

    /// 要素の数（次に足す要素の番号）。
    pub fn len(&self) -> usize {
        self.pieces.len()
    }

    pub fn rows(&self) -> &[Row<'a>] {
        &self.rows
    }

    pub fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    pub fn notes(&self) -> &[Vec<usize>] {
        &self.notes
    }

    /// 要素ごとの送りの指定（文書全体最適化で決めたもの）を入れる。
    pub fn set_push(&mut self, push: Vec<bool>) {
        for (piece, push) in self.pieces.iter_mut().zip(push) {
            piece.push = push;
        }
    }
}

/// 要素の並びと、ページ組版・表示リストに渡す、要素の番号で指す印。
pub struct Stacked<'a> {
    pub flow: Flow<'a>,
    /// 中扉・分割禁止のまとまりの中の段落（文書全体最適化で行分割を決め直さない）。
    pub fixed_paras: Vec<usize>,
    /// ノンブルを置かないページの最初の要素の番号。
    pub no_folio: Vec<usize>,
    /// ノンブルの数え直しと、その後ろの最初の要素の番号（文書の順）。
    pub folios: Vec<(usize, crate::Numbering)>,
    /// 重ねて描くものと、その終わり（`Err` は名前）。次の要素の番号と（文書の順）。
    pub overlays: Vec<(usize, Result<&'a crate::Overlay, &'a str>)>,
    /// ページの地の色の変更と、その後ろの最初の要素の番号（文書の順）。
    pub page_colors: Vec<(usize, Option<&'a crate::Fill>)>,
}

/// 文書全体最適化で決めた、段落（番号）の改行の位置と、行ごとの行長と行頭の下げ。
pub type Overrides = HashMap<usize, Vec<crate::compile::LineEnd>>;

/// 段の末尾の注の領域に置く注（脚注・横組の傍注など）の行と、領域の大きさ（JLReq §4.2.5）。
pub struct FootArea {
    /// 注ごとの、段落の番号と行。
    pub sets: Vec<Vec<(usize, SetLine)>>,
    /// 注ごとの種類。
    pub kinds: Vec<NoteKind>,
    /// 注ごとの、注の領域に置く行数（並列注は 0：ページ組版では置かない）。
    lines: Vec<usize>,
    /// 最後の段落を最も追い込んで組んだ（追い込み優先の改行で、行の数が最も少ない）注。行が減るときだけ。
    /// （最後の段落、その前の段落の行の数、最後の段落の行）。
    pub tight: Vec<Option<(usize, usize, Vec<SetLine>)>>,
    tight_lines: Vec<Option<usize>>,
    /// 注の字の大きさと行間。
    pub size: Sp,
    pub leading: Sp,
}

impl FootArea {
    pub fn new(cx: &Cx<'_>, foot_paras: &[std::ops::Range<usize>], diagnostics: &mut Vec<Diagnostic>) -> FootArea {
        let s = cx.s;
        let sets: Vec<Vec<(usize, SetLine)>> = foot_paras
            .iter()
            .map(|r| {
                r.clone()
                    .flat_map(|i| cx.set_lines(i, &Overrides::new(), diagnostics).into_iter().map(move |l| (i, l)))
                    .collect()
            })
            .collect();
        let kinds: Vec<NoteKind> = cx.notes.footnotes().iter().map(|(k, _)| *k).collect();
        let in_area = |k: NoteKind| crate::notes::placement(s.direction, k) == Some(crate::notes::Placement::Area);
        let lines = sets.iter().zip(&kinds).map(|(l, &k)| if in_area(k) { l.len() } else { 0 }).collect();
        let tight: Vec<Option<(usize, usize, Vec<SetLine>)>> = foot_paras
            .iter()
            .zip(&sets)
            .zip(&kinds)
            .map(|((r, sets), &k)| {
                if !in_area(k) {
                    return None;
                }
                let i = r.end.checked_sub(1).filter(|&i| i >= r.start)?;
                let e = &cx.entries[i];
                let ends = line::break_lines(e.para, e.measure, Method::Greedy);
                let kept = sets.iter().filter(|(p, _)| *p != i).count();
                if kept + ends.len() >= sets.len() {
                    return None;
                }
                Some((i, kept, line::set_lines(e.para, &ends, e.measure)))
            })
            .collect();
        let tight_lines = tight.iter().map(|t| t.as_ref().map(|(_, kept, l)| kept + l.len())).collect();
        let area_kind = match s.direction {
            Direction::Yoko => NoteKind::Footnote,
            Direction::Tate => NoteKind::Sidenote,
        };
        let (size, leading) = cx.note_metrics(area_kind);
        FootArea { sets, kinds, lines, tight, tight_lines, size, leading }
    }

    /// ページ組版に渡す注の領域（要素ごとの合印のある注は `of_piece`）。
    pub fn footnotes<'b>(&'b self, of_piece: &'b [Vec<usize>], direction: Direction) -> crate::page::Footnotes<'b> {
        crate::page::Footnotes {
            of_piece,
            lines: &self.lines,
            tight_lines: &self.tight_lines,
            extent: self.size,
            leading: self.leading,
            // 表罫（0.1 mm）。罫と脚注の間は、脚注の行間よりやや広く（1.5 倍）。
            rule: Sp(18647),
            rule_gap: self.leading.scale(Scaled(65536 * 3 / 2)),
            spread: direction == Direction::Tate,
        }
    }
}

/// 行を確定し、版面に積む要素（大きさと前の空き）を決める。文書全体最適化で決めた段落は `overrides` の改行の
/// 位置で組む。
pub fn stack<'a>(
    cx: &Cx<'a>,
    seq: &Sequence<'a>,
    mode: Mode,
    overrides: &Overrides,
    diagnostics: &mut Vec<Diagnostic>,
) -> Stacked<'a> {
    let (s, geometry) = (cx.s, cx.geometry);
    let body = cx.body();
    let mut out = Stacked {
        flow: Flow::default(),
        fixed_paras: Vec::new(),
        no_folio: Vec::new(),
        folios: Vec::new(),
        overlays: Vec::new(),
        page_colors: Vec::new(),
    };
    let flow = &mut out.flow;
    let mut in_title = false;
    // 分割禁止のまとまり：開いているものの最初の要素の番号と、閉じたものの範囲（最初の要素、終わりの次）。
    let mut keep_open: Option<usize> = None;
    let mut keep_depth = 0u32;
    let mut keeps: Vec<(usize, usize)> = Vec::new();
    // 改ページ：その後ろの最初の要素の番号と始め方。
    let mut breaks: Vec<(usize, PageBreak)> = Vec::new();
    // 中扉の中身の最初の要素の番号。
    let mut title_start = 0;
    // 浮動体の強制排出：その後ろの最初の要素の番号。
    let mut barriers: Vec<usize> = Vec::new();
    for slot in &seq.order {
        let i = match *slot {
            Slot::Para(i) => {
                if in_title || keep_open.is_some() {
                    out.fixed_paras.push(i);
                }
                i
            }
            Slot::TitleStart => {
                in_title = true;
                title_start = flow.len();
                continue;
            }
            Slot::TitleEnd(t) => {
                in_title = false;
                // 中身の全体を版面の中央に置く：前に空き行を入れる。
                let content = flow.pieces[title_start..]
                    .iter()
                    .enumerate()
                    .fold(Sp::ZERO, |end, (k, p)| end + if k == 0 { Sp::ZERO } else { p.gap } + p.extent);
                let mut slots = 1;
                while geometry.block_extent(slots) < content {
                    slots += 1;
                }
                let k = match s.page.mode {
                    crate::PageMode::Paged { .. } => geometry.lines_per_page().saturating_sub(slots) / 2,
                    crate::PageMode::Unpaged => 0,
                };
                for _ in 0..k {
                    flow.rows.insert(title_start, Row::Blank);
                    flow.pieces.insert(title_start, body);
                    flow.notes.insert(title_start, Vec::new());
                    flow.nests.insert(title_start, None);
                }
                for (n, _) in out.overlays.iter_mut().filter(|(n, _)| *n >= title_start) {
                    *n += k;
                }
                if !t.folio {
                    out.no_folio.push(title_start);
                }
                let after = match t.kind {
                    crate::TitlePageKind::Full => PageBreak::Recto,
                    crate::TitlePageKind::Half => PageBreak::Page,
                };
                breaks.push((flow.len(), after));
                continue;
            }
            Slot::NoFolio => {
                out.no_folio.push(flow.len());
                continue;
            }
            Slot::Folio(n) => {
                out.folios.push((flow.len(), n));
                continue;
            }
            Slot::PageColor(c) => {
                out.page_colors.push((flow.len(), c));
                continue;
            }
            Slot::FloatBarrier => {
                barriers.push(flow.len());
                continue;
            }
            Slot::KeepStart(implicit) => {
                keep_depth += 1;
                if keep_depth == 1 {
                    keep_open = Some(flow.len());
                } else if !implicit {
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Input,
                        source: SourceSpan::default(),
                        message: crate::Message::NestedKeep,
                    });
                }
                continue;
            }
            Slot::KeepEnd => {
                if keep_depth == 0 {
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Input,
                        source: SourceSpan::default(),
                        message: crate::Message::KeepEndWithoutStart,
                    });
                    continue;
                }
                keep_depth -= 1;
                if keep_depth == 0
                    && let Some(from) = keep_open.take()
                {
                    keeps.push((from, flow.len()));
                }
                continue;
            }
            Slot::Overlay(o) => {
                out.overlays.push((flow.len(), Ok(o)));
                continue;
            }
            Slot::OverlayEnd(name) => {
                out.overlays.push((flow.len(), Err(name)));
                continue;
            }
            Slot::Object(o, caption, nest) => {
                let (row, piece, notes) = object(cx, o, caption, mode, overrides, diagnostics);
                flow.nest = nest;
                flow.push(row, piece, notes);
                flow.nest = None;
                continue;
            }
            Slot::Table(k) => {
                flow.nest = seq.tables[k].nest;
                for (row, piece) in cx.tables[k].pieces(cx, &seq.tables[k], mode, diagnostics) {
                    flow.push(row, piece, Vec::new());
                }
                flow.nest = None;
                continue;
            }
            Slot::Separator(sep, nest) => {
                // 引用の中の区切りは、引用の行と同じに基本版面の行の位置に揃えない。
                let piece =
                    Piece { extent: geometry.block_extent(sep.lines.max(1) as usize), on_grid: nest.is_none(), ..body };
                flow.nest = nest;
                flow.push(Row::Separator(sep), piece, Vec::new());
                flow.nest = None;
                continue;
            }
            Slot::Break(b) => {
                breaks.push((flow.len(), b));
                continue;
            }
            Slot::Blank(n, nest) => {
                flow.nest = nest;
                for _ in 0..n {
                    flow.push(Row::Blank, Piece { on_grid: nest.is_none(), ..body }, Vec::new());
                }
                flow.nest = None;
                continue;
            }
        };
        let e = &cx.entries[i];
        flow.nest = e.source.nest;
        let set_lines = cx.set_lines(i, overrides, diagnostics);
        // 行ごとの、合印のある脚注。
        let para = e.para;
        let ids = e.source.doc_para.map_or(&[][..], |k| cx.notes.footnote_ids(k));
        let notes_of = |set: &SetLine| -> Vec<usize> {
            ids.iter()
                .zip(&para.note_units)
                .filter_map(|(id, &u)| id.filter(|_| (set.start..=set.last).contains(&(u as usize))))
                .collect()
        };
        match e.source.kind {
            Kind::Body => {
                let p = e.source.paragraph;
                // 回り込ませる外部オブジェクトの行（最初の `k` 行）は、ページで分けない一つの要素にする。
                let k = para.run_around.map_or(0, |(k, _)| k).min(set_lines.len());
                let mut set_lines = set_lines.into_iter();
                if k > 0 {
                    let group: Vec<SetLine> = set_lines.by_ref().take(k).collect();
                    let n = para.run_around.map_or(k, |(n, _)| n);
                    let notes = group.iter().flat_map(notes_of).collect();
                    flow.push(Row::Lines(i, group), Piece { extent: geometry.block_extent(n), ..body }, notes);
                }
                let adjustable = adjustable(para, in_title || keep_open.is_some());
                for set in set_lines {
                    let notes = notes_of(&set);
                    let extent = geometry.block_extent(line_lines(para, p, &set, geometry).0 as usize);
                    flow.push(Row::Line(i, set), Piece { extent, adjustable, ..body }, notes);
                }
            }
            Kind::Quote(q) => {
                // 引用の最初の行の前は基本版面の行間、引用の中（段落の間も）は引用の行間。
                let size = s.ja_font_size().scale(e.source.kind.scale());
                let leading = quote_leading(q, s, geometry, cx.latin_ex);
                let first =
                    !(i > 0 && matches!(cx.entries[i - 1].source.kind, Kind::Quote(prev) if std::ptr::eq(prev, q)));
                for (j, set) in set_lines.into_iter().enumerate() {
                    let notes = notes_of(&set);
                    let gap = if first && j == 0 { geometry.leading() } else { leading };
                    let extra = geometry.block_extent(line_lines(para, e.source.paragraph, &set, geometry).0 as usize)
                        - geometry.ja_size();
                    let span = e.source.kind.spans(geometry);
                    flow.push(
                        Row::Line(i, set),
                        Piece { extent: size + extra, gap, on_grid: false, span, ..body },
                        notes,
                    );
                }
            }
            Kind::Caption(..) => unreachable!("キャプションは図版と一緒に置く"),
            Kind::Cell(_) => unreachable!("表の中の段落は表と一緒に置く"),
            Kind::Subtitle(_) => unreachable!("副題は見出しと一緒に置く"),
            Kind::Heading(h) => {
                let sub = h.subtitle.is_some().then(|| (i + 1, cx.set_lines(i + 1, overrides, diagnostics)));
                let after_heading = matches!(flow.rows.last(), Some(Row::Heading { .. }));
                let lines = if after_heading { h.lines_after_heading.unwrap_or(h.lines) } else { h.lines };
                let slots = lines.max(1) as usize;
                let piece = Piece {
                    extent: geometry.block_extent(slots),
                    keep_with_body: true,
                    span: e.source.kind.spans(geometry),
                    ..body
                };
                flow.push(Row::Heading { para: i, lines: set_lines, sub }, piece, Vec::new());
            }
        }
    }

    out.flow.nest = None;
    out.flow.frame_gaps();
    let pieces = &mut out.flow.pieces;
    // 続けて書いた改ページは後のものを使う。改段だけは続けた数を数える。
    for (n, b) in breaks {
        if let Some(piece) = pieces.get_mut(n) {
            piece.column_breaks = match (piece.break_before, b) {
                (Some(PageBreak::Column), PageBreak::Column) => piece.column_breaks + 1,
                (_, PageBreak::Column) => 1,
                _ => 0,
            };
            piece.break_before = Some(b);
        }
    }
    if keep_open.is_some() {
        diagnostics.push(Diagnostic {
            kind: DiagnosticKind::Input,
            source: SourceSpan::default(),
            message: crate::Message::KeepWithoutEnd,
        });
    }
    for &(from, to) in &keeps {
        let extent = geometry.run_extent(&pieces[from..to]);
        if extent > geometry.capacity() {
            diagnostics.push(Diagnostic {
                kind: DiagnosticKind::Input,
                source: SourceSpan::default(),
                message: crate::Message::KeepTooLong,
            });
        }
        if let Some(first) = pieces.get_mut(from) {
            first.keep = extent.max(Sp(1));
        }
    }
    for &n in &barriers {
        if let Some(piece) = pieces.get_mut(n) {
            piece.flush_floats = true;
        }
    }
    out
}

/// ブロックの外部オブジェクトの要素：行、大きさと浮動体の指定、キャプションの合印のある脚注。
fn object<'a>(
    cx: &Cx<'a>,
    o: &'a crate::BlockObject,
    caption: Option<usize>,
    mode: Mode,
    overrides: &Overrides,
    diagnostics: &mut Vec<Diagnostic>,
) -> (Row<'a>, Piece, Vec<usize>) {
    let (s, geometry) = (cx.s, cx.geometry);
    let cell = cx.object_cell(o.lines);
    let mut extent = cell;
    let mut notes = Vec::new();
    let caption = caption.zip(o.caption.as_ref()).map(|(para, c)| {
        let lines = cx.set_lines(para, overrides, diagnostics);
        if let Kind::Caption(_, k) = cx.entries[para].source.kind {
            notes = cx.notes.footnote_ids(k).iter().flatten().copied().collect();
        }
        let gap = cx.resolve(c.gap);
        let height = geometry.block_extent(lines.len());
        let pitch = geometry.ja_size() + geometry.leading();
        extent = geometry.block_extent(geometry.lines_for(cell + gap + Sp(pitch.0 * lines.len() as i64)));
        let (object_start, caption_start) = match c.side {
            crate::CaptionSide::Before => (height + gap, Sp::ZERO),
            crate::CaptionSide::After => (Sp::ZERO, cell + gap),
        };
        CaptionLines { para, lines, caption_start, object_start }
    });
    let (head_off, side_off) = float_offset(o, s, cx.latin_ex);
    let piece = Piece {
        extent: (extent + head_off).max(Sp::ZERO),
        figure: o.float.is_none(),
        float: o.float.map(|f| crate::page::FloatSpec {
            area: match (f.area, mode) {
                (crate::FloatArea::Here, Mode::Compile) => {
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Input,
                        source: o.object.source,
                        message: crate::Message::HereFloatInCompile,
                    });
                    crate::FloatArea::TopOrBottom
                }
                (a, _) => a,
            },
            wrap: f.wrap,
            window: f.window,
            // 回り込むとき行から削る長さ：浮動体の長さ（既定は行長の半分）と全角の空き。
            cut: o.length.map_or(geometry.measure().half(), |l| cx.resolve(l)) + s.ja_font_size() + side_off,
        }),
        ..cx.body()
    };
    (Row::Object(o, caption), piece, notes)
}

/// 行 `set` の取る行数（外部オブジェクト・振分け・数式の行数の最大。なければ 1）と、
/// 字の行を行取りの中央に置くか（振分けか数式が行数を決めるとき。そうでなければ最後の行）。
pub fn line_lines(para: &Para, p: &Paragraph, set: &SetLine, geometry: &Geometry) -> (u32, bool) {
    let units = &para.units[set.start..=set.last];
    let objects = units
        .iter()
        .filter_map(|u| match &p.inlines[u.inline as usize].kind {
            InlineKind::Object(o) if o.wrap == crate::ObjectWrap::Expand => Some(o.lines.max(1)),
            _ => None,
        })
        .chain(line_discs(para, p, set).flat_map(|(_, parts, d)| {
            d.objects.iter().filter_map(move |o| match &parts[o.part] {
                crate::DiscPart::Object(obj) => Some(obj.lines.max(1)),
                _ => None,
            })
        }))
        .max()
        .unwrap_or(1);
    let furiwake = para
        .furiwake
        .iter()
        .filter(|f| units.iter().any(|u| u.inline == f.inline))
        .map(|f| {
            f.lines.map_or_else(
                || (1..).find(|&n| geometry.block_extent(n as usize) >= f.extent).unwrap_or(1),
                |n| n.max(1),
            )
        })
        .max()
        .unwrap_or(0);
    // 代替テキストになった式には行取りを付けない。
    let formulas = para
        .formulas
        .iter()
        .filter_map(|bx| {
            let InlineKind::Formula(f) = &p.inlines[bx.inline as usize].kind else { return None };
            let n = f.lines?;
            units.iter().any(|u| u.inline == bx.inline).then_some(n)
        })
        .max()
        .unwrap_or(0);
    let centered = furiwake.max(formulas);
    if centered >= objects { (centered, true) } else { (objects, false) }
}

/// 引用の中の行間（[`Quote::leading`]）。
pub fn quote_leading(q: &Quote, s: &Settings, geometry: &Geometry<'_>, latin_ex: Sp) -> Sp {
    let scale = if q.size.0 > 0 { q.size } else { Scaled::ONE };
    match q.leading {
        Some(l) => {
            para::resolve_length(l, s.ja_font_size().scale(scale), s.font_size.scale(scale), latin_ex.scale(scale))
        }
        None => geometry.leading().scale(scale),
    }
}

/// ブロックの外部オブジェクトが天地の浮動体なら、版面の辺からのずれ（[`crate::FloatOffset`]）の行送り方向と行の
/// 方向の長さ。縦組では天地が行の方向、寄せる側が行送り方向。
pub fn float_offset(o: &crate::BlockObject, s: &crate::Settings, latin_ex: Sp) -> (Sp, Sp) {
    use crate::FloatArea::{Bottom, Top, TopOrBottom};
    let Some(f) = o.float.filter(|f| matches!(f.area, Top | Bottom | TopOrBottom)) else {
        return (Sp::ZERO, Sp::ZERO);
    };
    let r = |l| para::resolve_length(l, s.ja_font_size(), s.font_size, latin_ex);
    let (head, side) = (r(f.offset.head), r(f.offset.side));
    match s.direction {
        Direction::Yoko => (head, side),
        Direction::Tate => (side, head),
    }
}

/// 本文の段落の行が、文書全体最適化で行分割と行長を決め直せるか（回り込ませる行・タブのある段落・中扉の中の段落
/// でない）。決め直せない行は、回り込む浮動体の横に置かない（[`crate::page::Piece::adjustable`]）。
pub fn adjustable(para: &Para, in_title: bool) -> bool {
    para.run_around.is_none() && para.tabs.is_none() && !para.units.is_empty() && !in_title
}
