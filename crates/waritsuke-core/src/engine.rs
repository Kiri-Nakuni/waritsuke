//! 組版のエンジン：文書を受け取り、段落ごとの結果をキャッシュしながら組む。
//!
//! 差分組版は、純粋な関数（段落の中間表現の構成、行分割）の結果のメモ化として作る。キャッシュの鍵は
//! 結果を決める引数をすべて含むので、キャッシュがあってもなくても結果は同じになる（要件 §3.6）。

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use xxhash_rust::xxh3::Xxh3;

use crate::display::{
    Diagnostic, DiagnosticKind, DisplayItem, Folio, GlyphRun, Layout, Page, PagePlace, PageSide, PositionedGlyph,
    Rotation, Rule, RunRole,
};
use crate::doc::{Block, Document, Heading, Paragraph, SourceSpan};
use crate::font::FontId;
use crate::length::{Length, Scaled, Sp};
use crate::line::{self, Method, SetLine};
use crate::para::{self, Ctx, FaceSel, Para};
use crate::settings::{Binding, Direction, HeadingLineGap, LineSpacing, PageMode, Pagination, Rules, Settings};
use crate::shape::Face;

/// 組み方。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mode {
    /// プレビュー：`focus` の段落（エディタのカーソルがある段落）は貪欲法、それ以外は段落最適化で行分割する。
    /// ページ分割は先頭から詰める。
    Preview { focus: Option<usize> },
}

/// ページなしのモードで、一つの区画に入れる行の数。
const UNPAGED_CHUNK_LINES: usize = 20;

/// 組版のエンジン。読み込んだフォントと、段落ごとの結果のキャッシュを持つ。
#[derive(Default)]
pub struct Engine {
    faces: HashMap<FontId, Face>,
    paras: HashMap<u128, Cached<Para>>,
    breaks: HashMap<u128, Cached<Vec<usize>>>,
    generation: u64,
}

struct Cached<T> {
    value: T,
    used: u64,
}

impl Engine {
    pub fn new() -> Engine {
        Engine::default()
    }

