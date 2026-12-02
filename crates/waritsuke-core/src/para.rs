//! 段落の中間表現：字の箱（[`Unit`]）と、隣り合う箱の間（[`Seam`]）。
//!
//! 段落ごとに、行長によらない形で作る（行長に依存するのは行分割だけ。差分組版のキャッシュの鍵を分けるため）。
//! 長さはすべて sp。「行の方向」（inline）は横組なら右向き、縦組なら下向き。「行送りの方向」（block）は
//! 行の中心線からのずれで、横組なら下向き、縦組なら右向きを正にする。

use std::collections::HashMap;
use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::doc::{InlineKind, Paragraph, Ruby, RubyPair, TcyPart};
use crate::jlreq::{self, Basis, Class, Side};
use crate::length::{Length, Sp};
use crate::settings::{Direction, Rules};
use crate::shape::{Face, Flow, ShapedGlyph};

/// 詰める処理の段階の数（第 1 段階は欧文間隔、第 2〜6 段階は表3）。
pub(crate) const SHRINK_STAGES: usize = 6;
/// 段階的でない（0 か元の量かの）詰める段階。表3 では第 2・3 段階（行末の約物の後ろ）だけがそう。
pub(crate) const DISCRETE_SHRINK: [bool; SHRINK_STAGES] = [false, true, true, false, false, false];
/// 限度のある空ける処理の段階の数（第 1〜3 段階）。第 4 段階は限度がなく、`stretch_weight` で配る。
pub(crate) const STRETCH_STAGES: usize = 3;

/// 伸び縮みする空き。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) struct GlueSpec {
    pub natural: Sp,
    /// 段階ごとの、詰めてよい量。
    pub shrink: [Sp; SHRINK_STAGES],
    /// 段階ごとの、空けてよい量。
    pub stretch: [Sp; STRETCH_STAGES],
    /// 第 4 段階（限度なし）で空ける量の重み。字の大きさ（JLReq の「文字サイズ比で均等に」）。
    pub stretch_weight: Sp,
}

impl GlueSpec {
    fn add(&mut self, o: &GlueSpec) {
        self.natural += o.natural;
        for k in 0..SHRINK_STAGES {
            self.shrink[k] += o.shrink[k];
        }
        for k in 0..STRETCH_STAGES {
            self.stretch[k] += o.stretch[k];
        }
        self.stretch_weight += o.stretch_weight;
    }
}

/// 箱と箱の間の一つの状態（行の途中、行末、行頭）の空き。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct Gap {
    /// 段落のグルーの表（[`Para::glues`]）の番号。
    pub glue: u16,
    /// 伸び縮みしない量（明示的な空き、ルビの掛けによる負の量）。
    pub kern: Sp,
}

/// 隣り合う箱の間。改行しないときは `mid`、改行するときは前の行の末尾に `end`、次の行の先頭に `head`。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Seam {
    pub mid: Gap,
    /// 後ろの箱で行が終わるときの `mid`（行末の中点類の前の四分を詰められるようにしたもの）。それ以外は `mid` と同じ。
    pub before_end: Gap,
    pub end: Gap,
    pub head: Gap,
    pub breakable: bool,
}

/// 字形の選択。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum FaceSel {
    Ja,
    Latin,
}

/// 箱の中の字形一つ。位置は箱の始まりと行の中心線からの距離。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Glyph {
    pub face: FaceSel,
    pub size: Sp,
    pub gid: u32,
    /// 90° 回転して置く（縦組の欧文）。
    pub rotated: bool,
    pub inline: Sp,
    pub block: Sp,
}

/// 字の箱。行分割の最小の単位（和文の字一つ、欧文の語一つ、ルビの親文字の群一つ）。
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Unit {
    pub width: Sp,
    /// [`Para::glyphs`] の範囲。
    pub glyphs: Range<u32>,
    /// この箱を作った段落の中のインライン要素の番号（ソースマップのため。原稿の範囲そのものは持たない）。
    pub inline: u32,
    /// ぶら下げ：この箱で行を終えるとき、版面の外に出してよい幅（句点・読点で、ぶら下げ組のとき）。
    pub hang: Sp,
    /// 割注の字なら、その割注の番号。行の確定の後で、行ごとに二行に組み直す（`warichu_layout`）。
    pub warichu: Option<u32>,
}

/// 段落の中間表現。
#[derive(Debug)]
pub(crate) struct Para {
    pub units: Vec<Unit>,
    /// `units.len() - 1` 個。
    pub seams: Vec<Seam>,
    /// 先頭行の先頭の空き（字下げを含む）。
    pub start: Gap,
    /// 最終行の末尾の空き。
    pub finish: Gap,
    pub glues: Vec<GlueSpec>,
    pub glyphs: Vec<Glyph>,
    /// 組版の前提を満たさない入力など（インライン要素の番号と説明）。
    pub problems: Vec<(u32, String)>,
}

impl Para {
    pub fn glue(&self, g: Gap) -> &GlueSpec {
        &self.glues[g.glue as usize]
    }

    /// 伸び縮みのない 0 の空きの番号（表の先頭に必ず置く）。
    pub fn zero_glue(&self) -> u16 {
        0
    }
}

