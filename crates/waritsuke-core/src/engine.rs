//! 組版のエンジン：文書を受け取り、段落ごとの結果をキャッシュしながら組む。
//!
//! 差分組版は、純粋な関数（段落の中間表現の構成、行分割）の結果のメモ化として作る。キャッシュの鍵は
//! 結果を決める引数をすべて含むので、キャッシュがあってもなくても結果は同じになる（要件 §3.6）。

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use xxhash_rust::xxh3::Xxh3;

use crate::display::{
    Diagnostic, DiagnosticKind, DisplayItem, GlyphRun, Layout, Page, PositionedGlyph, Rotation, Rule, RunRole,
};
use crate::doc::{Block, Document, Paragraph, SourceSpan};
use crate::font::FontId;
use crate::length::Sp;
use crate::line::{self, Method, SetLine};
use crate::para::{self, Ctx, FaceSel, Para};
use crate::settings::{Direction, LineSpacing, PageMode, Settings};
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
        // 段落ごとに、中間表現と行分割を（キャッシュから、なければ作って）得る。
        let mut paragraphs: Vec<&Paragraph> = Vec::new();
        // 行の並びの元（段落の番号か、空き行の数）。
        let mut order = Vec::with_capacity(doc.blocks.len());
        for b in &doc.blocks {
            match b {
                Block::Paragraph(p) => {
                    order.push(Slot::Para(paragraphs.len()));
                    paragraphs.push(p);
                }
                Block::BlankLines(n) => order.push(Slot::Blank(*n)),
            }
        }
        let mut keys = Vec::with_capacity(paragraphs.len());
        // 段落ごとの行長と、行頭の字下げ（字下げ・字上げ、JLReq §3.5.2）。
        let latin_ex = latin.to_sp(latin.x_height(), s.font_size);
        let resolve = |l| crate::para::resolve_length(l, s.ja_font_size(), s.font_size, latin_ex);
        let shapes: Vec<(Sp, Sp)> = paragraphs
            .iter()
            .map(|p| {
                let (start, end) = (resolve(p.style.start_indent), resolve(p.style.end_indent));
                (geometry.measure - start - end, start)
            })
            .collect();
        for (i, p) in paragraphs.iter().enumerate() {
            let measure = shapes[i].0;
            let key = paragraph_key(p, ctx_key);
            if !self.paras.contains_key(&key) {
                let cx = Ctx {
                    ja: &self.faces[&s.fonts.ja.id()],
                    latin: &self.faces[&s.fonts.latin.id()],
                    direction: s.direction,
                    ja_size: s.ja_font_size(),
                    latin_size: s.font_size,
                    rules: s.rules,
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

        // 行を確定する（空き行は `None`）。
        let mut lines: Vec<Option<(usize, SetLine)>> = Vec::new();
        for slot in &order {
            let i = match *slot {
                Slot::Para(i) => i,
                Slot::Blank(n) => {
                    lines.extend((0..n).map(|_| None));
                    continue;
                }
            };
            let (key, bkey) = &keys[i];
            let para = &self.paras[key].value;
            let p = paragraphs[i];
            for (inline, msg) in &para.problems {
                let kind =
                    if msg.contains("字形がない") { DiagnosticKind::MissingGlyph } else { DiagnosticKind::Input };
                diagnostics.push(Diagnostic { kind, source: p.inlines[*inline as usize].source, message: msg.clone() });
            }
            let mut start = 0;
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
                lines.push(Some((i, set)));
                start = last + 1;
            }
        }

        // ページに分け、表示リストを作る。
        let ja_id = s.fonts.ja.id();
        let latin_id = s.fonts.latin.id();
        let mut pages = Vec::new();
        let per_page = geometry.lines_per_page;
        for (page_no, chunk) in lines.chunks(per_page.max(1)).enumerate() {
            let mut items = Vec::new();
            for (k, line) in chunk.iter().enumerate() {
                let Some((pi, set)) = line else { continue };
                let para = &self.paras[&keys[*pi].0].value;
                let p = paragraphs[*pi];
                let (origin, center) = geometry.line_origin(page_no, k);
                let origin = origin + shapes[*pi].1;
                // 割注の字を、この行の中で二行に組み直す（字形ごとのずれ）。
                let mut shifts: std::collections::HashMap<u32, (Sp, Sp)> = std::collections::HashMap::new();
                shifts.extend(para::warichu_layout(
                    para,
                    set.start,
                    set.last,
                    &set.positions,
                    s.direction,
                    s.ja_font_size(),
                ));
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
                            FaceSel::Ja => ja_id,
                            FaceSel::Latin => latin_id,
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
            let (width, height) = geometry.page_size(chunk.len());
            let fingerprint = fingerprint(width, height, &items);
            pages.push(Page { width, height, items, fingerprint });
        }
        Layout { pages, fonts, diagnostics }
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
    paged: Option<(Sp, Sp, Sp, Sp)>, // (紙の幅, 紙の高さ, 天, ノド)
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
            PageMode::Paged { paper, lines_per_page, head, gutter } => {
                (lines_per_page as usize, Some((paper.width, paper.height, head, gutter)))
            }
            PageMode::Unpaged => (UNPAGED_CHUNK_LINES, None),
        };
        Geometry { direction: s.direction, measure, pitch, ja_size, lines_per_page, paged }
    }

    /// 版面の行送りの方向の大きさ（行数 n）。
    fn block_extent(&self, n: usize) -> Sp {
        Sp(self.pitch.0 * (n.max(1) as i64 - 1)) + self.ja_size
    }

    fn check(&self, s: &Settings) -> Option<String> {
        let (w, h, head, gutter) = self.paged?;
        let PageMode::Paged { lines_per_page, .. } = s.page.mode else { return None };
        let block = self.block_extent(lines_per_page as usize);
        let (need_w, need_h) = match self.direction {
            Direction::Yoko => (gutter + self.measure, head + block),
            Direction::Tate => (gutter + block, head + self.measure),
        };
        (need_w > w || need_h > h).then(|| "版面がページに収まらない".to_owned())
    }

    /// ページ `page_no`（0 始まり）の `k` 行目の、行頭の行の方向の位置と、行の中心線の位置。
    fn line_origin(&self, page_no: usize, k: usize) -> (Sp, Sp) {
        let k = k as i64;
        match (self.paged, self.direction) {
            (Some((w, _, head, gutter)), Direction::Yoko) => {
                // 左綴じ：奇数ページ（右ページ）はノドが左。
                let x0 = if page_no % 2 == 0 { gutter } else { w - gutter - self.measure };
                (x0, head + self.ja_size.half_() + Sp(self.pitch.0 * k))
            }
            (Some((w, _, head, gutter)), Direction::Tate) => {
                // 右綴じ：奇数ページ（左ページ）はノドが右。
                let block = self.block_extent(self.lines_per_page);
                let right = if page_no % 2 == 0 { w - gutter } else { gutter + block };
                (head, right - self.ja_size.half_() - Sp(self.pitch.0 * k))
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
        match (self.paged, self.direction) {
            (Some((w, h, _, _)), _) => (w, h),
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

/// 段落の中間表現の鍵。原稿の範囲（`source`）は含めない。
fn paragraph_key(p: &Paragraph, ctx: u128) -> u128 {
    let mut h = Xxh3::new();
    ctx.hash(&mut h);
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

fn fingerprint(w: Sp, hgt: Sp, items: &[DisplayItem]) -> u64 {
    let mut h = Xxh3::new();
    w.hash(&mut h);
    hgt.hash(&mut h);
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