    /// 文書を組む。
    pub fn layout(&mut self, doc: &Document, mode: Mode) -> Layout {
        self.generation += 1;
        let s = &doc.settings;
        let mut diagnostics = Vec::new();
        let fonts = vec![s.fonts.ja.clone(), s.fonts.latin.clone()];
        for f in &fonts {
            if let std::collections::hash_map::Entry::Vacant(e) = self.faces.entry(f.id()) {
                match Face::load(f) {
                    Some(face) => {
                        e.insert(face);
                    }
                    None => diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Settings,
                        source: SourceSpan::default(),
                        message: "フォントを読み込めない".into(),
                    }),
                }
            }
        }
        if !diagnostics.is_empty() {
            return Layout { pages: vec![], fonts, diagnostics };
        }
        let latin = &self.faces[&s.fonts.latin.id()];
        let geometry = Geometry::new(s, latin.to_sp(latin.x_height(), s.font_size));
        if let Some(msg) = geometry.check(s) {
            diagnostics.push(Diagnostic {
                kind: DiagnosticKind::Settings,
                source: SourceSpan::default(),
                message: msg,
            });
        }
        let ctx_key = context_key(s);
        let generation = self.generation;
        // 段落（見出しの文字列も）ごとに、中間表現と行分割を（キャッシュから、なければ作って）得る。
        let mut paragraphs: Vec<(&Paragraph, Option<&Heading>)> = Vec::new();
        // 行の並びの元（段落の番号か、空き行の数）。
        let mut order = Vec::with_capacity(doc.blocks.len());
        for b in &doc.blocks {
            match b {
                Block::Paragraph(p) => {
                    order.push(Slot::Para(paragraphs.len()));
                    paragraphs.push((p, None));
                }
                Block::Heading(h) => {
                    order.push(Slot::Para(paragraphs.len()));
                    paragraphs.push((&h.paragraph, Some(h)));
                }
                Block::BlankLines(n) => order.push(Slot::Blank(*n)),
            }
        }
        let mut keys = Vec::with_capacity(paragraphs.len());
        // 段落ごとの行長と、行頭の字下げ（字下げ・字上げ、JLReq §3.5.2。見出しも本文の字の大きさで解決する）。
        let latin_ex = latin.to_sp(latin.x_height(), s.font_size);
        let resolve = |l| crate::para::resolve_length(l, s.ja_font_size(), s.font_size, latin_ex);
        let shapes: Vec<(Sp, Sp)> = paragraphs
            .iter()
            .map(|(p, _)| {
                let (start, end) = (resolve(p.style.start_indent), resolve(p.style.end_indent));
                (geometry.measure - start - end, start)
            })
            .collect();
        for (i, (p, heading)) in paragraphs.iter().enumerate() {
            let measure = shapes[i].0;
            let scale = heading.map_or(Scaled::ONE, heading_scale);
            let key = paragraph_key(p, ctx_key, scale, heading.is_some());
            if !self.paras.contains_key(&key) {
                // 見出しは字の大きさを変え、本文の段落の字下げを使わない。
                let rules =
                    if heading.is_some() { Rules { indent: Length::Abs(Sp::ZERO), ..s.rules } } else { s.rules };
                let cx = Ctx {
                    ja: &self.faces[&s.fonts.ja.id()],
                    latin: &self.faces[&s.fonts.latin.id()],
                    direction: s.direction,
                    ja_size: s.ja_font_size().scale(scale),
                    latin_size: s.font_size.scale(scale),
                    rules,
                };
                let built = para::build(p, &cx);
                self.paras.insert(key, Cached { value: built, used: generation });
            }
            let entry = self.paras.get_mut(&key).expect("入れた");
            entry.used = generation;
            let method = match mode {
                Mode::Preview { focus } if focus == Some(i) => Method::Greedy,
                Mode::Preview { .. } => Method::Optimal,
            };
            let bkey = break_key(key, measure, method);
            if let std::collections::hash_map::Entry::Vacant(e) = self.breaks.entry(bkey) {
                let ends = line::break_lines(&entry.value, measure, method);
                e.insert(Cached { value: ends, used: generation });
            }
            self.breaks.get_mut(&bkey).expect("入れた").used = generation;
            keys.push((key, bkey));
        }
        // 使わなかったものを捨てる。
        self.paras.retain(|_, c| c.used == generation);
        self.breaks.retain(|_, c| c.used == generation);

        // 行を確定する。
        let mut rows: Vec<Row> = Vec::new();
        for slot in &order {
            let i = match *slot {
                Slot::Para(i) => i,
                Slot::Blank(n) => {
                    rows.extend((0..n).map(|_| Row::Blank));
                    continue;
                }
            };
            let (key, bkey) = &keys[i];
            let para = &self.paras[key].value;
            let (p, heading) = paragraphs[i];
            for (inline, msg) in &para.problems {
                let kind =
                    if msg.contains("字形がない") { DiagnosticKind::MissingGlyph } else { DiagnosticKind::Input };
                diagnostics.push(Diagnostic { kind, source: p.inlines[*inline as usize].source, message: msg.clone() });
            }
            let mut start = 0;
            let mut set_lines = Vec::new();
            for &last in &self.breaks[bkey].value {
                let set = line::set_line(para, start, last, shapes[i].0);
                if set.overflow > Sp::ZERO {
                    let inline = para.units[start].inline as usize;
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Overfull,
                        source: p.inlines[inline].source,
                        message: format!("行が行長を {:.2} pt 超えた", set.overflow.0 as f64 / 65536.0),
                    });
                }
                set_lines.push(set);
                start = last + 1;
            }
            match heading {
                None => rows.extend(set_lines.into_iter().map(|set| Row::Line(i, set))),
                Some(h) => {
                    let (size, gap) = heading_metrics(s, h);
                    let k = set_lines.len().max(1) as i64;
                    let extent = Sp(size.0 * k + gap.0 * (k - 1));
                    let mut slots = h.lines.max(1) as usize;
                    while geometry.block_extent(slots) < extent {
                        slots += 1;
                    }
                    rows.push(Row::Heading { para: i, lines: set_lines, slots });
                }
            }
        }

        // ページ（区画）に分ける：行ごとに（ページ、行の位置）を決める。
        let per_page = geometry.lines_per_page.max(1);
        let mut placed: Vec<(usize, usize)> = Vec::with_capacity(rows.len());
        let (mut page, mut k) = (0, 0);
        for (n, row) in rows.iter().enumerate() {
            let need = row.slots();
            if k > 0 && k + need > per_page {
                (page, k) = (page + 1, 0);
            } else if k > 0 && k + need == per_page && matches!(row, Row::Heading { .. }) && n + 1 < rows.len() {
                // 行取りは収まるが、後ろに本文が入らない：次のページへ送る（縦組の偶数ページは置いておける）。
                let even = s.direction == Direction::Tate && geometry.place(page).is_some_and(|p| !p.is_recto());
                if !(even && s.rules.heading.keep_at_even_page_end) {
                    (page, k) = (page + 1, 0);
                }
            }
            placed.push((page, k));
            k += need;
            if k >= per_page {
                (page, k) = (page + 1, 0);
            }
        }
        let page_count = placed.last().map_or(0, |&(p, _)| p + 1);
        let mut used = vec![0usize; page_count];
        for (row, &(p, k)) in rows.iter().zip(&placed) {
            used[p] = used[p].max(k + row.slots());
        }

        // 表示リストを作る。
        let emit = Emit { s, faces: &self.faces, ja: s.fonts.ja.id(), latin: s.fonts.latin.id() };
        let mut items_of: Vec<Vec<DisplayItem>> = (0..page_count).map(|_| Vec::new()).collect();
        for (row, &(page_no, k)) in rows.iter().zip(&placed) {
            let items = &mut items_of[page_no];
            match row {
                Row::Blank => {}
                Row::Line(pi, set) => {
                    let (origin, center) = geometry.line_origin(page_no, k);
                    let para = &self.paras[&keys[*pi].0].value;
                    emit.line(para, paragraphs[*pi].0, set, (origin + shapes[*pi].1, center), s.ja_font_size(), items);
                }
                Row::Heading { para: pi, lines, slots } => {
                    let h = paragraphs[*pi].1.expect("見出し");
                    let (size, gap) = heading_metrics(s, h);
                    let (origin, first) = geometry.line_origin(page_no, k);
                    let (_, last) = geometry.line_origin(page_no, k + slots - 1);
                    // 行取りの領域の中央に、見出しの行の全体の中央を合わせる。
                    let mid = Sp((first.0 + last.0) / 2);
                    let sign = if s.direction == Direction::Tate { -1 } else { 1 };
                    let pitch = (size + gap).0;
                    let n = lines.len() as i64;
                    let para = &self.paras[&keys[*pi].0].value;
                    for (j, set) in lines.iter().enumerate() {
                        let center = Sp(mid.0 + sign * (2 * j as i64 - (n - 1)) * pitch / 2);
                        emit.line(para, paragraphs[*pi].0, set, (origin + shapes[*pi].1, center), size, items);
                    }
                }
            }
        }
        let mut pages = Vec::with_capacity(page_count);
        for (page_no, items) in items_of.into_iter().enumerate() {
            let (width, height) = geometry.page_size(used[page_no]);
            let (place, folio) = (geometry.place(page_no), geometry.folio(page_no));
            let fingerprint = fingerprint((width, height, place, folio), &items);
            pages.push(Page { width, height, items, place, folio, fingerprint });
        }
        Layout { pages, fonts, diagnostics }
    }
}