/// 段落を組むのに要る、文書の設定から決まる値。
pub(crate) struct Ctx<'a> {
    pub ja: &'a Face,
    pub latin: &'a Face,
    pub direction: Direction,
    pub ja_size: Sp,
    pub latin_size: Sp,
    pub rules: Rules,
}

/// 長さを sp にする。`zw`・`zh` は和文の字の大きさ、`em` は欧文の字の大きさ、`ex` は欧文のフォントの
/// x の高さ（`latin_ex`）。
pub(crate) fn resolve_length(l: Length, ja_size: Sp, latin_size: Sp, latin_ex: Sp) -> Sp {
    match l {
        Length::Abs(s) => s,
        Length::Zw(k) | Length::Zh(k) => ja_size.scale(k),
        Length::Em(k) => latin_size.scale(k),
        Length::Ex(k) => latin_ex.scale(k),
    }
}

impl Ctx<'_> {
    pub fn resolve(&self, l: Length) -> Sp {
        resolve_length(l, self.ja_size, self.latin_size, self.latin.to_sp(self.latin.x_height(), self.latin_size))
    }

    fn ruby_size(&self) -> Sp {
        Sp(self.ja_size.0 / 2)
    }

    /// 和文の字の中心線から、和文のフォントの基準線までの距離（行送りの方向）。
    fn ja_baseline(&self, size: Sp) -> Sp {
        self.ja.to_sp(self.ja.ascender() + self.ja.descender(), size).half()
    }
}

impl Sp {
    fn half(self) -> Sp {
        Sp(self.0 / 2)
    }

    fn eighths(self, n: u8) -> Sp {
        Sp(self.0 * i64::from(n) / 8)
    }
}

/// 字の箱を作るときの、箱の両側の情報。
struct Atom {
    unit: Unit,
    /// 前・後ろの字のクラス（字間の空きを引くため）。
    left: Class,
    right: Class,
    /// 前・後ろの字の大きさ（`1/2 be` などの基準）。
    left_size: Sp,
    right_size: Sp,
    /// ルビの親文字の群の番号（同じ群の箱の間は空けない）。
    group: Option<u32>,
    /// 同じ群の箱の間で改行してよいか（モノルビ・熟語ルビの字の間）。
    group_breakable: bool,
    /// ルビが親文字からはみ出した量（前・後ろ）。隣の字に掛けてよい分だけ字間を詰める。
    overhang: (Sp, Sp),
    /// 最初・最後の字（禁則の段階による許容、分離禁止文字の並びの判定のため）。字のない箱は `'\0'`。
    first: char,
    last: char,
}

/// 字形の置き方（`Builder::place`）。
#[derive(Clone, Copy)]
enum Placement {
    /// 横組。`baseline_size` の和文の字の中心から基準線までの距離で、基準線を決める。
    Horizontal { baseline_size: Sp },
    /// 縦組の正立。
    Upright,
    /// 縦組の 90° 回転。
    Rotated,
}

enum Piece {
    Atom(Atom),
    Kern(Sp),
    Space,
}

/// 段落の中間表現を作る。
pub(crate) fn build(p: &Paragraph, cx: &Ctx<'_>) -> Para {
    let mut b = Builder { cx, glyphs: Vec::new(), pieces: Vec::new(), problems: Vec::new(), next_group: 0 };
    for (idx, inline) in p.inlines.iter().enumerate() {
        let idx = idx as u32;
        match &inline.kind {
            InlineKind::Text(t) => b.text(t, idx),
            InlineKind::Ruby(r) => b.ruby(r, idx),
            InlineKind::Kern(l) => b.pieces.push(Piece::Kern(cx.resolve(*l))),
            InlineKind::Space => b.pieces.push(Piece::Space),
            InlineKind::TateChuYoko(parts) => b.tcy(parts, idx),
            InlineKind::Warichu(text) => b.warichu(text, idx),
        }
    }
    b.finish()
}

struct Builder<'a, 'b> {
    cx: &'a Ctx<'b>,
    glyphs: Vec<Glyph>,
    pieces: Vec<Piece>,
    problems: Vec<(u32, String)>,
    next_group: u32,
}

impl Builder<'_, '_> {
    fn flow_ja(&self) -> Flow {
        match self.cx.direction {
            Direction::Yoko => Flow::Horizontal,
            Direction::Tate => Flow::Vertical,
        }
    }

    fn face(&self, sel: FaceSel) -> &Face {
        match sel {
            FaceSel::Ja => self.cx.ja,
            FaceSel::Latin => self.cx.latin,
        }
    }

