//! 表（[`crate::Table`]、JLReq §4.4）を組む。
//!
//! 1. こまの中身・隅の見出し・キャプション・表の注を、表の中の段落（[`Kind::Cell`]）として並べる（[`TableSeq`]。
//!    並べるのは [`super::sequence::Sequence`]）。
//! 2. 段落の中間表現から罫と列の幅を決め、表の中の段落の行長を決める（[`Columns::new`]）。行分割はほかの段落と
//!    同じくキャッシュで行う。
//! 3. 行を確定して行の高さを決める（[`TableLayout::new`]）。
//! 4. 版面に積む要素に分け（[`TableLayout::pieces`]）、表示リストに足す（[`TableLayout::emit`]）。
//!
//! 表の中の位置は、表の組方向の座標で持つ：`u` は字詰め方向（列の並ぶ向き）、`v` は行送り方向（行の並ぶ向き）。
//! 横組の表では `u` が右、`v` が下、縦組の表では `u` が下、`v` が左に進む。こまは小さな版面として組む：こまの
//! 中身は、こまの組方向の座標（行の方向 `i`、行送り方向 `b`）で並べ、こまの矩形に写す。

use std::ops::Range;

use super::flow::{Overrides, Row};
use super::sequence::Kind;
use super::*;
use crate::doc::Inline;
use crate::table::{CellVAlign, ColumnWidth, Grid, RowPart, RuleWeight, TableRule};

/// こまの中身のブロック。
pub enum CellBlock<'a> {
    /// 段落（[`Source`] の番号）。
    Para(usize),
    Object(&'a crate::BlockObject),
    /// 入れ子の表（[`TableSeq`] の番号。包む表より小さい）。
    Table(usize),
}

/// 並べたこま（[`TablePrep::grid`] のこまと同じ並び）。
pub struct CellSeq<'a> {
    pub direction: Direction,
    pub blocks: Vec<CellBlock<'a>>,
    /// 隅の見出し（列の見出し、行の見出し）の段落の番号。
    pub corner: Option<[usize; 2]>,
}

/// 並べた表。
pub struct TableSeq<'a> {
    pub table: &'a crate::Table,
    pub prep: &'a TablePrep<'a>,
    /// 表の全体の組方向。
    pub direction: Direction,
    pub cells: Vec<CellSeq<'a>>,
    pub caption: Option<usize>,
    /// 表の注の段落：表に書いた注の後ろに、こまの注の本文から作ったもの。
    pub notes: Vec<usize>,
    /// 引用の中に置く表なら、包む引用（字下げ・字上げの間に置く）。
    pub nest: Option<&'a super::sequence::Nest<'a>>,
}

/// 組版のエンジンが表から作るもの：こまの並べ方、こまの中のコードブロックの引用、注の番号と表の注の段落、
/// 入れ子の表のもの。
pub struct TablePrep<'d> {
    pub grid: Grid<'d>,
    codes: HashMap<*const crate::CodeBlock, Quote>,
    nested: HashMap<*const crate::Table, TablePrep<'d>>,
    /// キャプション・こまの中身・隅の見出しの段落ごとの、注の番号（表ごとに 1 から、出てくる順）。
    numbers: HashMap<*const Paragraph, Vec<u32>>,
    /// こまの注の本文から作った表の注の段落と、その元（注の本文の段落と、インライン要素ごとのその中の番号）。
    notes: Vec<Paragraph>,
    origins: Vec<(&'d Paragraph, Vec<Option<usize>>)>,
}