/// 確定した行の並び（ページに分ける前）。
enum Row {
    /// 段落の行（段落の番号）。
    Line(usize, SetLine),
    /// 空き行一行。
    Blank,
    /// 見出し：行取りの `slots` 行を占め、その中央に見出しの行（`lines`）を置く。
    Heading { para: usize, lines: Vec<SetLine>, slots: usize },
}

impl Row {
    /// 占める行の数。
    fn slots(&self) -> usize {
        match self {
            Row::Line(..) | Row::Blank => 1,
            Row::Heading { slots, .. } => *slots,
        }
    }
}

/// 見出しの字の大きさの比（0 以下なら本文と同じ）。
fn heading_scale(h: &Heading) -> Scaled {
    if h.size.0 > 0 { h.size } else { Scaled::ONE }
}

/// 見出しの和文の字の大きさと、折り返したときの行間。
fn heading_metrics(s: &Settings, h: &Heading) -> (Sp, Sp) {
    let size = s.ja_font_size().scale(heading_scale(h));
    let gap = match s.rules.heading.line_gap {
        HeadingLineGap::Half => Sp(size.0 / 2),
        HeadingLineGap::Third => Sp(size.0 / 3),
    };
    (size, gap)
}

/// 行の字形を表示リストに足すのに要るもの。
struct Emit<'a> {
    s: &'a Settings,
    faces: &'a HashMap<FontId, Face>,
    ja: FontId,
    latin: FontId,
}