    /// 字形を置く。`center` は字の中心線の、行の中心線からの距離。`start` は最初の字形の行の方向の位置。
    /// 戻り値は（置いた字形の範囲、送り幅の合計）。
    ///
    /// - 横組：字形の基準線を、和文のフォントの字の中心からの距離で決める（欧文も和文と同じ基準線に置く）。
    /// - 縦組の正立：HarfBuzz の縦書きの位置（字形の水平の原点が、字送りの位置からずれる）をそのまま使う。
    /// - 縦組の回転：横書きで整形し、90° 回転して置く。字の高さの中央を `center` に合わせる。
    fn place(
        &mut self,
        sel: FaceSel,
        shaped: &[ShapedGlyph],
        size: Sp,
        center: Sp,
        start: Sp,
        how: Placement,
    ) -> (Range<u32>, Sp) {
        let cx = self.cx;
        let face = self.face(sel);
        let first = self.glyphs.len() as u32;
        let mut pen = start;
        let mut out = Vec::with_capacity(shaped.len());
        for g in shaped {
            let (x, y) = (face.to_sp(g.x_offset, size), face.to_sp(g.y_offset, size));
            let (inline, block, rotated) = match how {
                Placement::Horizontal { baseline_size } => (pen + x, center + cx.ja_baseline(baseline_size) - y, false),
                Placement::Upright => (pen - y, center + x, false),
                Placement::Rotated => {
                    let to_baseline = face.to_sp(face.ascender() + face.descender(), size).half();
                    (pen + x, center - to_baseline + y, true)
                }
            };
            out.push(Glyph { face: sel, size, gid: g.gid, rotated, inline, block });
            pen += face.to_sp(g.advance, size);
        }
        self.glyphs.extend(out);
        (first..self.glyphs.len() as u32, pen - start)
    }

    /// 和文の字形の置き方。
    fn ja_placement(&self, size: Sp) -> Placement {
        match self.cx.direction {
            Direction::Yoko => Placement::Horizontal { baseline_size: size },
            Direction::Tate => Placement::Upright,
        }
    }

    fn place_ja(&mut self, shaped: &[ShapedGlyph], size: Sp, center: Sp, start: Sp) -> (Range<u32>, Sp) {
        let how = self.ja_placement(size);
        self.place(FaceSel::Ja, shaped, size, center, start, how)
    }

    fn report_missing(&mut self, shaped: &[ShapedGlyph], text: &str, idx: u32, font: &str) {
        for g in shaped.iter().filter(|g| g.gid == 0) {
            let c = text[g.cluster as usize..].chars().next().unwrap_or('?');
            self.problems.push((idx, format!("{font}のフォントに字形がない：`{c}`（U+{:04X}）", c as u32)));
        }
    }

    fn text(&mut self, text: &str, idx: u32) {
        // 和文の部分と欧文の部分に分ける。
        let mut start = 0;
        let mut latin = None;
        for (i, c) in text.char_indices() {
            let is_latin = jlreq::classify(c).is_western();
            if latin.is_some_and(|l| l != is_latin) {
                self.run(&text[start..i], latin.unwrap(), idx);
                start = i;
            }
            latin = Some(is_latin);
        }
        if let Some(l) = latin {
            self.run(&text[start..], l, idx);
        }
    }

    fn run(&mut self, text: &str, latin: bool, idx: u32) {
        if latin {
            for (k, word) in text.split(' ').enumerate() {
                if k > 0 {
                    self.pieces.push(Piece::Space);
                }
                if !word.is_empty() {
                    self.latin_word(word, idx);
                }
            }
        } else {
            self.ja_run(text, idx);
        }
    }

    fn latin_word(&mut self, word: &str, idx: u32) {
        let shaped = self.cx.latin.shape(word, Flow::Horizontal, false);
        self.report_missing(&shaped, word, idx, "欧文");
        let how = match self.cx.direction {
            Direction::Yoko => Placement::Horizontal { baseline_size: self.cx.ja_size },
            Direction::Tate => Placement::Rotated,
        };
        let (glyphs, width) = self.place(FaceSel::Latin, &shaped, self.cx.latin_size, Sp::ZERO, Sp::ZERO, how);
        let numeral = word.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.');
        let class = if numeral { Class::GROUPED_NUMERAL } else { Class::WESTERN };
        let size = self.cx.latin_size;
        self.push_atom(
            Unit { width, glyphs, inline: idx, hang: Sp::ZERO, warichu: None },
            class,
            class,
            size,
            None,
            false,
            (Sp::ZERO, Sp::ZERO),
        );
        self.mark_chars(word);
    }

    fn ja_run(&mut self, text: &str, idx: u32) {
        // 縦組では、Unicode の縦書きの向き（UAX #50）が R の字を横書きで整形して回転する。
        if self.cx.direction == Direction::Tate {
            let rotated = |c: char| unicode_vo::char_orientation(c) == unicode_vo::Orientation::Rotated;
            let mut start = 0;
            let mut cur = None;
            for (i, c) in text.char_indices() {
                let r = rotated(c);
                if cur.is_some_and(|x| x != r) {
                    self.ja_segment(&text[start..i], cur.unwrap(), idx);
                    start = i;
                }
                cur = Some(r);
            }
            if let Some(r) = cur {
                self.ja_segment(&text[start..], r, idx);
            }
        } else {
            self.ja_segment(text, false, idx);
        }
    }