impl<'d> TablePrep<'d> {
    /// こまを並べ、注に番号を振り（入れ子の表の注も、この表の注として通して数える）、入れられないブロック・
    /// 捨てたこま・置けない入れ子の表の診断を足す。`direction` は表の全体の組方向。
    pub fn new(
        t: &'d crate::Table,
        direction: Direction,
        s: &Settings,
        faces: &Fonts<'_>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> TablePrep<'d> {
        let mut prep = TablePrep::build(t, direction, faces, diagnostics);
        let mut owners = Vec::new();
        prep.owners(t, &mut owners);
        prep.number_notes(owners, direction, t.style.note_size, s, diagnostics);
        prep
    }

    /// 注の番号のほかを作る（入れ子の表も）。
    fn build(
        t: &'d crate::Table,
        direction: Direction,
        faces: &Fonts<'_>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> TablePrep<'d> {
        let grid = Grid::new(t);
        let report = |diagnostics: &mut Vec<Diagnostic>, message| {
            diagnostics.push(Diagnostic { kind: DiagnosticKind::Input, source: SourceSpan::default(), message })
        };
        if grid.dropped > 0 {
            report(diagnostics, crate::Message::TableCellsDropped { count: grid.dropped });
        }
        if grid.clipped > 0 {
            report(diagnostics, crate::Message::TableSpanClipped { count: grid.clipped });
        }
        let mut codes = HashMap::new();
        let mut nested = HashMap::new();
        for g in &grid.cells {
            let cell_direction = g.cell.direction.unwrap_or(direction);
            for b in &g.cell.blocks {
                match b {
                    Block::Paragraph(_) | Block::Quote(_) => {}
                    Block::Object(o) if o.float.is_none() => {}
                    Block::Code(c) => {
                        codes.insert(c as *const crate::CodeBlock, crate::code::quote(c, faces));
                    }
                    Block::Table(inner) => {
                        let inner_direction = inner.style.direction.unwrap_or(cell_direction);
                        if cell_direction != direction || inner_direction != cell_direction {
                            report(diagnostics, crate::Message::NestedTableDirection);
                            continue;
                        }
                        let p = TablePrep::build(inner, inner_direction, faces, diagnostics);
                        nested.insert(&**inner as *const crate::Table, p);
                    }
                    _ => report(diagnostics, crate::Message::BlockInTableCell),
                }
            }
        }
        TablePrep { grid, codes, nested, numbers: HashMap::new(), notes: Vec::new(), origins: Vec::new() }
    }

    /// 注を持てる段落を原稿順に並べる：キャプション、こまの中身（入れ子の表は、その場所で同じ順に）、隅の見出し。
    fn owners(&self, t: &'d crate::Table, out: &mut Vec<&'d Paragraph>) {
        out.extend(t.caption.iter().map(|c| &c.paragraph));
        for g in &self.grid.cells {
            for b in &g.cell.blocks {
                match b {
                    Block::Paragraph(p) => out.push(p),
                    Block::Quote(q) => out.extend(q.paragraphs()),
                    Block::Object(o) if o.float.is_none() => out.extend(o.caption.iter().map(|c| &c.paragraph)),
                    Block::Table(inner) => {
                        if let Some(p) = self.nested(inner) {
                            p.owners(inner, out);
                        }
                    }
                    _ => {}
                }
            }
            out.extend(g.cell.corner.iter().flat_map(|k| [&k.columns, &k.rows]));
        }
    }

    /// 注に表ごとの番号を振り、注の本文から表の注の段落を作る：合印の番号、注の字の全角アキ、本文。2 行目以下は
    /// 全角下げる（合印の番号はぶら下げる）。縦組の表では、番号の ASCII の字の並びを縦中横にする。
    fn number_notes(
        &mut self,
        owners: Vec<&'d Paragraph>,
        direction: Direction,
        note_size: Scaled,
        s: &Settings,
        diags: &mut Vec<Diagnostic>,
    ) {
        let size = if note_size.0 > 0 { note_size } else { Scaled::ONE };
        let zw = s.ja_font_size().scale(size);
        let tate = direction == Direction::Tate;
        let mut n = 0;
        for p in owners {
            let mut list = Vec::new();
            for mark in &p.inlines {
                let InlineKind::Note(note) = &mark.kind else { continue };
                n += 1;
                list.push(n);
                if note.body.iter().any(|b| b.inlines.iter().any(|i| matches!(i.kind, InlineKind::Note(_)))) {
                    diags.push(Diagnostic {
                        kind: DiagnosticKind::Input,
                        source: mark.source,
                        message: crate::Message::NestedNote,
                    });
                }
                let label = s.notes.style(note.kind).numbering.label(n);
                for (k, body) in note.body.iter().enumerate() {
                    let mut inlines = Vec::new();
                    if k == 0 {
                        let mut rest = label.as_str();
                        while let Some(c) = rest.chars().next() {
                            let ascii = tate && c.is_ascii();
                            let end = rest.find(|d: char| (tate && d.is_ascii()) != ascii).unwrap_or(rest.len());
                            let (run, tail) = rest.split_at(end);
                            let kind = if ascii {
                                InlineKind::TateChuYoko(vec![crate::TcyPart::Text(run.into())])
                            } else {
                                InlineKind::Text(run.into())
                            };
                            inlines.push(Inline { kind, source: mark.source, style: Default::default() });
                            rest = tail;
                        }
                        inlines.push(Inline {
                            kind: InlineKind::Kern(Length::Abs(zw)),
                            source: mark.source,
                            style: Default::default(),
                        });
                    }
                    let mut map = vec![None; inlines.len()];
                    for (i, x) in body.inlines.iter().enumerate() {
                        if !matches!(x.kind, InlineKind::Note(_)) {
                            inlines.push(x.clone());
                            map.push(Some(i));
                        }
                    }
                    self.origins.push((body, map));
                    self.notes.push(Paragraph {
                        inlines,
                        tabs: Vec::new(),
                        spans: Vec::new(),
                        style: crate::ParagraphStyle {
                            start_indent: Length::Abs(zw),
                            end_indent: Length::Abs(Sp::ZERO),
                            first_indent: Some(Length::Abs(if k == 0 { -zw } else { Sp::ZERO })),
                            ..body.style
                        },
                    });
                }
            }
            if !list.is_empty() {
                self.numbers.insert(p as *const Paragraph, list);
            }
        }
    }

    /// 段落 `p`（キャプション・こまの中身・隅の見出し。入れ子の表のものも）の注の番号。いちばん外の表のものに
    /// 聞く。
    pub fn numbers(&self, p: &Paragraph) -> &[u32] {
        self.numbers.get(&(p as *const Paragraph)).map_or(&[], Vec::as_slice)
    }

    /// こまの注の本文から作った表の注の段落（入れ子の表のものは空）。
    pub fn notes(&self) -> &[Paragraph] {
        &self.notes
    }

    /// 入れ子の表 `t` のもの（置けない表は `None`）。
    pub fn nested(&self, t: &crate::Table) -> Option<&TablePrep<'d>> {
        self.nested.get(&(t as *const crate::Table))
    }

    /// こまの中のコードブロック `c` の引用。
    pub fn code(&self, c: &crate::CodeBlock) -> &Quote {
        &self.codes[&(c as *const crate::CodeBlock)]
    }

    /// 組版のエンジンが作った段落の構造の節：コードブロックの行はこまの節に入れ、表の注は注の本文から引き継ぐ
    /// （入れ子の表も）。
    pub fn specials(&self, specials: &mut crate::special::SpecialPlan) {
        for g in &self.grid.cells {
            for b in &g.cell.blocks {
                if let Block::Code(c) = b {
                    for p in self.code(c).paragraphs() {
                        specials.adopt_in_cell(p, g.cell);
                    }
                }
            }
        }
        for (made, (body, map)) in self.notes.iter().zip(&self.origins) {
            specials.derive(made, map.iter().map(|m| m.map(|i| (*body, i))));
        }
        for p in self.nested.values() {
            p.specials(specials);
        }
    }
}

/// 表の字の大きさで決まる量。
#[derive(Clone, Copy)]
struct Metrics {
    /// 表の和文の字の大きさと、こまの中の行間。
    size: Sp,
    lead: Sp,
    /// こまの字詰め方向の余白と、行送り方向の余白（見える罫との間、見えない罫との間）。
    pad: Sp,
    visible: Sp,
    invisible: Sp,
    /// 長さを表の字の大きさで解決するための、和文・欧文の字の大きさと x ハイト。
    ja: Sp,
    latin: Sp,
    ex: Sp,
}

impl Metrics {
    fn new(t: &crate::Table, s: &Settings, latin_ex: Sp) -> Metrics {
        let scale = if t.style.size.0 > 0 { t.style.size } else { Scaled::ONE };
        let (ja, latin, ex) = (s.ja_font_size().scale(scale), s.font_size.scale(scale), latin_ex.scale(scale));
        let r = |l| para::resolve_length(l, ja, latin, ex);
        let p = &t.style.padding;
        Metrics {
            size: ja,
            lead: t.style.leading.map_or(ja.half(), r),
            pad: r(p.inline),
            visible: r(p.visible),
            invisible: r(p.invisible),
            ja,
            latin,
            ex,
        }
    }

    fn resolve(&self, l: Length) -> Sp {
        para::resolve_length(l, self.ja, self.latin, self.ex)
    }

    /// 太さ `thick` の罫に接する、行送り方向の余白。
    fn pad_for(&self, thick: Sp) -> Sp {
        if thick > Sp::ZERO { self.visible } else { self.invisible }
    }