impl Emit<'_> {
    /// 確定した行一つの字形と罫を足す。`origin` は行頭の行の方向の位置、`center` は行の中心線、`ja_size` はその
    /// 段落の和文の字の大きさ（割注の組み直しに使う）。
    fn line(
        &self,
        para: &Para,
        p: &Paragraph,
        set: &SetLine,
        (origin, center): (Sp, Sp),
        ja_size: Sp,
        items: &mut Vec<DisplayItem>,
    ) {
        let s = self.s;
        // 割注の字を、この行の中で二行に組み直す（字形ごとのずれ）。
        let mut shifts: std::collections::HashMap<u32, (Sp, Sp)> = std::collections::HashMap::new();
        shifts.extend(para::warichu_layout(para, set.start, set.last, &set.positions, s.direction, ja_size));
        // 熟語の中で改行した熟語ルビを、この行の部分だけで組み直す。
        for (gi, d) in para::split_shifts(para, set.start..=set.last, &set.positions) {
            shifts.entry(gi).or_default().0 += d;
        }
        // ハイフンで終わる行は、最後の箱の後ろにハイフンを置く。
        let hyphenated = set.last + 1 < para.units.len() && para.seams[set.last].hyphen;
        let tail = hyphenated.then(|| {
            let u = &para.units[set.last];
            (set.positions[set.last - set.start] + u.width, u.inline, para.hyphen_glyphs.clone())
        });
        let boxes = para.units[set.start..=set.last]
            .iter()
            .enumerate()
            .map(|(n, u)| (set.positions[n], u.inline, u.glyphs.clone()))
            .chain(tail);
        // 字形の並びは、行の中で、同じインライン要素の字形をまとめる。本文の並びは読む順を保つため、直前の
        // 本文の並びにだけ続ける。ルビ・圏点などは、同じ要素の開いている並びならどれに続けてもよい。
        let mut open: Vec<GlyphRun> = Vec::new();
        let mut last_text: Option<usize> = None;
        // 直前の本文の字がダッシュなら、その墨の枠（続くダッシュとの間を罫で埋めるため）。
        let mut dash: Option<[Sp; 4]> = None;
        let mut rules = Vec::new();
        for (pos, inline, glyph_range) in boxes {
            let source = p.inlines[inline as usize].source;
            for gi in glyph_range {
                let g = &para.glyphs[gi as usize];
                let (shift_inline, shift_block) = shifts.get(&gi).copied().unwrap_or_default();
                let font = match g.face {
                    FaceSel::Ja => self.ja,
                    FaceSel::Latin => self.latin,
                };
                let rotation = if g.rotated { Rotation::Clockwise90 } else { Rotation::Upright };
                let inline = origin + pos + g.inline + shift_inline;
                let block = center + g.block + shift_block;
                let (x, y) = match s.direction {
                    Direction::Yoko => (inline, block),
                    Direction::Tate => (block, inline),
                };
                let fits = |r: &GlyphRun| {
                    r.font == font
                        && r.size == g.size
                        && r.rotation == rotation
                        && r.x_scale == g.x_scale
                        && r.role == g.role
                        && r.source == source
                };
                let found = if g.role == RunRole::Text {
                    last_text.filter(|&k| fits(&open[k]))
                } else {
                    open.iter().rposition(fits)
                };
                let k = found.unwrap_or_else(|| {
                    open.push(GlyphRun {
                        font,
                        size: g.size,
                        rotation,
                        x_scale: g.x_scale,
                        glyphs: Vec::new(),
                        text: String::new(),
                        role: g.role,
                        source,
                    });
                    open.len() - 1
                });
                if g.role == RunRole::Text {
                    last_text = Some(k);
                }
                let r = &mut open[k];
                let (a, b) = para.glyph_text[gi as usize];
                if g.role == RunRole::Text && a < b {
                    let ink = (s.rules.connect_dashes && is_dash(&para.text[a as usize..b as usize]))
                        .then(|| self.faces[&font].ink_box(g.gid))
                        .flatten()
                        .map(|(bx, by, w, h)| {
                            let face = &self.faces[&font];
                            let sp = |v| face.to_sp(v, g.size);
                            // 字面の枠（フォントの座標は上が正、h は負）。回した字（縦組の欧文の向き）は、
                            // 字の x がページの下へ、字の上がページの右へ向く。
                            if g.rotated {
                                [x + sp(by + h), y + sp(bx), x + sp(by), y + sp(bx + w)]
                            } else {
                                [x + sp(bx), y - sp(by), x + sp(bx + w), y - sp(by + h)]
                            }
                        });
                    if let (Some(prev), Some(cur)) = (dash, ink) {
                        rules.extend(dash_join(prev, cur, s.direction, g.size));
                    }
                    dash = ink;
                }
                // 文字列のない字形（同じクラスタの二つ目以降）は、前の字形と同じクラスタ。
                let cluster = match r.glyphs.last() {
                    Some(prev) if a == b => prev.cluster,
                    _ => r.text.len() as u32,
                };
                r.text.push_str(&para.text[a as usize..b as usize]);
                r.glyphs.push(PositionedGlyph { id: g.gid, x, y, cluster });
            }
        }
        items.extend(open.into_iter().map(DisplayItem::Glyphs));
        items.extend(rules.into_iter().map(DisplayItem::Rule));
    }
}