    fn ja_segment(&mut self, text: &str, rotated: bool, idx: u32) {
        let cx = self.cx;
        let size = cx.ja_size;
        let (flow, how) =
            if rotated { (Flow::Horizontal, Placement::Rotated) } else { (self.flow_ja(), self.ja_placement(size)) };
        let shaped = cx.ja.shape(text, flow, true);
        self.report_missing(&shaped, text, idx, "和文");
        // クラスタごとに箱を作る。
        let mut k = 0;
        while k < shaped.len() {
            let cluster = shaped[k].cluster;
            let end = shaped[k..].iter().position(|g| g.cluster != cluster).map_or(shaped.len(), |n| k + n);
            let c = text[cluster as usize..].chars().next().expect("クラスタの先頭の字");
            let class = jlreq::relax(c, jlreq::classify(c), cx.rules.kinsoku);
            let (glyphs, advance) = self.place(FaceSel::Ja, &shaped[k..end], size, Sp::ZERO, Sp::ZERO, how);
            let mut width = advance;
            // 約物は半角の箱にし、字形の墨を箱に合わせて動かす（JLReq §2.5.3）。全角の字形のときだけ。
            if let Some(offset) = class.half_width_ink_offset()
                && !rotated
                && advance.0 * 10 >= size.0 * 9
            {
                width = size.half();
                let shift = size.eighths(offset);
                for g in &mut self.glyphs[glyphs.start as usize..glyphs.end as usize] {
                    g.inline -= shift;
                }
            }
            let hang =
                if cx.rules.hanging && matches!(class, Class::FULL_STOP | Class::COMMA) { width } else { Sp::ZERO };
            self.push_atom(
                Unit { width, glyphs, inline: idx, hang, warichu: None },
                class,
                class,
                size,
                None,
                false,
                (Sp::ZERO, Sp::ZERO),
            );
            self.mark_chars(&text[cluster as usize..cluster as usize + c.len_utf8()]);
            k = end;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_atom(
        &mut self,
        unit: Unit,
        left: Class,
        right: Class,
        size: Sp,
        group: Option<u32>,
        group_breakable: bool,
        overhang: (Sp, Sp),
    ) {
        self.pieces.push(Piece::Atom(Atom {
            unit,
            left,
            right,
            left_size: size,
            right_size: size,
            group,
            group_breakable,
            overhang,
            first: '\0',
            last: '\0',
        }));
    }

    /// 直前に置いた箱の、最初と最後の字を記録する。
    fn mark_chars(&mut self, text: &str) {
        if let Some(Piece::Atom(a)) = self.pieces.last_mut() {
            a.first = text.chars().next().unwrap_or('\0');
            a.last = text.chars().last().unwrap_or('\0');
        }
    }

    fn ruby(&mut self, ruby: &Ruby, idx: u32) {
        let group = self.next_group;
        self.next_group += 1;
        match ruby {
            Ruby::Group { base, ruby } => self.ruby_group(base, ruby, Class::RUBY_BASE, group, idx),
            Ruby::Mono(pairs) => {
                for p in pairs {
                    self.check_pair(p, idx);
                    self.ruby_mono(p, Class::RUBY_BASE, group, idx);
                }
            }
            Ruby::Jukugo(pairs) => {
                for p in pairs {
                    self.check_pair(p, idx);
                }
                // 熟語のどの親文字もルビが親文字の長さ以下なら、各字をモノルビとして組む（R-5.15）。
                // そうでなければ、熟語の全体をグループルビと同じに組む（R-5.16 の方式 (a)）。
                // v0.1.0 では、この場合は熟語の中で改行しない（JLReq は字の間での改行を許す）。
                let fits = pairs.iter().all(|p| self.measure_ruby(&p.ruby) <= self.measure_base(&p.base));
                if fits {
                    for p in pairs {
                        self.ruby_mono(p, Class::JUKUGO_RUBY_BASE, group, idx);
                    }
                } else {
                    let base: String = pairs.iter().map(|p| p.base.as_str()).collect();
                    let ruby: String = pairs.iter().map(|p| p.ruby.as_str()).collect();
                    self.ruby_group(&base, &ruby, Class::JUKUGO_RUBY_BASE, group, idx);
                }
            }
        }
    }

    /// 縦中横。縦組では中身を横書きで整形し、一字分の高さに置く（字の幅の中央を行の中心線に合わせる）。
    /// 中身のルビは、縦中横の右に、縦中横の中央に揃えて置く。横組では普通の文字列とルビとして組む。
    fn tcy(&mut self, parts: &[TcyPart], idx: u32) {
        if self.cx.direction == Direction::Yoko {
            for p in parts {
                match p {
                    TcyPart::Text(t) => self.text(t, idx),
                    TcyPart::Ruby(r) => self.ruby(r, idx),
                }
            }
            return;
        }
        let cx = self.cx;
        let em = cx.ja_size;
        let mut base = String::new();
        let mut ruby = String::new();
        for p in parts {
            match p {
                TcyPart::Text(t) => base.push_str(t),
                TcyPart::Ruby(Ruby::Group { base: b, ruby: r }) => {
                    base.push_str(b);
                    ruby.push_str(r);
                }
                TcyPart::Ruby(Ruby::Mono(pairs) | Ruby::Jukugo(pairs)) => {
                    for pr in pairs {
                        base.push_str(&pr.base);
                        ruby.push_str(&pr.ruby);
                    }
                }
            }
        }
        // 欧文の字は欧文のフォント、それ以外は和文のフォントで、横書きで整形する。
        let mut runs: Vec<(FaceSel, Sp, Vec<ShapedGlyph>)> = Vec::new();
        let mut start = 0;
        let mut cur = None;
        let mut flush = |this: &mut Self, s: &str, latin: bool| {
            let (sel, size) = if latin { (FaceSel::Latin, cx.latin_size) } else { (FaceSel::Ja, em) };
            let shaped = this.face(sel).shape(s, Flow::Horizontal, !latin);
            this.report_missing(&shaped, s, idx, if latin { "欧文" } else { "和文" });
            runs.push((sel, size, shaped));
        };
        for (i, c) in base.char_indices() {
            let latin = jlreq::classify(c).is_western();
            if cur.is_some_and(|l| l != latin) {
                flush(self, &base[start..i], cur.unwrap());
                start = i;
            }
            cur = Some(latin);
        }
        if let Some(l) = cur {
            flush(self, &base[start..], l);
        }
        let hw: Sp = runs
            .iter()
            .flat_map(|(sel, size, g)| g.iter().map(move |g| (*sel, *size, g.advance)))
            .map(|(sel, size, a)| self.face(sel).to_sp(a, size))
            .sum();
        let ruby_shaped = cx.ja.shape(&ruby, Flow::Vertical, true);
        let rw: Sp = ruby_shaped.iter().map(|g| cx.ja.to_sp(g.advance, cx.ruby_size())).sum();
        let width = em.max(rw);
        let cell = (width - em).half();
        let baseline = cell + em.half() + cx.ja_baseline(em);
        let first = self.glyphs.len() as u32;
        let mut pen = -hw.half();
        for (sel, size, shaped) in &runs {
            let face = match sel {
                FaceSel::Ja => cx.ja,
                FaceSel::Latin => cx.latin,
            };
            for g in shaped {
                let glyph = Glyph {
                    face: *sel,
                    size: *size,
                    gid: g.gid,
                    rotated: false,
                    inline: baseline - face.to_sp(g.y_offset, *size),
                    block: pen + face.to_sp(g.x_offset, *size),
                };
                pen += face.to_sp(g.advance, *size);
                self.glyphs.push(glyph);
            }
        }
        if !ruby.is_empty() {
            let center = hw.half().max(em.half()) + cx.ruby_size().half();
            self.place_ja(&ruby_shaped, cx.ruby_size(), center, (width - rw).half());
        }
        let glyphs = first..self.glyphs.len() as u32;
        let unit = Unit { width, glyphs, inline: idx, hang: Sp::ZERO, warichu: None };
        self.push_atom(unit, Class::TATECHUYOKO, Class::TATECHUYOKO, em, None, false, (Sp::ZERO, Sp::ZERO));
    }

    /// 割注。字は本文の半分の大きさで、字ごとに箱を作る。二行に組むので、箱の幅は字の送り幅の半分にする。
    /// 字の置き場所（どちらの行か、行の方向の位置）は行が決まるまで決まらないので、ここでは行の中心線に
    /// 置いておき、行の確定の後で [`warichu_layout`] が組み直す。
    fn warichu(&mut self, text: &str, idx: u32) {
        let cx = self.cx;
        let size = cx.ruby_size();
        let group = self.next_group;
        self.next_group += 1;
        let shaped = cx.ja.shape(text, self.flow_ja(), true);
        self.report_missing(&shaped, text, idx, "和文");
        let mut k = 0;
        while k < shaped.len() {
            let cluster = shaped[k].cluster;
            let end = shaped[k..].iter().position(|g| g.cluster != cluster).map_or(shaped.len(), |n| k + n);
            let c = text[cluster as usize..].chars().next().expect("クラスタの先頭の字");
            let class = jlreq::relax(c, jlreq::classify(c), cx.rules.kinsoku);
            let (glyphs, advance) = self.place_ja(&shaped[k..end], size, Sp::ZERO, Sp::ZERO);
            let unit = Unit { width: advance.half(), glyphs, inline: idx, hang: Sp::ZERO, warichu: Some(group) };
            // 割注の中の字の間は、表2 の禁則に従って改行できる（同じ群でも改行してよい）。
            self.push_atom(unit, class, class, size, Some(group), true, (Sp::ZERO, Sp::ZERO));
            self.mark_chars(&text[cluster as usize..cluster as usize + c.len_utf8()]);
            k = end;
        }
    }

    fn check_pair(&mut self, p: &RubyPair, idx: u32) {
        if p.base.graphemes(true).count() != 1 {
            self.problems.push((idx, format!("モノルビ・熟語ルビの親文字が一字でない：`{}`", p.base)));
        }
    }

    fn measure_base(&self, base: &str) -> Sp {
        let s = self.cx.ja.shape(base, self.flow_ja(), true);
        s.iter().map(|g| self.cx.ja.to_sp(g.advance, self.cx.ja_size)).sum()
    }

    fn measure_ruby(&self, ruby: &str) -> Sp {
        let s = self.cx.ja.shape(ruby, self.flow_ja(), true);
        s.iter().map(|g| self.cx.ja.to_sp(g.advance, self.cx.ruby_size())).sum()
    }

    /// ルビの中心線（親文字の中心線からの距離）。横組は上、縦組は右。
    fn ruby_center(&self) -> Sp {
        let d = self.cx.ja_size.half() + self.cx.ruby_size().half();
        match self.cx.direction {
            Direction::Yoko => -d,
            Direction::Tate => d,
        }
    }

    /// 親文字一字とルビ（モノルビ）。ルビは親文字の中央に揃える（中付き）。ルビが長ければ、はみ出した分を
    /// 隣の字に掛けられるように `overhang` に記録する。
    fn ruby_mono(&mut self, p: &RubyPair, class: Class, group: u32, idx: u32) {
        let cx = self.cx;
        let base = cx.ja.shape(&p.base, self.flow_ja(), true);
        let ruby = cx.ja.shape(&p.ruby, self.flow_ja(), true);
        self.report_missing(&base, &p.base, idx, "和文");
        self.report_missing(&ruby, &p.ruby, idx, "和文");
        let bw: Sp = base.iter().map(|g| cx.ja.to_sp(g.advance, cx.ja_size)).sum();
        let rw: Sp = ruby.iter().map(|g| cx.ja.to_sp(g.advance, cx.ruby_size())).sum();
        let width = bw.max(rw);
        let base_start = (width - bw).half();
        let ruby_start = (width - rw).half();
        let first = self.glyphs.len() as u32;
        self.place_ja(&base, cx.ja_size, Sp::ZERO, base_start);
        let rc = self.ruby_center();
        self.place_ja(&ruby, cx.ruby_size(), rc, ruby_start);
        let glyphs = first..self.glyphs.len() as u32;
        let ext = base_start;
        let unit = Unit { width, glyphs, inline: idx, hang: Sp::ZERO, warichu: None };
        self.push_atom(unit, class, class, cx.ja_size, Some(group), true, (ext, width - bw - ext));
        self.mark_chars(&p.base);
    }

    /// グループルビ（と、まとめて組む熟語ルビ）。短い方の字の間を 1:2:1 で空ける（R-5.4、R-5.6）。
    fn ruby_group(&mut self, base_text: &str, ruby_text: &str, class: Class, group: u32, idx: u32) {
        let cx = self.cx;
        let rs = cx.ruby_size();
        let base = cx.ja.shape(base_text, self.flow_ja(), true);
        let ruby = cx.ja.shape(ruby_text, self.flow_ja(), true);
        self.report_missing(&base, base_text, idx, "和文");
        self.report_missing(&ruby, ruby_text, idx, "和文");
        let bw: Sp = base.iter().map(|g| cx.ja.to_sp(g.advance, cx.ja_size)).sum();
        let rw: Sp = ruby.iter().map(|g| cx.ja.to_sp(g.advance, rs)).sum();
        let first = self.glyphs.len() as u32;
        let rc = self.ruby_center();
        let width = bw.max(rw);
        // 短い方の字を一つずつ置く。
        let (short, short_size, short_center, long_size, long_center, long) = if rw <= bw {
            (&ruby, rs, rc, cx.ja_size, Sp::ZERO, &base)
        } else {
            (&base, cx.ja_size, Sp::ZERO, rs, rc, &ruby)
        };
        self.place_ja(long, long_size, long_center, Sp::ZERO);
        let n = short.len().max(1) as i64;
        let slack = (bw - rw).0.abs();
        // 1:2:1。前後の空きはルビの字一字分を超えない（ルビが短いとき、R-5.4）。
        let unit = slack / (2 * n);
        let (ends, inner) = if rw <= bw && unit > rs.0 && n > 1 {
            (rs.0, (slack - 2 * rs.0) / (n - 1))
        } else if n == 1 {
            (slack / 2, 0)
        } else {
            (unit, 2 * unit)
        };
        let mut pen = Sp(ends);
        for g in short.iter() {
            self.place_ja(std::slice::from_ref(g), short_size, short_center, pen);
            pen += cx.ja.to_sp(g.advance, short_size) + Sp(inner);
        }
        let glyphs = first..self.glyphs.len() as u32;
        self.push_atom(
            Unit { width, glyphs, inline: idx, hang: Sp::ZERO, warichu: None },
            class,
            class,
            cx.ja_size,
            Some(group),
            false,
            (Sp::ZERO, Sp::ZERO),
        );
        self.mark_chars(base_text);
    }

    fn finish(mut self) -> Para {
        let cx = self.cx;
        let mut glues = Interner::default();
        glues.id(GlueSpec::default()); // 番号 0 は 0 の空き（Para::zero_glue）
        let mut units = Vec::new();
        let mut seams = Vec::new();
        let atoms: Vec<(usize, &Atom)> = self
            .pieces
            .iter()
            .enumerate()
            .filter_map(|(k, p)| if let Piece::Atom(a) = p { Some((k, a)) } else { None })
            .collect();
        let space = self.space_glue();
        for (n, &(k, a)) in atoms.iter().enumerate() {
            units.push(a.unit.clone());
            let Some(&(k2, b)) = atoms.get(n + 1) else { break };
            let mut kern = Sp::ZERO;
            let mut spaces = 0;
            for p in &self.pieces[k + 1..k2] {
                match p {
                    Piece::Kern(s) => kern += *s,
                    Piece::Space => spaces += 1,
                    Piece::Atom(_) => unreachable!(),
                }
            }
            let prev = n.checked_sub(1).map(|m| atoms[m].1);
            let next = atoms.get(n + 2).map(|x| x.1);
            seams.push(self.seam(a, b, kern, spaces, &space, prev, next, &mut glues));
        }
        let (start, finish) = match (atoms.first(), atoms.last()) {
            (Some(&(_, first)), Some(&(_, last))) => {
                let indent = cx.resolve(cx.rules.indent);
                let head = glues.gap(spacing_glue(Side::Head, first_side(first), cx, first.left_size, first.left_size));
                let end = glues.gap(spacing_glue(last_side(last), Side::End, cx, last.right_size, last.right_size));
                (Gap { glue: head.glue, kern: indent }, end)
            }
            _ => (Gap::default(), Gap::default()),
        };
        let problems = std::mem::take(&mut self.problems);
        Para { units, seams, start, finish, glues: glues.list, glyphs: self.glyphs, problems }
    }

    /// 欧文間隔（cl-26）のグルー：欧文のフォントの空白の幅。第 1 段階で四分まで詰め、二分まで空ける。
    fn space_glue(&self) -> GlueSpec {
        let cx = self.cx;
        let size = cx.latin_size;
        let natural: Sp =
            cx.latin.shape(" ", Flow::Horizontal, false).iter().map(|g| cx.latin.to_sp(g.advance, size)).sum();
        let mut g = GlueSpec { natural, stretch_weight: size, ..GlueSpec::default() };
        g.shrink[0] = (natural - size.eighths(2)).max(Sp::ZERO);
        g.stretch[0] = (size.eighths(4) - natural).max(Sp::ZERO);
        g
    }

    #[allow(clippy::too_many_arguments)]
    fn seam(
        &self,
        a: &Atom,
        b: &Atom,
        kern: Sp,
        spaces: u32,
        space: &GlueSpec,
        prev: Option<&Atom>,
        next: Option<&Atom>,
        glues: &mut Interner,
    ) -> Seam {
        let cx = self.cx;
        let method = cx.rules.reduction;
        let level = cx.rules.kinsoku;
        let same_group = a.group.is_some() && a.group == b.group;
        let (ra, lb) = (a.right, b.left);
        let mut spaces_mid = jlreq::spacing(Side::Char(ra), Side::Char(lb), method).unwrap_or_default();
        // 「これは−5」：漢字・仮名の後ろの演算記号に連数字・欧文が続くときは、演算記号の前を四分にする
        // （JLReq §3.7.4 の注）。和欧間と同じく、段階 6 で八分まで詰める。
        if lb == Class::MATH_OPERATOR
            && matches!(ra, Class::HIRAGANA | Class::KATAKANA | Class::IDEOGRAPHIC)
            && next.is_some_and(|n| matches!(n.left, Class::GROUPED_NUMERAL | Class::WESTERN))
        {
            spaces_mid.push(jlreq::Space {
                amount: 2,
                basis: Basis::After,
                shrink: Some(jlreq::Shrink { min: 1, stage: 6, discrete: false }),
            });
        }
        // 行の途中の字間：空き、空ける処理、欧文間隔。
        let finish_mid = |parts: &[jlreq::Space]| {
            let mut g = spaces_to_glue(parts, a.right_size, b.left_size);
            if !same_group && let Some(st) = jlreq::stretch(ra, lb, false) {
                let em = a.right_size;
                if let Some(max) = st.max {
                    let room = (em.eighths(max) - g.natural).max(Sp::ZERO);
                    g.stretch[(st.stage - 1) as usize] += room;
                }
                g.stretch_weight += em;
            }
            for _ in 0..spaces {
                g.add(space);
            }
            g
        };
        let mid = finish_mid(&spaces_mid);
        // 後ろの箱が行末の中点類になるときの字間（JLReq の方法の第 3 段階：中点の前後の四分を一緒にベタに）。
        let before_end =
            if lb == Class::MIDDLE_DOT { finish_mid(&jlreq::line_end_middle_dot(&spaces_mid, method)) } else { mid };
        // ルビの掛け：はみ出した分を、掛けてよい量まで字間から引く。
        let ruby_size = cx.ruby_size();
        let sandwiched_b = next.is_some_and(|n| n.overhang.0 > Sp::ZERO) && b.overhang.0 == Sp::ZERO;
        let sandwiched_a = prev.is_some_and(|p| p.overhang.1 > Sp::ZERO) && a.overhang.1 == Sp::ZERO;
        let onto_b = a.overhang.1.min(hang_allowance(lb, ruby_size, sandwiched_b, false));
        let onto_a = b.overhang.0.min(hang_allowance(ra, ruby_size, sandwiched_a, true));
        let overhang = if spaces == 0 && kern == Sp::ZERO { onto_a + onto_b } else { Sp::ZERO };
        let ca = jlreq::Char { c: a.last, class: ra };
        let cb = jlreq::Char { c: b.first, class: lb };
        let space_char = jlreq::Char { c: ' ', class: Class::WESTERN_SPACE };
        let end_spaces = jlreq::spacing(Side::Char(ra), Side::End, method);
        let head_spaces = jlreq::spacing(Side::Head, Side::Char(lb), method);
        let breakable = kern == Sp::ZERO
            && if spaces > 0 {
                jlreq::can_break(space_char, cb, level)
            } else if same_group && a.unit.warichu.is_none() {
                a.group_breakable
            } else {
                jlreq::can_break(ca, cb, level)
            }
            && (end_spaces.is_some() || jlreq::allowed_by_level(ca, level))
            && (head_spaces.is_some() || jlreq::allowed_by_level(cb, level));
        let end = spaces_to_glue(&end_spaces.unwrap_or_default(), a.right_size, a.right_size);
        let head = spaces_to_glue(&head_spaces.unwrap_or_default(), b.left_size, b.left_size);
        Seam {
            mid: Gap { glue: glues.id(mid), kern: kern - overhang },
            before_end: Gap { glue: glues.id(before_end), kern: kern - overhang },
            end: glues.gap(end),
            head: glues.gap(head),
            breakable,
        }
    }
}

fn first_side(a: &Atom) -> Side {
    Side::Char(a.left)
}

fn last_side(a: &Atom) -> Side {
    Side::Char(a.right)
}

/// ルビを隣の字に掛けてよい量（R-5.8）。`before_ruby` は、隣の字がルビの前にあるとき。
fn hang_allowance(neighbor: Class, ruby_size: Sp, sandwiched: bool, before_ruby: bool) -> Sp {
    match neighbor {
        Class::HIRAGANA | Class::KATAKANA | Class::PROLONGED | Class::SMALL_KANA => {
            if sandwiched {
                ruby_size.half()
            } else {
                ruby_size
            }
        }
        Class::INSEPARABLE | Class::MIDDLE_DOT | Class::IDEOGRAPHIC_SPACE => ruby_size,
        Class::OPENING if before_ruby => ruby_size,
        Class::CLOSING | Class::FULL_STOP | Class::COMMA if !before_ruby => ruby_size,
        Class::WESTERN | Class::GROUPED_NUMERAL => ruby_size.half(),
        _ => Sp::ZERO,
    }
}

/// 表1・表3 から、二つの位置の間の空き（と詰める量）を作る。
fn spacing_glue(a: Side, b: Side, cx: &Ctx<'_>, a_size: Sp, b_size: Sp) -> GlueSpec {
    spaces_to_glue(&jlreq::spacing(a, b, cx.rules.reduction).unwrap_or_default(), a_size, b_size)
}

/// 空きの成分の列をグルーにする。
fn spaces_to_glue(spaces: &[jlreq::Space], a_size: Sp, b_size: Sp) -> GlueSpec {
    let mut g = GlueSpec::default();
    for s in spaces {
        let size = match s.basis {
            Basis::Before => a_size,
            Basis::After => b_size,
        };
        let natural = size.eighths(s.amount);
        g.natural += natural;
        if let Some(sh) = s.shrink {
            g.shrink[(sh.stage - 1) as usize] += natural - size.eighths(sh.min);
        }
    }
    g
}

#[derive(Default)]
struct Interner {
    list: Vec<GlueSpec>,
    index: HashMap<GlueSpec, u16>,
}

impl Interner {
    fn id(&mut self, g: GlueSpec) -> u16 {
        *self.index.entry(g).or_insert_with(|| {
            self.list.push(g);
            u16::try_from(self.list.len() - 1).expect("グルーの種類が多すぎる")
        })
    }

    fn gap(&mut self, g: GlueSpec) -> Gap {
        Gap { glue: self.id(g), kern: Sp::ZERO }
    }
}

/// 割注の字の、行の中での置き場所（行の確定の後に呼ぶ）。
///
/// `units` は一つの行の中の、同じ割注の続いた箱（`positions` はその行頭からの位置）。字を前半と後半に分け、
/// 前半を一行目（横組は上、縦組は右）、後半を二行目に置く。字の数が奇数なら一行目を一字多くする。
/// 二行はどちらも、箱の並びの始まりから終わりまでに均等に並べる。戻り値は字形ごとの
/// （行の方向のずれ、行送りの方向のずれ）で、箱の中の字形の位置に足す。
pub(crate) fn warichu_layout(
    para: &Para,
    units: &[usize],
    positions: &[Sp],
    direction: Direction,
    ja_size: Sp,
) -> Vec<(Sp, Sp)> {
    let n = units.len();
    let start = positions[0];
    let end = positions[n - 1] + para.units[units[n - 1]].width;
    let rows = n.div_ceil(2);
    let pitch = Sp((end - start).0 / rows as i64);
    let half = Sp(ja_size.0 / 4); // 割注の字の大きさ（本文の半分）の半分
    let mut out = Vec::new();
    for (k, &u) in units.iter().enumerate() {
        let (row, col) = if k < rows { (0, k) } else { (1, k - rows) };
        let target = start + Sp(pitch.0 * col as i64);
        let block = match (row, direction) {
            (0, Direction::Yoko) | (1, Direction::Tate) => -half,
            _ => half,
        };
        let shift = target - positions[k];
        for _ in para.units[u].glyphs.clone() {
            out.push((shift, block));
        }
    }
    out
}