    fn thickness(&self, r: &TableRule) -> Sp {
        match r.weight {
            RuleWeight::None => Sp::ZERO,
            RuleWeight::Thin => RuleWeight::THIN,
            RuleWeight::Medium => RuleWeight::MEDIUM,
            RuleWeight::Thick => RuleWeight::THICK,
            RuleWeight::Width(l) => self.resolve(l).max(Sp::ZERO),
        }
    }
}

/// 罫の格子：横の罫（行の境 `k` の、列 `c` の区間）と縦の罫（列の境 `k` の、行 `r` の区間）。`None` は合成した
/// こまの中で、罫の区間がない。
struct RuleGrid {
    h: Vec<Vec<Option<TableRule>>>,
    v: Vec<Vec<Option<TableRule>>>,
    /// 境ごとの最も太い罫の太さ（行の境・列の境の場所の大きさ）。
    hthick: Vec<Sp>,
    vthick: Vec<Sp>,
}

impl RuleGrid {
    fn new(t: &crate::Table, grid: &Grid<'_>, m: &Metrics) -> RuleGrid {
        let (rows, cols) = (grid.parts.len(), grid.columns);
        let mut owner: Vec<Vec<Option<usize>>> = vec![vec![None; cols]; rows];
        for (k, g) in grid.cells.iter().enumerate() {
            for row in &mut owner[g.row..g.row + g.rows] {
                row[g.col..g.col + g.cols].fill(Some(k));
            }
        }
        let rr = &t.style.rules;
        let thicker = |a: TableRule, b: TableRule| if m.thickness(&b) > m.thickness(&a) { b } else { a };
        // 二つのこまの罫（上書きがなければ既定）の太い方。
        let pick = |a: Option<&Option<TableRule>>, b: Option<&Option<TableRule>>, default: &TableRule| {
            let side = |x: Option<&Option<TableRule>>| x.map(|o| o.clone().unwrap_or_else(|| default.clone()));
            match (side(a), side(b)) {
                (Some(a), Some(b)) => thicker(a, b),
                (Some(x), None) | (None, Some(x)) => x,
                (None, None) => default.clone(),
            }
        };
        let h: Vec<Vec<Option<TableRule>>> = (0..=rows)
            .map(|k| {
                let default = if k == 0 {
                    &rr.before
                } else if k == rows {
                    &rr.after
                } else {
                    match (grid.parts[k - 1], grid.parts[k]) {
                        (RowPart::Head, p) if p != RowPart::Head => &rr.head,
                        (p, RowPart::Foot) if p != RowPart::Foot => &rr.foot,
                        (RowPart::Body(a), RowPart::Body(b)) if a != b => &rr.groups,
                        _ => &rr.rows,
                    }
                };
                (0..cols)
                    .map(|c| {
                        let above = k.checked_sub(1).and_then(|r| owner[r][c]);
                        let below = owner.get(k).and_then(|row| row[c]);
                        if above.is_some() && above == below {
                            return None;
                        }
                        let a = above.map(|i| &grid.cells[i].cell.rules.after);
                        let b = below.map(|i| &grid.cells[i].cell.rules.before);
                        Some(pick(a, b, default))
                    })
                    .collect()
            })
            .collect();
        let v: Vec<Vec<Option<TableRule>>> = (0..=cols)
            .map(|k| {
                let default = if k == 0 {
                    &rr.start
                } else if k == cols {
                    &rr.end
                } else if t.columns[k - 1].header {
                    &rr.header_column
                } else {
                    &rr.columns
                };
                (0..rows)
                    .map(|r| {
                        let before = k.checked_sub(1).and_then(|c| owner[r][c]);
                        let after = owner[r].get(k).copied().flatten();
                        if before.is_some() && before == after {
                            return None;
                        }
                        let a = before.map(|i| &grid.cells[i].cell.rules.end);
                        let b = after.map(|i| &grid.cells[i].cell.rules.start);
                        Some(pick(a, b, default))
                    })
                    .collect()
            })
            .collect();
        let widest =
            |line: &Vec<Option<TableRule>>| line.iter().flatten().map(|r| m.thickness(r)).max().unwrap_or_default();
        let hthick = h.iter().map(widest).collect();
        let vthick = v.iter().map(widest).collect();
        RuleGrid { h, v, hthick, vthick }
    }
}

/// 段落 `src` の行頭・行末の字下げ（段落の字下げ・箇条書きのラベル・包む引用の字下げ）を、表の中の字の大きさで
/// 解決したもの。
fn indents(src: &Source<'_>, s: &Settings, latin_ex: Sp) -> (Sp, Sp) {
    let scale = src.kind.scale();
    let r = |l| para::resolve_length(l, s.ja_font_size().scale(scale), s.font_size.scale(scale), latin_ex.scale(scale));
    let p = src.paragraph;
    let (mut start, mut end) = (r(p.style.start_indent), r(p.style.end_indent));
    if let Some(l) = p.label() {
        start += r(l.width) + r(l.gap);
    }
    if let Kind::Cell(c) = src.kind
        && let Some(q) = c.quote
    {
        start += r(q.start_indent);
        end += r(q.end_indent);
    }
    (start, end)
}

/// 表の列の自然な幅と最小の幅（こまの余白を含む）。行分割の前に、入れ子の表から（内側から）決める。
pub struct Needs {
    m: Metrics,
    rules: RuleGrid,
    nat: Vec<Sp>,
    min: Vec<Sp>,
}

impl Needs {
    /// `paras` は段落（[`Source`] の番号）の中間表現、`inner` はこの表より前の表（入れ子の表を含む）のもの。
    pub fn new(
        ts: &TableSeq<'_>,
        sources: &[Source<'_>],
        paras: &[&Para],
        s: &Settings,
        latin_ex: Sp,
        inner: &[Needs],
    ) -> Needs {
        let t = ts.table;
        let grid = &ts.prep.grid;
        let m = Metrics::new(t, s, latin_ex);
        let rules = RuleGrid::new(t, grid, &m);
        let n = grid.columns;
        let natural = |i: usize| line::widest_segment(paras[i], |seam| seam.forced);
        let shortest = |i: usize| line::widest_segment(paras[i], |seam| seam.breakable);
        // こまごとの、中身の自然な幅と最小の幅（余白を含まない）。
        let needs: Vec<(Sp, Sp)> = ts
            .cells
            .iter()
            .map(|cs| {
                if let Some([a, b]) = cs.corner {
                    let w = natural(a) + natural(b) + m.size;
                    return (w, w);
                }
                let same = cs.direction == ts.direction;
                let (mut nat, mut min, mut block) = (Sp::ZERO, Sp::ZERO, Sp::ZERO);
                for (k, b) in cs.blocks.iter().enumerate() {
                    if k > 0 {
                        block += m.lead;
                    }
                    match b {
                        CellBlock::Para(i) => {
                            let (start, end) = indents(&sources[*i], s, latin_ex);
                            if same {
                                nat = nat.max(natural(*i) + start + end);
                                min = min.max(shortest(*i) + start + end);
                            } else {
                                let size = s.ja_font_size().scale(sources[*i].kind.scale());
                                let lines = line::forced_ends(paras[*i]).len().max(1) as i64;
                                block += Sp(size.0 * lines + m.lead.0 * (lines - 1));
                            }
                        }
                        CellBlock::Object(o) => {
                            let len = o.length.map_or(Sp::ZERO, |l| m.resolve(l));
                            if same {
                                nat = nat.max(len);
                                min = min.max(len);
                            } else {
                                block += object_extent(o, &m);
                            }
                        }
                        // 入れ子の表は、表と同じ組方向のこまにだけ置く（[`TablePrep::new`]）。
                        CellBlock::Table(j) => {
                            nat = nat.max(inner[*j].total(&inner[*j].nat));
                            min = min.max(inner[*j].total(&inner[*j].min));
                        }
                    }
                }
                if same { (nat, min) } else { (block, block) }
            })
            .collect();
        let pads = m.pad + m.pad;
        let mut nat = vec![pads; n];
        let mut min = vec![pads; n];
        for (j, c) in t.columns.iter().enumerate() {
            if let ColumnWidth::Fixed(l) = c.width {
                nat[j] = m.resolve(l).max(pads);
                min[j] = nat[j];
            }
        }
        let flexible = |j: usize| !matches!(t.columns[j].width, ColumnWidth::Fixed(_));
        for (g, &(a, b)) in grid.cells.iter().zip(&needs).filter(|(g, _)| g.cols == 1) {
            if flexible(g.col) {
                nat[g.col] = nat[g.col].max(a + pads);
                min[g.col] = min[g.col].max(b + pads);
            }
        }
        // 字の位置・数値でそろえる列：そろえた行の全体（前の最大と後ろの最大の和）が入る幅（[`TableLayout::new`] と同じ
        // 行を対象にする）。
        for j in (0..n).filter(|&j| flexible(j)) {
            let (mut before, mut after) = (Sp::ZERO, Sp::ZERO);
            for (g, cs) in grid.cells.iter().zip(&ts.cells) {
                if g.col != j || g.cols != 1 || cs.direction != ts.direction {
                    continue;
                }
                let target = match g.align(t) {
                    crate::CellAlign::Char(c) => Some(c),
                    crate::CellAlign::Figures => None,
                    _ => continue,
                };
                for b in &cs.blocks {
                    if let CellBlock::Para(i) = b {
                        for (o, rest) in line::aligned_segments(paras[*i], target) {
                            before = before.max(o);
                            after = after.max(rest);
                        }
                    }
                }
            }
            let want = before + after + pads;
            nat[j] = nat[j].max(want);
            min[j] = min[j].max(want);
        }
        // 列を合成したこま：合成した列の幅（間の罫を含む）で足りなければ、足りない分を列に等しく分ける。
        for (g, &(a, b)) in grid.cells.iter().zip(&needs).filter(|(g, _)| g.cols > 1) {
            let span = g.col..g.col + g.cols;
            let between: Sp = rules.vthick[g.col + 1..g.col + g.cols].iter().copied().sum();
            let targets: Vec<usize> = span.clone().filter(|&j| flexible(j)).collect();
            let targets = if targets.is_empty() { span.clone().collect() } else { targets };
            for (want, list) in [(a, &mut nat), (b, &mut min)] {
                let have: Sp = list[span.clone()].iter().copied().sum::<Sp>() + between;
                let short = want + pads - have;
                if short > Sp::ZERO {
                    let k = targets.len() as i64;
                    for (x, &j) in targets.iter().enumerate() {
                        list[j] += Sp(short.0 / k + i64::from((x as i64) < short.0 % k));
                    }
                }
            }
        }
        Needs { m, rules, nat, min }
    }

    /// 列の幅 `widths` の表の、罫の外側までの幅。
    fn total(&self, widths: &[Sp]) -> Sp {
        widths.iter().copied().sum::<Sp>() + self.rules.vthick.iter().copied().sum::<Sp>()
    }
}

/// [`Columns::new`] が書き込む先：段落ごとの行長と行頭の下げ、折り返すか、表ごとの入れ子の表に使える長さ。
pub type Outputs<'o> = (&'o mut [(Sp, Sp)], &'o mut [bool], &'o mut [Option<Sp>]);

/// 表の罫と列の幅（行分割の前に決まるもの）。
pub struct Columns {
    m: Metrics,
    rules: RuleGrid,
    /// 列の境の縦の罫の始まり（列の数 + 1）。列 `c` の矩形は `edges[c] + vthick[c]..edges[c + 1]`。
    edges: Vec<Sp>,
    /// 罫の外側までの表の幅。
    total: Sp,
    /// 表の全体の幅（キャプション・表の注の行長が表より広ければ、その幅）と、キャプション・表の注の行長。
    width: Sp,
    caption_measure: Sp,
    notes_measure: Sp,
}

impl Columns {
    /// 字詰め方向に使える長さ `avail` で列の幅を決め、表の中の段落の行長と行頭の下げを `shapes` に、折り返すかを
    /// `wraps` に、入れ子の表に使える長さ（こまの中身の幅）を `avails` に入れる。包む表から（外側から）決める。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ts: &TableSeq<'_>,
        needs: Needs,
        avail: Sp,
        sources: &[Source<'_>],
        paras: &[&Para],
        s: &Settings,
        latin_ex: Sp,
        (shapes, wraps, avails): Outputs<'_>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Columns {
        let t = ts.table;
        let grid = &ts.prep.grid;
        let Needs { m, rules, nat, min } = needs;
        let n = grid.columns;
        let rule_sum: Sp = rules.vthick.iter().copied().sum();
        let room = (avail - rule_sum).max(Sp::ZERO);
        let natural = |i: usize| line::widest_segment(paras[i], |seam| seam.forced);
        let pads = m.pad + m.pad;
        let flexible = |j: usize| !matches!(t.columns[j].width, ColumnWidth::Fixed(_));
        // 比で分ける列は、残りの長さを比で分ける（最小の幅より狭くはしない）。
        let mut widths = nat.clone();
        let ratio: i64 =
            t.columns.iter().map(|c| if let ColumnWidth::Ratio(r) = c.width { i64::from(r) } else { 0 }).sum();
        if ratio > 0 {
            let fixed: Sp =
                (0..n).filter(|&j| !matches!(t.columns[j].width, ColumnWidth::Ratio(_))).map(|j| widths[j]).sum();
            let rest = (room - fixed).max(Sp::ZERO);
            for (j, c) in t.columns.iter().enumerate() {
                if let ColumnWidth::Ratio(r) = c.width {
                    widths[j] = Sp(rest.0 * i64::from(r) / ratio).max(min[j]);
                }
            }
        }
        // 入らなければ、自然な幅と最小の幅の差に比例して縮める。
        let sum: Sp = widths.iter().copied().sum();
        let mut overflow = Sp::ZERO;
        let mut shrunk = false;
        if sum > room {
            let short = sum - room;
            let slack: Vec<Sp> =
                (0..n).map(|j| if flexible(j) { (widths[j] - min[j]).max(Sp::ZERO) } else { Sp::ZERO }).collect();
            let total: Sp = slack.iter().copied().sum();
            if total >= short {
                let mut left = short;
                let last = (0..n).rev().find(|&j| slack[j] > Sp::ZERO);
                for j in 0..n {
                    if slack[j] == Sp::ZERO {
                        continue;
                    }
                    let cut = if Some(j) == last {
                        left
                    } else {
                        Sp((i128::from(short.0) * i128::from(slack[j].0) / i128::from(total.0)) as i64)
                    };
                    widths[j] -= cut;
                    left -= cut;
                }
            } else {
                for j in 0..n {
                    widths[j] -= slack[j];
                }
                overflow = widths.iter().copied().sum::<Sp>() - room;
            }
            shrunk = true;
        }
        // 中身から決めた列の幅を表の字の大きさの整数倍に切り上げる（入るときだけ）。
        if t.style.snap && !shrunk && m.size > Sp::ZERO {
            let snapped: Vec<Sp> = (0..n)
                .map(|j| {
                    if matches!(t.columns[j].width, ColumnWidth::Auto) {
                        let content = (widths[j] - pads).max(Sp::ZERO);
                        Sp((content.0 + m.size.0 - 1) / m.size.0 * m.size.0) + pads
                    } else {
                        widths[j]
                    }
                })
                .collect();
            if snapped.iter().copied().sum::<Sp>() <= room {
                widths = snapped;
            }
        }
        if overflow > Sp::ZERO {
            diagnostics.push(Diagnostic {
                kind: DiagnosticKind::Overfull,
                source: SourceSpan::default(),
                message: crate::Message::TableTooWide { overflow },
            });
        }
        let mut edges = Vec::with_capacity(n + 1);
        let mut at = Sp::ZERO;
        for j in 0..n {
            edges.push(at);
            at += rules.vthick[j] + widths[j];
        }
        edges.push(at);
        let total = at + rules.vthick[n];
        // 表の中の段落の行長。
        let content = |col: usize, cols: usize| edges[col + cols] - edges[col] - rules.vthick[col] - pads;
        for (g, cs) in grid.cells.iter().zip(&ts.cells) {
            let cw = content(g.col, g.cols).max(Sp::ZERO);
            let same = cs.direction == ts.direction;
            for b in &cs.blocks {
                match b {
                    CellBlock::Para(i) => {
                        let (start, end) = indents(&sources[*i], s, latin_ex);
                        shapes[*i] =
                            if same { ((cw - start - end).max(Sp::ZERO), start) } else { (natural(*i), start) };
                        wraps[*i] = same;
                    }
                    CellBlock::Table(j) => avails[*j] = Some(cw),
                    CellBlock::Object(_) => {}
                }
            }
            for &i in cs.corner.iter().flatten() {
                shapes[i] = (natural(i), Sp::ZERO);
                wraps[i] = false;
            }
        }
        // キャプションと表の注：表の幅に入れば表の幅、入らなければ使える長さで組む。
        let mut block_measure = |list: &mut dyn Iterator<Item = usize>| {
            let list: Vec<usize> = list.collect();
            let fits = list.iter().all(|&i| {
                let (start, end) = indents(&sources[i], s, latin_ex);
                natural(i) + start + end <= total
            });
            let measure = if fits { total } else { avail.max(total) };
            for &i in &list {
                let (start, end) = indents(&sources[i], s, latin_ex);
                shapes[i] = ((measure - start - end).max(Sp::ZERO), start);
            }
            if list.is_empty() { Sp::ZERO } else { measure }
        };
        let caption_measure = block_measure(&mut ts.caption.into_iter());
        let notes_measure = block_measure(&mut ts.notes.iter().copied());
        let width = total.max(caption_measure).max(notes_measure);
        Columns { m, rules, edges, total, width, caption_measure, notes_measure }
    }
}

/// ブロックの外部オブジェクトの、こまの中の行送り方向の大きさ。
fn object_extent(o: &crate::BlockObject, m: &Metrics) -> Sp {
    match o.lines {
        crate::BlockLines::Lines(n) => {
            let n = i64::from(n.max(1));
            Sp(m.size.0 * n + m.lead.0 * (n - 1))
        }
        crate::BlockLines::Length(l) => m.resolve(l),
    }
}

/// こまの中身の一つ（こまの組方向の座標。中身の全体の始まりから）。
enum CellItem<'a> {
    /// 段落の行：行頭の位置と行の中心の位置。
    Line { para: usize, set: SetLine, size: Sp, i: Sp, b: Sp },
    /// ブロックの外部オブジェクト：始まりと大きさ。
    Object { o: &'a crate::BlockObject, i: Sp, b: Sp, length: Sp, extent: Sp },
    /// 入れ子の表（[`TableSeq`] の番号）：始まりと大きさ。
    Table { k: usize, i: Sp, b: Sp, length: Sp, extent: Sp },
}

/// 組んだこま。
struct CellLayout<'a> {
    /// こまの最初の行。
    row: usize,
    items: Vec<CellItem<'a>>,
    /// 中身の全体の、こまの組方向の行の方向の長さと行送り方向の大きさ。
    group: (Sp, Sp),
    /// 隅の見出し：段落の番号と行。
    corner: Option<[(usize, SetLine, Sp); 2]>,
}