/// 行の並びの元。
enum Slot {
    /// 段落（`paragraphs` の番号）。
    Para(usize),
    /// 空き行の数。
    Blank(u32),
}

/// 字形の文字列（前の区切りを除く）がダッシュ（U+2014・U+2015）か。
fn is_dash(text: &str) -> bool {
    matches!(text.trim_start_matches(['\n', ' ']), "\u{2014}" | "\u{2015}")
}

/// 続く二つのダッシュの墨の枠（x0, y0, x1, y1）の間を埋める罫。字の方向に並び、間が一字より狭く、行と直角の
/// 方向に重なるときだけ。
fn dash_join(prev: [Sp; 4], cur: [Sp; 4], direction: Direction, size: Sp) -> Option<Rule> {
    // 行の方向を x にして考える。
    let (p, c) = match direction {
        Direction::Yoko => (prev, cur),
        Direction::Tate => ([prev[1], prev[0], prev[3], prev[2]], [cur[1], cur[0], cur[3], cur[2]]),
    };
    let (from, to) = (p[2], c[0]);
    let (top, bottom) = (p[1].max(c[1]), p[3].min(c[3]));
    if to <= from || to - from >= size || bottom <= top {
        return None;
    }
    let (x, y, w, h) = (from, top, to - from, bottom - top);
    Some(match direction {
        Direction::Yoko => Rule { x, y, width: w, height: h },
        Direction::Tate => Rule { x: y, y: x, width: h, height: w },
    })
}

/// 版面の寸法と、行の置き場所。
struct Geometry {
    direction: Direction,
    measure: Sp,
    pitch: Sp,
    ja_size: Sp,
    lines_per_page: usize,
    paged: Option<Paged>,
}

/// ページありのモードの版面。
struct Paged {
    width: Sp,
    height: Sp,
    head: Sp,
    gutter: Sp,
    pagination: Pagination,
}

impl Geometry {
    fn new(s: &Settings, latin_ex: Sp) -> Geometry {
        let ja_size = s.ja_font_size();
        let resolve = |l| crate::para::resolve_length(l, ja_size, s.font_size, latin_ex);
        let pitch = match s.page.line_spacing {
            LineSpacing::Pitch(l) => resolve(l),
            LineSpacing::Leading(l) => ja_size + resolve(l),
        };
        let measure = Sp(ja_size.0 * i64::from(s.page.chars_per_line));
        let (lines_per_page, paged) = match s.page.mode {
            PageMode::Paged { paper, lines_per_page, head, gutter, pagination } => (
                lines_per_page as usize,
                Some(Paged { width: paper.width, height: paper.height, head, gutter, pagination }),
            ),
            PageMode::Unpaged => (UNPAGED_CHUNK_LINES, None),
        };
        Geometry { direction: s.direction, measure, pitch, ja_size, lines_per_page, paged }
    }

    /// 版面の行送りの方向の大きさ（行数 n）。
    fn block_extent(&self, n: usize) -> Sp {
        Sp(self.pitch.0 * (n.max(1) as i64 - 1)) + self.ja_size
    }

    fn check(&self, s: &Settings) -> Option<String> {
        let &Paged { width: w, height: h, head, gutter, .. } = self.paged.as_ref()?;
        let PageMode::Paged { lines_per_page, .. } = s.page.mode else { return None };
        let block = self.block_extent(lines_per_page as usize);
        let (need_w, need_h) = match self.direction {
            Direction::Yoko => (gutter + self.measure, head + block),
            Direction::Tate => (gutter + block, head + self.measure),
        };
        (need_w > w || need_h > h).then(|| "版面がページに収まらない".to_owned())
    }

    /// ページ `page_no`（0 始まり）の本の中の位置。ページなしのモードでは `None`。
    fn place(&self, page_no: usize) -> Option<PagePlace> {
        let p = &self.paged.as_ref()?.pagination;
        let number = p.first_page.saturating_add(u32::try_from(page_no).unwrap_or(u32::MAX));
        let recto = number % 2 == 1;
        let side = match (p.binding, recto) {
            (Binding::Right, true) | (Binding::Left, false) => PageSide::Left,
            (Binding::Right, false) | (Binding::Left, true) => PageSide::Right,
        };
        Some(PagePlace { number, side })
    }

