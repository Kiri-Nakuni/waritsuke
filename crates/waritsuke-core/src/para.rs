//! 段落の中間表現：字の箱（[`Unit`]）と、隣り合う箱の間（[`Seam`]）。
//!
//! 段落ごとに、行長によらない形で作る（行長に依存するのは行分割だけ。差分組版のキャッシュの鍵を分けるため）。
//! 長さはすべて sp。「行の方向」（inline）は横組なら右向き、縦組なら下向き。「行送りの方向」（block）は
//! 行の中心線からのずれで、横組なら下向き、縦組なら右向きを正にする。

use std::collections::HashMap;
use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::display::RunRole;
use crate::doc::{
    Align, InlineKind, InlineStyle, LabelPart, Paragraph, Ruby, RubyKind, RubyPair, RubyPosition, TcyPart,
};
use crate::jlreq::{self, Basis, Class, Side};
use crate::length::{Length, Scaled, Sp};
use crate::ruby::{self, PairAdv};
use crate::settings::{BracketOverhang, Direction, RubyLineEdge, RubyOverhang, Rules, TcyFit};
use crate::shape::{FaceSel, Flow, FontView, ShapedGlyph};

/// 詰める処理の段階の数（第 1 段階は欧文間隔、第 2〜6 段階は表3）。
pub(crate) const SHRINK_STAGES: usize = 6;
/// 段階的でない（0 か元の量かの）詰める段階。表3 では第 2・3 段階（行末の約物の後ろ）だけがそう。
pub(crate) const DISCRETE_SHRINK: [bool; SHRINK_STAGES] = [false, true, true, false, false, false];
/// 限度のある空ける処理の段階の数（第 1〜3 段階）。第 4 段階は限度がなく、`stretch_weight` で配る。
pub(crate) const STRETCH_STAGES: usize = 3;

/// 伸び縮みする空き。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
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
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct Gap {
    /// 段落のグルーの表（[`Para::glues`]）の番号。
    pub glue: u16,
    /// 伸び縮みしない量（明示的な空き、ルビの掛けによる負の量）。
    pub kern: Sp,
}

/// 隣り合う箱の間。改行しないときは `mid`、改行するときは前の行の末尾に `end`、次の行の先頭に `head`。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct Seam {
    pub mid: Gap,
    /// 後ろの箱で行が終わるときの `mid`（行末の中点類の前の四分を詰められるようにしたもの）。それ以外は `mid` と同じ。
    pub before_end: Gap,
    pub end: Gap,
    pub head: Gap,
    pub breakable: bool,
    /// ハイフネーションの位置（ここで改行したら、前の行の末尾にハイフンを置く。`end` はハイフンの幅を含む）。
    pub hyphen: bool,
    /// 強制改行（必ずここで改行する。`breakable` も真）。
    pub forced: bool,
    /// この字間にあるタブ記号の数（[`Tabs`]）。
    pub tabs: u16,
    /// 任意の改行位置（[`Para::discs`] の番号）。ここで改行すると、前の箱の代わりに [`Disc::pre`] を、次の行の
    /// 先頭に [`Disc::post`] を置く。幅の差は `end`・`head` の `kern` に入れてある。
    pub disc: Option<u32>,
    /// 行末寄せの空き（[`crate::InlineKind::Fill`]）。
    pub fill: bool,
}

/// 任意の改行位置（[`crate::InlineKind::Discretionary`]）の、改行したときの字形。字形は [`Para::glyphs`] の範囲で、
/// 箱の始まりを 0 として置いてある。
#[derive(Clone, Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct Disc {
    /// 前の行の末尾に、改行しないときの箱（`nobreak`）の代わりに置く字形と幅。
    pub pre: DiscSide,
    /// 次の行の先頭に置く字形と幅。
    pub post: DiscSide,
    /// 改行の罰（[`crate::InlineKind::Discretionary::penalty`]）。
    pub penalty: Option<u32>,
}

/// 任意の改行位置の `pre`・`post` の、組んだ形。
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct DiscSide {
    /// 字形（[`Para::glyphs`] の範囲。位置は `pre`・`post` の始まりから）。
    pub glyphs: Range<u32>,
    /// 全体の幅。
    pub width: Sp,
    /// 外部オブジェクト（[`crate::DiscPart::Object`] の、部分の番号・始まりからの位置・幅・深さ）。
    pub objects: Vec<DiscObject>,
}

impl DiscSide {
    /// 字形だけの形（字形の範囲と幅）。
    fn text((glyphs, width): (Range<u32>, Sp)) -> Self {
        DiscSide { glyphs, width, objects: Vec::new() }
    }
}

/// 任意の改行位置の `pre`・`post` の中の外部オブジェクト。
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct DiscObject {
    /// `pre`・`post` の中の部分の番号。
    pub part: usize,
    pub offset: Sp,
    pub width: Sp,
    /// [`crate::InlineObject::descent`]。
    pub descent: Option<Sp>,
}

/// 箱の中の字形一つ。位置は箱の始まりと行の中心線からの距離。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct Glyph {
    pub face: FaceSel,
    pub size: Sp,
    pub gid: u32,
    /// 90° 回転して置く（縦組の欧文）。
    pub rotated: bool,
    /// 縦書きとして整形した字形（[`crate::GlyphRun::vertical`]）。
    pub vertical: bool,
    /// 字形の横・縦（字形自身の x・y 方向）の倍率。縦中横を一字分に縮めるときと、振分けの括弧を伸ばすときだけ
    /// 1 でない。
    pub x_scale: Scaled,
    pub y_scale: Scaled,
    pub inline: Sp,
    pub block: Sp,
    /// 文字列の元（`Builder::sources` の番号）と、クラスタの始まりの `Builder::text` の中の位置。`finish` で
    /// [`Para::glyph_text`] にする。
    pub src: u32,
    pub cluster: u32,
    pub role: RunRole,
}

/// 字形の文字列の元（`Builder::source`）。
#[derive(Clone, Copy)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
struct Src {
    id: u32,
    /// 整形した文字列の始まりの、`Builder::text` の中の位置（整形した文字列のクラスタに足す）。
    offset: u32,
    role: RunRole,
}

/// 字の箱。行分割の最小の単位（和文の字一つ、欧文の語一つ、ルビの親文字の群一つ）。
#[derive(Clone, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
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
    /// 熟語ルビの親文字なら、[`Para::splits`] の番号。熟語の中で改行したら、行ごとに組み直す（`split_shifts`）。
    pub split: Option<u32>,
}

/// 熟語ルビの、熟語の中で改行したときの組み直し。
#[derive(Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct Split {
    /// 熟語の最初の親文字の箱の番号と、親文字の数。
    pub first: usize,
    pub n: usize,
    /// 熟語の字形の範囲の始まり（[`Para::glyphs`] の番号）。
    pub glyph_start: u32,
    /// 字形ごとの、熟語の全体を一行に組んだときの、その字形の箱の始まりからの位置。
    pub full: Vec<Sp>,
    /// 熟語の一部（親文字 `a..b`）を一行に組むときの配置。全体（`0..n`）は、行頭・行末に親文字の端を揃える
    /// とき（[`RubyLineEdge::Base`]）の、行頭・行末の形だけを含む。
    pub parts: Vec<SplitPart>,
    /// 部分を、行頭・行末にあるか（`SplitPart::head`・`tail`）でも分けるか（[`RubyLineEdge::Base`]）。
    /// 分けないときは、熟語の中で分けた側だけが行頭・行末。
    pub edges: bool,
}

#[derive(Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct SplitPart {
    pub a: usize,
    pub b: usize,
    /// 部分の先頭が行頭か、末尾が行末か。
    pub head: bool,
    pub tail: bool,
    /// 部分の始まりの、親文字 `a` の箱の位置からのずれ。
    pub start: Sp,
    /// 字形ごとの、部分の始まりからの位置。
    pub pens: Vec<Sp>,
}

/// 行中の数式。基準線の位置は行の中心線から測る。
#[derive(Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct FormulaBox {
    /// 式の直前の改行か空白（選択した文字列に入れる）。
    pub separator: Option<char>,
    pub inline: u32,
    pub baseline: Sp,
    pub layout: crate::FormulaLayout,
}

/// 段落の中間表現。
#[derive(Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct Para {
    pub formulas: Vec<FormulaBox>,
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
    pub problems: Vec<(u32, crate::Message)>,
    pub splits: Vec<Split>,
    /// 割注（[`Unit::warichu`] の番号）。
    pub warichu: Vec<WarichuGroup>,
    /// 注ごと（出てくる順）の、合印のある箱の番号（行間の合印は、付いた箱）。
    pub note_units: Vec<u32>,
    /// 行間の合印ごとの、付いた箱の番号、箱の始まりからの合印の始まり（負なら箱の前へ出る）、合印の字形。
    /// 行頭で行の前へはみ出すなら、表示リストを作るときに行頭へ寄せる（JLReq §4.2.3）。
    pub interlinear_marks: Vec<(u32, Sp, Range<u32>)>,
    /// 書体・大きさ・位置を変えた要素ごとの、字の枠の、行の中心から行送りの方向の前（横組は上、縦組は右）と
    /// 後ろへの広がり。行が隣の行に掛かるかを調べるのに使う（行送りは変えない）。
    pub extents: Vec<(u32, Sp, Sp)>,
    /// そろえ（段落の整形）。
    pub align: Align,
    /// 任意の改行位置（[`Seam::disc`] の番号）。
    pub discs: Vec<Disc>,
    /// ハイフンの字形（[`Para::glyphs`] の範囲。箱の始まりを 0 として置いてある）。ハイフネーションの位置が
    /// なければ空。
    pub hyphen_glyphs: Range<u32>,
    /// 段落の最終行の字数の下限（`Rules::widow` を長さにしたもの）。
    pub widow: Sp,
    /// 字形の文字列をつないだもの。
    pub text: String,
    /// 字形ごとの、[`Para::text`] の中の文字列の範囲（[`crate::GlyphRun::glyph_text`] と同じ規則。同じクラスタの
    /// 二つ目以降は空）。
    pub glyph_text: Vec<(u32, u32)>,
    /// 段落の先頭の、本文を回り込ませる外部オブジェクト（[`crate::ObjectWrap::RunAround`]）の行数と、2 行目から
    /// その行数の行までの下げ（1 行目の先頭の空きと箱の幅）。
    pub run_around: Option<(usize, Sp)>,
    /// 振分け（要素ごと）。
    pub furiwake: Vec<FuriwakeBox>,
    /// アンカー（インライン要素の番号と、名前を付けた箱の番号）。
    pub anchors: Vec<(u32, usize)>,
    /// 基準線に置くインラインの外部オブジェクト（[`crate::InlineObject::descent`]）の、要素の番号と深さ。
    pub descents: Vec<(u32, Sp)>,
    /// 横組の、行の中心線から基準線までの距離（[`crate::InlineObject::descent`] を置くのに使う）。縦組では 0。
    pub baseline: Sp,
    /// タブ処理（タブ記号のある段落だけ）。
    pub tabs: Option<Tabs>,
    /// 空白を残して組む段落（[`crate::Verbatim`]）なら、箱ごとの、その後ろで先に改行するか（空白の後ろ）。
    pub verbatim: Option<Vec<bool>>,
}

/// 段落のタブ処理（JLReq §3.6）の値。タブ記号は字間（[`Seam::tabs`]）と段落の両端に数える。
#[derive(Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct Tabs {
    pub stops: Vec<Stop>,
    /// 最初の箱の前・最後の箱の後ろのタブ記号の数。
    pub lead: u16,
    pub trail: u16,
}

/// 長さにしたタブ位置。
#[derive(Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct Stop {
    /// 行の始まり（字下げの後ろ）からの距離。
    pub position: Sp,
    pub align: crate::TabAlign,
    pub leader: Option<LeaderFill>,
}

/// 長さにしたリーダー。
#[derive(Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) enum LeaderFill {
    /// 字形（[`Para::glyphs`] の範囲。箱の始まりを 0 として置いてある）と、その送り幅（一単位）。
    Glyphs {
        glyphs: Range<u32>,
        advance: Sp,
        inline: u32,
    },
    Image {
        object: crate::Object,
        length: Sp,
        cut: Option<Sp>,
    },
}

/// 組んだ振分け一つの、行送りと表示リストに要る値。
#[derive(Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct FuriwakeBox {
    /// インライン要素の番号。
    pub inline: u32,
    /// 指定の行取りの行数（[`crate::Furiwake::lines`]）と、行送りの方向の全体の長さ。
    pub lines: Option<u32>,
    pub extent: Sp,
    /// 外部オブジェクトの括弧：箱の始まりからの位置、字詰め方向の幅、もの。行送りの方向は全体の長さで、中央は
    /// 行の中心。
    pub objects: Vec<(Sp, Sp, crate::Object)>,
}

impl Para {
    /// 行 `j`（0 始まり）の行頭の下げ（本文を回り込ませる行。ほかは 0）。
    pub fn line_indent(&self, j: usize) -> Sp {
        match self.run_around {
            Some((n, indent)) if (1..n).contains(&j) => indent,
            _ => Sp::ZERO,
        }
    }
}

/// 割注一つの、二行に分けるための値。量はすべて、割注の字の一行の中の量（箱の幅の 2 倍に当たる）。
#[derive(Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub(crate) struct WarichuGroup {
    /// 最初の字の箱の番号。
    pub first: usize,
    /// 字ごとの送り幅。
    pub adv: Vec<Sp>,
    /// 字間 i（字 i と i+1 の間）の、行の途中・行末・行頭の空き。
    pub mid: Vec<Sp>,
    pub end: Vec<Sp>,
    pub head: Vec<Sp>,
    pub breakable: Vec<bool>,
    /// `pre[i]`：字 0..i の送り幅と、その後ろの字間（行の途中）の和。
    pre: Vec<Sp>,
}

impl WarichuGroup {
    fn start(first: usize) -> WarichuGroup {
        WarichuGroup {
            first,
            adv: Vec::new(),
            mid: Vec::new(),
            end: Vec::new(),
            head: Vec::new(),
            breakable: Vec::new(),
            pre: Vec::new(),
        }
    }

    fn finish(mut self) -> WarichuGroup {
        let mut acc = Sp::ZERO;
        self.pre = vec![acc];
        for (i, a) in self.adv.iter().enumerate() {
            acc += *a + self.mid.get(i).copied().unwrap_or_default();
            self.pre.push(acc);
        }
        self
    }

    /// 字 `x..y` を一行に並べた長さ（両端の空きを除く）。
    fn len(&self, x: usize, y: usize) -> Sp {
        self.pre[y] - self.pre[x] - self.mid.get(y - 1).copied().unwrap_or_default()
    }

    /// 字 `a..b` を二行に分ける（JLReq §3.4.2）。二行目の始まりの字 k と、一行目・二行目の長さを返す。
    /// 分けてよい位置（本文と同じ禁則）のうち、二行目が一行目より長くならず、一行目が最も短い所で分ける。
    /// そういう位置がなければ、字の数の半分（一行目を一字多く）で分ける。
    pub fn rows(&self, a: usize, b: usize) -> (usize, Sp, Sp) {
        if b - a == 1 {
            return (b, self.adv[a], Sp::ZERO);
        }
        let row = |k: usize| (self.len(a, k) + self.end[k - 1], self.head[k - 1] + self.len(k, b));
        for k in a + 1..b {
            let (r1, r2) = row(k);
            if self.breakable[k - 1] && r2 <= r1 {
                return (k, r1, r2);
            }
        }
        let k = a + (b - a).div_ceil(2);
        let (r1, r2) = row(k);
        (k, r1, r2)
    }

    /// 字 `a..b` の二行の、行の方向の長さ（長い方の行）。
    pub fn width(&self, a: usize, b: usize) -> Sp {
        let (_, r1, r2) = self.rows(a, b);
        r1.max(r2)
    }
}

impl Para {
    /// 行 `start..=last` の中の割注の部分：（割注の番号、割注の中の字の範囲 a..b）。
    pub fn warichu_segments(&self, start: usize, last: usize) -> Vec<(usize, usize, usize)> {
        let mut out = Vec::new();
        if self.warichu.is_empty() {
            return out;
        }
        let mut u = start;
        while u <= last {
            let Some(id) = self.units[u].warichu else {
                u += 1;
                continue;
            };
            let g = &self.warichu[id as usize];
            let a = u - g.first;
            let b = (g.first + g.adv.len()).min(last + 1) - g.first;
            out.push((id as usize, a, b));
            u = g.first + b;
        }
        out
    }

    /// 割注の部分の、二行に組んだ幅と、行分割が数える幅（箱と字間の和）との差。`ends_line` は、部分の最後の字が
    /// 行の最後の箱であること（最後の字間を行末の形 `before_end` で数える）。
    pub fn warichu_extra(&self, id: usize, a: usize, b: usize, ends_line: bool) -> Sp {
        let g = &self.warichu[id];
        let mut counted = Sp::ZERO;
        for i in a..b {
            counted += self.units[g.first + i].width;
            if i + 1 < b {
                let seam = &self.seams[g.first + i];
                let gap = if ends_line && i + 2 == b { seam.before_end } else { seam.mid };
                counted += self.glue(gap).natural + gap.kern;
            }
        }
        g.width(a, b) - counted
    }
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
#[derive(Clone, Copy)]
pub(crate) struct Ctx<'a> {
    pub formulas: Option<&'a dyn crate::Formulas>,
    pub math: Option<&'a crate::FontData>,
    /// 和文・欧文の主のフォントは、組んでいる要素の書体のもの。
    pub fonts: FontView<'a>,
    pub direction: Direction,
    pub ja_size: Sp,
    pub latin_size: Sp,
    pub rules: Rules,
    pub notes: &'a crate::NoteSettings,
    /// 段落の注の番号（出てくる順）。
    pub numbers: &'a [u32],
    /// 見出しの約物の空き（本文は `Normal`）。
    pub heading_punctuation: crate::HeadingPunctuation,
    /// 組んでいる要素の欧字の役割（[`InlineStyle::role`]）。
    pub role: crate::TextRole,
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
        let latin = self.fonts.latin();
        resolve_length(l, self.ja_size, self.latin_size, latin.to_sp(latin.x_height(), self.latin_size))
    }

    fn ruby_size(&self) -> Sp {
        Sp(self.ja_size.0 / 2)
    }

    /// 和文の字の中心線から、和文のフォントの基準線までの距離（行送りの方向）。
    fn ja_baseline(&self, size: Sp) -> Sp {
        let ja = self.fonts.ja();
        ja.to_sp(ja.ascender() + ja.descender(), size).half()
    }
}