/// 確定した表の行。
struct BlockLines {
    paras: Vec<(usize, Vec<SetLine>)>,
    size: Sp,
    lead: Sp,
}

impl BlockLines {
    fn new(cx: &Cx<'_>, list: &[usize], diagnostics: &mut Vec<Diagnostic>) -> BlockLines {
        let size = list.first().map_or(Sp::ZERO, |&i| cx.s.ja_font_size().scale(cx.entries[i].source.kind.scale()));
        let paras = list.iter().map(|&i| (i, cx.set_lines(i, &Overrides::new(), diagnostics))).collect();
        BlockLines { paras, size, lead: size.half() }
    }

    /// 行送り方向の大きさ。
    fn extent(&self) -> Sp {
        let n = self.paras.iter().map(|(_, l)| l.len()).sum::<usize>() as i64;
        if n == 0 { Sp::ZERO } else { Sp(self.size.0 * n + self.lead.0 * (n - 1)) }
    }
}

/// 組んだ表。
pub struct TableLayout<'a> {
    seq: usize,
    cols: Columns,
    /// 行の境の横の罫の始まり（行の数 + 1）。
    lines: Vec<Sp>,
    /// 行ごとの、前の罫との間と後ろの罫との間の余白。
    pads: Vec<(Sp, Sp)>,
    cells: Vec<CellLayout<'a>>,
    caption: Option<BlockLines>,
    caption_gap: Sp,
    notes: Option<BlockLines>,
    /// ヘッダー行の数。
    head: usize,
    /// 分けてよい本体の行のまとまり（行の合成でつながった行は一つ）。
    units: Vec<Range<usize>>,
    /// 分けない表の、表の組方向での字詰め方向の長さと行送り方向の大きさ。
    size: (Sp, Sp),
}