    /// ページ `page_no`（0 始まり）のノンブル。
    fn folio(&self, page_no: usize) -> Option<Folio> {
        let p = &self.paged.as_ref()?.pagination;
        let number = p.folio_start.saturating_add(u32::try_from(page_no).unwrap_or(u32::MAX));
        Some(Folio { number, style: p.folio_style })
    }

    /// ページ `page_no`（0 始まり）の `k` 行目の、行頭の行の方向の位置と、行の中心線の位置。
    fn line_origin(&self, page_no: usize, k: usize) -> (Sp, Sp) {
        let k = k as i64;
        // 版面はノドから測る：左ページはノドが右、右ページはノドが左。
        let left = |place: Option<PagePlace>| place.is_some_and(|p| p.side == PageSide::Left);
        match (&self.paged, self.direction) {
            (Some(p), Direction::Yoko) => {
                let x0 = if left(self.place(page_no)) { p.width - p.gutter - self.measure } else { p.gutter };
                (x0, p.head + self.ja_size.half_() + Sp(self.pitch.0 * k))
            }
            (Some(p), Direction::Tate) => {
                let block = self.block_extent(self.lines_per_page);
                let right = if left(self.place(page_no)) { p.width - p.gutter } else { p.gutter + block };
                (p.head, right - self.ja_size.half_() - Sp(self.pitch.0 * k))
            }
            (None, Direction::Yoko) => (Sp::ZERO, Sp(self.pitch.0 * k) + self.pitch.half_()),
            (None, Direction::Tate) => {
                let width = Sp(self.pitch.0 * self.lines_per_page as i64);
                (Sp::ZERO, width - self.pitch.half_() - Sp(self.pitch.0 * k))
            }
        }
    }

    /// ページ（区画）の大きさ。区画は `n` 行。
    fn page_size(&self, n: usize) -> (Sp, Sp) {
        match (&self.paged, self.direction) {
            (Some(p), _) => (p.width, p.height),
            (None, Direction::Yoko) => (self.measure, Sp(self.pitch.0 * n as i64)),
            (None, Direction::Tate) => (Sp(self.pitch.0 * self.lines_per_page as i64), self.measure),
        }
    }
}

impl Sp {
    fn half_(self) -> Sp {
        Sp(self.0 / 2)
    }
}

/// 中間表現を決める設定の鍵。
fn context_key(s: &Settings) -> u128 {
    let mut h = Xxh3::new();
    s.direction.hash(&mut h);
    s.fonts.ja.id().hash(&mut h);
    s.fonts.latin.id().hash(&mut h);
    s.font_size.hash(&mut h);
    s.ja_font_scale.hash(&mut h);
    s.rules.hash(&mut h);
    h.digest128()
}

/// 段落（見出しの文字列も）の中間表現の鍵。原稿の範囲（`source`）は含めない。
fn paragraph_key(p: &Paragraph, ctx: u128, scale: Scaled, heading: bool) -> u128 {
    let mut h = Xxh3::new();
    ctx.hash(&mut h);
    scale.hash(&mut h);
    heading.hash(&mut h);
    p.style.hash(&mut h);
    for i in &p.inlines {
        i.kind.hash(&mut h);
    }
    h.digest128()
}

fn break_key(para: u128, measure: Sp, method: Method) -> u128 {
    let mut h = Xxh3::new();
    para.hash(&mut h);
    measure.hash(&mut h);
    method.hash(&mut h);
    h.digest128()
}

/// ページの内容のハッシュ。`frame` はページの大きさ、本の中の位置、ノンブル。
fn fingerprint(frame: (Sp, Sp, Option<PagePlace>, Option<Folio>), items: &[DisplayItem]) -> u64 {
    let mut h = Xxh3::new();
    frame.hash(&mut h);
    for item in items {
        match item {
            DisplayItem::Glyphs(r) => {
                r.font.hash(&mut h);
                r.size.hash(&mut h);
                r.rotation.hash(&mut h);
                r.x_scale.hash(&mut h);
                r.glyphs.hash(&mut h);
                r.text.hash(&mut h);
                r.role.hash(&mut h);
                r.source.hash(&mut h);
            }
            DisplayItem::Rule(r) => r.hash(&mut h),
        }
    }
    h.finish()
}