impl Sp {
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
    /// 約物を半角の箱にしたときの、元の箱の幅と字形を動かした量（割注の括弧にするとき元に戻すため）。
    halved: Option<(Sp, Sp)>,
    /// この箱の後ろが、欧文の語の途中の改行してよい位置か。
    break_after: WordBreak,
    /// 字取りの番号（`Builder::jidori` の番号）。
    jidori: Option<u32>,
    /// この箱は任意の改行位置の `nobreak` で、後ろで改行したら [`Disc`] に替える。
    disc: Option<Box<Disc>>,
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
    /// 強制改行。
    Break,
    /// タブ記号。
    Tab,
    /// 決まった空き：字間の空きを数えず、伸び縮みせず、改行しない（箇条書きのラベルの後ろ）。
    Hard(Sp),
    /// 行末寄せの空き。
    Fill,
}

/// 段落の中間表現を作る。
pub(crate) fn build<'a>(p: &'a Paragraph, cx: &Ctx<'a>) -> Para {
    let mut b = Builder {
        cx: *cx,
        base: *cx,
        glyphs: Vec::new(),
        pieces: Vec::new(),
        problems: Vec::new(),
        next_group: 0,
        rubies: Vec::new(),
        group_edges: Vec::new(),
        jidori: Vec::new(),
        text: String::new(),
        sources: Vec::new(),
        separator: Some('\n'),
        notes: 0,
        note_units: Vec::new(),
        interlinear_marks: Vec::new(),
        formulas: Vec::new(),
        extents: Vec::new(),
        furiwake: Vec::new(),
        anchors: Vec::new(),
        descents: Vec::new(),
        verbatim_soft: Vec::new(),
    };
    let verbatim = p.style.verbatim;
    let mut tab_inline = None;
    // 箇条書きのラベル：（1 行目の始まりの、本文の始まりからの位置、ラベルの箱の数）。
    let mut label: Option<(Sp, usize)> = None;
    for (idx, inline) in p.inlines.iter().enumerate() {
        let idx = idx as u32;
        let first_glyph = b.glyphs.len();
        let styled = inline.style != InlineStyle::default();
        if styled {
            b.set_style(&inline.style, idx);
        }
        let cx = b.cx;
        match &inline.kind {
            InlineKind::Text(t) => match verbatim {
                Some(v) => b.verbatim_text(t, idx, v),
                None => b.text(t, idx),
            },
            // 空白を残して組む段落は字だけを組む。
            _ if verbatim.is_some() => {}
            InlineKind::Counter(r) => b.counter_text(r.text.as_deref().unwrap_or("??"), r.tcy, idx),
            InlineKind::CounterRef(r) => b.counter_text(r.text.as_deref().unwrap_or("??"), r.tcy, idx),
            InlineKind::Step { .. } | InlineKind::IndexEntry(_) => {}
            InlineKind::PageList(r) => b.text(r.text.as_deref().unwrap_or("??"), idx),
            InlineKind::Ruby(r) => b.ruby(r, idx),
            InlineKind::Anchor(_) | InlineKind::Reference(_) => {
                let next = b.atoms() as usize;
                b.anchors.push((idx, next));
            }
            InlineKind::PageRef(r) => b.page_ref(r, idx),
            InlineKind::PlaceRef(r) => {
                let next = b.atoms() as usize;
                b.anchors.push((idx, next));
                b.text(r.text.as_deref().unwrap_or(&r.after), idx);
            }
            InlineKind::ListLabel(_) if idx > 0 => {
                b.problems.push((idx, crate::Message::ListLabelNotAtStart));
            }
            InlineKind::ListLabel(l) => label = Some(b.label(l, idx)),
            InlineKind::Tab if p.tabs.is_empty() => {
                b.pieces.push(Piece::Kern(cx.ja_size));
                b.problems.push((idx, crate::Message::TabWithoutStops));
            }
            InlineKind::Tab => {
                b.pieces.push(Piece::Tab);
                tab_inline.get_or_insert(idx);
            }
            InlineKind::Kern(l) => b.pieces.push(Piece::Kern(cx.resolve(*l))),
            InlineKind::Space => b.space(),
            InlineKind::Fill => b.pieces.push(Piece::Fill),
            InlineKind::LineBreak => {
                b.pieces.push(Piece::Break);
                b.separator = Some('\n');
            }
            InlineKind::TateChuYoko(parts) => b.tcy(parts, idx),
            InlineKind::Warichu(text) => b.warichu(text, idx),
            InlineKind::Emphasis { text, mark } => b.emphasis(text, *mark, idx),
            InlineKind::Jidori { text, width } => b.jidori(text, cx.resolve(*width), idx),
            InlineKind::Discretionary { pre, post, nobreak, penalty } => {
                b.discretionary(pre, post, nobreak, *penalty, idx)
            }
            InlineKind::Scripted(s) => b.scripted(s, idx),
            InlineKind::Note(note) => b.note_mark(note.kind, idx),
            InlineKind::Furiwake(f) => b.furiwake(f, idx),
            InlineKind::Formula(f) => b.formula(f, idx),
            InlineKind::Object(o) => {
                let width = cx.resolve(o.length).max(Sp::ZERO);
                if let Some(d) = o.descent.filter(|_| o.wrap == crate::ObjectWrap::Expand) {
                    b.descents.push((idx, cx.resolve(d)));
                }
                let unit = Unit { width, glyphs: 0..0, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
                let class = Class::IDEOGRAPHIC;
                b.push_atom(unit, class, class, cx.ja_size, None, false, (Sp::ZERO, Sp::ZERO));
            }
        }
        if styled {
            b.raise(&inline.style, first_glyph, idx);
            b.cx = b.base;
        }
    }
    let stops = tab_inline.map(|idx| b.tab_stops(&p.tabs, p.style.start_indent, idx));
    let cx = &b.base;
    let first_indent = match label {
        Some((start, _)) => start,
        None => cx.resolve(p.style.first_indent.unwrap_or(cx.rules.indent)),
    };
    let soft = std::mem::take(&mut b.verbatim_soft);
    let mut para = b.finish(first_indent, p.style.align, stops);
    if let Some(v) = verbatim {
        verbatim::settle(&mut para, soft, v, first_indent);
        return para;
    }
    // ラベルの中と、ラベルの直後では改行しない。
    if let Some((_, n)) = label {
        for seam in para.seams.iter_mut().take(n) {
            seam.breakable = false;
            seam.hyphen = false;
        }
    }
    // 改行しない要素（`InlineStyle::no_break`）の中の字間。
    for (k, seam) in para.seams.iter_mut().enumerate() {
        let inside = |u: &Unit| p.inlines[u.inline as usize].style.no_break;
        if !seam.forced && inside(&para.units[k]) && inside(&para.units[k + 1]) {
            seam.breakable = false;
            seam.hyphen = false;
        }
    }
    for (idx, inline) in p.inlines.iter().enumerate() {
        let InlineKind::Object(o) = &inline.kind else { continue };
        if o.wrap != crate::ObjectWrap::RunAround || o.lines <= 1 {
            continue;
        }
        if idx == 0 && !para.units.is_empty() {
            para.run_around = Some((o.lines as usize, first_indent + para.units[0].width));
        } else if idx > 0 {
            para.problems.push((idx as u32, crate::Message::RunAroundNotAtStart));
        }
    }
    para
}

#[path = "verbatim.rs"]
mod verbatim;

struct Builder<'b> {
    formulas: Vec<FormulaBox>,
    /// 組んでいる要素の書体と大きさの文脈（要素ごとに `base` から作る）。
    cx: Ctx<'b>,
    base: Ctx<'b>,
    /// ここまでに組んだ注の数（`Ctx::numbers` の添え字）。
    notes: usize,
    /// 注ごとの、合印のある箱の番号（[`Para::note_units`]）と、行間の合印（[`Para::interlinear_marks`]）。
    note_units: Vec<u32>,
    interlinear_marks: Vec<(u32, Sp, Range<u32>)>,
    /// [`Para::extents`]。
    extents: Vec<(u32, Sp, Sp)>,
    furiwake: Vec<FuriwakeBox>,
    /// アンカー（インライン要素の番号と、その後ろの最初の箱の番号）。
    anchors: Vec<(u32, usize)>,
    /// [`Para::descents`]。
    descents: Vec<(u32, Sp)>,
    /// 空白を残して組む段落の、箱ごとの、その後ろが空白の後ろか（[`Para::verbatim`]）。
    verbatim_soft: Vec<bool>,
    glyphs: Vec<Glyph>,
    pieces: Vec<Piece>,
    problems: Vec<(u32, crate::Message)>,
    next_group: u32,
    rubies: Vec<PendingRuby>,
    /// グループルビの、行頭・行末の形（[`RubyLineEdge::Base`] のとき）。
    group_edges: Vec<PlacedSplit>,
    /// 字取りの長さ（番号順）。
    jidori: Vec<Sp>,
    /// 字形の文字列の元をつないだもの。
    text: String,
    /// 字形の文字列の元の、`text` の中の範囲（`Glyph::src` の番号順。前に付けた区切りを含む）。
    sources: Vec<(u32, u32)>,
    /// 次の本文の字の前に付ける区切り（段落の始まりと強制改行は `'\n'`、欧文の語の間は `' '`）。
    separator: Option<char>,
}

/// 熟語の中で改行したときの組み直しの、`finish` の中での途中の値。
struct PlacedSplit {
    pieces: Vec<usize>,
    glyph_start: u32,
    /// 字形ごとの、その字形の箱の始まりからの位置。
    unit_pens: Vec<Sp>,
    /// 熟語の中の字間 k（親文字 k と k+1 の間）で改行したときの、行末・行頭の空きに足す量。
    end_kern: Vec<Sp>,
    head_kern: Vec<Sp>,
    /// 並びの全体が行頭・行末に来たときの、その前・後ろの行頭・行末の空きに足す量（[`RubyLineEdge::Base`]）。
    ext: (Sp, Sp),
    parts: Vec<SplitPart>,
    edges: bool,
}

/// 行の方向の配置がまだ決まっていないルビの並び（モノルビの一字、または熟語ルビ）。
struct PendingRuby {
    /// 親文字一字ごとの箱の、`pieces` の中の番号。
    pieces: Vec<usize>,
    pairs: Vec<PairAdv>,
    /// 並びの最初の字形の番号。字形は、親文字一字ごとに親文字、ルビの順に続く。
    glyph_start: u32,
    /// 字形ごとの、仮に置いた位置（親文字・ルビの字形の並びの中の送りの和）。
    local: Vec<Sp>,
    position: RubyPosition,
    /// 熟語ルビ（熟語の中で改行したら、分けた部分を組み直す）。
    jukugo: bool,
}

impl<'b> Builder<'b> {
    /// 要素の書体と大きさの文脈にする（[`InlineStyle`]）。合う書体がなく替えたら、その旨を問題に足す。
    fn set_style(&mut self, style: &'b InlineStyle, idx: u32) {
        let base = self.base;
        let (ja, latin, notes) = base.fonts.select(style);
        self.problems.extend(notes.into_iter().map(|m| (idx, m)));
        let size = if style.size.0 > 0 { style.size } else { Scaled::ONE };
        self.cx = Ctx {
            fonts: base.fonts.with(ja, latin).with_features(&style.features),
            ja_size: base.ja_size.scale(size),
            latin_size: base.latin_size.scale(size),
            role: style.role,
            ..base
        };
    }