/// 表の要素の部分：行の範囲と、表の最初・最後の部分か。
#[derive(Clone, Debug)]
pub struct TablePart {
    pub table: usize,
    pub rows: Range<usize>,
    pub first: bool,
    pub last: bool,
}

impl<'a> TableLayout<'a> {
    /// 表の中の段落の行を確定し、行の高さを決める。`seq` は [`super::sequence::Sequence::tables`] の番号、`inner`
    /// はこの表より前の表（入れ子の表を含む）。
    pub fn new(
        cx: &Cx<'a>,
        seq: usize,
        ts: &TableSeq<'a>,
        cols: Columns,
        inner: &[TableLayout<'a>],
        diagnostics: &mut Vec<Diagnostic>,
    ) -> TableLayout<'a> {
        let (s, t, grid) = (cx.s, ts.table, &ts.prep.grid);
        let m = cols.m;
        let rows = grid.parts.len();
        let content = |col: usize, cols_n: usize| {
            cols.edges[col + cols_n] - cols.edges[col] - cols.rules.vthick[col] - m.pad - m.pad
        };
        let mut cells: Vec<CellLayout<'a>> = grid
            .cells
            .iter()
            .zip(&ts.cells)
            .map(|(g, cs)| {
                let cw = content(g.col, g.cols).max(Sp::ZERO);
                let same = cs.direction == ts.direction;
                let mut items = Vec::new();
                let (mut b, mut gi) = (Sp::ZERO, Sp::ZERO);
                for (k, block) in cs.blocks.iter().enumerate() {
                    if k > 0 {
                        b += m.lead;
                    }
                    match block {
                        CellBlock::Para(i) => {
                            let e = &cx.entries[*i];
                            let size = s.ja_font_size().scale(e.source.kind.scale());
                            for (j, set) in cx.set_lines(*i, &Overrides::new(), diagnostics).into_iter().enumerate() {
                                if j > 0 {
                                    b += m.lead;
                                }
                                gi = gi.max(e.indent + if same { e.measure } else { line::set_width(e.para, &set) });
                                items.push(CellItem::Line { para: *i, set, size, i: e.indent, b: b + size.half() });
                                b += size;
                            }
                        }
                        CellBlock::Object(o) => {
                            let length = o.length.map_or(if same { cw } else { Sp::ZERO }, |l| m.resolve(l));
                            let length = if same { length.min(cw) } else { length };
                            let extent = object_extent(o, &m);
                            items.push(CellItem::Object { o, i: Sp::ZERO, b, length, extent });
                            gi = gi.max(length);
                            b += extent;
                        }
                        // 入れ子の表は、こまのそろえで字詰め方向に寄せる。
                        CellBlock::Table(k) => {
                            let (length, extent) = inner[*k].size;
                            let i = match g.align(t) {
                                crate::CellAlign::Center => (cw - length).half(),
                                crate::CellAlign::End => cw - length,
                                _ => Sp::ZERO,
                            };
                            items.push(CellItem::Table { k: *k, i: i.max(Sp::ZERO), b, length, extent });
                            gi = gi.max(length);
                            b += extent;
                        }
                    }
                }
                let corner = cs.corner.map(|list| {
                    list.map(|i| {
                        let set = cx.set_lines(i, &Overrides::new(), diagnostics).into_iter().next();
                        let set = set.unwrap_or(SetLine {
                            start: 0,
                            last: 0,
                            positions: Vec::new(),
                            overflow: Sp::ZERO,
                            fills: Vec::new(),
                        });
                        let width = cx.entries[i].measure;
                        (i, set, width)
                    })
                });
                CellLayout { row: g.row, items, group: (if same { cw.max(gi) } else { gi }, b), corner }
            })
            .collect();
        // 字の位置・数値でそろえる列：列の中の行を、そろえる位置で並べ、その全体をこまの中央に置く。
        for col in 0..grid.columns {
            let mut lines: Vec<(usize, usize, Sp, Sp)> = Vec::new();
            for (k, (g, cs)) in grid.cells.iter().zip(&ts.cells).enumerate() {
                let align = g.align(t);
                if g.col != col || g.cols != 1 || cs.direction != ts.direction {
                    continue;
                }
                let target = match align {
                    crate::CellAlign::Char(c) => Some(c),
                    crate::CellAlign::Figures => None,
                    _ => continue,
                };
                for (n, item) in cells[k].items.iter().enumerate() {
                    if let CellItem::Line { para, set, .. } = item {
                        let p = cx.entries[*para].para;
                        let w = line::set_width(p, set);
                        let o = target.and_then(|c| line::char_position(p, set, c)).unwrap_or(w);
                        lines.push((k, n, o, w - o));
                    }
                }
            }
            if lines.is_empty() {
                continue;
            }
            let before = lines.iter().map(|l| l.2).max().unwrap_or_default();
            let after = lines.iter().map(|l| l.3).max().unwrap_or_default();
            let free = (content(col, 1) - before - after).max(Sp::ZERO);
            // 後ろの空きを前の空きより大きくしない。
            let front = free - Sp(free.0 / 2);
            for (k, n, o, _) in lines {
                if let CellItem::Line { i, .. } = &mut cells[k].items[n] {
                    *i = front + before - o;
                }
            }
        }
        // 行の高さ。
        let hthick = &cols.rules.hthick;
        let mut pads: Vec<(Sp, Sp)> = (0..rows).map(|r| (m.pad_for(hthick[r]), m.pad_for(hthick[r + 1]))).collect();
        if let Some(every) = t.style.group_every.filter(|&e| e > 0) {
            let mut count = 0u32;
            for r in 0..rows {
                if matches!(grid.parts[r], RowPart::Body(_)) {
                    if r > 0 && grid.parts[r - 1] != grid.parts[r] {
                        count = 0;
                    }
                    if count > 0 && count.is_multiple_of(every) {
                        pads[r].0 += m.size.scale(Scaled(65536 / 4));
                    }
                    count += 1;
                }
            }
        }
        // こまの中身が要る、表の行送り方向の大きさ（余白を含まない）。
        let need = |k: usize, lines: &[Sp]| -> Sp {
            let (g, cs, c) = (&grid.cells[k], &ts.cells[k], &cells[k]);
            if let Some([(_, _, a), (_, _, b)]) = &c.corner {
                let w = cols.edges[g.col + g.cols] - cols.edges[g.col] - cols.rules.vthick[g.col];
                let (pb, pa) = (pads[g.row].0, pads[g.row + g.rows - 1].1);
                let q = m.size.scale(Scaled(65536 / 4));
                let side = |pad: Sp, label: Sp| {
                    let room = (w - m.pad - label - q).max(Sp(1));
                    Sp((i128::from((pad + m.size + q).0) * i128::from(w.0) / i128::from(room.0)) as i64)
                };
                let _ = lines;
                return (side(pb, *a).max(side(pa, *b)) - pb - pa).max(m.size);
            }
            if cs.direction == ts.direction { c.group.1 } else { c.group.0 }
        };
        let mut inner: Vec<Sp> = vec![m.size; rows];
        for (k, g) in grid.cells.iter().enumerate().filter(|(_, g)| g.rows == 1) {
            inner[g.row] = inner[g.row].max(need(k, &[]));
        }
        let place = |inner: &[Sp]| -> Vec<Sp> {
            let mut lines = vec![Sp::ZERO];
            for r in 0..rows {
                let at = lines[r] + hthick[r] + pads[r].0 + inner[r] + pads[r].1;
                lines.push(at);
            }
            lines
        };
        let mut order: Vec<usize> = (0..grid.cells.len()).filter(|&k| grid.cells[k].rows > 1).collect();
        order.sort_by_key(|&k| grid.cells[k].rows);
        for k in order {
            let g = &grid.cells[k];
            let lines = place(&inner);
            let have =
                lines[g.row + g.rows] - lines[g.row] - hthick[g.row] - pads[g.row].0 - pads[g.row + g.rows - 1].1;
            let want = need(k, &lines);
            if want > have {
                inner[g.row + g.rows - 1] += want - have;
            }
        }
        let lines = place(&inner);
        // 分けてよいまとまり。
        let head = grid.parts.iter().take_while(|p| **p == RowPart::Head).count();
        let foot = grid.parts.iter().position(|p| *p == RowPart::Foot).unwrap_or(rows);
        let mut units = Vec::new();
        let mut start = head;
        while start < foot {
            let mut end = start + 1;
            loop {
                let reach = grid
                    .cells
                    .iter()
                    .filter(|g| (start..end).contains(&g.row))
                    .map(|g| g.row + g.rows)
                    .max()
                    .unwrap_or(end);
                if reach <= end {
                    break;
                }
                end = reach;
            }
            units.push(start..end);
            start = end;
        }
        let caption = ts.caption.map(|i| BlockLines::new(cx, &[i], diagnostics));
        let caption_gap = m.lead + t.caption.as_ref().map_or(Sp::ZERO, |c| cx.resolve(c.gap));
        let notes = (!ts.notes.is_empty()).then(|| BlockLines::new(cx, &ts.notes, diagnostics));
        let mut layout = TableLayout {
            seq,
            cols,
            lines,
            pads,
            cells,
            caption,
            caption_gap,
            notes,
            head,
            units,
            size: (Sp::ZERO, Sp::ZERO),
        };
        layout.size = (layout.cols.width, layout.part_extent(ts, &layout.whole()));
        layout
    }

    /// 表の全体を一つの部分にしたもの。
    fn whole(&self) -> TablePart {
        TablePart { table: self.seq, rows: 0..self.lines.len() - 1, first: true, last: true }
    }

    fn caption_before(&self, ts: &TableSeq<'_>) -> bool {
        ts.table.caption.as_ref().is_some_and(|c| c.side == crate::CaptionSide::Before)
    }

    /// 部分の、表の組方向の行送り方向の大きさ（分けた後ろの部分に繰り返すヘッダー行は含まない）。
    fn part_extent(&self, ts: &TableSeq<'_>, part: &TablePart) -> Sp {
        let hthick = &self.cols.rules.hthick;
        let mut extent = self.lines[part.rows.end] - self.lines[part.rows.start];
        if part.last {
            extent += hthick[part.rows.end];
        }
        let before = self.caption_before(ts);
        if let Some(c) = &self.caption
            && ((part.first && before) || (part.last && !before))
        {
            extent += c.extent() + self.caption_gap;
        }
        if let Some(n) = &self.notes
            && part.last
        {
            extent += self.cols.m.lead + n.extent();
        }
        extent
    }

    /// 分けた後ろの部分の先頭の罫を `line` に替えたとき、行 `row` の前の罫より太くなる分（こまをその分下げる）。
    fn top_extra(&self, row: usize, line: &[Option<TableRule>]) -> Sp {
        let m = &self.cols.m;
        let thick = line.iter().flatten().map(|r| m.thickness(r)).max().unwrap_or(Sp::ZERO);
        (thick - self.cols.rules.hthick[row]).max(Sp::ZERO)
    }

    /// 別の段に分けた後ろの部分の先頭に引く、表の前の罫（見える罫）。
    fn before_line(&self, t: &crate::Table) -> Vec<Option<TableRule>> {
        vec![Some(t.style.rules.before.clone()); self.cols.edges.len() - 1]
    }

    /// 繰り返すヘッダー行の大きさ。
    fn head_extent(&self) -> Sp {
        self.lines[self.head] - self.lines[0]
    }