    /// 式は欧文の語と同じ空きを取る、途中では切れない箱にする。
    fn formula(&mut self, f: &crate::Formula, idx: u32) {
        let cx = self.cx;
        let (Some(formulas), Some(font)) = (cx.formulas, cx.math) else {
            self.problems.push((idx, crate::Message::FormulaUnavailable));
            return self.text(&f.alt, idx);
        };
        let context = crate::FormulaContext::new(cx.latin_size, f.display, font);
        let mut layout = match formulas.layout(&f.source, &context) {
            Ok(layout) => layout,
            Err(why) => {
                self.problems.push((idx, crate::Message::FormulaFailed { why }));
                return self.text(&f.alt, idx);
            }
        };
        layout.width = layout.width.max(Sp::ZERO);
        let unit = Unit { width: layout.width, glyphs: 0..0, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
        self.push_atom(unit, Class::WESTERN, Class::WESTERN, cx.latin_size, None, false, (Sp::ZERO, Sp::ZERO));
        self.problems.extend(layout.problems.drain(..).map(|p| (idx, crate::Message::FormulaProblem(p))));
        let baseline = match cx.direction {
            Direction::Yoko => cx.ja_baseline(cx.ja_size),
            Direction::Tate => {
                let face = cx.fonts.latin();
                face.to_sp(face.ascender() + face.descender(), cx.latin_size).half()
            }
        };
        self.extents.push((idx, layout.ascent - baseline, layout.descent + baseline));
        self.formulas.push(FormulaBox { inline: idx, baseline, layout, separator: self.separator.take() });
    }

    /// カウンタの値の文字列。`tcy` なら、縦組では ASCII の英数字の並びを縦中横にする。
    fn counter_text(&mut self, text: &str, tcy: bool, idx: u32) {
        if !tcy || self.cx.direction != Direction::Tate {
            return self.text(text, idx);
        }
        let mut rest = text;
        while !rest.is_empty() {
            let alnum = rest.starts_with(|c: char| c.is_ascii_alphanumeric());
            let end = rest.find(|c: char| c.is_ascii_alphanumeric() != alnum).unwrap_or(rest.len());
            let (part, tail) = rest.split_at(end);
            if alnum {
                self.tcy(&[TcyPart::Text(part.to_owned())], idx);
            } else {
                self.text(part, idx);
            }
            rest = tail;
        }
    }

    /// 欧文の語 `word` のクラス：役割があればそのクラス、なければ連数字か欧文用文字。
    fn latin_class(&self, word: &str) -> Class {
        match self.cx.role {
            crate::TextRole::Unit => Class::UNIT,
            crate::TextRole::Quantity => Class::QUANTITY,
            _ if word.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.') => Class::GROUPED_NUMERAL,
            _ => Class::WESTERN,
        }
    }

    /// 要素の字形（`first` から後ろ）を、行送りの方向に `style.raise` だけ動かし、字の大きさと合わせた
    /// 行の中心からの広がり（[`Para::extents`]）を記録する。
    fn raise(&mut self, style: &InlineStyle, first: usize, idx: u32) {
        let cx = self.cx;
        let r = cx.resolve(style.raise);
        // 横組の行送りの方向は下が正、縦組は右が正（表示リストの座標）。
        let d = if cx.direction == Direction::Tate { r } else { -r };
        for g in &mut self.glyphs[first..] {
            g.block += d;
        }
        if self.glyphs.len() > first {
            let half = cx.ja_size.max(cx.latin_size).half();
            self.extents.push((idx, half + r, half - r));
        }
    }

    /// 字形の文字列の元を足す。本文なら、待っている区切りを前に付ける。
    fn source(&mut self, text: &str, role: RunRole) -> Src {
        let start = self.text.len() as u32;
        if role == RunRole::Text
            && let Some(c) = self.separator.take()
        {
            self.text.push(c);
        }
        let offset = self.text.len() as u32;
        self.text.push_str(text);
        self.sources.push((start, self.text.len() as u32));
        Src { id: self.sources.len() as u32 - 1, offset, role }
    }

    /// 空白（欧文の語の間、強制空白）。
    fn space(&mut self) {
        self.pieces.push(Piece::Space);
        if self.separator.is_none() {
            self.separator = Some(' ');
        }
    }

    fn flow_ja(&self) -> Flow {
        match self.cx.direction {
            Direction::Yoko => Flow::Horizontal,
            Direction::Tate => Flow::Vertical,
        }
    }

    /// 字形を置く。`at` は（`center`、`start`）：`center` は字の中心線の、行の中心線からの距離。`start` は最初の
    /// 字形の行の方向の位置。
    /// 戻り値は（置いた字形の範囲、送り幅の合計）。
    ///
    /// - 横組：字形の基準線を、和文のフォントの字の中心からの距離で決める（欧文も和文と同じ基準線に置く）。
    /// - 縦組の正立：HarfBuzz の縦書きの位置（字形の水平の原点が、字送りの位置からずれる）をそのまま使う。
    /// - 縦組の回転：横書きで整形し、90° 回転して置く。字の高さの中央を `center` に合わせる。
    fn place(
        &mut self,
        shaped: &[ShapedGlyph],
        size: Sp,
        (center, start): (Sp, Sp),
        how: Placement,
        src: Src,
    ) -> (Range<u32>, Sp) {
        let cx = self.cx;
        let first = self.glyphs.len() as u32;
        let mut pen = start;
        let mut out = Vec::with_capacity(shaped.len());
        for g in shaped {
            let face = cx.fonts.face(g.face);
            let (x, y) = (face.to_sp(g.x_offset, size), face.to_sp(g.y_offset, size));
            let (inline, block, rotated) = match how {
                Placement::Horizontal { baseline_size } => (pen + x, center + cx.ja_baseline(baseline_size) - y, false),
                Placement::Upright => (pen - y, center + x, false),
                Placement::Rotated => {
                    let to_baseline = face.to_sp(face.ascender() + face.descender(), size).half();
                    (pen + x, center - to_baseline + y, true)
                }
            };
            out.push(Glyph {
                face: g.face,
                size,
                gid: g.gid,
                rotated,
                vertical: matches!(how, Placement::Upright),
                x_scale: Scaled::ONE,
                y_scale: Scaled::ONE,
                inline,
                block,
                src: src.id,
                cluster: g.cluster + src.offset,
                role: src.role,
            });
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

    fn place_ja(&mut self, shaped: &[ShapedGlyph], size: Sp, center: Sp, start: Sp, src: Src) -> (Range<u32>, Sp) {
        let how = self.ja_placement(size);
        self.place(shaped, size, (center, start), how, src)
    }

    fn report_missing(&mut self, shaped: &[ShapedGlyph], text: &str, idx: u32, script: crate::Script) {
        for g in shaped.iter().filter(|g| g.gid == 0) {
            let ch = text[g.cluster as usize..].chars().next().unwrap_or('?');
            self.problems.push((idx, crate::Message::MissingGlyph { script, ch }));
        }
    }

    fn text(&mut self, text: &str, idx: u32) {
        // 漢字の直後の「々」を、行頭に来たら前の漢字に戻す任意の改行位置にする。
        if self.cx.rules.restore_iteration_mark
            && let Some((i, prev)) = text
                .char_indices()
                .zip(text.chars().skip(1))
                .find_map(|((i, c), next)| (next == '々' && is_han(c)).then_some((i + c.len_utf8(), c)))
        {
            self.text_runs(&text[..i], idx);
            let post = [crate::DiscPart::Text(prev.to_string())];
            self.discretionary(&[], &post, "々", None, idx);
            self.text(&text[i + '々'.len_utf8()..], idx);
            return;
        }
        self.text_runs(text, idx);
    }

    fn text_runs(&mut self, text: &str, idx: u32) {
        // 和文の部分と欧文の部分に分ける。結合文字は前の字と一つの書記素なので、分けない（書記素の最初の字で決める）。
        let mut start = 0;
        let mut latin = None;
        for (i, g) in text.grapheme_indices(true) {
            // 欧文の字に挟まれたアポストロフィ（`don’t`）は、閉じ括弧でなく語の一部。
            let apostrophe = g == "\u{2019}"
                && text[..i].chars().next_back().is_some_and(char::is_alphabetic)
                && text[i + g.len()..].chars().next().is_some_and(char::is_alphabetic);
            let is_latin = apostrophe || g.chars().next().is_some_and(|c| jlreq::classify(c).is_western());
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
                    self.space();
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
        // 任意のハイフン（U+00AD）：字形を置かず、その位置だけをハイフネーションの位置にする。
        const SHY: char = '\u{AD}';
        let mut shaped = self.cx.fonts.shape(word, Flow::Horizontal, false, self.cx.fonts.latin_sel());
        shaped.retain(|g| !word[g.cluster as usize..].starts_with(SHY));
        self.report_missing(&shaped, word, idx, crate::Script::Latin);
        let src = self.source(word, RunRole::Text);
        let how = match self.cx.direction {
            Direction::Yoko => Placement::Horizontal { baseline_size: self.cx.ja_size },
            Direction::Tate => Placement::Rotated,
        };
        let class = self.latin_class(word);
        let size = self.cx.latin_size;
        // ハイフネーションの位置で、字形の並びを箱に分ける（合字の中では分けない）。
        // 任意のハイフンのある語は、パターンを使わずにその位置だけで分ける（`hyphenate` によらない）。
        let manual: Vec<usize> = word.match_indices(SHY).map(|(i, _)| i).collect();
        let url = self.cx.role == crate::TextRole::Url;
        let mut cuts: Vec<usize> = if url {
            url_breaks(word)
        } else if !manual.is_empty() {
            manual.clone()
        } else if self.cx.rules.hyphenate && self.cx.role == crate::TextRole::Plain {
            hyphenation_points(word)
        } else {
            Vec::new()
        };
        // 語の中のハイフン（`well-known`）の後ろでは、ハイフンを足さずに改行してよい。URL の改行位置もハイフンを
        // 足さない。
        let hard: Vec<usize> = if url {
            cuts.clone()
        } else {
            word.char_indices()
                .filter(|&(i, c)| {
                    matches!(c, '-' | '\u{2010}')
                        && word[..i].chars().next_back().is_some_and(char::is_alphabetic)
                        && word[i + c.len_utf8()..].chars().next().is_some_and(char::is_alphabetic)
                })
                .map(|(i, c)| i + c.len_utf8())
                .collect()
        };
        cuts.extend(&hard);
        cuts.sort_unstable();
        cuts.dedup();
        let after = |b: usize| if manual.contains(&b) { b + SHY.len_utf8() } else { b };
        cuts.retain(|&b| {
            let a = after(b);
            shaped.iter().any(|g| g.cluster as usize >= a) && shaped.iter().any(|g| (g.cluster as usize) < b)
        });
        let ends: Vec<usize> = cuts.iter().copied().chain([word.len()]).collect();
        let (mut from, mut text_from, mut k) = (0, 0, 0);
        while k < ends.len() && from < shaped.len() {
            let end = ends[k];
            let kind = if hard.contains(&end) {
                WordBreak::Plain
            } else if k < cuts.len() {
                WordBreak::Hyphen
            } else {
                WordBreak::None
            };
            let to = shaped.iter().position(|g| g.cluster as usize >= end).unwrap_or(shaped.len());
            let aligned = kind == WordBreak::None || shaped.iter().any(|g| g.cluster as usize == after(end));
            if aligned {
                let (glyphs, width) = self.place(&shaped[from..to], size, (Sp::ZERO, Sp::ZERO), how, src);
                let unit = Unit { width, glyphs, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
                self.push_atom(unit, class, class, size, None, false, (Sp::ZERO, Sp::ZERO));
                self.mark_chars(&word[text_from..end]);
                if let Some(Piece::Atom(a)) = self.pieces.last_mut() {
                    a.break_after = kind;
                }
                (from, text_from, k) = (to, after(end).min(word.len()), k + 1);
                continue;
            }
            // 合字の中の位置：合字を任意の改行位置の箱にする。改行すれば、前の行の末尾に合字の前の部分（と
            // ハイフン）を、次の行の先頭に後ろの部分を、それぞれ組み直して置く。同じ合字の中の他の位置は使わない。
            let cs = shaped[to - 1].cluster as usize;
            let li = shaped.iter().position(|g| g.cluster as usize == cs).unwrap_or(from).max(from);
            let ce = shaped.get(to).map_or(word.len(), |g| g.cluster as usize);
            if li > from {
                let (glyphs, width) = self.place(&shaped[from..li], size, (Sp::ZERO, Sp::ZERO), how, src);
                let unit = Unit { width, glyphs, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
                self.push_atom(unit, class, class, size, None, false, (Sp::ZERO, Sp::ZERO));
                self.mark_chars(&word[text_from..cs]);
            }
            let plain = |t: &str| t.replace(SHY, "");
            let mut pre = plain(&word[cs..end]);
            if kind == WordBreak::Hyphen {
                pre.push('-');
            }
            let post = plain(&word[after(end).min(ce)..ce]);
            let pre = DiscSide::text(self.latin_glyphs(&pre, size, how));
            let post = DiscSide::text(self.latin_glyphs(&post, size, how));
            let (glyphs, width) = self.place(&shaped[li..to], size, (Sp::ZERO, Sp::ZERO), how, src);
            let unit = Unit { width, glyphs, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
            self.push_atom(unit, class, class, size, None, false, (Sp::ZERO, Sp::ZERO));
            self.mark_chars(&word[cs..ce]);
            if let Some(Piece::Atom(a)) = self.pieces.last_mut() {
                a.disc = Some(Box::new(Disc { pre, post, penalty: None }));
            }
            while k < ends.len() && ends[k] < ce {
                k += 1;
            }
            (from, text_from) = (to, ce);
        }
    }

    /// 欧文の文字列を欧文のフォントで組み、箱の始まりを 0 として置いた字形と幅を返す（箱は置かない）。
    fn latin_glyphs(&mut self, text: &str, size: Sp, how: Placement) -> (Range<u32>, Sp) {
        if text.is_empty() {
            return (0..0, Sp::ZERO);
        }
        let shaped = self.cx.fonts.shape(text, Flow::Horizontal, false, self.cx.fonts.latin_sel());
        let src = self.source(text, RunRole::Text);
        self.place(&shaped, size, (Sp::ZERO, Sp::ZERO), how, src)
    }

    /// 圏点（JLReq §3.3.9）。文字列を普通に組み、和文の字（句読点・括弧類などを除く）の箱に記号を足す。
    fn emphasis(&mut self, text: &str, mark: Option<char>, idx: u32) {
        let cx = self.cx;
        let g0 = self.glyphs.len();
        let p0 = self.pieces.len();
        self.text(text, idx);
        let mark = mark.unwrap_or(match cx.direction {
            Direction::Tate => '\u{FE45}',
            Direction::Yoko => '\u{2022}',
        });
        let rs = cx.ruby_size();
        let mark_text = mark.to_string();
        let shaped = cx.fonts.shape(&mark_text, self.flow_ja(), true, cx.fonts.ja_sel());
        self.report_missing(&shaped, &mark_text, idx, crate::Script::Ja);
        let adv = cx.fonts.advance(&shaped, rs);
        let center = self.ruby_center();
        // 箱ごとに、字形の後ろに記号を続ける（箱の字形の範囲を連続に保つため、並べ直す）。
        let old = self.glyphs.split_off(g0);
        for k in p0..self.pieces.len() {
            let Piece::Atom(a) = &self.pieces[k] else { continue };
            let range = a.unit.glyphs.clone();
            let marked = !a.left.is_punctuation_or_space() && !a.left.is_western() && a.unit.warichu.is_none();
            let width = a.unit.width;
            let start = self.glyphs.len() as u32;
            self.glyphs.extend_from_slice(&old[range.start as usize - g0..range.end as usize - g0]);
            if marked {
                let src = self.source(&mark_text, RunRole::Emphasis);
                let (marks, _) = self.place_ja(&shaped, rs, center, (width - adv).half(), src);
                self.center_ink(marks, width.half(), center);
            }
            let end = self.glyphs.len() as u32;
            if let Piece::Atom(a) = &mut self.pieces[k] {
                a.unit.glyphs = start..end;
            }
        }
    }

    /// 圏点の字形を、墨の枠の中心が行の方向で `inline`、行と直角の方向で `block` に来るように動かす。
    /// 圏点の字形は、フォントによって送り幅の中の片寄った位置に墨があるので（縦組の `﹅` など）、送り幅で
    /// 揃えると親文字の中心からずれる。
    fn center_ink(&mut self, glyphs: Range<u32>, inline: Sp, block: Sp) {
        let cx = self.cx;
        let upright = cx.direction == Direction::Tate;
        for g in &mut self.glyphs[glyphs.start as usize..glyphs.end as usize] {
            let face = cx.fonts.face(g.face);
            let Some((x, y)) = face.ink_center(g.gid) else { continue };
            let (x, y) = (face.to_sp(x, g.size), face.to_sp(y, g.size));
            let (ink_inline, ink_block) =
                if upright { (g.inline - y, g.block + x) } else { (g.inline + x, g.block - y) };
            g.inline += inline - ink_inline;
            g.block += block - ink_block;
        }
    }

    /// 字取り（JLReq §3.7.3）。文字列を普通に組み、箱に字取りの番号を付ける（長さは `finish` で合わせる）。
    fn jidori(&mut self, text: &str, width: Sp, idx: u32) {
        let id = self.jidori.len() as u32;
        self.jidori.push(width);
        let p0 = self.pieces.len();
        self.text(text, idx);
        for p in &mut self.pieces[p0..] {
            if let Piece::Atom(a) = p {
                a.jidori = Some(id);
            }
        }
    }

    /// 添え字（JLReq §3.7.1）。親文字・下付き・上付きを、この順にベタで一つの箱に並べる（cl-21）。横書きで整形し、
    /// 縦組では全体を 90° 回して置く。欧文の字は欧文のフォント、それ以外は和文のフォント。添え字の大きさと位置は、
    /// 親文字の最初の字のフォントの OS/2 の値を、親文字の字の大きさに掛けたもの。
    fn scripted(&mut self, s: &crate::ScriptedBase, idx: u32) {
        let cx = self.cx;
        let base_latin = s.base.chars().next().is_some_and(|c| jlreq::classify(c).is_western());
        let base_size = if base_latin { cx.latin_size } else { cx.ja_size };
        let first = self.glyphs.len() as u32;
        let pen = self.script_glyphs(s, Sp::ZERO, cx.direction == Direction::Yoko, idx);
        let glyphs = first..self.glyphs.len() as u32;
        let unit = Unit { width: pen, glyphs, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
        self.push_atom(unit, Class::SCRIPTED, Class::SCRIPTED, base_size, None, false, (Sp::ZERO, Sp::ZERO));
        // 箱の最初・最後の字：最も外側の列（前は先頭の字、後ろは最後の字）か、親文字。
        let ends = |cols: &[crate::ScriptColumn], last: bool| {
            let col = cols.last()?;
            let t = col.sup.as_deref().or(col.sub.as_deref())?;
            if last { t.chars().last() } else { t.chars().next() }
        };
        let first_char = ends(&s.before, false).or_else(|| s.base.chars().next()).unwrap_or('\0');
        let last_char = ends(&s.after, true).or_else(|| s.base.chars().last()).unwrap_or('\0');
        if let Some(Piece::Atom(a)) = self.pieces.last_mut() {
            a.first = first_char;
            a.last = last_char;
        }
    }

    /// 添え字の付いた親文字の字を `pen` から置き、次の位置を返す。`yoko` なら横組と同じに置く（縦中横の中身）。
    fn script_glyphs(&mut self, s: &crate::ScriptedBase, mut pen: Sp, yoko: bool, idx: u32) -> Sp {
        let base_latin = s.base.chars().next().is_some_and(|c| jlreq::classify(c).is_western());
        // 前の列は外側から、親文字、後ろの列は内側から。前の列は親文字の側（右）に揃える。
        for col in s.before.iter().rev() {
            pen = self.script_column(col, base_latin, pen, true, yoko, idx);
        }
        let (_, w) = self.script_text(&s.base, None, base_latin, pen, idx, yoko);
        pen += w;
        for col in &s.after {
            pen = self.script_column(col, base_latin, pen, false, yoko, idx);
        }
        pen
    }

    /// 添え字の一列を `pen` から置き、次の位置を返す。上下に重ねるなら、短い方を `right` なら右、そうでなければ
    /// 左に揃える。
    fn script_column(
        &mut self,
        col: &crate::ScriptColumn,
        base_latin: bool,
        pen: Sp,
        right: bool,
        yoko: bool,
        idx: u32,
    ) -> Sp {
        let mut placed = Vec::new();
        for (text, sup) in [(&col.sup, true), (&col.sub, false)] {
            if let Some(t) = text.as_deref().filter(|t| !t.is_empty()) {
                placed.push(self.script_text(t, Some(sup), base_latin, pen, idx, yoko));
            }
        }
        let width = placed.iter().map(|p| p.1).max().unwrap_or(Sp::ZERO);
        if right {
            for (glyphs, w) in placed {
                for g in &mut self.glyphs[glyphs] {
                    g.inline += width - w;
                }
            }
        }
        pen + width
    }

    /// 親文字か添え字（`script` が `Some(上付きか)`）の文字列を `pen` から置き、字形の範囲と送り幅を返す。
    /// 添え字の大きさと位置は、親文字のフォント（`base_latin` なら欧文）の OS/2 の値。`yoko` なら横組と同じに
    /// 置き、そうでなければ縦組で回して置く。
    fn script_text(
        &mut self,
        text: &str,
        script: Option<bool>,
        base_latin: bool,
        pen: Sp,
        idx: u32,
        yoko: bool,
    ) -> (std::ops::Range<usize>, Sp) {
        let cx = self.cx;
        let latin_of = |c: char| jlreq::classify(c).is_western();
        let (metrics, base_size) =
            if base_latin { (cx.fonts.latin(), cx.latin_size) } else { (cx.fonts.ja(), cx.ja_size) };
        let how = if yoko { Placement::Horizontal { baseline_size: cx.ja_size } } else { Placement::Rotated };
        // 添え字の字の大きさの比と、基準線から上げる量（下付きは負）。
        let (scale, raise) = match script {
            None => (Scaled::ONE, Sp::ZERO),
            Some(sup) => {
                let (size, offset) = metrics.script(sup);
                let raise = metrics.to_sp(offset, base_size);
                (metrics.ratio(size), if sup { raise } else { -raise })
            }
        };
        // 欧文と和文の部分に分ける。
        let mut runs: Vec<(usize, usize, bool)> = Vec::new();
        for (i, c) in text.char_indices() {
            let l = latin_of(c);
            match runs.last_mut() {
                Some(r) if r.2 == l => r.1 = i + c.len_utf8(),
                _ => runs.push((i, i + c.len_utf8(), l)),
            }
        }
        let start = self.glyphs.len();
        let mut advance = Sp::ZERO;
        for (a, b, latin) in runs {
            let s = &text[a..b];
            let (sel, size0) =
                if latin { (cx.fonts.latin_sel(), cx.latin_size) } else { (cx.fonts.ja_sel(), cx.ja_size) };
            let size = size0.scale(scale);
            let shaped = cx.fonts.shape(s, Flow::Horizontal, !latin, sel);
            self.report_missing(&shaped, s, idx, if latin { crate::Script::Latin } else { crate::Script::Ja });
            let src = self.source(s, RunRole::Text);
            let (glyphs, w) = self.place(&shaped, size, (Sp::ZERO, pen + advance), how, src);
            advance += w;
            // 上げ下げ。回した字は、字の大きさごとに字の高さの中央を行の中心に置くので、親文字の大きさの
            // 基準線に戻してから動かす。
            let face = cx.fonts.face(sel);
            let half = |z: Sp| face.to_sp(face.ascender() + face.descender(), z).half();
            let shift = if yoko { -raise } else { raise + half(size) - half(size0) };
            for g in &mut self.glyphs[glyphs.start as usize..glyphs.end as usize] {
                g.block += shift;
            }
        }
        (start..self.glyphs.len(), advance)
    }

    /// 注の合印（JLReq §4.2.3、cl-20）。
    fn note_mark(&mut self, kind: crate::NoteKind, idx: u32) {
        let cx = self.cx;
        let style = cx.notes.style(kind);
        let n = cx.numbers.get(self.notes).copied().unwrap_or(1);
        self.notes += 1;
        let label = style.numbering.label(n);
        if style.mark == crate::MarkPlacement::Interlinear
            && let Some((start, glyphs)) = self.interlinear_mark(&label)
        {
            let unit = self.atoms() - 1;
            self.note_units.push(unit);
            self.interlinear_marks.push((unit, start, glyphs));
            return;
        }
        // 行の中：横組は上付き文字（添え字と同じ大きさと位置）、縦組は本文の 7 割の字を行の右端に揃える。
        let (size, center) = match cx.direction {
            Direction::Yoko => {
                let ja = cx.fonts.ja();
                let (size, offset) = ja.script(true);
                (cx.ja_size.scale(ja.ratio(size)), -ja.to_sp(offset, cx.ja_size))
            }
            Direction::Tate => {
                let size = cx.ja_size.scale(Scaled(65536 * 7 / 10));
                (size, (cx.ja_size - size).half())
            }
        };
        let (glyphs, width) = self.mark_glyphs(&label, size, center, Sp::ZERO, cx.ja_size);
        let unit = Unit { width, glyphs, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
        let (open, close) = (Class::REFERENCE_MARK, Class::REFERENCE_MARK);
        self.push_atom(unit, open, close, cx.ja_size, None, false, (Sp::ZERO, Sp::ZERO));
        if let Some(Piece::Atom(a)) = self.pieces.last_mut() {
            a.first = label.chars().next().unwrap_or('\0');
            a.last = label.chars().last().unwrap_or('\0');
        }
        self.note_units.push(self.atoms() - 1);
    }

    /// ここまでの箱の数（箱は `finish` でこの順に [`Para::units`] になる）。
    fn atoms(&self) -> u32 {
        self.pieces.iter().filter(|p| matches!(p, Piece::Atom(_))).count() as u32
    }

    /// 行間の合印：直前の箱（該当項目）に、ルビの大きさで、縦組は右、横組は上に、末尾を箱の末尾に揃えて足す。
    /// 直前が箱でなければ（段落の先頭など）`None` を返す（呼ぶ側が行の中に置く）。戻り値は、箱の始まりからの合印の始まりと字形。
    fn interlinear_mark(&mut self, label: &str) -> Option<(Sp, Range<u32>)> {
        let end = self.glyphs.len() as u32;
        let Some(Piece::Atom(a)) = self.pieces.last() else { return None };
        if a.unit.glyphs.end != end {
            return None;
        }
        let width = a.unit.width;
        let size = self.cx.ruby_size();
        let center = self.ruby_center();
        let length = self.mark_length(label, size);
        let (glyphs, _) = self.mark_glyphs(label, size, center, width - length, size);
        if let Some(Piece::Atom(a)) = self.pieces.last_mut() {
            a.unit.glyphs.end = glyphs.end;
        }
        Some((width - length, glyphs))
    }

    /// 合印の行の方向の長さ（[`Builder::mark_glyphs`] と同じ分け方）。
    fn mark_length(&self, label: &str, size: Sp) -> Sp {
        let cx = self.cx;
        mark_runs(label, cx.direction)
            .map(|(s, tcy)| match (cx.direction, tcy) {
                (Direction::Tate, true) => size,
                (Direction::Tate, false) => {
                    cx.fonts.advance(&cx.fonts.shape(s, Flow::Vertical, true, cx.fonts.ja_sel()), size)
                }
                (Direction::Yoko, _) => {
                    cx.fonts.advance(&cx.fonts.shape(s, Flow::Horizontal, true, cx.fonts.ja_sel()), size)
                }
            })
            .fold(Sp::ZERO, |a, b| a + b)
    }

    /// 合印の字形を和文のフォントで置く。`center` は行と直角の方向の字の中心、`start` は行の方向の始まり、
    /// `baseline_size` は横組の基準線を決める字の大きさ。縦組では、ASCII の字の並び（アラビア数字など）を
    /// 縦中横にして一字分（`size`）に収め、ほかは正立させる。戻り値は（字形の範囲、行の方向の長さ）。
    fn mark_glyphs(&mut self, label: &str, size: Sp, center: Sp, start: Sp, baseline_size: Sp) -> (Range<u32>, Sp) {
        let cx = self.cx;
        let first = self.glyphs.len() as u32;
        let mut pen = start;
        let runs: Vec<(&str, bool)> = mark_runs(label, cx.direction).collect();
        for (s, tcy) in runs {
            let src = self.source(s, RunRole::NoteMark);
            match (cx.direction, tcy) {
                (Direction::Yoko, _) => {
                    let shaped = cx.fonts.shape(s, Flow::Horizontal, true, cx.fonts.ja_sel());
                    let how = Placement::Horizontal { baseline_size };
                    pen += self.place(&shaped, size, (center, pen), how, src).1;
                }
                (Direction::Tate, false) => {
                    let shaped = cx.fonts.shape(s, Flow::Vertical, true, cx.fonts.ja_sel());
                    pen += self.place(&shaped, size, (center, pen), Placement::Upright, src).1;
                }
                (Direction::Tate, true) => {
                    let shaped = cx.fonts.shape(s, Flow::Horizontal, false, cx.fonts.ja_sel());
                    let hw = cx.fonts.advance(&shaped, size);
                    let x_scale = if hw > size {
                        Scaled(((i128::from(size.0) << 16) / i128::from(hw.0)) as i32)
                    } else {
                        Scaled::ONE
                    };
                    let baseline = pen + size.half() + cx.ja_baseline(size);
                    let mut x = center - hw.scale(x_scale).half();
                    for g in &shaped {
                        let face = cx.fonts.face(g.face);
                        self.glyphs.push(Glyph {
                            face: g.face,
                            size,
                            gid: g.gid,
                            rotated: false,
                            vertical: false,
                            x_scale,
                            y_scale: Scaled::ONE,
                            inline: baseline - face.to_sp(g.y_offset, size),
                            block: x + face.to_sp(g.x_offset, size).scale(x_scale),
                            src: src.id,
                            cluster: g.cluster + src.offset,
                            role: src.role,
                        });
                        x += face.to_sp(g.advance, size).scale(x_scale);
                    }
                    pen += size;
                }
            }
        }
        (first..self.glyphs.len() as u32, pen - start)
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
        let shaped = cx.fonts.shape(text, flow, true, cx.fonts.ja_sel());
        self.report_missing(&shaped, text, idx, crate::Script::Ja);
        let src = self.source(text, RunRole::Text);
        // クラスタごとに箱を作る。
        let mut k = 0;
        while k < shaped.len() {
            let cluster = shaped[k].cluster;
            let end = shaped[k..].iter().position(|g| g.cluster != cluster).map_or(shaped.len(), |n| k + n);
            let c = text[cluster as usize..].chars().next().expect("クラスタの先頭の字");
            let mut class = jlreq::relax(c, jlreq::classify(c), cx.rules.kinsoku);
            // 単位記号の中の中点（`N・m`）は単位記号中の文字：前後はベタ（JLReq §3.1.3）。
            if class == Class::MIDDLE_DOT && cx.role == crate::TextRole::Unit {
                class = Class::UNIT;
            }
            // 割注のすぐ後ろの終わり括弧類は、割注終わり括弧類（JLReq §3.4.2）。全角の箱のまま組む。
            if class == Class::CLOSING && self.after_warichu() {
                class = Class::WARICHU_CLOSING;
            }
            let (glyphs, advance) = self.place(&shaped[k..end], size, (Sp::ZERO, Sp::ZERO), how, src);
            let mut width = advance;
            let mut halved = None;
            // 約物は半角の箱にし、字形の墨を箱に合わせて動かす（JLReq §2.5.3）。全角の字形のときだけ。
            if let Some(offset) = class.half_width_ink_offset()
                && !rotated
                && advance.0 * 10 >= size.0 * 9
            {
                width = size.half();
                let shift = size.eighths(offset);
                halved = Some((advance, shift));
                for g in &mut self.glyphs[glyphs.start as usize..glyphs.end as usize] {
                    g.inline -= shift;
                }
            }
            // ハイフン類（cl-03）の全角の字形は、‐ を四分、゠・– を二分の箱にし、墨を箱の中央に動かす（JLReq の
            // cl-03 の字の幅）。
            let narrow = match c {
                '\u{2010}' => Some(size.0 / 4),
                '\u{30A0}' | '\u{2013}' => Some(size.0 / 2),
                _ => None,
            };
            if let Some(w) = narrow.filter(|_| class == Class::HYPHEN && !rotated && advance.0 * 10 >= size.0 * 9) {
                width = Sp(w);
                let shift = Sp((advance.0 - w) / 2);
                for g in &mut self.glyphs[glyphs.start as usize..glyphs.end as usize] {
                    g.inline -= shift;
                }
            }
            let hang =
                if cx.rules.hanging && matches!(class, Class::FULL_STOP | Class::COMMA) { width } else { Sp::ZERO };
            self.push_atom(
                Unit { width, glyphs, inline: idx, hang, warichu: None, split: None },
                class,
                class,
                size,
                None,
                false,
                (Sp::ZERO, Sp::ZERO),
            );
            if let Some(Piece::Atom(a)) = self.pieces.last_mut() {
                a.halved = halved;
            }
            self.mark_chars(&text[cluster as usize..cluster as usize + c.len_utf8()]);
            k = end;
        }
    }

    /// 直前の箱が割注の字か（間に空き・強制空白があれば違う）。
    fn after_warichu(&self) -> bool {
        matches!(self.pieces.last(), Some(Piece::Atom(a)) if a.unit.warichu.is_some())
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
            halved: None,
            break_after: WordBreak::None,
            jidori: None,
            disc: None,
        }));
    }

    /// 任意の改行位置（[`crate::InlineKind::Discretionary`]）。`nobreak` を一つの箱にし、改行したときの `pre`・
    /// `post` の字形を付ける。`nobreak` が空なら幅 0 の箱（前の箱の後ろのクラスを両側に使い、前後の字間を
    /// 変えない）。
    fn discretionary(
        &mut self,
        pre: &[crate::DiscPart],
        post: &[crate::DiscPart],
        nobreak: &str,
        penalty: Option<u32>,
        idx: u32,
    ) {
        let pre = self.disc_side(pre, idx);
        let post = self.disc_side(post, idx);
        let p0 = self.pieces.len();
        self.text(nobreak, idx);
        let mut atom = match self.merge_atoms(p0) {
            Some(a) => a,
            None => {
                let class = self.pieces.iter().rev().find_map(|p| match p {
                    Piece::Atom(a) => Some(a.right),
                    _ => None,
                });
                let class = class.unwrap_or(Class::IDEOGRAPHIC);
                let unit =
                    Unit { width: Sp::ZERO, glyphs: 0..0, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
                self.push_atom(unit, class, class, self.cx.ja_size, None, false, (Sp::ZERO, Sp::ZERO));
                let Some(Piece::Atom(a)) = self.pieces.pop() else { unreachable!("置いた箱") };
                a
            }
        };
        atom.disc = Some(Box::new(Disc { pre, post, penalty }));
        self.pieces.push(Piece::Atom(atom));
    }

    /// `pre`・`post` を組む（箱は置かない）。部分ごとに組んで順に並べ、部分の間の字間の空きは数えない。
    fn disc_side(&mut self, parts: &[crate::DiscPart], idx: u32) -> DiscSide {
        let mut side = DiscSide { glyphs: self.glyphs.len() as u32..self.glyphs.len() as u32, ..DiscSide::default() };
        for (part, p) in parts.iter().enumerate() {
            match p {
                crate::DiscPart::Text(text) => {
                    let (glyphs, width) = self.detached(text, idx);
                    for g in &mut self.glyphs[glyphs.start as usize..glyphs.end as usize] {
                        g.inline += side.width;
                    }
                    if !glyphs.is_empty() {
                        side.glyphs.end = glyphs.end;
                    }
                    side.width += width;
                }
                crate::DiscPart::Object(o) => {
                    let width = self.cx.resolve(o.length).max(Sp::ZERO);
                    let descent = o.descent.map(|d| self.cx.resolve(d));
                    side.objects.push(DiscObject { part, offset: side.width, width, descent });
                    side.width += width;
                }
            }
        }
        side
    }

    /// 文字列を組み、一つの箱の字形と幅にして返す（箱は置かない）。
    fn detached(&mut self, text: &str, idx: u32) -> (Range<u32>, Sp) {
        let p0 = self.pieces.len();
        self.text(text, idx);
        self.merge_atoms(p0).map_or((0..0, Sp::ZERO), |a| (a.unit.glyphs, a.unit.width))
    }

    /// `pieces[p0..]` を取り除き、その中の箱を一つの箱にまとめて返す（箱がなければ `None`）。幅は箱の幅の和
    /// （字間の空きは数えない）で、字形は前の箱の幅の和だけ動かす。クラスは最初の箱の前と最後の箱の後ろ。
    fn merge_atoms(&mut self, p0: usize) -> Option<Atom> {
        let mut atoms = self.pieces.split_off(p0).into_iter().filter_map(|p| match p {
            Piece::Atom(a) => Some(a),
            _ => None,
        });
        let mut first = atoms.next()?;
        for a in atoms {
            let shift = first.unit.width;
            for g in &mut self.glyphs[a.unit.glyphs.start as usize..a.unit.glyphs.end as usize] {
                g.inline += shift;
            }
            // 字形は置いた順に続いている。
            first.unit.glyphs.end = a.unit.glyphs.end;
            first.unit.width += a.unit.width;
            (first.right, first.right_size, first.last) = (a.right, a.right_size, a.last);
        }
        first.break_after = WordBreak::None;
        Some(first)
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
        // 肩付きは縦組だけ（JLReq §3.3.5。横組では肩付きにしない）。
        let position = match self.cx.direction {
            Direction::Tate => ruby.position.unwrap_or(self.cx.rules.ruby.position),
            Direction::Yoko => RubyPosition::Naka,
        };
        match &ruby.kind {
            // 親文字が一字なら、モノルビと同じ（JLReq §3.3.1：モノルビは親文字一字に付くルビ）。
            RubyKind::Group { base, ruby } if base.graphemes(true).count() == 1 => {
                let pair = RubyPair { base: base.clone(), ruby: ruby.clone() };
                self.ruby_pairs(std::slice::from_ref(&pair), Class::RUBY_BASE, group, idx, position);
            }
            RubyKind::Group { base, ruby } => self.ruby_group(base, ruby, group, idx),
            RubyKind::Mono(pairs) => {
                for p in pairs {
                    self.check_pair(p, idx);
                    self.ruby_pairs(std::slice::from_ref(p), Class::RUBY_BASE, group, idx, position);
                }
            }
            RubyKind::Jukugo(pairs) => {
                for p in pairs {
                    self.check_pair(p, idx);
                }
                self.ruby_pairs(pairs, Class::JUKUGO_RUBY_BASE, group, idx, position);
            }
        }
    }

    /// 縦中横（JLReq §3.2.5）。縦組では中身を横書きで整形し、一字分の高さに置く（中身の幅の中央を行の中心線に
    /// 合わせる）。中身が一字分より広ければ、設定により横に縮めるか、そのまま前後の行に重ねる。
    ///
    /// ルビ：中身の全体に付くルビは、縦中横の右に縦書きで、縦中横の中央に揃えて置く（親文字一字と同じ）。
    /// 中身の一部に付くルビは、右に置くとどの部分に付くかが分からないので、その部分の上に横書きで、部分の
    /// 中央に揃えて置く（JLReq に定めがない。縦中横の箱をルビの字の大きさだけ上に延ばす）。
    /// 横組では普通の文字列とルビとして組む。
    fn tcy(&mut self, parts: &[TcyPart], idx: u32) {
        if self.cx.direction == Direction::Yoko {
            for p in parts {
                match p {
                    TcyPart::Text(t) => self.text(t, idx),
                    TcyPart::Ruby(r) => self.ruby(r, idx),
                    TcyPart::Scripted(s) => self.scripted(s, idx),
                }
            }
            return;
        }
        let cx = self.cx;
        let em = cx.ja_size;
        let rs = cx.ruby_size();
        // 部分の列（文字列か添え字と、付くルビ）。モノルビ・熟語ルビは親文字一字ずつの部分にする。
        enum Seg<'p> {
            Text(&'p str),
            ScriptedBase(&'p crate::ScriptedBase),
        }
        let mut segs: Vec<(Seg<'_>, Option<&str>)> = Vec::new();
        for p in parts {
            match p {
                TcyPart::Text(t) => segs.push((Seg::Text(t), None)),
                TcyPart::Ruby(Ruby { kind: RubyKind::Group { base, ruby }, .. }) => {
                    segs.push((Seg::Text(base), Some(ruby.as_str())))
                }
                TcyPart::Ruby(Ruby { kind: RubyKind::Mono(pairs) | RubyKind::Jukugo(pairs), .. }) => {
                    segs.extend(pairs.iter().map(|p| (Seg::Text(p.base.as_str()), Some(p.ruby.as_str()))))
                }
                TcyPart::Scripted(s) => segs.push((Seg::ScriptedBase(s), None)),
            }
        }
        let whole = segs.len() == 1 && segs[0].1.is_some();
        // 中身を横組と同じに置き（x が行の方向、基準線は行の中心線から和文の基準線まで）、部分ごとに中身の中の
        // 範囲を記録する。後で縦中横の箱の中の位置に移す。
        let first = self.glyphs.len();
        let mut ranges: Vec<(Sp, Sp)> = Vec::new();
        let mut pen = Sp::ZERO;
        for (seg, _) in &segs {
            let from = pen;
            pen = match seg {
                Seg::Text(text) => pen + self.script_text(text, None, false, pen, idx, true).1,
                Seg::ScriptedBase(s) => self.script_glyphs(s, pen, true, idx),
            };
            ranges.push((from, pen));
        }
        let hw = pen;
        // 一字分より広ければ縮める（設定による）。
        let x_scale = if cx.rules.tatechuyoko == TcyFit::Compress && hw > em {
            Scaled(((i128::from(em.0) << 16) / i128::from(hw.0)) as i32)
        } else {
            Scaled::ONE
        };
        let sx = |v: Sp| v.scale(x_scale);
        let shw = sx(hw);
        let ruby_whole = if whole { segs[0].1 } else { None };
        let ruby_shaped = ruby_whole.map(|r| cx.fonts.shape(r, Flow::Vertical, true, cx.fonts.ja_sel()));
        let rw = ruby_shaped.as_deref().map_or(Sp::ZERO, |g| cx.fonts.advance(g, rs));
        let partial = !whole && segs.iter().any(|s| s.1.is_some());
        // 一部に付くルビの分だけ、箱を上に延ばす。
        let top = if partial { rs } else { Sp::ZERO };
        let width = em.max(rw) + top;
        let cell = (em.max(rw) - em).half() + top;
        // 横組の位置を、縦中横の箱の中の位置に移す：行の方向の位置は中身の幅の中央を行の中心線に、基準線は
        // 字の高さの中央を箱の一字分の中央に。
        for g in &mut self.glyphs[first..] {
            let x = g.inline;
            g.inline = cell + em.half() + g.block;
            g.block = sx(x) - shw.half();
            g.x_scale = x_scale;
        }
        if let (Some(shaped), Some(text)) = (&ruby_shaped, ruby_whole) {
            let center = shw.half().max(em.half()) + rs.half();
            let src = self.source(text, RunRole::Ruby);
            self.place_ja(shaped, rs, center, (width - rw).half(), src);
        }
        if partial {
            let ruby_baseline = rs.half() + cx.ja_baseline(rs);
            for ((_, ruby), (a, b)) in segs.iter().zip(&ranges) {
                let Some(ruby) = *ruby else { continue };
                let shaped = cx.fonts.shape(ruby, Flow::Horizontal, true, cx.fonts.ja_sel());
                self.report_missing(&shaped, ruby, idx, crate::Script::Ja);
                let src = self.source(ruby, RunRole::Ruby);
                let w = cx.fonts.advance(&shaped, rs);
                let mut pen = -shw.half() + sx(*a) + (sx(*b - *a) - w).half();
                for g in &shaped {
                    self.glyphs.push(Glyph {
                        face: g.face,
                        size: rs,
                        gid: g.gid,
                        rotated: false,
                        vertical: false,
                        x_scale: Scaled::ONE,
                        y_scale: Scaled::ONE,
                        inline: ruby_baseline - cx.fonts.to_sp(g, g.y_offset, rs),
                        block: pen + cx.fonts.to_sp(g, g.x_offset, rs),
                        src: src.id,
                        cluster: g.cluster + src.offset,
                        role: RunRole::Ruby,
                    });
                    pen += cx.fonts.to_sp(g, g.advance, rs);
                }
            }
        }
        let glyphs = first as u32..self.glyphs.len() as u32;
        let unit = Unit { width, glyphs, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
        self.push_atom(unit, Class::TATECHUYOKO, Class::TATECHUYOKO, em, None, false, (Sp::ZERO, Sp::ZERO));
    }

    /// 振分け（JLReq §3.7.2、[`crate::Furiwake`]）。行を行送りの方向に重ね、全体の中央を行の中心に置く。括弧の字は
    /// 本文の字の大きさで整形し、行送りの方向に全体の長さまで、字詰め方向に [`crate::Bracket::width`] の比で
    /// 伸縮する（字形の基準の位置も同じ比で動かし、字の中央を行の中心に保つ）。
    fn furiwake(&mut self, f: &crate::Furiwake, idx: u32) {
        let cx = self.cx;
        let em = cx.ja_size;
        let size = cx.resolve(f.size).max(Sp(1));
        let latin_size = Sp((i128::from(cx.latin_size.0) * i128::from(size.0) / i128::from(em.0.max(1))) as i64);
        let yoko = cx.direction == Direction::Yoko;
        // 行送りの方向の、行の中心から前（横組は上、縦組は右）を負にした位置を、字形の `block` にする向き。
        let sign = if yoko { 1 } else { -1 };
        let (item_gap, line_gap) = (cx.resolve(f.item_gap), cx.resolve(f.line_gap));
        // ルビは振分けの字の大きさの半分で、ルビのある行の前（横組は上、縦組は右）に置く。
        let rs = size.half();
        let has_ruby = |line: &[TcyPart]| line.iter().any(|p| matches!(p, TcyPart::Ruby(_)));
        let mut rows: Vec<(&[TcyPart], Sp)> = Vec::new();
        let mut at = Sp::ZERO;
        for (i, item) in f.items.iter().enumerate() {
            for (k, line) in item.iter().enumerate() {
                if !rows.is_empty() {
                    at += if k == 0 && i > 0 { item_gap } else { line_gap };
                }
                if has_ruby(line) {
                    at += rs;
                }
                rows.push((line, at + size.half()));
                at += size;
            }
        }
        let extent = at;
        let widths = f.brackets.each_ref().map(|b| b.as_ref().map_or(Sp::ZERO, |b| em.scale(b.width)));
        let first = self.glyphs.len();
        let mut measure = Sp::ZERO;
        for &(line, c) in &rows {
            let center = Sp(sign * (c - extent.half()).0);
            let mut pen = widths[0];
            for part in line {
                match part {
                    TcyPart::Text(t) => pen += self.furiwake_text(t, (size, latin_size), (center, pen), idx),
                    TcyPart::Scripted(sb) => {
                        // 添え字は、振分けの字の大きさで組み、行の中心へ動かす。
                        let g0 = self.glyphs.len();
                        let saved = self.cx;
                        (self.cx.ja_size, self.cx.latin_size) = (size, latin_size);
                        let end = self.script_glyphs(sb, pen, yoko, idx);
                        self.cx = saved;
                        for g in &mut self.glyphs[g0..] {
                            g.block += center;
                        }
                        pen = end;
                    }
                    TcyPart::Ruby(r) => {
                        let pairs: Vec<(&str, &str)> = match &r.kind {
                            RubyKind::Group { base, ruby } => vec![(base.as_str(), ruby.as_str())],
                            RubyKind::Mono(ps) | RubyKind::Jukugo(ps) => {
                                ps.iter().map(|p| (p.base.as_str(), p.ruby.as_str())).collect()
                            }
                        };
                        for (base, ruby) in pairs {
                            // 親文字とルビの長い方の幅を取り、短い方をその中央に置く。
                            let g0 = self.glyphs.len();
                            let bw = self.furiwake_text(base, (size, latin_size), (center, pen), idx);
                            let shaped = cx.fonts.shape(ruby, self.flow_ja(), true, cx.fonts.ja_sel());
                            self.report_missing(&shaped, ruby, idx, crate::Script::Ja);
                            let rw = cx.fonts.advance(&shaped, rs);
                            let w = bw.max(rw);
                            for g in &mut self.glyphs[g0..] {
                                g.inline += (w - bw).half();
                            }
                            let src = self.source(ruby, RunRole::Ruby);
                            let rc = center - Sp(sign * (size.half() + rs.half()).0);
                            self.place_ja(&shaped, rs, rc, pen + (w - rw).half(), src);
                            pen += w;
                        }
                    }
                }
            }
            measure = measure.max(pen - widths[0]);
        }
        let measure = f.measure.map_or(measure, |m| cx.resolve(m));
        let mut objects = Vec::new();
        {
            let stretch = Scaled(((i128::from(extent.0) << 16) / i128::from(em.0.max(1))) as i32);
            for (k, b) in f.brackets.iter().enumerate() {
                let Some(b) = b else { continue };
                let start = if k == 0 { Sp::ZERO } else { widths[0] + measure };
                match &b.kind {
                    crate::BracketKind::Object(o) => objects.push((start, widths[k], o.clone())),
                    crate::BracketKind::Char(c) if jlreq::classify(*c).is_western() => {
                        // 欧文の字（半角の括弧など）：欧文のフォントで横書きに整形し、縦組では回す。字の高さ
                        // （アセンダーからディセンダーまで）を全体の長さに伸ばし、高さの中央を行の中心に、送り幅
                        // を括弧の箱の中央に置く。
                        let text = c.to_string();
                        let shaped = cx.fonts.shape(&text, Flow::Horizontal, false, cx.fonts.latin_sel());
                        self.report_missing(&shaped, &text, idx, crate::Script::Latin);
                        let Some(g0) = shaped.first() else { continue };
                        let face = cx.fonts.face(g0.face);
                        let height = face.to_sp(face.ascender() - face.descender(), em).max(Sp(1));
                        let mid = face.to_sp(face.ascender() + face.descender(), em).half();
                        let stretch = Scaled(((i128::from(extent.0) << 16) / i128::from(height.0)) as i32);
                        let advance = cx.fonts.advance(&shaped, em).scale(b.width);
                        let src = self.source(&text, RunRole::Text);
                        let how = if yoko { Placement::Horizontal { baseline_size: em } } else { Placement::Rotated };
                        let (range, _) = self.place(&shaped, em, (Sp::ZERO, Sp::ZERO), how, src);
                        let baseline = if yoko { mid.scale(stretch) } else { -mid.scale(stretch) };
                        for g in &mut self.glyphs[range.start as usize..range.end as usize] {
                            g.inline = start + (widths[k] - advance).half() + g.inline.scale(b.width);
                            g.block = baseline;
                            (g.x_scale, g.y_scale) = (b.width, stretch);
                        }
                    }
                    crate::BracketKind::Char(c) => {
                        let text = c.to_string();
                        let shaped = cx.fonts.shape(&text, self.flow_ja(), true, cx.fonts.ja_sel());
                        self.report_missing(&shaped, &text, idx, crate::Script::Ja);
                        let src = self.source(&text, RunRole::Text);
                        let (range, _) = self.place_ja(&shaped, em, Sp::ZERO, Sp::ZERO, src);
                        for g in &mut self.glyphs[range.start as usize..range.end as usize] {
                            g.inline = start + g.inline.scale(b.width);
                            g.block = g.block.scale(stretch);
                            (g.x_scale, g.y_scale) = if yoko { (b.width, stretch) } else { (stretch, b.width) };
                        }
                    }
                }
            }
        }
        let width = widths[0] + measure + widths[1];
        let glyphs = first as u32..self.glyphs.len() as u32;
        let unit = Unit { width, glyphs, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
        let class = Class::IDEOGRAPHIC;
        self.push_atom(unit, class, class, em, None, false, (Sp::ZERO, Sp::ZERO));
        self.furiwake.push(FuriwakeBox { inline: idx, lines: f.lines, extent, objects });
    }

    /// 振分けの文字列を、和文の字の大きさ `size.0`・欧文の字の大きさ `size.1` で、行の中心からの距離 `at.0`、
    /// 行の方向の位置 `at.1` から置く。送り幅の合計を返す。
    fn furiwake_text(&mut self, text: &str, size: (Sp, Sp), (center, pen): (Sp, Sp), idx: u32) -> Sp {
        let cx = self.cx;
        let yoko = cx.direction == Direction::Yoko;
        let latin_of = |c: char| jlreq::classify(c).is_western();
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let (mut from, mut w) = (0, Sp::ZERO);
        while from < chars.len() {
            let latin = latin_of(chars[from].1);
            let to = chars[from..].iter().position(|&(_, c)| latin_of(c) != latin).map_or(chars.len(), |n| from + n);
            let s = &text[chars[from].0..chars.get(to).map_or(text.len(), |&(i, _)| i)];
            let src = self.source(s, RunRole::Text);
            w += if latin {
                let shaped = cx.fonts.shape(s, Flow::Horizontal, false, cx.fonts.latin_sel());
                self.report_missing(&shaped, s, idx, crate::Script::Latin);
                let how = if yoko { Placement::Horizontal { baseline_size: size.0 } } else { Placement::Rotated };
                self.place(&shaped, size.1, (center, pen + w), how, src).1
            } else {
                let shaped = cx.fonts.shape(s, self.flow_ja(), true, cx.fonts.ja_sel());
                self.report_missing(&shaped, s, idx, crate::Script::Ja);
                self.place_ja(&shaped, size.0, center, pen + w, src).1
            };
            from = to;
        }
        w
    }

    /// 割注（JLReq §3.4）。字は本文の半分の大きさで、和文は字ごと、欧文は語ごとに箱を作る。二行に組むので、
    /// 箱の幅は送り幅の半分にする（行の幅の正しい値は、行ごとに二行に分けて行分割が求める。`WarichuGroup`）。
    /// 字の置き場所（どちらの行か、行の方向の位置）は行が決まるまで決まらないので、ここでは行の中心線に
    /// 置いておき、行の確定の後で [`warichu_layout`] が組み直す。
    ///
    /// 直前の始め括弧類は割注始め括弧類（cl-28）にし、全角の箱に戻す（表1 で前の字とベタになる）。
    fn warichu(&mut self, text: &str, idx: u32) {
        let cx = self.cx;
        let size = cx.ruby_size();
        let latin_size = Sp(cx.latin_size.0 / 2);
        let group = self.next_group;
        self.next_group += 1;
        if let Some(Piece::Atom(a)) = self.pieces.last_mut()
            && a.right == Class::OPENING
            && a.unit.warichu.is_none()
        {
            a.left = Class::WARICHU_OPENING;
            a.right = Class::WARICHU_OPENING;
            if let Some((width, shift)) = a.halved.take() {
                a.unit.width = width;
                for g in &mut self.glyphs[a.unit.glyphs.start as usize..a.unit.glyphs.end as usize] {
                    g.inline += shift;
                }
            }
        }
        // 和文の部分と欧文の部分に分ける。
        let mut start = 0;
        let mut latin = None;
        let mut runs = Vec::new();
        for (i, c) in text.char_indices() {
            let l = jlreq::classify(c).is_western();
            if latin.is_some_and(|x| x != l) {
                runs.push((&text[start..i], latin.unwrap()));
                start = i;
            }
            latin = Some(l);
        }
        if let Some(l) = latin {
            runs.push((&text[start..], l));
        }
        for (run, is_latin) in runs {
            if is_latin {
                for (k, word) in run.split(' ').enumerate() {
                    if k > 0 {
                        self.space();
                    }
                    if word.is_empty() {
                        continue;
                    }
                    let shaped = cx.fonts.shape(word, Flow::Horizontal, false, cx.fonts.latin_sel());
                    self.report_missing(&shaped, word, idx, crate::Script::Latin);
                    let how = match cx.direction {
                        Direction::Yoko => Placement::Horizontal { baseline_size: size },
                        Direction::Tate => Placement::Rotated,
                    };
                    let src = self.source(word, RunRole::Text);
                    let (glyphs, advance) = self.place(&shaped, latin_size, (Sp::ZERO, Sp::ZERO), how, src);
                    let class = self.latin_class(word);
                    let unit = Unit {
                        width: advance.half(),
                        glyphs,
                        inline: idx,
                        hang: Sp::ZERO,
                        warichu: Some(group),
                        split: None,
                    };
                    self.push_atom(unit, class, class, latin_size, Some(group), true, (Sp::ZERO, Sp::ZERO));
                    self.mark_chars(word);
                }
                continue;
            }
            let shaped = cx.fonts.shape(run, self.flow_ja(), true, cx.fonts.ja_sel());
            self.report_missing(&shaped, run, idx, crate::Script::Ja);
            let src = self.source(run, RunRole::Text);
            let mut k = 0;
            while k < shaped.len() {
                let cluster = shaped[k].cluster;
                let end = shaped[k..].iter().position(|g| g.cluster != cluster).map_or(shaped.len(), |n| k + n);
                let c = run[cluster as usize..].chars().next().expect("クラスタの先頭の字");
                let class = jlreq::relax(c, jlreq::classify(c), cx.rules.kinsoku);
                let (glyphs, mut advance) = self.place_ja(&shaped[k..end], size, Sp::ZERO, Sp::ZERO, src);
                // 割注の中の約物も、本文と同じく半角の箱にする（JLReq §3.4.2）。
                if let Some(offset) = class.half_width_ink_offset()
                    && advance.0 * 10 >= size.0 * 9
                {
                    advance = size.half();
                    let shift = size.eighths(offset);
                    for g in &mut self.glyphs[glyphs.start as usize..glyphs.end as usize] {
                        g.inline -= shift;
                    }
                }
                let unit = Unit {
                    width: advance.half(),
                    glyphs,
                    inline: idx,
                    hang: Sp::ZERO,
                    warichu: Some(group),
                    split: None,
                };
                // 割注の中の字の間は、表2 の禁則に従って改行できる（同じ群でも改行してよい）。
                self.push_atom(unit, class, class, size, Some(group), true, (Sp::ZERO, Sp::ZERO));
                self.mark_chars(&run[cluster as usize..cluster as usize + c.len_utf8()]);
                k = end;
            }
        }
    }

    fn check_pair(&mut self, p: &RubyPair, idx: u32) {
        if p.base.graphemes(true).count() != 1 {
            self.problems.push((idx, crate::Message::RubyBaseNotSingle { base: p.base.clone() }));
        }
    }

    /// ルビの中心線（親文字の中心線からの距離）。横組は上、縦組は右。
    fn ruby_center(&self) -> Sp {
        let d = self.cx.ja_size.half() + self.cx.ruby_size().half();
        match self.cx.direction {
            Direction::Yoko => -d,
            Direction::Tate => d,
        }
    }

    /// モノルビの一字、または熟語ルビ。親文字一字ごとに箱を作り、字形を仮に置く。行の方向の配置は隣の字で
    /// 変わる（掛けてよい量、肩付きのはみ出しの向き、附属書 F）ので、`finish` で決める。
    fn ruby_pairs(&mut self, pairs: &[RubyPair], class: Class, group: u32, idx: u32, position: RubyPosition) {
        let cx = self.cx;
        let flow = self.flow_ja();
        let mut pending = PendingRuby {
            pieces: Vec::new(),
            pairs: Vec::new(),
            glyph_start: self.glyphs.len() as u32,
            local: Vec::new(),
            position,
            jukugo: class == Class::JUKUGO_RUBY_BASE,
        };
        for p in pairs {
            let base = cx.fonts.shape(&p.base, flow, true, cx.fonts.ja_sel());
            let ruby = cx.fonts.shape(&p.ruby, flow, true, cx.fonts.ja_sel());
            self.report_missing(&base, &p.base, idx, crate::Script::Ja);
            self.report_missing(&ruby, &p.ruby, idx, crate::Script::Ja);
            let first = self.glyphs.len() as u32;
            let (base_src, ruby_src) = (self.source(&p.base, RunRole::Text), self.source(&p.ruby, RunRole::Ruby));
            self.place_ja(&base, cx.ja_size, Sp::ZERO, Sp::ZERO, base_src);
            let rc = self.ruby_center();
            self.place_ja(&ruby, cx.ruby_size(), rc, Sp::ZERO, ruby_src);
            let adv = |g: &[ShapedGlyph], size: Sp| -> Vec<Sp> {
                g.iter().map(|g| cx.fonts.to_sp(g, g.advance, size)).collect()
            };
            let pa = PairAdv { base: adv(&base, cx.ja_size), ruby: adv(&ruby, cx.ruby_size()) };
            for list in [&pa.base, &pa.ruby] {
                let mut pen = Sp::ZERO;
                for a in list {
                    pending.local.push(pen);
                    pen += *a;
                }
            }
            pending.pairs.push(pa);
            let unit = Unit {
                width: Sp::ZERO,
                glyphs: first..self.glyphs.len() as u32,
                inline: idx,
                hang: Sp::ZERO,
                warichu: None,
                split: None,
            };
            self.push_atom(unit, class, class, cx.ja_size, Some(group), true, (Sp::ZERO, Sp::ZERO));
            self.mark_chars(&p.base);
            pending.pieces.push(self.pieces.len() - 1);
        }
        self.rubies.push(pending);
    }

    /// グループルビ。短い方の字の間を 1:2:1 で空けるか、両端を揃えて字間だけを空ける（JLReq §3.3.6）。隣の字
    /// には掛けない。行頭・行末に親文字の端を揃えるときは、行頭・行末の形も作る（幅は変わらない）。
    fn ruby_group(&mut self, base_text: &str, ruby_text: &str, group: u32, idx: u32) {
        let cx = self.cx;
        let rs = cx.ruby_size();
        let base = cx.fonts.shape(base_text, self.flow_ja(), true, cx.fonts.ja_sel());
        let ruby = cx.fonts.shape(ruby_text, self.flow_ja(), true, cx.fonts.ja_sel());
        self.report_missing(&base, base_text, idx, crate::Script::Ja);
        self.report_missing(&ruby, ruby_text, idx, crate::Script::Ja);
        let adv =
            |g: &[ShapedGlyph], size: Sp| -> Vec<Sp> { g.iter().map(|g| cx.fonts.to_sp(g, g.advance, size)).collect() };
        let (ba, ra) = (adv(&base, cx.ja_size), adv(&ruby, rs));
        let gs = self.ruby_style(RubyPosition::Naka).group;
        let pens = |edges: (bool, bool)| {
            let (width, base_at, ruby_at) = ruby::group(&ba, &ra, gs, edges);
            (width, base_at.into_iter().chain(ruby_at).collect::<Vec<Sp>>())
        };
        let (width, full) = pens((false, false));
        let first = self.glyphs.len() as u32;
        let rc = self.ruby_center();
        let (base_src, ruby_src) = (self.source(base_text, RunRole::Text), self.source(ruby_text, RunRole::Ruby));
        for (g, at) in base.iter().zip(&full) {
            self.place_ja(std::slice::from_ref(g), cx.ja_size, Sp::ZERO, *at, base_src);
        }
        for (g, at) in ruby.iter().zip(&full[base.len()..]) {
            self.place_ja(std::slice::from_ref(g), rs, rc, *at, ruby_src);
        }
        let glyphs = first..self.glyphs.len() as u32;
        self.push_atom(
            Unit { width, glyphs, inline: idx, hang: Sp::ZERO, warichu: None, split: None },
            Class::RUBY_BASE,
            Class::RUBY_BASE,
            cx.ja_size,
            Some(group),
            false,
            (Sp::ZERO, Sp::ZERO),
        );
        self.mark_chars(base_text);
        if cx.rules.ruby.line_edge == RubyLineEdge::Base {
            let parts = [(true, false), (false, true), (true, true)]
                .into_iter()
                .map(|(head, tail)| SplitPart { a: 0, b: 1, head, tail, start: Sp::ZERO, pens: pens((head, tail)).1 })
                .collect();
            self.group_edges.push(PlacedSplit {
                pieces: vec![self.pieces.len() - 1],
                glyph_start: first,
                unit_pens: full,
                end_kern: Vec::new(),
                head_kern: Vec::new(),
                ext: (Sp::ZERO, Sp::ZERO),
                parts,
                edges: true,
            });
        }
    }

    /// `pieces[k]` の隣（`step` が -1 なら前、1 なら後ろ）の箱。間に明示的な空き・強制空白があれば `None`。
    fn neighbor(&self, k: usize, step: isize) -> Option<(usize, &Atom)> {
        let j = k.checked_add_signed(step)?;
        match self.pieces.get(j)? {
            Piece::Atom(a) => Some((j, a)),
            Piece::Kern(_) | Piece::Space | Piece::Break | Piece::Tab | Piece::Hard(_) | Piece::Fill => None,
        }
    }

    /// ルビの組み方の選択（位置は解決済みのもの）。
    fn ruby_style(&self, position: RubyPosition) -> ruby::Style {
        let rules = &self.cx.rules.ruby;
        let rs = self.cx.ruby_size();
        ruby::Style {
            position,
            jukugo: rules.jukugo,
            ruby_size: rs,
            reach: rules.jukugo_reach.of(rs),
            group: ruby::GroupStyle { spacing: rules.group, end_limit: rules.group_end_limit.of(rs) },
            line_edge: rules.line_edge,
        }
    }

    /// ルビの並びの行の方向の配置を、前から順に決める。前の字に掛けてよい量は、その字にさらに前のルビが
    /// 掛かっていれば、その分を引く（JLReq §3.3.8 の注：平仮名一字を挟んだ二つのルビの間を空ける）。
    fn place_rubies(&mut self) -> Vec<PlacedSplit> {
        let cx = self.cx;
        let rs = cx.ruby_size();
        let rules = &cx.rules;
        let mut covered: HashMap<usize, Sp> = HashMap::new();
        let mut out = Vec::new();
        for r in std::mem::take(&mut self.rubies) {
            let (first, last) = (r.pieces[0], *r.pieces.last().expect("親文字がある"));
            let before = self.neighbor(first, -1).map_or(Sp::ZERO, |(k, a)| {
                let full = allowance(a.right, a.last, rules, rs, true);
                (full - covered.get(&k).copied().unwrap_or_default()).max(Sp::ZERO)
            });
            let after_atom = self.neighbor(last, 1).map(|(k, a)| (k, a.left));
            let after = self.neighbor(last, 1).map_or(Sp::ZERO, |(_, a)| allowance(a.left, a.first, rules, rs, false));
            let st = self.ruby_style(r.position);
            let piece = ruby::layout(&r.pairs, st, (before, after), (false, false));
            if let Some((k, class)) = after_atom
                && is_kana(class)
            {
                covered.insert(k, piece.overhang.1);
            }
            // 字形を置き、箱の幅と掛けの量を決める。
            let mut g = 0;
            let mut cell_start = Sp::ZERO;
            let mut unit_pens = Vec::with_capacity(piece.pens.len());
            for (i, &k) in r.pieces.iter().enumerate() {
                let Piece::Atom(atom) = &mut self.pieces[k] else { unreachable!() };
                let n = (atom.unit.glyphs.end - atom.unit.glyphs.start) as usize;
                for gi in atom.unit.glyphs.clone() {
                    let pen = piece.pens[g] - cell_start;
                    self.glyphs[gi as usize].inline += pen - r.local[g];
                    unit_pens.push(pen);
                    g += 1;
                }
                debug_assert!(n > 0 || r.pairs[i].base.is_empty());
                atom.unit.width = piece.cells[i];
                atom.overhang = (
                    if i == 0 { piece.overhang.0 } else { Sp::ZERO },
                    if i + 1 == r.pieces.len() { piece.overhang.1 } else { Sp::ZERO },
                );
                cell_start += piece.cells[i];
            }
            // 熟語の一部を一行に組むときの配置（熟語の中で改行したとき）と、行頭・行末に親文字の端を揃えるときの
            // 行頭・行末の形。
            let mut parts = Vec::new();
            let n = r.pairs.len();
            let edges = rules.ruby.line_edge == RubyLineEdge::Base;
            if (r.jukugo && n > 1) || edges {
                let sum = |a: usize, b: usize| piece.cells[a..b].iter().copied().sum::<Sp>();
                let mut end_kern = vec![Sp::ZERO; n - 1];
                let mut head_kern = vec![Sp::ZERO; n - 1];
                let mut ext = (Sp::ZERO, Sp::ZERO);
                let mut layouts = Vec::new();
                for a in 0..n {
                    for b in a + 1..=n {
                        let heads: &[bool] = if a > 0 {
                            &[true]
                        } else if edges {
                            &[false, true]
                        } else {
                            &[false]
                        };
                        let tails: &[bool] = if b < n {
                            &[true]
                        } else if edges {
                            &[false, true]
                        } else {
                            &[false]
                        };
                        for (&head, &tail) in heads.iter().flat_map(|h| tails.iter().map(move |t| (h, t))) {
                            if (a, b) == (0, n) && !head && !tail {
                                continue;
                            }
                            let allow = (if a == 0 { before } else { Sp::ZERO }, if b == n { after } else { Sp::ZERO });
                            let sub = ruby::layout(&r.pairs[a..b], st, allow, (head, tail));
                            // 行末の部分：行の幅が、部分を組んだ幅になるように、行末の空きで差を埋める。
                            if a == 0 && tail && !head {
                                let d = (sub.width - sub.overhang.0) - (sum(0, b) - piece.overhang.0);
                                if b < n { end_kern[b - 1] = d } else { ext.1 = d }
                            }
                            // 行頭の部分：行頭の空きで差を埋める。
                            if b == n && head && !tail {
                                let d = (sub.width - sub.overhang.1) - (sum(a, n) - piece.overhang.1);
                                if a > 0 { head_kern[a - 1] = d } else { ext.0 = d }
                            }
                            layouts.push((a, b, head, tail, sub));
                        }
                    }
                }
                for (a, b, head, tail, sub) in layouts {
                    let start = if head {
                        -(if a > 0 { head_kern[a - 1] } else { ext.0 })
                    } else {
                        piece.overhang.0 - sub.overhang.0
                    };
                    parts.push(SplitPart { a, b, head, tail, start, pens: sub.pens });
                }
                out.push(PlacedSplit {
                    pieces: r.pieces,
                    glyph_start: r.glyph_start,
                    unit_pens,
                    end_kern,
                    head_kern,
                    ext,
                    parts,
                    edges,
                });
            }
        }
        out
    }

    /// ページ参照（[`crate::PageRef`]）の箱：幅の決まった箱に番号の字を入れ、長ければ字幅を縮める。
    fn page_ref(&mut self, r: &crate::PageRef, idx: u32) {
        let cx = self.cx;
        let text = r.text.clone().unwrap_or_default();
        if r.tcy && cx.direction == Direction::Tate {
            let shown = if text.is_empty() { "\u{3000}".to_string() } else { text };
            self.tcy(&[TcyPart::Text(shown)], idx);
            return;
        }
        let width = cx.resolve(r.width).max(Sp::ZERO);
        let first = self.glyphs.len() as u32;
        let (range, adv) = if text.is_empty() {
            (first..first, Sp::ZERO)
        } else if text.is_ascii() {
            let how = match cx.direction {
                Direction::Yoko => Placement::Horizontal { baseline_size: cx.ja_size },
                Direction::Tate => Placement::Rotated,
            };
            let shaped = cx.fonts.shape(&text, Flow::Horizontal, false, cx.fonts.latin_sel());
            let src = self.source(&text, RunRole::Text);
            self.place(&shaped, cx.latin_size, (Sp::ZERO, Sp::ZERO), how, src)
        } else {
            let shaped = cx.fonts.shape(&text, self.flow_ja(), false, cx.fonts.ja_sel());
            let src = self.source(&text, RunRole::Text);
            self.place_ja(&shaped, cx.ja_size, Sp::ZERO, Sp::ZERO, src)
        };
        let scale = if adv > width && adv > Sp::ZERO {
            Scaled((i64::from(Scaled::ONE.0) * width.0 / adv.0) as i32)
        } else {
            Scaled::ONE
        };
        let used = adv.scale(scale);
        let offset = match r.align {
            crate::LabelAlign::Start => Sp::ZERO,
            crate::LabelAlign::Center => (width - used).half(),
            crate::LabelAlign::End => width - used,
        };
        for g in &mut self.glyphs[range.start as usize..range.end as usize] {
            g.inline = offset + g.inline.scale(scale);
            g.x_scale = scale;
        }
        let unit = Unit { width, glyphs: range, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
        let class = Class::IDEOGRAPHIC;
        self.push_atom(unit, class, class, cx.ja_size, None, false, (Sp::ZERO, Sp::ZERO));
    }

    /// 箇条書きのラベルを組み、（1 行目の始まりの、本文の始まりからの位置、ラベルの箱の数）を返す。
    fn label(&mut self, l: &crate::ListLabel, idx: u32) -> (Sp, usize) {
        let cx = self.cx;
        let (width, gap) = (self.base.resolve(l.width), self.base.resolve(l.gap));
        let atoms = self.atoms();
        // ラベルの前後の、行の途中と同じ空き（前は 1 行目の始まりに足す）。
        let (mut lead, mut trail) = (Sp::ZERO, Sp::ZERO);
        let w = match &l.content {
            crate::LabelContent::Text(parts) => {
                // 長さは、ラベルを漢字に挟んだ段落を組んで測る。ラベルは行の途中と同じに組む：和文の約物の前後の
                // 空き（中点の四分など）は取り、和欧間の空きは取らない。
                let wrap = |t: &str| crate::Inline {
                    kind: InlineKind::Text(t.into()),
                    source: Default::default(),
                    style: Default::default(),
                };
                let inlines = std::iter::once(wrap("一"))
                    .chain(parts.iter().map(|part| crate::Inline {
                        kind: match part {
                            LabelPart::Plain(TcyPart::Text(t)) => InlineKind::Text(t.clone()),
                            LabelPart::Plain(TcyPart::Ruby(r)) => InlineKind::Ruby(r.clone()),
                            LabelPart::Plain(TcyPart::Scripted(s)) => InlineKind::Scripted(s.clone()),
                            LabelPart::TateChuYoko(p) => InlineKind::TateChuYoko(p.clone()),
                        },
                        source: Default::default(),
                        style: Default::default(),
                    }))
                    .chain(std::iter::once(wrap("一")))
                    .collect();
                let style = crate::ParagraphStyle { first_indent: Some(Length::Abs(Sp::ZERO)), ..Default::default() };
                let alone = build(&Paragraph { inlines, style, tabs: Vec::new(), spans: Vec::new() }, &cx);
                let n = alone.units.len();
                let mid = |k: usize| alone.glue(alone.seams[k].mid).natural + alone.seams[k].mid.kern;
                let text: String = parts.iter().map(LabelPart::text).collect();
                let ja = |c: Option<char>| c.is_some_and(|c| !c.is_ascii());
                lead = if ja(text.chars().next()) { mid(0) } else { Sp::ZERO };
                trail = if ja(text.chars().last()) { mid(n - 2) } else { Sp::ZERO };
                let inner: Sp = (1..n - 2).map(mid).sum();
                for part in parts {
                    match part {
                        LabelPart::Plain(TcyPart::Text(t)) => self.text(t, idx),
                        LabelPart::Plain(TcyPart::Ruby(r)) => self.ruby(r, idx),
                        LabelPart::Plain(TcyPart::Scripted(s)) => self.scripted(s, idx),
                        LabelPart::TateChuYoko(p) => self.tcy(p, idx),
                    }
                }
                lead + inner + alone.units[1..n - 1].iter().map(|u| u.width).sum::<Sp>() + trail
            }
            crate::LabelContent::Object { length, .. } => {
                let width = cx.resolve(*length).max(Sp::ZERO);
                let unit = Unit { width, glyphs: 0..0, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
                let class = Class::IDEOGRAPHIC;
                self.push_atom(unit, class, class, cx.ja_size, None, false, (Sp::ZERO, Sp::ZERO));
                width
            }
        };
        let pre = match l.align {
            crate::LabelAlign::End => (width - w).max(Sp::ZERO),
            crate::LabelAlign::Center => (width - w).max(Sp::ZERO).half(),
            crate::LabelAlign::Start => Sp::ZERO,
        };
        // ラベルの箱の後ろから本文まで（ラベルの後ろの空き `trail` は `w` に含めて測ってある）。
        let post = (width - pre - w).max(Sp::ZERO) + trail + gap;
        self.pieces.push(Piece::Hard(post));
        (pre + lead - width - gap, (self.atoms() - atoms) as usize)
    }

    /// タブ位置を長さにし、リーダーの字を組む（字の書体と大きさは、最初のタブ記号の要素 `idx` のもの）。
    fn tab_stops(&mut self, tabs: &[crate::TabStop], start_indent: Length, idx: u32) -> Vec<Stop> {
        let cx = self.cx;
        let indent = cx.resolve(start_indent);
        tabs.iter()
            .map(|t| {
                let leader = t.leader.as_ref().map(|l| match l {
                    crate::Leader::Char(c) => {
                        let text = c.to_string();
                        let src = self.source(&text, RunRole::Leader);
                        let (glyphs, advance) = if c.is_ascii() {
                            let how = match cx.direction {
                                Direction::Yoko => Placement::Horizontal { baseline_size: cx.ja_size },
                                Direction::Tate => Placement::Rotated,
                            };
                            let shaped = cx.fonts.shape(&text, Flow::Horizontal, false, cx.fonts.latin_sel());
                            self.place(&shaped, cx.latin_size, (Sp::ZERO, Sp::ZERO), how, src)
                        } else {
                            let shaped = cx.fonts.shape(&text, self.flow_ja(), false, cx.fonts.ja_sel());
                            self.place_ja(&shaped, cx.ja_size, Sp::ZERO, Sp::ZERO, src)
                        };
                        LeaderFill::Glyphs { glyphs, advance, inline: idx }
                    }
                    crate::Leader::Image { object, length, cut } => LeaderFill::Image {
                        object: object.clone(),
                        length: cx.resolve(*length),
                        cut: cut.map(|c| cx.resolve(c)),
                    },
                });
                Stop { position: cx.resolve(t.position) - indent, align: t.align, leader }
            })
            .collect()
    }

    fn finish(mut self, first_indent: Sp, align: Align, stops: Option<Vec<Stop>>) -> Para {
        let cx = self.cx;
        let mut placed = self.place_rubies();
        placed.append(&mut self.group_edges);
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
        let space = self.space_glue(cx.latin_size);
        let warichu_space = self.space_glue(Sp(cx.latin_size.0 / 2));
        let warichu_gap = cx.rules.warichu_gap.map(|l| cx.resolve(l));
        let mut groups: Vec<(u32, WarichuGroup)> = Vec::new();
        let mut discs = Vec::new();
        for (n, &(k, a)) in atoms.iter().enumerate() {
            units.push(a.unit.clone());
            let Some(&(k2, b)) = atoms.get(n + 1) else { break };
            let mut kern = Sp::ZERO;
            let mut spaces = 0;
            let mut forced = false;
            let mut tabs = 0;
            let mut hard = None;
            let mut fill = false;
            for p in &self.pieces[k + 1..k2] {
                match p {
                    Piece::Kern(s) => kern += *s,
                    Piece::Space => spaces += 1,
                    Piece::Break => forced = true,
                    Piece::Tab => tabs += 1,
                    Piece::Hard(s) => hard = Some(hard.unwrap_or(Sp::ZERO) + *s),
                    Piece::Fill => fill = true,
                    Piece::Atom(_) => unreachable!(),
                }
            }
            let next = atoms.get(n + 2).map(|x| x.1);
            let in_warichu = a.unit.warichu.is_some() && a.unit.warichu == b.unit.warichu;
            let sp = if in_warichu { &warichu_space } else { &space };
            let mut seam = self.seam(a, b, kern, spaces, sp, next, &mut glues);
            // 書式の境目（下線を引いた要素の始まりなど）で続く欧文の字の間のカーニング。
            if spaces == 0 && tabs == 0 && kern == Sp::ZERO && !forced {
                let k = self.boundary_kern(a, b);
                seam.mid.kern += k;
                seam.before_end.kern += k;
            }
            // 割注と本文の間の決まった空き（括弧で囲まないとき）。行の途中だけに取る。
            if let Some(gap) = warichu_gap
                && a.unit.warichu != b.unit.warichu
                && a.right != Class::WARICHU_OPENING
                && b.left != Class::WARICHU_CLOSING
                && !(a.unit.warichu.is_some() && b.unit.warichu.is_some())
            {
                seam.mid.kern += gap;
                seam.before_end.kern += gap;
            }
            if forced {
                seam.breakable = true;
                seam.forced = true;
                seam.hyphen = false;
            }
            if let Some(h) = hard {
                let fixed = Gap { glue: 0, kern: h };
                (seam.mid, seam.before_end, seam.end, seam.head) = (fixed, fixed, fixed, fixed);
            }
            if tabs > 0 {
                // タブの前後は、行の調整をしない決まった位置（`line::tab_lines`）。字間の空きは数えない。
                let zero = Gap { glue: 0, kern: Sp::ZERO };
                seam.mid = zero;
                seam.before_end = zero;
                seam.end = zero;
                seam.head = zero;
                // 改行できるかは、タブを挟む字の禁則で決める（欧文の語の中でも、タブの前後では改行してよい）。
                let (ca, cb) = (jlreq::Char { c: a.last, class: a.right }, jlreq::Char { c: b.first, class: b.left });
                seam.breakable = jlreq::can_break(ca, cb, cx.rules.kinsoku);
                seam.hyphen = false;
                seam.tabs = tabs;
            }
            if fill && !forced {
                seam.fill = true;
                seam.breakable = false;
                seam.hyphen = false;
            }
            // 任意の改行位置：`nobreak` の箱の前では改行せず、後ろではいつでも改行してよい（禁則によらない）。
            if b.disc.is_some() {
                seam.breakable = false;
                seam.hyphen = false;
            }
            if let Some(d) = &a.disc
                && !forced
            {
                seam.end.kern += d.pre.width - a.unit.width;
                seam.head.kern += d.post.width;
                seam.breakable = d.penalty.is_none_or(|p| p < InlineKind::FORBID_BREAK);
                // 前の行が字で終わる（`pre` が空でない）なら、ハイフンで終わる行と同じに数える。
                seam.hyphen = !d.pre.glyphs.is_empty() || !d.pre.objects.is_empty();
                seam.disc = Some(discs.len() as u32);
                discs.push(Disc::clone(d));
            }
            if in_warichu {
                // 割注の中の字間：一行の中の量を記録し、行分割には半分（二行で分け合う）を数える。
                let id = a.unit.warichu.expect("割注");
                if groups.last().is_none_or(|g| g.0 != id) {
                    groups.push((id, WarichuGroup::start(units.len() - 1)));
                }
                let g = &mut groups.last_mut().expect("入れた").1;
                let nat = |gap: Gap| glues.list[gap.glue as usize].natural + gap.kern;
                g.adv.push(a.unit.width + a.unit.width);
                g.mid.push(nat(seam.mid));
                g.end.push(nat(seam.end));
                g.head.push(nat(seam.head));
                g.breakable.push(seam.breakable);
                seam.mid = glues.halve(seam.mid);
                seam.before_end = glues.halve(seam.before_end);
            } else if let Some(id) = a.unit.warichu {
                // 割注の最後の字。
                if groups.last().is_none_or(|g| g.0 != id) {
                    groups.push((id, WarichuGroup::start(units.len() - 1)));
                }
                groups.last_mut().expect("入れた").1.adv.push(a.unit.width + a.unit.width);
            }
            seams.push(seam);
        }
        // 段落の最後の箱が割注の字なら、その送り幅を足す。
        if let Some(&(_, last)) = atoms.last()
            && let Some(id) = last.unit.warichu
        {
            if groups.last().is_none_or(|g| g.0 != id) {
                groups.push((id, WarichuGroup::start(units.len() - 1)));
            }
            groups.last_mut().expect("入れた").1.adv.push(last.unit.width + last.unit.width);
        }
        // 割注の番号を、`Para::warichu` の番号に付け直す。
        let ids: HashMap<u32, u32> = groups.iter().enumerate().map(|(k, g)| (g.0, k as u32)).collect();
        for u in &mut units {
            u.warichu = u.warichu.map(|id| ids[&id]);
        }
        let warichu: Vec<WarichuGroup> = groups.into_iter().map(|(_, g)| g.finish()).collect();
        let (mut start, mut finish) = match (atoms.first(), atoms.last()) {
            (Some(&(_, first)), Some(&(_, last))) => {
                let indent = first_indent;
                let head =
                    glues.gap(spacing_glue(Side::Head, first_side(first), &cx, first.left_size, first.left_size));
                let end = glues.gap(spacing_glue(last_side(last), Side::End, &cx, last.right_size, last.right_size));
                (Gap { glue: head.glue, kern: indent }, end)
            }
            _ => (Gap::default(), Gap::default()),
        };
        // 熟語の中の字間の行末・行頭の空きに、組み直した部分の幅との差を足す。
        let unit_of: HashMap<usize, usize> = atoms.iter().enumerate().map(|(u, &(k, _))| (k, u)).collect();
        let mut splits = Vec::with_capacity(placed.len());
        for p in placed {
            let first = unit_of[&p.pieces[0]];
            let id = splits.len() as u32;
            for k in 0..p.pieces.len() {
                units[first + k].split = Some(id);
            }
            for k in 0..p.pieces.len() - 1 {
                seams[first + k].end.kern += p.end_kern[k];
                seams[first + k].head.kern += p.head_kern[k];
            }
            let last = first + p.pieces.len() - 1;
            match first.checked_sub(1) {
                Some(u) => seams[u].head.kern += p.ext.0,
                None => start.kern += p.ext.0,
            }
            match seams.get_mut(last) {
                Some(seam) => seam.end.kern += p.ext.1,
                None => finish.kern += p.ext.1,
            }
            splits.push(Split {
                first,
                n: p.pieces.len(),
                glyph_start: p.glyph_start,
                full: p.unit_pens,
                parts: p.parts,
                edges: p.edges,
            });
        }
        self.fit_jidori(&atoms, &mut units, &mut seams, &mut glues);
        let tabs = stops.map(|stops| {
            let count = |r: &[Piece]| r.iter().filter(|p| matches!(p, Piece::Tab)).count() as u16;
            let (first, last) = (atoms.first().map_or(self.pieces.len(), |a| a.0), atoms.last().map_or(0, |a| a.0 + 1));
            Tabs { stops, lead: count(&self.pieces[..first]), trail: count(&self.pieces[last.max(first)..]) }
        });
        // ハイフンの字形（ハイフネーションの位置があるときだけ）。
        let hyphen_glyphs = if seams.iter().any(|s| s.hyphen) {
            let how = match cx.direction {
                Direction::Yoko => Placement::Horizontal { baseline_size: cx.ja_size },
                Direction::Tate => Placement::Rotated,
            };
            let shaped = cx.fonts.shape("-", Flow::Horizontal, false, cx.fonts.latin_sel());
            let src = self.source("-", RunRole::Hyphen);
            self.place(&shaped, cx.latin_size, (Sp::ZERO, Sp::ZERO), how, src).0
        } else {
            0..0
        };
        let problems = std::mem::take(&mut self.problems);
        let units_len = units.len();
        let widow = Sp(cx.ja_size.0 * i64::from(cx.rules.widow));
        let glyph_text = glyph_texts(&self.sources, &self.glyphs);
        let text = std::mem::take(&mut self.text);

        Para {
            units,
            seams,
            start,
            finish,
            // 追い出し限定：詰めてよい量をなくす。
            glues: match self.cx.rules.adjust {
                crate::LineAdjust::PushOutOnly => {
                    glues.list.into_iter().map(|g| GlueSpec { shrink: [Sp::ZERO; SHRINK_STAGES], ..g }).collect()
                }
                _ => glues.list,
            },
            glyphs: self.glyphs,
            problems,
            splits,
            warichu,
            note_units: self.note_units,
            interlinear_marks: self.interlinear_marks,
            formulas: self.formulas,
            extents: self.extents,
            align,
            discs,
            hyphen_glyphs,
            widow,
            text,
            glyph_text,
            run_around: None,
            furiwake: self.furiwake,
            descents: self.descents,
            baseline: match self.cx.direction {
                crate::Direction::Yoko => self.base.ja_baseline(self.base.ja_size),
                crate::Direction::Tate => Sp::ZERO,
            },
            anchors: {
                let last = units_len.saturating_sub(1);
                self.anchors.iter().filter(|_| units_len > 0).map(|&(i, u)| (i, u.min(last))).collect()
            },
            tabs,
            verbatim: None,
        }
    }

    /// 字取りの文字列を、決めた長さにする。中の字間は改行できない所にし、伸び縮みしない空きにする。長さの
    /// 足りない分は、改行できる字間（表2。空白は一つの字間として数える）に均等に配る。そういう字間がなければ、
    /// 最後の字の後ろを空ける。文字列が長さより長ければ、ベタのまま。
    fn fit_jidori(&self, atoms: &[(usize, &Atom)], units: &mut [Unit], seams: &mut [Seam], glues: &mut Interner) {
        for (id, &target) in self.jidori.iter().enumerate() {
            let members: Vec<usize> =
                atoms.iter().enumerate().filter(|(_, (_, a))| a.jidori == Some(id as u32)).map(|(u, _)| u).collect();
            let (Some(&first), Some(&last)) = (members.first(), members.last()) else { continue };
            let mut natural = Sp::ZERO;
            let mut eligible = Vec::new();
            for u in first..=last {
                natural += units[u].width;
                if u < last {
                    let seam = &mut seams[u];
                    natural += glues.list[seam.mid.glue as usize].natural + seam.mid.kern;
                    // 和字間隔は、前だけを空ける（前と後ろの二か所で空けると空き過ぎる。JLReq §3.7.3）。
                    // 欧文の語の中（ハイフネーションの位置など）は空けない。
                    if seam.breakable
                        && atoms[u].1.break_after == WordBreak::None
                        && atoms[u].1.right != Class::IDEOGRAPHIC_SPACE
                    {
                        eligible.push(u);
                    }
                    // 字取りの中の空きは伸び縮みしない。
                    let mid_natural = glues.list[seam.mid.glue as usize].natural;
                    let glue = glues.id(GlueSpec { natural: mid_natural, ..GlueSpec::default() });
                    seam.mid = Gap { glue, kern: seam.mid.kern };
                    seam.before_end = seam.mid;
                    seam.breakable = false;
                }
            }
            let extra = target - natural;
            if extra <= Sp::ZERO {
                continue;
            }
            if eligible.is_empty() {
                units[last].width += extra;
                continue;
            }
            let n = eligible.len() as i64;
            for (k, &u) in eligible.iter().enumerate() {
                let share = Sp(extra.0 / n + i64::from((k as i64) < extra.0 % n));
                seams[u].mid.kern += share;
                seams[u].before_end.kern += share;
            }
        }
    }

    /// 要素の境目で続く欧文の箱 `a`・`b` の、最後と最初の字の間のカーニング（同じフォント・大きさの本文の字が
    /// 続き、合字にならないときだけ）。要素の中の箱の間は、整形で入れてあるので 0。
    fn boundary_kern(&self, a: &Atom, b: &Atom) -> Sp {
        let text = |g: &Glyph| g.role == RunRole::Text && !g.rotated;
        let (Some(ga), Some(gb)) = (
            self.glyphs[a.unit.glyphs.start as usize..a.unit.glyphs.end as usize].last(),
            self.glyphs[b.unit.glyphs.start as usize..b.unit.glyphs.end as usize].first(),
        ) else {
            return Sp::ZERO;
        };
        if a.unit.inline == b.unit.inline
            || a.disc.is_some()
            || b.disc.is_some()
            || !a.right.is_western()
            || !b.left.is_western()
            || !text(ga)
            || !text(gb)
            || ga.face != gb.face
            || ga.size != gb.size
            || (ga.x_scale, ga.y_scale) != (gb.x_scale, gb.y_scale)
            || ga.block != gb.block
        {
            return Sp::ZERO;
        }
        let fonts = self.cx.fonts;
        let shape = |t: &str| fonts.shape(t, Flow::Horizontal, false, ga.face);
        let pair = shape(&format!("{}{}", a.last, b.first));
        if pair.len() != 2 {
            return Sp::ZERO;
        }
        let one = |c: char| fonts.advance(&shape(c.encode_utf8(&mut [0; 4])), ga.size);
        fonts.advance(&pair, ga.size) - one(a.last) - one(b.first)
    }

    /// 欧文間隔（cl-26）のグルー：欧文のフォントの空白の幅。第 1 段階で四分まで詰め、二分まで空ける。
    fn space_glue(&self, size: Sp) -> GlueSpec {
        let cx = self.cx;
        let natural = cx.fonts.advance(&cx.fonts.shape(" ", Flow::Horizontal, false, cx.fonts.latin_sel()), size);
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
        next: Option<&Atom>,
        glues: &mut Interner,
    ) -> Seam {
        let cx = self.cx;
        // 欧文の語の中の改行してよい位置：行の途中ではベタ。ハイフネーションの位置では、改行したら前の行の末尾に
        // ハイフンを足す。語の中のハイフンの後ろでは足さない。
        if a.break_after != WordBreak::None {
            let plain = a.break_after == WordBreak::Plain;
            let hyphen = if plain {
                Sp::ZERO
            } else {
                cx.fonts.advance(&cx.fonts.shape("-", Flow::Horizontal, false, cx.fonts.latin_sel()), cx.latin_size)
            };
            let zero = Gap { glue: 0, kern: Sp::ZERO };
            return Seam {
                mid: zero,
                before_end: zero,
                end: Gap { glue: 0, kern: hyphen },
                head: zero,
                breakable: true,
                hyphen: !plain,
                forced: false,
                tabs: 0,
                disc: None,
                fill: false,
            };
        }
        let method = cx.rules.reduction;
        let level = cx.rules.kinsoku;
        let same_group = a.group.is_some() && a.group == b.group;
        let (ra, lb) = (a.right, b.left);
        let mut spaces_mid = spacing(Side::Char(ra), Side::Char(lb), &cx).unwrap_or_default();
        // 欧文用の括弧の内側（`(` の後ろ、`)` の前）には、和欧間の空きを入れない（pTeX の \xspcode にならう）。
        // 内側の和文の括弧・句読点との間もベタ（全角の括弧どうしと同じ。JLReq 表3）。
        let wa = |c: Class| {
            matches!(
                c,
                Class::ITERATION
                    | Class::PROLONGED
                    | Class::SMALL_KANA
                    | Class::HIRAGANA
                    | Class::KATAKANA
                    | Class::IDEOGRAPHIC
                    | Class::SCRIPTED
                    | Class::RUBY_BASE
                    | Class::JUKUGO_RUBY_BASE
            )
        };
        let close_inner = |c: Class| wa(c) || matches!(c, Class::CLOSING | Class::FULL_STOP | Class::COMMA);
        let open_inner = |c: Class| wa(c) || c == Class::OPENING;
        // 空ける処理（行の調整で延ばす）もしない。
        let bracket_inner = matches!(b.first, ')' | ']' | '}') && lb.is_latin_letter() && close_inner(ra)
            || matches!(a.last, '(' | '[' | '{') && ra.is_latin_letter() && open_inner(lb);
        if bracket_inner {
            spaces_mid.clear();
        }
        // 「これは−5」：漢字・仮名の後ろの演算記号に連数字・欧文が続くときは、演算記号の前を四分にする
        // （JLReq §3.7.4 の注）。和欧間と同じく、段階 6 で八分まで詰める。
        if lb == Class::MATH_OPERATOR
            && matches!(ra, Class::HIRAGANA | Class::KATAKANA | Class::IDEOGRAPHIC)
            && next.is_some_and(|n| n.left == Class::GROUPED_NUMERAL || n.left.is_latin_letter())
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
            if !same_group
                && !bracket_inner
                && let Some(st) = jlreq::stretch(ra, lb, false)
            {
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
        // ルビの掛け（量はルビの配置で決めてある）。字間の空き（約物の二分・四分、和欧間）に先に掛け、
        // 残りを隣の字に掛ける。空きに掛けた分は空きから引く。行の調整で空きを詰めたら、掛けの量も詰めた
        // 後の空きまでに減る（JLReq §3.3.8。詰めても、ルビが隣の約物の字面に入り込まない）。
        let onto = if spaces == 0 && kern == Sp::ZERO { a.overhang.1 + b.overhang.0 } else { Sp::ZERO };
        let (mid, mid_fixed) = absorb(mid, onto);
        let (before_end, end_fixed) = absorb(before_end, onto);
        let ca = jlreq::Char { c: a.last, class: ra };
        let cb = jlreq::Char { c: b.first, class: lb };
        let space_char = jlreq::Char { c: ' ', class: Class::WESTERN_SPACE };
        let end_spaces = spacing(Side::Char(ra), Side::End, &cx);
        let head_spaces = spacing(Side::Head, Side::Char(lb), &cx);
        let breakable = kern == Sp::ZERO
            && if spaces > 0 {
                jlreq::can_break(space_char, cb, level)
            } else if same_group && a.unit.warichu.is_none() {
                a.group_breakable
            } else {
                jlreq::can_break(ca, cb, level) && (cx.rules.break_before_unit || !jlreq::before_unit(ra, lb))
            }
            && (end_spaces.is_some() || jlreq::allowed_by_level(ca, level))
            && (head_spaces.is_some() || jlreq::allowed_by_level(cb, level));
        let end = spaces_to_glue(&end_spaces.unwrap_or_default(), a.right_size, a.right_size);
        let head = spaces_to_glue(&head_spaces.unwrap_or_default(), b.left_size, b.left_size);
        Seam {
            mid: Gap { glue: glues.id(mid), kern: kern - mid_fixed },
            before_end: Gap { glue: glues.id(before_end), kern: kern - end_fixed },
            end: glues.gap(end),
            head: glues.gap(head),
            breakable,
            hyphen: false,
            forced: false,
            tabs: 0,
            disc: None,
            fill: false,
        }
    }
}

fn first_side(a: &Atom) -> Side {
    Side::Char(a.left)
}

fn last_side(a: &Atom) -> Side {
    Side::Char(a.right)
}

/// ルビを隣の字に掛けてよい量（JLReq §3.3.8）。隣の字との間の空き（約物の二分・四分）に掛ける分を含む。
/// `before` は、隣の字がルビの前にあるか。
fn allowance(neighbor: Class, c: char, rules: &Rules, rs: Sp, before: bool) -> Sp {
    let katakana = neighbor == Class::KATAKANA || (neighbor == Class::SMALL_KANA && is_katakana(c));
    let letters = |kana: Sp| match rules.ruby.overhang {
        RubyOverhang::Jlreq => kana,
        RubyOverhang::Half => rs.half(),
        _ => Sp::ZERO,
    };
    match neighbor {
        _ if katakana && !rules.ruby.overhang_katakana => Sp::ZERO,
        Class::HIRAGANA | Class::KATAKANA | Class::PROLONGED | Class::SMALL_KANA => letters(rs),
        Class::IDEOGRAPHIC => letters(Sp::ZERO),
        // 前の始め括弧類の字面（後ろの始め括弧類の前の二分は、どの設定でも全角まで）。
        Class::OPENING if before => match rules.ruby.opening_bracket {
            BracketOverhang::Full => rs,
            BracketOverhang::Half => rs.half(),
            _ => Sp::ZERO,
        },
        // 中点類：前後の四分と、字面の半分（ルビの字の半分）。
        Class::INSEPARABLE | Class::MIDDLE_DOT | Class::IDEOGRAPHIC_SPACE => rs,
        // 前の始め括弧・後ろの終わり括弧類は字面に、後ろの始め括弧・前の終わり括弧類はその二分の空きに。
        Class::OPENING | Class::CLOSING | Class::FULL_STOP | Class::COMMA => rs,
        Class::WESTERN | Class::QUANTITY | Class::UNIT | Class::GROUPED_NUMERAL => rs.half(),
        _ => Sp::ZERO,
    }
}

/// 英語の語のハイフネーションの位置（語の中のバイトの位置）。語の前後の英字でない部分は除いて調べる。
/// 英字が ASCII でない語は分けない。
/// URL の中の改行してよい位置（バイトの位置。そこより前が前の行に残る）：[`crate::TextRole::Url`] の規則。
fn url_breaks(word: &str) -> Vec<usize> {
    let chars: Vec<(usize, char)> = word.char_indices().collect();
    let mut out = Vec::new();
    for (k, &(i, c)) in chars.iter().enumerate() {
        let prev = k.checked_sub(1).map(|j| chars[j].1);
        let next = chars.get(k + 1).map(|&(_, c)| c);
        let after = i + c.len_utf8();
        match c {
            // コロンの後ろ（`https://` は `//` の後ろで分ける）。
            ':' if next != Some('/') => out.push(after),
            '/' if prev == Some('/') => out.push(after),
            '/' if next == Some('/') => {}
            '/' | '~' | '.' | ',' | '-' | '_' | '?' | '#' | '%' => out.push(i),
            '=' | '&' => out.extend([i, after]),
            _ => {}
        }
    }
    out.retain(|&b| b > 0 && b < word.len());
    out.sort_unstable();
    out.dedup();
    out
}

fn hyphenation_points(word: &str) -> Vec<usize> {
    use hyphenation::{Hyphenator, Language, Load, Standard};
    static DICT: std::sync::LazyLock<Option<Standard>> =
        std::sync::LazyLock::new(|| Standard::from_embedded(Language::EnglishUS).ok());
    let Some(dict) = DICT.as_ref() else { return Vec::new() };
    let start = word.find(|c: char| c.is_alphabetic()).unwrap_or(word.len());
    let end = word.char_indices().rfind(|(_, c)| c.is_alphabetic()).map_or(start, |(i, c)| i + c.len_utf8());
    let core = &word[start..end];
    if core.is_empty() || !core.chars().all(|c| c.is_ascii_alphabetic()) {
        return Vec::new();
    }
    let lower = core.to_ascii_lowercase();
    dict.hyphenate(&lower).breaks.iter().map(|b| start + b).collect()
}

/// 漢字（CJK 統合漢字と拡張、互換漢字。「々」を除く）。
fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3FFFF}')
}

/// 欧文の語の中の、箱の後ろの改行してよい位置の種類。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WordBreak {
    None,
    /// ハイフネーションの位置（改行したら行末にハイフンを足す）。
    Hyphen,
    /// 語の中のハイフンの後ろ（何も足さない）。
    Plain,
}

/// 平仮名・片仮名の類（前後のルビの掛けがつながらないように、前から掛かった量を後ろの掛けから引く字）。
fn is_kana(c: Class) -> bool {
    matches!(c, Class::HIRAGANA | Class::KATAKANA | Class::PROLONGED | Class::SMALL_KANA)
}

fn is_katakana(c: char) -> bool {
    matches!(c, '\u{30A0}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' | '\u{FF66}'..='\u{FF9F}')
}

/// 空き `g` に、ルビの掛け `onto` のうち空きに収まる分を掛ける。戻り値は（掛けた後の空き、空きに収まらず
/// 隣の字に掛ける量）。掛けた後の空きは、詰めても 0 未満にならない（後の段階の詰めの量から減らす）。
fn absorb(mut g: GlueSpec, onto: Sp) -> (GlueSpec, Sp) {
    let d = onto.min(g.natural).max(Sp::ZERO);
    g.natural -= d;
    let mut room = g.natural;
    for sh in &mut g.shrink {
        *sh = (*sh).min(room);
        room -= *sh;
    }
    (g, onto - d)
}

/// 表1・表3 から、二つの位置の間の空き（と詰める量）を作る。
fn spacing_glue(a: Side, b: Side, cx: &Ctx<'_>, a_size: Sp, b_size: Sp) -> GlueSpec {
    spaces_to_glue(&spacing(a, b, cx).unwrap_or_default(), a_size, b_size)
}

/// 表1・表3 の空き。見出しの中では、始め括弧類の前と、終わり括弧類・読点類の後ろの空きを
/// [`Ctx::heading_punctuation`] の量までにする（JLReq §4.1.2）。
fn spacing(a: Side, b: Side, cx: &Ctx<'_>) -> Option<Vec<jlreq::Space>> {
    let mut spaces = jlreq::spacing(a, b, cx.rules.reduction)?;
    let cap = match cx.heading_punctuation {
        crate::HeadingPunctuation::Normal => return Some(spaces),
        crate::HeadingPunctuation::Quarter => 2,
        crate::HeadingPunctuation::Solid => 0,
    };
    let after_a = matches!(a, Side::Char(Class::CLOSING | Class::COMMA));
    let before_b = matches!(b, Side::Char(Class::OPENING));
    for sp in &mut spaces {
        if (sp.basis == Basis::Before && after_a) || (sp.basis == Basis::After && before_b) {
            sp.amount = sp.amount.min(cap);
            if let Some(sh) = &mut sp.shrink {
                sh.min = sh.min.min(sp.amount);
            }
        }
    }
    Some(spaces)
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

    /// 空きを半分にする（伸び縮みの量も）。
    fn halve(&mut self, gap: Gap) -> Gap {
        let mut g = self.list[gap.glue as usize];
        g.natural = g.natural.half();
        for v in g.shrink.iter_mut().chain(g.stretch.iter_mut()) {
            *v = v.half();
        }
        g.stretch_weight = g.stretch_weight.half();
        Gap { glue: self.id(g), kern: gap.kern.half() }
    }
}

/// 熟語の中で改行した熟語ルビを、行ごとに組み直す（行の確定の後に呼ぶ）。`units` は行の箱の範囲、
/// `positions` はその行頭からの位置。戻り値は字形ごとの行の方向のずれ（箱の中の字形の位置に足す）。
pub(crate) fn split_shifts(para: &Para, units: std::ops::RangeInclusive<usize>, positions: &[Sp]) -> Vec<(u32, Sp)> {
    let (start, last) = (*units.start(), *units.end());
    let mut out = Vec::new();
    let mut seen = None;
    for u in units {
        let Some(id) = para.units[u].split else { continue };
        if seen == Some(id) {
            continue;
        }
        seen = Some(id);
        let sp = &para.splits[id as usize];
        let a = sp.first.max(start) - sp.first;
        let b = (sp.first + sp.n).min(last + 1) - sp.first;
        let (head, tail) = if sp.edges { (sp.first + a == start, sp.first + b - 1 == last) } else { (a > 0, b < sp.n) };
        let Some(part) = sp.parts.iter().find(|p| (p.a, p.b, p.head, p.tail) == (a, b, head, tail)) else { continue };
        let origin = positions[sp.first + a - start] + part.start;
        let first_glyph = para.units[sp.first + a].glyphs.start;
        for k in a..b {
            let unit = &para.units[sp.first + k];
            let pos = positions[sp.first + k - start];
            for gi in unit.glyphs.clone() {
                let target = origin + part.pens[(gi - first_glyph) as usize];
                let current = pos + sp.full[(gi - sp.glyph_start) as usize];
                out.push((gi, target - current));
            }
        }
    }
    out
}

/// 割注の字の、行の中での置き場所（行の確定の後に呼ぶ）。
///
/// 行 `start..=last`（`positions` はその行頭からの位置）の中の割注の部分ごとに、字を二行に分け
/// （[`WarichuGroup::rows`]）、一行目（横組は上、縦組は右）と二行目に置く。二行は部分の始まりから並べ、
/// 行の調整で部分の幅が変わったら、同じ比で字間を伸び縮みさせる（二行目は一行目より短いまま）。戻り値は
/// 字形ごとの（行の方向のずれ、行送りの方向のずれ）で、箱の中の字形の位置に足す。
pub(crate) fn warichu_layout(
    para: &Para,
    start: usize,
    last: usize,
    positions: &[Sp],
    direction: Direction,
    ja_size: Sp,
) -> Vec<(u32, (Sp, Sp))> {
    let half = Sp(ja_size.0 / 4); // 割注の字の大きさ（本文の半分）の半分
    let mut out = Vec::new();
    for (id, a, b) in para.warichu_segments(start, last) {
        let g = &para.warichu[id];
        let (k, r1, r2) = g.rows(a, b);
        let natural = r1.max(r2);
        let first = g.first + a;
        let end_unit = g.first + b - 1;
        let from = positions[first - start];
        let to =
            positions[end_unit - start] + para.units[end_unit].width + para.warichu_extra(id, a, b, end_unit == last);
        let span = to - from;
        let scaled = |v: Sp| {
            if natural.0 == 0 { v } else { Sp((i128::from(v.0) * i128::from(span.0) / i128::from(natural.0)) as i64) }
        };
        let mut pen = Sp::ZERO;
        for i in a..b {
            if i == k {
                pen = g.head[k - 1];
            }
            let row = usize::from(i >= k);
            let block = match (row, direction) {
                (0, Direction::Yoko) | (1, Direction::Tate) => -half,
                _ => half,
            };
            let u = g.first + i;
            let shift = from + scaled(pen) - positions[u - start];
            for gi in para.units[u].glyphs.clone() {
                out.push((gi, (shift, block)));
            }
            pen += g.adv[i] + g.mid.get(i).copied().unwrap_or_default();
        }
    }
    out
}

/// 字形ごとの文字列の範囲を決める（[`Para::glyph_text`]）。同じ元の文字列の字形をクラスタの順に並べ、クラスタの
/// 範囲を、次のクラスタの始まりまでとする（最初のクラスタは元の文字列の始まりから。前に付けた区切りを含む）。
/// 同じクラスタの字形は、字形の順で最初のものだけが文字列を持つ。
fn glyph_texts(sources: &[(u32, u32)], glyphs: &[Glyph]) -> Vec<(u32, u32)> {
    let mut order: Vec<u32> = (0..glyphs.len() as u32).collect();
    order.sort_unstable_by_key(|&i| {
        let g = &glyphs[i as usize];
        (g.src, g.cluster, i)
    });
    let mut ranges = vec![(0, 0); glyphs.len()];
    let mut k = 0;
    while k < order.len() {
        let g = &glyphs[order[k] as usize];
        let same = order[k..].iter().take_while(|&&i| {
            let h = &glyphs[i as usize];
            (h.src, h.cluster) == (g.src, g.cluster)
        });
        let n = same.count();
        let (src_start, src_end) = sources[g.src as usize];
        let first_of_src = k == 0 || glyphs[order[k - 1] as usize].src != g.src;
        let start = if first_of_src { src_start } else { g.cluster };
        let end =
            order.get(k + n).map(|&i| &glyphs[i as usize]).filter(|h| h.src == g.src).map_or(src_end, |h| h.cluster);
        ranges[order[k] as usize] = (start, end);
        for &i in &order[k + 1..k + n] {
            ranges[i as usize] = (g.cluster, g.cluster);
        }
        k += n;
    }
    ranges
}

/// 合印の文字列を、縦組で縦中横にする部分（ASCII の字の並び）とそれ以外に分ける。横組では全体を一つにする。
fn mark_runs(label: &str, direction: Direction) -> impl Iterator<Item = (&str, bool)> {
    let mut rest = label;
    std::iter::from_fn(move || {
        let c = rest.chars().next()?;
        let tcy = direction == Direction::Tate && c.is_ascii();
        let n = match direction {
            Direction::Yoko => rest.len(),
            Direction::Tate => rest.find(|d: char| d.is_ascii() != tcy).unwrap_or(rest.len()),
        };
        let (run, tail) = rest.split_at(n);
        rest = tail;
        Some((run, tcy))
    })
}