    /// 版面に積む要素に分ける：分けてよい表は、本体の行のまとまりごと（最初の部分はキャプション・ヘッダー行・
    /// 最初のまとまり、最後の部分はフッター行・後ろのキャプション・表の注を含む）。そうでなければ一つ。
    pub fn pieces(
        &self,
        cx: &Cx<'a>,
        ts: &TableSeq<'a>,
        mode: Mode,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Vec<(Row<'a>, Piece)> {
        let (s, geometry) = (cx.s, cx.geometry);
        let t = ts.table;
        let rows = self.lines.len() - 1;
        let same = ts.direction == s.direction;
        let float = match t.placement {
            crate::TablePlacement::Float(f) => Some(f),
            _ => None,
        };
        // 本文と組方向の違う表は分けない。
        let split = matches!(t.placement, crate::TablePlacement::Split) && self.units.len() > 1 && same;
        let parts: Vec<TablePart> = if split {
            let n = self.units.len();
            self.units
                .iter()
                .enumerate()
                .map(|(k, u)| TablePart {
                    table: self.seq,
                    rows: (if k == 0 { 0 } else { u.start })..(if k + 1 == n { rows } else { u.end }),
                    first: k == 0,
                    last: k + 1 == n,
                })
                .collect()
        } else {
            vec![TablePart { table: self.seq, rows: 0..rows, first: true, last: true }]
        };
        let body = cx.body();
        let (inline, _) = self.box_size(ts, s.direction);
        let head = if self.head > 0 { self.head_extent() } else { Sp::ZERO };
        let before_line = self.before_line(t);
        parts
            .into_iter()
            .map(|part| {
                let extent = if same { self.part_extent(ts, &part) } else { self.box_size(ts, s.direction).1 };
                // 空の段にも入らない部分は、そのまま置く（版面から出る）ので知らせる。後ろの部分は、段の先頭で繰り返す
                // ヘッダー行の分も含める。
                let tallest = extent + if part.first { Sp::ZERO } else { head };
                let overflow = tallest - geometry.capacity();
                if geometry.is_paged() && overflow > Sp::ZERO {
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Overfull,
                        source: SourceSpan::default(),
                        message: crate::Message::TableTooTall { overflow },
                    });
                }
                let piece = Piece {
                    extent,
                    gap: if part.first { geometry.leading() } else { Sp::ZERO },
                    on_grid: false,
                    head: if part.first || head == Sp::ZERO {
                        Sp::ZERO
                    } else {
                        head + self.top_extra(part.rows.start, &self.cols.rules.h[self.head])
                    },
                    split_top: if part.first { Sp::ZERO } else { self.top_extra(part.rows.start, &before_line) },
                    head_verso: s.direction == Direction::Tate && !t.style.repeat_head_always,
                    float: float.map(|f| crate::page::FloatSpec {
                        area: match (f.area, mode) {
                            (crate::FloatArea::Here, Mode::Compile) => {
                                diagnostics.push(Diagnostic {
                                    kind: DiagnosticKind::Input,
                                    source: SourceSpan::default(),
                                    message: crate::Message::HereFloatInCompile,
                                });
                                crate::FloatArea::TopOrBottom
                            }
                            (a, _) => a,
                        },
                        wrap: f.wrap,
                        window: f.window,
                        cut: inline + s.ja_font_size(),
                    }),
                    ..body
                };
                (Row::Table(part), piece)
            })
            .collect()
    }

    /// 分けない表の箱の、本文の組方向での字詰め方向の長さと行送り方向の大きさ。
    fn box_size(&self, ts: &TableSeq<'_>, body: Direction) -> (Sp, Sp) {
        let (u, v) = self.size;
        if ts.direction == body { (u, v) } else { (v, u) }
    }

    /// 部分の行の段落と行（アンカーを集める。入れ子の表の行も）。`tables` は組んだ表の全体。
    pub fn lines_of<'s>(&'s self, part: &TablePart, tables: &'s [TableLayout<'a>]) -> Vec<(usize, &'s SetLine)> {
        let mut out = Vec::new();
        if part.first
            && let Some(c) = &self.caption
        {
            out.extend(c.paras.iter().flat_map(|(i, l)| l.iter().map(move |set| (*i, set))));
        }
        for cell in self.cells.iter().filter(|c| part.rows.contains(&c.row)) {
            for item in &cell.items {
                match item {
                    CellItem::Line { para, set, .. } => out.push((*para, set)),
                    CellItem::Table { k, .. } => out.extend(tables[*k].lines_of(&tables[*k].whole(), tables)),
                    CellItem::Object { .. } => {}
                }
            }
        }
        if part.last
            && let Some(n) = &self.notes
        {
            out.extend(n.paras.iter().flat_map(|(i, l)| l.iter().map(move |set| (*i, set))));
        }
        out
    }

    /// 部分を表示リストに足す。`at` は要素を置いた場所、`repeat` は分けた後ろの部分の先頭にヘッダー行を繰り返すか、
    /// `split_top` は前の部分と別の段・ページに置いたか。
    #[allow(clippy::too_many_arguments)]
    pub fn emit(
        &self,
        cx: &Cx<'a>,
        seqs: &[TableSeq<'a>],
        emit: &Emit<'_>,
        part: &TablePart,
        piece: &Piece,
        (page, column, start): (usize, usize, Sp),
        flags: (bool, bool),
        items: &mut Vec<DisplayItem>,
    ) {
        let geometry = cx.geometry;
        // 要素の矩形（表の全体の幅を、段の行長の中央に置く）。
        let measure = match piece.float {
            Some(f) if matches!(f.area, crate::FloatArea::Page | crate::FloatArea::Spread) => geometry.span_measure(),
            _ => geometry.measure(),
        };
        // 引用の中の表は、引用の字下げ・字上げの間の中央に置く。
        let (indent, outdent) = seqs[self.seq].nest.map_or((Sp::ZERO, Sp::ZERO), |n| (n.start, n.end));
        let measure = measure - indent - outdent;
        let (length, _) = self.box_size(&seqs[self.seq], cx.s.direction);
        // 回り込む表は、本文が避ける側（図版と同じ側）に寄せる。そうでなければ中央に置く。
        let inline = match piece.float.filter(|f| f.wraps(cx.s.direction)) {
            Some(f) => {
                let at_start = start + piece.extent.half() <= geometry.capacity().half();
                if geometry.wrap_sides(&f, page, at_start).1 { Sp::ZERO } else { measure - length }
            }
            None => (measure - length).half(),
        }
        .max(Sp::ZERO)
            + indent;
        let rect = geometry.area(page, column, start, piece.extent, inline, length);
        self.draw(cx, seqs, emit, part, (page, rect), flags, items);
    }

    /// 部分を矩形 `rect` に描く（`repeat`・`split_top` は [`TableLayout::emit`] と同じ）。
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        cx: &Cx<'a>,
        seqs: &[TableSeq<'a>],
        emit: &Emit<'_>,
        part: &TablePart,
        (page, rect): (usize, Rect),
        (repeat, split_top): (bool, bool),
        items: &mut Vec<DisplayItem>,
    ) {
        let ts = &seqs[self.seq];
        let t = ts.table;
        let m = &self.cols.m;
        let frame = Frame { direction: ts.direction, rect };
        let table_emit = emit.with_direction(ts.direction);
        let grid_u = (self.cols.width - self.cols.total).half();
        let mut v = Sp::ZERO;
        let before = self.caption_before(ts);
        let block = |b: &BlockLines, measure: Sp, v: Sp, items: &mut Vec<DisplayItem>| {
            let u0 = (self.cols.width - measure).half();
            let mut at = v;
            for (i, sets) in &b.paras {
                let e = &cx.entries[*i];
                for set in sets {
                    let (origin, center) = frame.line(u0 + e.indent, at + b.size.half());
                    table_emit.line(e.para, e.source.paragraph, set, (origin, center), b.size, (page, &mut *items));
                    at += b.size + b.lead;
                }
            }
        };
        if part.first
            && before
            && let Some(c) = &self.caption
        {
            block(c, self.cols.caption_measure, v, items);
            v += c.extent() + self.caption_gap;
        }
        let rules = &self.cols.rules;
        if repeat {
            self.emit_rows(cx, seqs, emit, &frame, (grid_u, v - self.lines[0]), 0..self.head, page, items);
            self.emit_rules(&frame, (grid_u, v - self.lines[0]), 0..self.head, None, false, emit, items);
            v += self.head_extent();
        }
        // 前の部分の罫：ヘッダー行を繰り返したなら、ヘッダー行の後ろの罫。別の段に分けたなら、表の前の罫（見える罫）。
        // 替えた罫が太ければ、その分こまを下げる（割り付けでも [`TableLayout::top_extra`] の分を取っている）。
        let top = if repeat {
            Some(rules.h[self.head].clone())
        } else if split_top {
            Some(self.before_line(t))
        } else {
            None
        };
        let extra = top.as_ref().map_or(Sp::ZERO, |line| self.top_extra(part.rows.start, line));
        let shift = v + extra - self.lines[part.rows.start];
        self.emit_rows(cx, seqs, emit, &frame, (grid_u, shift), part.rows.clone(), page, items);
        self.emit_rules(&frame, (grid_u, shift), part.rows.clone(), top, part.last, emit, items);
        v = shift + self.lines[part.rows.end];
        if part.last {
            v += rules.hthick[part.rows.end];
            if !before && let Some(c) = &self.caption {
                v += self.caption_gap;
                block(c, self.cols.caption_measure, v, items);
                v += c.extent();
            }
            if let Some(n) = &self.notes {
                v += m.lead;
                block(n, self.cols.notes_measure, v, items);
            }
        }
    }

    /// 行 `rows` のこま（背景・中身・斜めの線）を、表の座標を `(du, dv)` だけずらして足す。
    #[allow(clippy::too_many_arguments)]
    fn emit_rows(
        &self,
        cx: &Cx<'a>,
        seqs: &[TableSeq<'a>],
        emit: &Emit<'_>,
        frame: &Frame,
        (du, dv): (Sp, Sp),
        rows: Range<usize>,
        page: usize,
        items: &mut Vec<DisplayItem>,
    ) {
        let ts = &seqs[self.seq];
        let m = &self.cols.m;
        let grid = &ts.prep.grid;
        let (edges, vthick, hthick) = (&self.cols.edges, &self.cols.rules.vthick, &self.cols.rules.hthick);
        for ((g, cs), cell) in grid.cells.iter().zip(&ts.cells).zip(&self.cells) {
            if !rows.contains(&g.row) {
                continue;
            }
            let special = emit.specials.and_then(|p| p.of_cell(g.cell));
            let (u0, u1) = (du + edges[g.col] + vthick[g.col], du + edges[g.col + g.cols]);
            let (v0, v1) = (dv + self.lines[g.row] + hthick[g.row], dv + self.lines[g.row + g.rows]);
            let rect = frame.rect(u0, v0, u1, v1);
            if let (Some(p), Some(id)) = (emit.specials, special) {
                p.rect_fragment(id, page, rect);
            }
            if let Some(f) = &g.cell.background {
                emit.fill(f, rect, special, items);
            }
            let (pb, pa) = (self.pads[g.row].0, self.pads[g.row + g.rows - 1].1);
            // 隅のこま：二つの見出しを隅に置き、間に斜めの線を引く。
            if let (Some(k), Some([(ci, cset, a), (ri, rset, _)])) = (&g.cell.corner, &cell.corner) {
                let table_emit = emit.with_direction(ts.direction);
                for (i, set, u, v) in [
                    (*ci, cset, u1 - m.pad - *a, v0 + pb + m.size.half()),
                    (*ri, rset, u0 + m.pad, v1 - pa - m.size.half()),
                ] {
                    let e = &cx.entries[i];
                    let (origin, center) = frame.line(u, v);
                    table_emit.line(e.para, e.source.paragraph, set, (origin, center), m.size, (page, &mut *items));
                }
                let rule = k.rule.clone().unwrap_or(TableRule::THIN);
                emit.segment(
                    frame.point(u0, v0),
                    frame.point(u1, v1),
                    m.thickness(&rule),
                    rule.fill.as_ref(),
                    special,
                    items,
                );
                continue;
            }
            // 中身の矩形と、こまの組方向の座標。
            let content = frame.rect(u0 + m.pad, v0 + pb, u1 - m.pad, v1 - pa);
            let (ii, bb) = match cs.direction {
                Direction::Yoko => (content.width, content.height),
                Direction::Tate => (content.height, content.width),
            };
            let valign = |room: Sp| match g.cell.v_align {
                CellVAlign::Start => Sp::ZERO,
                CellVAlign::End => room.max(Sp::ZERO),
                _ => room.max(Sp::ZERO).half(),
            };
            let (oi, ob) = if cs.direction == ts.direction {
                (Sp::ZERO, valign(bb - cell.group.1))
            } else {
                (valign(ii - cell.group.0), (bb - cell.group.1).max(Sp::ZERO).half())
            };
            let at = |i: Sp, b: Sp| match cs.direction {
                Direction::Yoko => (content.x + oi + i, content.y + ob + b),
                Direction::Tate => (content.y + oi + i, content.x + content.width - ob - b),
            };
            let cell_emit = emit.with_direction(cs.direction);
            for item in &cell.items {
                match item {
                    CellItem::Line { para, set, size, i, b } => {
                        let e = &cx.entries[*para];
                        let (origin, center) = at(*i, *b);
                        cell_emit.line(e.para, e.source.paragraph, set, (origin, center), *size, (page, &mut *items));
                    }
                    CellItem::Object { o, i, b, length, extent } => {
                        let (a, c) = at(*i, *b);
                        let rect = match cs.direction {
                            Direction::Yoko => Rect { x: a, y: c, width: *length, height: *extent },
                            Direction::Tate => Rect { x: c - *extent, y: a, width: *extent, height: *length },
                        };
                        items.push(DisplayItem::Object(crate::PlacedObject {
                            key: o.object.key.clone(),
                            alt: o.object.alt.clone(),
                            media: o.object.media.clone(),
                            rect,
                            depth: 0,
                            clip: None,
                            special: emit.specials.and_then(|p| p.of_object(o)),
                        }));
                        if let Some(p) = emit.specials {
                            p.object_fragment(o, page, rect);
                        }
                    }
                    CellItem::Table { k, i, b, length, extent } => {
                        let (a, c) = at(*i, *b);
                        let rect = match cs.direction {
                            Direction::Yoko => Rect { x: a, y: c, width: *length, height: *extent },
                            Direction::Tate => Rect { x: c - *extent, y: a, width: *extent, height: *length },
                        };
                        let nested = &cx.tables[*k];
                        nested.draw(cx, seqs, emit, &nested.whole(), (page, rect), (false, false), items);
                    }
                }
            }
            let r = &g.cell.rules;
            for (rule, from, to) in [(&r.down, (u0, v0), (u1, v1)), (&r.up, (u1, v0), (u0, v1))] {
                if let Some(rule) = rule {
                    let (from, to) = (frame.point(from.0, from.1), frame.point(to.0, to.1));
                    emit.segment(from, to, m.thickness(rule), rule.fill.as_ref(), special, items);
                }
            }
        }
    }

    /// 行 `rows` の罫を足す：行の前の横の罫（`top` があれば、最初の行の前はそれ）、縦の罫、`close` なら最後の行の
    /// 後ろの横の罫。
    #[allow(clippy::too_many_arguments)]
    fn emit_rules(
        &self,
        frame: &Frame,
        (du, dv): (Sp, Sp),
        rows: Range<usize>,
        top: Option<Vec<Option<TableRule>>>,
        close: bool,
        emit: &Emit<'_>,
        items: &mut Vec<DisplayItem>,
    ) {
        let m = &self.cols.m;
        let rules = &self.cols.rules;
        let edges = &self.cols.edges;
        let n = edges.len() - 1;
        let hlines = rows.clone().chain(close.then_some(rows.end));
        for k in hlines {
            let line = match &top {
                Some(top) if k == rows.start => top,
                _ => &rules.h[k],
            };
            let v = dv + self.lines[k];
            for (c, rule) in line.iter().enumerate() {
                let Some(rule) = rule else { continue };
                let thick = m.thickness(rule);
                if thick <= Sp::ZERO {
                    continue;
                }
                // 替えた先頭の罫は、こまの手前に接するように引く（太い罫の分は、こまを下げてある）。
                let v = if top.is_some() && k == rows.start { v + rules.hthick[k] - thick } else { v };
                let (u0, u1) = (du + edges[c], du + edges[c + 1] + rules.vthick[c + 1]);
                emit.rule(frame.rect(u0, v, u1, v + thick), rule.fill.as_ref(), items);
            }
        }
        for (k, line) in rules.v.iter().enumerate().take(n + 1) {
            for r in rows.clone() {
                let Some(rule) = &line[r] else { continue };
                let thick = m.thickness(rule);
                if thick <= Sp::ZERO {
                    continue;
                }
                let (v0, v1) = (dv + self.lines[r], dv + self.lines[r + 1] + rules.hthick[r + 1]);
                let u = du + edges[k];
                emit.rule(frame.rect(u, v0, u + thick, v1), rule.fill.as_ref(), items);
            }
        }
    }
}

/// 表の座標からページの座標への写し方：表を矩形 `rect` に置く（横組の表は左上から、縦組の表は右上から）。
struct Frame {
    direction: Direction,
    rect: Rect,
}

impl Frame {
    fn point(&self, u: Sp, v: Sp) -> (Sp, Sp) {
        match self.direction {
            Direction::Yoko => (self.rect.x + u, self.rect.y + v),
            Direction::Tate => (self.rect.x + self.rect.width - v, self.rect.y + u),
        }
    }

    fn rect(&self, u0: Sp, v0: Sp, u1: Sp, v1: Sp) -> Rect {
        let (a, b) = (self.point(u0, v0), self.point(u1, v1));
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        Rect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }
    }

    /// 表の組方向の行の、行頭 `u` と中心線 `v` の、ページの座標での行頭と中心線（[`Emit::line`] の形）。
    fn line(&self, u: Sp, v: Sp) -> (Sp, Sp) {
        let (x, y) = self.point(u, v);
        match self.direction {
            Direction::Yoko => (x, y),
            Direction::Tate => (y, x),
        }
    }
}
