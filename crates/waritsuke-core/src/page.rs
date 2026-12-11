//! ページ：版面の寸法と段組（JLReq §2.2.4）、ページの左右とノンブル（§2.6）、行送り方向に積む要素のページと段
//! への割り付け（§4.5、§4.1.4、§4.1.11）。
//!
//! 版面の中の位置は、版面の行送り方向の始まり（縦組は右端、横組は上端）からの距離で表す。基本版面の行の位置
//! （行の枠）は、`k` 行目の字の外側の始まりが `k × 行送り` の位置。段組では、どの段も同じ行の位置を使い、段は
//! 行の方向に並ぶ（横組は左から右、縦組は上から下）。

use crate::display::{Folio, PagePlace, PageSide, Rect, Region};
use crate::doc::{NoteKind, PageBreak};
use crate::length::Sp;
use crate::settings::{
    Binding, Columns, Direction, LineSpacing, PageMode, Pagination, ParallelArea, Settings, SidenoteSide,
};

/// ページなしのモードの、一つの区画（ブロック一つ）の行数の上限。ブロックはこれを超えない前提で、超えたら
/// 区画を分ける。
const UNPAGED_SECTION_LINES: usize = 1 << 20;

/// 版面の寸法と、ページ・行の置き場所。
pub(crate) struct Geometry<'a> {
    direction: Direction,
    /// 本文の行長（一段の。並列注の領域を版面の中に取るなら、その分を引いたもの）。
    measure: Sp,
    /// 基本版面の字詰め方向の大きさ（すべての段と段間）。
    full_span: Sp,
    /// 並列注の領域（JLReq §4.2.7）。
    parallel: Parallel,
    /// 段数（1 以上）と段間。
    columns: usize,
    column_gap: Sp,
    /// 横組の段組で、帯の各段の行数をそろえるか。
    balance: bool,
    /// 基本版面の行送り。
    pitch: Sp,
    /// 基本版面の和文の字の大きさ。
    ja_size: Sp,
    /// 一ページ（ページなしのモードでは一区画）の行数。
    lines_per_page: usize,
    paged: Option<Paged<'a>>,
    /// ページなしのモードの、区画ごとの使った長さ（版面の始まりから最後の要素の終わりまで）。割り付けの後に
    /// [`Geometry::set_sections`] で決める。縦組の区画の幅（行の位置の基準になる右端）に使う。
    sections: std::cell::OnceCell<Vec<Sp>>,
}

/// 並列注の領域：文書にある種類ごとの、領域の行の方向の長さと、本文との空き・取る場所・横組の傍注の側。
struct Parallel {
    areas: Vec<(NoteKind, Sp)>,
    gap: Sp,
    area: ParallelArea,
    side: SidenoteSide,
}

/// ページありのモードの紙と版面の位置。
struct Paged<'a> {
    width: Sp,
    height: Sp,
    head: Sp,
    gutter: Sp,
    pagination: &'a Pagination,
}

/// 版面の行送り方向に積む要素（本文の行、空き行、見出しの行取りの領域など）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Piece {
    /// 行送り方向の大きさ（字の外側から外側まで）。
    pub extent: Sp,
    /// 前の要素との間に取る最小の空き。
    pub gap: Sp,
    /// 基本版面の行の位置に揃えるか（本文の行・空き行・見出し）。揃えない要素（別行の引用の行など）の
    /// 後ろに揃える要素が来ると、その間で行送り方向の半端を調整する（§4.5.3）。
    pub on_grid: bool,
    /// 後ろに本文の行が一行も入らないなら、次のページへ送る（別行見出し、§4.1.7）。
    pub keep_with_body: bool,
    /// この要素から新しいページ・段を始める（§4.1.4）。
    pub break_before: Option<PageBreak>,
    /// 続けて書いた改段の数（`break_before` が改段のとき。1 以上）。二つ目からは段を一つずつ空ける。
    pub column_breaks: u32,
    /// 段抜き：すべての段にわたって置く（§4.1.11）。1 段組では意味がない。
    pub span: bool,
    /// 入っても次の段（最後の段なら次のページ）から置く。文書全体最適化が選ぶ（段抜きの要素には効かない）。
    pub push: bool,
    /// 浮動体（[`crate::Float`]）なら、その置き方。`None` は流れの中に置く。
    pub float: Option<FloatSpec>,
    /// その場に置く図版（ブロックの外部オブジェクト）。図版の前後の行を数えるのに使う（[`crate::Rules::figure_lines`]）。
    pub figure: bool,
    /// この要素の前で、置き待ちの浮動体をすべて置く（[`crate::Block::FloatBarrier`]）。
    pub flush_floats: bool,
    /// 参照の費用（[`crate::Reference`]）の参照先（名前の付いた外部オブジェクト）なら、参照先の番号
    /// （[`FlowCtx::refs`] の [`RefSpec::target`]）。
    pub target: Option<u16>,
    /// 分割禁止のまとまり（[`crate::Block::KeepStart`]）の最初の要素なら、まとまり全体の行送り方向の大きさ（段の
    /// 始まりに置いたとき）。今の段に入らなければ次の段から置く。0 はまとまりの始まりでない。
    pub keep: Sp,
    /// 行長を決め直せる本文の行（文書全体最適化の対象の段落の行）。決め直せない要素は、回り込む浮動体の占める行を
    /// 飛ばして置く。
    pub adjustable: bool,
    /// 分けた表の後ろの部分なら、段の先頭に置いたときに繰り返すヘッダー行の大きさ（0 は繰り返さない）。
    pub head: Sp,
    /// ヘッダー行を、偶数ページの最初の段の先頭に置いたときだけ繰り返す（縦組の本、JLReq §4.4.6）。
    pub head_verso: bool,
    /// 分けた表の後ろの部分なら、段の先頭に置いてヘッダー行を繰り返さないときに増える大きさ（先頭の罫を表の前の罫に
    /// 替えて太くなる分）。
    pub split_top: Sp,
    /// 囲みの中の要素の、開いている囲みの罫と空きの合計。段の先頭に置いたら前に、段の末尾に置いたら後ろに、
    /// この分を取る（分かれた囲みを閉じる辺の分）。
    pub frame_inset: Sp,
}

/// 浮動体の要素の置き方。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FloatSpec {
    pub area: crate::FloatArea,
    pub wrap: Option<crate::WrapSide>,
    /// 参照の位置の見開きから何見開き後まで置いてよいか（[`crate::Float::window`]）。
    pub window: u8,
    /// 回り込むとき、行から削る長さ（浮動体の字詰め方向の長さと、本文との空き）。
    pub cut: Sp,
}

impl FloatSpec {
    /// 本文を回り込ませる浮動体か（横組で寄せる側の指定があるもの、縦組の天地）。
    pub fn wraps(&self, direction: Direction) -> bool {
        !matches!(self.area, crate::FloatArea::Page | crate::FloatArea::Spread | crate::FloatArea::Here)
            && (self.wrap.is_some() || direction == Direction::Tate)
    }
}

/// 回り込む浮動体が今の段に占める行の位置（`first..end`）と、その行の行頭・行末から削る長さ。`blocked` なら、
/// 残る行長が短すぎるので、その行には本文を置かない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Wrap {
    first: usize,
    end: usize,
    indent: Sp,
    reduce: Sp,
    blocked: bool,
}

/// 要素を置いた場所：ページと段の番号（0 始まり。段抜きの要素は段 0）と、版面の始まりから要素の始まりまでの距離。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Placed {
    pub page: usize,
    pub column: usize,
    pub start: Sp,
}

/// 脚注の領域（横組の脚注、JLReq §4.2.5）：要素ごとの脚注と、領域の大きさを決める値。
///
/// 領域は段の末尾に接し、本文との間に基本版面の行間以上を空け、区切りの罫、罫と最初の行の間の空き、脚注の行を
/// この順に置く。行送り方向の半端は本文と罫の間に取る。
pub(crate) struct Footnotes<'a> {
    /// 要素ごとの、合印のある脚注の番号（[`Footnotes::lines`] の添え字）。
    pub of_piece: &'a [Vec<usize>],
    /// 脚注ごとの行数と、最後の段落を最も追い込んで組んだときの行数（それより少なければ）。次の段へ回る行が
    /// 脚注の最後の一行だけになるとき、追い込んだ組み方に替えて回さない（できなければ、前の行も一緒に回す）。
    pub lines: &'a [usize],
    pub tight_lines: &'a [Option<usize>],
    /// 脚注の一行の大きさ（注の字の大きさ）と、行の間（脚注の間も同じ）。
    pub extent: Sp,
    pub leading: Sp,
    /// 罫の太さと、罫と最初の行の間の空き。
    pub rule: Sp,
    pub rule_gap: Sp,
    /// 見開きごとに置くか（縦組の傍注、§4.2.6）。置くのは見開きの奇数ページ（表）の最後の段だけで、ほかの段・
    /// ページの注はそこまで回す。改ページの直前では、奇数・偶数に関わらずその段の本文の後ろに置き、空きは注の
    /// 後ろに残す（入りきらなければ次のページの先頭から置く）。
    pub spread: bool,
}

/// 脚注の一行を置いた場所（脚注の番号と、その中の行の番号）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FootLine {
    pub note: usize,
    pub line: usize,
    pub at: Placed,
}

/// ページの割り付けの結果。
pub(crate) struct Paginated {
    /// 要素ごとの場所（要素の並びの番号の順）。
    pub placed: Vec<Placed>,
    pub foot_lines: Vec<FootLine>,
    /// 脚注の区切りの罫の場所（罫の始まり）。
    pub foot_rules: Vec<Placed>,
    /// 脚注ごとの、追い込んだ組み方（[`Footnotes::tight_lines`]）に替えたかどうか。替えた脚注の
    /// [`FootLine::line`] は、その組み方の行の番号。
    pub tightened: Vec<bool>,
}

impl<'a> Geometry<'a> {
    /// `parallel` は、文書にある並列注の種類（その領域を取る）。
    pub fn new(s: &'a Settings, latin_ex: Sp, parallel: &[NoteKind]) -> Geometry<'a> {
        let ja_size = s.ja_font_size();
        let resolve = |l| crate::para::resolve_length(l, ja_size, s.font_size, latin_ex);
        let pitch = match s.page.line_spacing {
            LineSpacing::Pitch(l) => resolve(l),
            LineSpacing::Leading(l) => ja_size + resolve(l),
        };
        let measure = Sp(ja_size.0 * i64::from(s.page.chars_per_line));
        let (lines_per_page, columns, paged) = match &s.page.mode {
            PageMode::Paged { paper, lines_per_page, head, gutter, pagination, columns } => (
                (*lines_per_page as usize).max(1),
                *columns,
                Some(Paged { width: paper.width, height: paper.height, head: *head, gutter: *gutter, pagination }),
            ),
            PageMode::Unpaged => (UNPAGED_SECTION_LINES, Columns::default(), None),
        };
        let n = (columns.count as i64).max(1);
        let column_gap = resolve(columns.gap);
        let full_span = Sp(measure.0 * n + column_gap.0 * (n - 1));
        let p = &s.notes.parallel;
        let areas: Vec<(NoteKind, Sp)> =
            parallel.iter().map(|&k| (k, Sp(ja_size.scale(s.notes.style(k).size).0 * i64::from(p.chars)))).collect();
        let gap = resolve(p.gap);
        // 版面の中に取るなら、本文の行長（すべての段の分）から領域と空きを引く。
        let measure = match p.area {
            ParallelArea::TextBlock => {
                let taken: Sp = areas.iter().map(|&(_, l)| l + gap).sum();
                Sp((full_span - taken - Sp(column_gap.0 * (n - 1))).0 / n)
            }
            ParallelArea::Margin => measure,
        };
        Geometry {
            direction: s.direction,
            measure,
            full_span,
            parallel: Parallel { areas, gap, area: p.area, side: p.side },
            columns: (columns.count as usize).max(1),
            column_gap,
            balance: columns.balance,
            pitch,
            ja_size,
            lines_per_page,
            paged,
            sections: std::cell::OnceCell::new(),
        }
    }

    /// ページなしのモードの、区画ごとの使った長さを決める（割り付けの後、表示リストを作る前に一度だけ）。
    pub fn set_sections(&self, used: Vec<Sp>) {
        assert!(self.sections.set(used).is_ok(), "区画の長さは一度だけ決める");
    }

    /// ページなしのモードで、区画が本当にある範囲の終わり（使った長さと行間の半分）。ページありのモードでは版面の
    /// 終わり。
    pub fn extent_of(&self, page_no: usize) -> Sp {
        match &self.paged {
            Some(_) => self.capacity(),
            None => self.sections.get().and_then(|s| s.get(page_no)).copied().unwrap_or_default(),
        }
    }

    /// 一段の行長。
    pub fn measure(&self) -> Sp {
        self.measure
    }

    /// 段数。
    pub fn columns(&self) -> usize {
        self.columns
    }

    /// 段抜きの行長（すべての段と段間）。
    pub fn span_measure(&self) -> Sp {
        let n = self.columns as i64;
        Sp(self.measure.0 * n + self.column_gap.0 * (n - 1))
    }

    /// 基本版面の行間（行送りから字の大きさを引いたもの）。
    pub fn leading(&self) -> Sp {
        self.pitch - self.ja_size
    }

    /// 基本版面の `n` 行分の行送り方向の大きさ（行取りの領域）。
    pub fn block_extent(&self, n: usize) -> Sp {
        Sp(self.pitch.0 * (n.max(1) as i64 - 1)) + self.ja_size
    }

    /// 行送り方向の長さ `extent` が収まる最小の行取りの行数（[`Self::block_extent`] の逆。1 以上）。
    pub fn lines_for(&self, extent: Sp) -> usize {
        let rest = (extent - self.ja_size).0.max(0);
        let pitch = self.pitch.0.max(1);
        1 + ((rest + pitch - 1) / pitch) as usize
    }

    /// 版面の行数（ページなしのモードでは区画の行数）。
    pub fn lines_per_page(&self) -> usize {
        self.lines_per_page
    }

    /// 版面（ページなしのモードでは区画）の行送り方向の大きさ。
    pub fn capacity(&self) -> Sp {
        self.block_extent(self.lines_per_page)
    }

    /// ページに組むか（ページなしのモードでないか）。
    pub fn is_paged(&self) -> bool {
        self.paged.is_some()
    }

    /// 版面がページに収まらなければ、その旨。
    pub fn check(&self) -> Option<crate::Message> {
        let p = self.paged.as_ref()?;
        let block = self.capacity();
        let (need_w, need_h) = match self.direction {
            Direction::Yoko => (p.gutter + self.full_span, p.head + block),
            Direction::Tate => (p.gutter + block, p.head + self.full_span),
        };
        (need_w > p.width || need_h > p.height).then_some(crate::Message::TextBlockTooLarge)
    }

    /// ページ `page_no`（0 始まり）の本の中の位置。ページなしのモードでは `None`。
    pub fn place(&self, page_no: usize) -> Option<PagePlace> {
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
    pub fn folio(&self, page_no: usize) -> Option<Folio> {
        let n = self.paged.as_ref()?.pagination.folio;
        Some(Folio { number: n.number(page_no)?, style: n.style })
    }

    /// ページありのモードの紙の大きさと、ページの左右とノンブルの決め方。
    pub fn paper(&self) -> Option<(Sp, Sp, &'a Pagination)> {
        self.paged.as_ref().map(|p| (p.width, p.height, p.pagination))
    }

    /// 基本版面の和文の字の大きさ。
    pub fn ja_size(&self) -> Sp {
        self.ja_size
    }

    /// ページ `page_no` の版面の矩形（ページの座標）。版面はノドから測る：左ページはノドが右、右ページは
    /// ノドが左。ページなしのモードでは `None`。
    pub fn text_block(&self, page_no: usize) -> Option<Rect> {
        let p = self.paged.as_ref()?;
        let left = self.place(page_no).is_some_and(|p| p.side == PageSide::Left);
        let (w, h) = match self.direction {
            Direction::Yoko => (self.full_span, self.capacity()),
            Direction::Tate => (self.capacity(), self.full_span),
        };
        let x = if left { p.width - p.gutter - w } else { p.gutter };
        Some(Rect { x, y: p.head, width: w, height: h })
    }

    /// 見開きの左右の版面とノドを合わせた矩形（左ページの座標）。
    pub fn spread_block(&self) -> Option<Rect> {
        let block = self.text_block(0)?;
        let paper = self.paged.as_ref()?;
        let width = Sp(2 * (block.width + paper.gutter).0);
        Some(Rect { x: paper.width - paper.gutter - block.width, width, ..block })
    }

    /// ページ `page_no` の領域（[`Region`]）：紙（ページありのモード）、版面、段。
    pub fn regions(&self, page_no: usize) -> Vec<(Region, Rect)> {
        let mut out = Vec::new();
        if let Some(p) = &self.paged {
            out.push((Region::Paper, Rect { x: Sp::ZERO, y: Sp::ZERO, width: p.width, height: p.height }));
        }
        let capacity = self.block_extent(self.lines_per_page);
        if let Some(b) = self.text_block(page_no) {
            out.push((Region::TextBlock, b));
        } else {
            out.push((
                Region::TextBlock,
                self.area(page_no, 0, Sp::ZERO, capacity, -self.body_offset(page_no), self.full_span),
            ));
        }
        for c in 0..self.columns {
            out.push((Region::Column(c as u32), self.area(page_no, c, Sp::ZERO, capacity, Sp::ZERO, self.measure)));
        }
        for &(kind, len) in &self.parallel.areas {
            let (a, b) = self.origin_at(page_no, self.parallel_offset(kind, page_no), Sp::ZERO);
            let rect = match self.direction {
                Direction::Yoko => Rect { x: a, y: b, width: len, height: capacity },
                Direction::Tate => Rect { x: b - capacity, y: a, width: capacity, height: len },
            };
            out.push((Region::Parallel(kind), rect));
        }
        out
    }

    /// ページ `page_no` の段 `column` の、版面の始まりから `start` で行送り方向に `extent`、段の行頭から `inline`
    /// で行の方向に `length` の矩形（ページの座標）。
    pub fn area(&self, page_no: usize, column: usize, start: Sp, extent: Sp, inline: Sp, length: Sp) -> Rect {
        let (a, b) = self.line_origin(page_no, column, start);
        let a = a + inline;
        match self.direction {
            Direction::Yoko => Rect { x: a, y: b, width: length, height: extent },
            Direction::Tate => Rect { x: b - extent, y: a, width: extent, height: length },
        }
    }

    /// 分けた表の後ろの部分 `piece` を、ページ `page_no` の段 `column` の先頭に置いたとき、ヘッダー行を繰り返すか
    /// （[`Piece::head_verso`] なら、偶数ページの最初の段だけ）。
    pub fn repeats_head(&self, piece: &Piece, page_no: usize, column: usize) -> bool {
        piece.head > Sp::ZERO
            && (!piece.head_verso || (column == 0 && self.place(page_no).is_none_or(|p| !p.is_recto())))
    }

    /// ページ `page_no` の段 `column` で、版面の始まりから `center` の位置に中心線のある行の、行頭の行の方向の
    /// 位置と、中心線の位置（ページの座標）。段抜きの行は段 0。
    pub fn line_origin(&self, page_no: usize, column: usize, center: Sp) -> (Sp, Sp) {
        let offset = Sp((self.measure.0 + self.column_gap.0) * column as i64) + self.body_offset(page_no);
        self.origin_at(page_no, offset, center)
    }

    /// 並列注の領域の行の、行頭と中心線の位置（[`Geometry::line_origin`] と同じ形）。
    pub fn parallel_origin(&self, kind: NoteKind, page_no: usize, center: Sp) -> (Sp, Sp) {
        self.origin_at(page_no, self.parallel_offset(kind, page_no), center)
    }

    /// 並列注の領域の行頭の、版面の行頭からの距離。
    fn parallel_offset(&self, kind: NoteKind, page_no: usize) -> Sp {
        let p = &self.parallel;
        let len = p.areas.iter().find(|a| a.0 == kind).map_or(Sp::ZERO, |a| a.1);
        match (self.at_line_start(kind, page_no), p.area) {
            (true, ParallelArea::TextBlock) => Sp::ZERO,
            (true, ParallelArea::Margin) => -(len + p.gap),
            (false, ParallelArea::TextBlock) => self.full_span - len,
            (false, ParallelArea::Margin) => self.full_span + p.gap,
        }
    }

    /// 並列注の領域が、ページ `page_no` の行頭の側（縦組の天、横組の左）にあるか。
    fn at_line_start(&self, kind: NoteKind, page_no: usize) -> bool {
        match (self.direction, kind) {
            (Direction::Tate, k) => k == NoteKind::Headnote,
            (Direction::Yoko, _) => {
                self.parallel.side == SidenoteSide::ForeEdge
                    && self.place(page_no).is_some_and(|p| p.side == PageSide::Left)
            }
        }
    }

    /// 本文の行頭の、版面の行頭からの距離：版面の中の行頭の側の並列注の領域と空き。
    fn body_offset(&self, page_no: usize) -> Sp {
        let p = &self.parallel;
        if p.area == ParallelArea::Margin {
            return Sp::ZERO;
        }
        p.areas.iter().filter(|a| self.at_line_start(a.0, page_no)).map(|&(_, l)| l + p.gap).sum()
    }

    /// 版面の行頭から `offset` の位置で始まる行の、行頭と中心線の位置。
    fn origin_at(&self, page_no: usize, offset: Sp, center: Sp) -> (Sp, Sp) {
        match (self.text_block(page_no), self.direction) {
            (Some(b), Direction::Yoko) => (b.x + offset, b.y + center),
            (Some(b), Direction::Tate) => (b.y + offset, b.x + b.width - center),
            // ページなしのモード：区画の端に行間の半分を空ける。
            (None, Direction::Yoko) => (Sp::ZERO, self.leading().half() + center),
            (None, Direction::Tate) => {
                (Sp::ZERO, self.page_size(self.extent_of(page_no)).0 - self.leading().half() - center)
            }
        }
    }

    /// ページ（区画）の大きさ。`used` は版面の始まりから最後の要素の終わりまで。
    pub fn page_size(&self, used: Sp) -> (Sp, Sp) {
        match (&self.paged, self.direction) {
            (Some(p), _) => (p.width, p.height),
            (None, Direction::Yoko) => (self.measure, used + self.leading()),
            (None, Direction::Tate) => (used + self.leading(), self.measure),
        }
    }

    /// 回り込む浮動体の置き方：（段の最初の行から占めるか（偽なら最後の行まで）、行頭の側を削るか）。`top` は、
    /// 横組で天に置くか（縦組では使わない：縦組の天地は `spec.area`、どの行かは寄せる側で決まる）。
    pub fn wrap_sides(&self, spec: &FloatSpec, page_no: usize, top: bool) -> (bool, bool) {
        use crate::WrapSide::{ForeEdge, Gutter, Left, Right};
        let right_page = self.place(page_no).is_none_or(|p| p.side == PageSide::Right);
        let right = match spec.wrap.unwrap_or(ForeEdge) {
            Right => true,
            Left => false,
            ForeEdge => right_page,
            Gutter => !right_page,
        };
        match self.direction {
            Direction::Yoko => (top, !right),
            // 縦組の行は右から並ぶ。天（行頭）に置くものは行頭を削る。
            Direction::Tate => (right, spec.area != crate::FloatArea::Bottom),
        }
    }

    /// ページ `page_no` が、改ページ `b` で始めてよいページか。
    fn parity_fits(&self, page_no: usize, b: PageBreak) -> bool {
        let recto = self.place(page_no).is_some_and(|p| p.is_recto());
        match b {
            PageBreak::Page | PageBreak::Column => true,
            PageBreak::Recto => recto,
            PageBreak::Verso => !recto,
        }
    }

    /// 要素を先頭から詰めてページと段に割り付ける（[`PageState`] を先頭から進める）。`keep_at_verso` は、偶数
    /// ページ（紙葉の裏）の最後の段の末尾では見出しを次へ送らない（縦組の別行見出し、§4.1.7）。
    pub fn paginate(&self, pieces: &[Piece], keep_at_verso: bool, foot: &Footnotes<'_>) -> Paginated {
        let cx = FlowCtx { g: self, foot, keep_at_verso, figure_lines: 0, refs: &[], dangling: 0 };
        let mut out = Paginated {
            placed: vec![Placed::default(); pieces.len()],
            foot_lines: Vec::new(),
            foot_rules: Vec::new(),
            tightened: vec![false; foot.lines.len()],
        };
        let mut state = PageState::default();
        for (n, piece) in pieces.iter().enumerate() {
            let notes = foot.of_piece.get(n).map_or(&[][..], Vec::as_slice);
            state.place(&cx, n, piece, notes, Follow::of(pieces, n), Some(&mut out));
        }
        state.finish(&cx, Some(&mut out));
        out
    }

    /// 前の要素の終わり `end` の後ろに `piece` を置く位置：`gap` を足し、行の位置に揃える要素は次の行の位置まで
    /// 送る。
    fn after(&self, end: Sp, piece: &Piece) -> Sp {
        let s = end + piece.gap;
        if piece.on_grid { Sp((s.0 + self.pitch.0 - 1).div_euclid(self.pitch.0.max(1)) * self.pitch.0) } else { s }
    }

    /// 要素の並びを段の始まりから続けて置いたときの、行送り方向の大きさ（浮動体は流れの外なので数えない）。
    pub fn run_extent(&self, pieces: &[Piece]) -> Sp {
        let mut end: Option<Sp> = None;
        for p in pieces.iter().filter(|p| p.float.is_none()) {
            let start = end.map_or(Sp::ZERO, |e| self.after(e, p));
            end = Some(start + p.extent);
        }
        end.unwrap_or(Sp::ZERO)
    }

    /// 本文の一行の要素。
    fn body_line(&self) -> Piece {
        Piece {
            extent: self.ja_size,
            gap: self.leading(),
            on_grid: true,
            keep_with_body: false,
            break_before: None,
            column_breaks: 0,
            span: false,
            push: false,
            float: None,
            figure: false,
            flush_floats: false,
            keep: Sp::ZERO,
            target: None,
            adjustable: false,
            head: Sp::ZERO,
            head_verso: false,
            split_top: Sp::ZERO,
            frame_inset: Sp::ZERO,
        }
    }
}

/// 要素をページと段に割り付ける途中の状態。
///
/// ページの中は、段抜きの要素で区切った帯の並び。帯の中では、各段が帯の始まり（`floor` の後ろ）から要素を積む。
/// - 前の要素の終わりに `gap` を足した位置に置く（[`Geometry::after`]）。
/// - 段に収まらなければ次の段へ、最後の段なら次のページへ（ページの先頭の要素は、収まらなくても置く）。その
///   とき、段の末尾にある揃えない要素の並び（前に揃える要素があるもの）を段の末尾に接するまで送る（§4.5.3）。
/// - `keep_with_body` の要素の後ろに本文の行が入らなければ、次の段へ送る（§4.1.7）。この送りで空いた段の末尾は
///   空けておく。
/// - `break_before` の要素は新しいページ・段の先頭に置き、改丁・偶数ページ起こしでは偶奇が合うまで白ページを
///   入れる（ページなしのモードでは無視する）。直前のページの末尾は空けておき、横組の段組では各段の行数を
///   揃える（§4.1.5。半端は最後の段を空ける）。
/// - 段抜きの要素の前では、帯の要素を各段の行数を揃えて折り返し、その後ろに置く（§4.1.11）。後ろに本文の行が
///   入らなければ次のページの先頭に置き、前のページは改ページの直前のページと同じに扱う。
/// - 脚注（§4.2.5）：合印のある行を置くとき、その脚注の行を段の脚注の領域に足し、本文に使える長さを減らす。
///   行と脚注の全部が入らなくても、行と脚注の最初の行が入るなら行を置き、入るだけの脚注の行を置いて、残りを
///   次の段（最後の段なら次のページ）の脚注の領域の先頭に回す。回るのが脚注の最後の一行だけなら、追い込んだ
///   組み方（[`Footnotes::tight_lines`]）に替え、なければ前の行も一緒に回す（一行だけの切れ端を作らない）。脚注のある帯では、段の行数を揃えない。
///
/// 状態は値で、出力（[`Paginated`]）を持たない。先頭から詰める割り付け（[`Geometry::paginate`]）も、文書全体
/// 最適化の動的計画法も、同じ遷移（[`PageState::place`]）を使う。出力を受け取らない呼び方（`out` が `None`）は、
/// 判断だけを進める。帯の要素の場所は、帯を閉じる（段抜き・改ページ・新しいページ・文書の終わり）まで状態の中に
/// 持つ（帯の段の行数をそろえるとき、置き直すため）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct PageState {
    page: usize,
    column: usize,
    /// 今のページの最後の段抜きの要素の終わり。なければ `None`（帯はページの始まりから）。
    floor: Option<Sp>,
    /// 今の段の最後の要素の終わり。段が空なら `None`。
    end: Option<Sp>,
    /// 今の帯の要素と、その場所。
    band: Vec<BandItem>,
    /// 今の段の最初の要素の、帯の中の番号。
    column_first: usize,
    /// 今の帯に改段があったか（あれば段の行数をそろえない）。
    band_broken: bool,
    /// 今の帯に、合印のある脚注を持つ要素があるか（あれば段の行数をそろえない）。
    band_notes: bool,
    /// 今の段の脚注の領域の行（脚注の番号、行の番号）と、次の段へ回す行。
    col_lines: Vec<(usize, usize)>,
    carry: std::collections::VecDeque<(usize, usize)>,
    /// 置き待ちの全面の浮動体（要素の番号と要素）。今のページの次のページから一枚ずつ置く。
    float_pages: Vec<(usize, Piece)>,
    /// 次の段の天に置く浮動体（要素の番号、要素、参照の位置の見開き）。
    float_queue: Vec<(usize, Piece, usize)>,
    /// 今の段の地に置く浮動体（要素の番号と要素）。段を閉じるとき、脚注の領域の上に置く。
    bottoms: Vec<(usize, Piece)>,
    /// 今の段の回り込む浮動体と、次の段に置くもの（要素の番号、要素、参照の位置の見開き）。
    wraps: Vec<Wrap>,
    wrap_queue: Vec<(usize, Piece, usize)>,
    /// 今の段で、段の天か図版の後ろから続く本文の行の数と、それが図版の後ろから始まったか。
    run_lines: u32,
    run_after_figure: bool,
    /// 前に [`PageState::take_figure_lines`] を呼んでから、図版の前後に本文が数行だけ挟まった回数。
    figure_lines: u32,
    /// 前に [`PageState::take_float_distance`] を呼んでから置いた天地の浮動体の、参照の位置の見開きからの見開きの
    /// 数の和（文書全体最適化の費用）。
    float_distance: u32,
    /// 片方の端だけを置いた参照（[`FlowCtx::refs`]）と、前に [`PageState::take_ref_cost`] を呼んでから両端を置いた
    /// 参照の費用の和。窓を越えたか、ぶら下がりが宣言の数を超えたら `ref_invalid`。
    dangling: Vec<Dangling>,
    ref_cost: u64,
    ref_invalid: bool,
}

/// 帯の要素：要素の並びの番号、要素、場所。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct BandItem {
    n: usize,
    piece: Piece,
    at: Placed,
}

/// [`PageState::key`]。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PageKey {
    core: PageState,
    band: Vec<Piece>,
    band_end: Option<Sp>,
}

/// 割り付けの、どの状態にも共通の値。
pub(crate) struct FlowCtx<'a> {
    pub g: &'a Geometry<'a>,
    pub foot: &'a Footnotes<'a>,
    /// 偶数ページの最後の段の末尾では、見出しを次へ送らない（[`Geometry::paginate`]）。
    pub keep_at_verso: bool,
    /// 図版の前後に挟まる本文の行を数える行数（[`crate::Rules::figure_lines`]。0 は数えない）。
    pub figure_lines: u32,
    /// 参照の費用（文書全体最適化だけ。先頭から詰める割り付けでは空）と、同時にぶら下がってよい参照の数。
    pub refs: &'a [RefSpec],
    pub dangling: u8,
}

/// 参照の費用の一つ（[`crate::Reference`] を番号にしたもの）。
#[derive(Clone, Debug)]
pub(crate) struct RefSpec {
    /// 参照先の番号。
    pub target: u16,
    /// 見開きの差（参照先 − 参照の位置）が `-window..=window` の費用。
    pub by_spread: Vec<u32>,
    pub window: usize,
    /// 参照先が偶数ページ・奇数ページのときに足す費用。
    pub side: [u32; 2],
}

/// 行に含まれる、参照の端：参照の位置（参照の番号）か、参照先のアンカー（参照先の番号）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Mark {
    From(u16),
    To(u16),
}

/// 片方の端だけを置いた参照：参照の番号、置いたのが参照の位置か、置いた見開きと、ページが奇数ページか。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Dangling {
    r: u16,
    from: bool,
    spread: usize,
    recto: bool,
}

/// 要素の後ろの先読み：すぐ後ろに続けて掲げる `keep_with_body` の要素（改ページの指定のないもの）の並びと、その
/// 後ろにまだ要素があるか。
#[derive(Clone, Copy)]
pub(crate) struct Follow<'p> {
    pub chain: &'p [Piece],
    pub more: bool,
}

impl<'p> Follow<'p> {
    /// 要素の並び `pieces` の `n` 番目の後ろ。
    pub fn of(pieces: &'p [Piece], n: usize) -> Follow<'p> {
        let rest = &pieces[n + 1..];
        let k = rest.iter().position(|p| !(p.keep_with_body && p.break_before.is_none())).unwrap_or(rest.len());
        Follow { chain: &rest[..k], more: k < rest.len() }
    }
}

impl PageState {
    /// 見積もり（結果を受け取らない割り付け）で、要素 `piece` を置き、要素の行に含まれる参照の端 `marks` を数える
    /// （[`PageState::take_ref_cost`]）。ほかは [`PageState::place`] と同じ。
    pub fn place_marked(
        &mut self,
        cx: &FlowCtx<'_>,
        n: usize,
        piece: &Piece,
        notes: &[usize],
        marks: &[Mark],
        next: Follow<'_>,
    ) {
        self.place(cx, n, piece, notes, next, None);
        // 参照の端：流れの中の要素は置いたページで数える（浮動体は置いたときに数える）。
        if !cx.refs.is_empty() && piece.float.is_none() {
            let page = self.page;
            for &m in marks {
                self.mark(cx, m, page);
            }
            if let Some(t) = piece.target {
                self.mark(cx, Mark::To(t), page);
            }
        }
        self.expire_refs(cx);
    }

    /// 要素の並びの `n` 番目の要素 `piece`（合印のある脚注 `notes`、後ろの先読み `next`）を置く。`n` は結果
    /// （[`Paginated::placed`]）に書く位置で、結果を受け取らないとき（`out` が `None`）は使わない。
    pub fn place(
        &mut self,
        cx: &FlowCtx<'_>,
        n: usize,
        piece: &Piece,
        notes: &[usize],
        next: Follow<'_>,
        mut out: Option<&mut Paginated>,
    ) {
        let g = cx.g;
        let piece = *piece;
        let capacity = g.capacity();
        // 浮動体の強制排出：置き待ちがなくなるまで段・ページを進める（新しい段・ページの始まりで置かれる）。
        if piece.flush_floats && g.paged.is_some() {
            while !self.float_queue.is_empty() || !self.wrap_queue.is_empty() || !self.float_pages.is_empty() {
                self.next_column(cx, false, out.as_deref_mut());
            }
        }
        self.flush_overdue(cx, out.as_deref_mut());
        // ページなしのモード：改ページの指定は区画を改める（ブロックの始まりにも置いてある）。
        if piece.break_before.is_some() && g.paged.is_none() {
            if !self.page_is_empty() {
                self.new_page(cx, out.as_deref_mut());
            }
        } else if let Some(b) = piece.break_before {
            match b {
                // 空の段でも次の段へ移る（続けて書けば段を空ける）。ページの先頭では何もしない。
                PageBreak::Column => {
                    for _ in 0..piece.column_breaks.max(1) {
                        if !self.page_is_empty() {
                            self.band_broken = true;
                            self.next_column(cx, false, out.as_deref_mut());
                        }
                    }
                }
                _ => {
                    if !self.page_is_empty() {
                        self.close_band_for_break(cx);
                        self.settle_spread(cx, false, out.as_deref_mut());
                        self.new_page(cx, out.as_deref_mut());
                    }
                    while !g.parity_fits(self.page, b) {
                        self.page += 1;
                    }
                }
            }
        }
        match piece.float.filter(|_| g.paged.is_some()) {
            Some(f) if matches!(f.area, crate::FloatArea::Page | crate::FloatArea::Spread) => {
                self.float_pages.push((n, piece));
                return;
            }
            Some(f) if f.wraps(g.direction) => return self.place_wrap(cx, n, piece, out),
            // 本文の中の浮動体：今の段に入り、置き待ちの浮動体がなければ、流れの中に置く（下へ続ける）。
            Some(f) if f.area == crate::FloatArea::Here => {
                if !self.here_fits(cx, &piece) {
                    // 全面・見開きの浮動体が置き待ちなら、その後ろ（次のページ）の天まで待つ。
                    if !self.float_pages.is_empty() {
                        let spread = self.spread(cx);
                        self.float_queue.push((n, piece, spread));
                        return;
                    }
                    return self.place_float(cx, n, piece, crate::FloatArea::Top, out);
                }
            }
            Some(f) => return self.place_float(cx, n, piece, f.area, out),
            None => {}
        }
        if piece.span && g.columns > 1 {
            self.place_span(cx, n, piece, next, out);
            // 段抜きの行（引用）の注は、後ろの段の脚注の領域に回す。
            self.carry.extend(notes.iter().flat_map(|&note| (0..cx.foot.lines[note]).map(move |line| (note, line))));
            self.pull_carry(cx);
            return;
        }
        if piece.push && self.end.is_some() {
            self.next_column(cx, !piece.keep_with_body, out.as_deref_mut());
        }
        // 分割禁止のまとまり：今の段に入らなければ次の段から（段より長ければ送らない）。
        if piece.keep > Sp::ZERO && self.end.is_some() && piece.keep <= capacity {
            let start = self.start_of(cx, &piece);
            if start + piece.keep > capacity - self.reserve(cx, self.col_lines.len()) - self.bottom_used(cx) {
                self.next_column(cx, true, out.as_deref_mut());
            }
        }
        let all: Vec<(usize, usize)> =
            notes.iter().flat_map(|&note| (0..cx.foot.lines[note]).map(move |line| (note, line))).collect();
        let base = piece;
        loop {
            // 分けた表の後ろの部分は、段の先頭ならヘッダー行（または替えた先頭の罫）の分も取る。
            let piece = match self.end {
                None if g.repeats_head(&base, self.page, self.column) => {
                    Piece { extent: base.extent + base.head + base.frame_inset, ..base }
                }
                None => Piece { extent: base.extent + base.split_top + base.frame_inset, ..base },
                Some(_) => base,
            };
            // 注の領域のない段では、注を領域のある段まで回す（段・ページを移るたびに決め直す）。
            let area = self.at_area(cx);
            let mut new = if area { all.clone() } else { Vec::new() };
            let start = self.start_of(cx, &piece);
            let end = start + piece.extent;
            let fresh = self.end.is_none() && self.floor.is_none();
            // 脚注の行を `k` 行足しても行が入るか。
            let fits = |k: usize| self.notes_fit(cx, k, end + piece.frame_inset + self.bottom_used(cx));
            let full = fits(new.len());
            let partial = !full && !new.is_empty() && fits(1);
            let overflow = !fresh && !full && !partial;
            let pushed = !overflow && !fresh && piece.keep_with_body && self.leaves_no_body(cx, next, end);
            if !(overflow || pushed) {
                let mut k = (0..=new.len()).rev().find(|&k| fits(k)).unwrap_or(0);
                // 回るのが脚注の最後の一行だけなら、追い込んで回さないか、前の行も一緒に回す。
                if k > 0 && k + 1 == new.len() {
                    let note = new[k].0;
                    if cx.foot.tight_lines[note].is_some_and(|t| t + 1 == cx.foot.lines[note]) {
                        if let Some(o) = out.as_deref_mut() {
                            o.tightened[note] = true;
                        }
                        new.pop();
                    } else if k >= 2 {
                        k -= 1;
                    }
                }
                self.band.push(BandItem { n, piece, at: Placed { page: self.page, column: self.column, start } });
                self.count_run(cx, &piece);
                self.band_notes |= !notes.is_empty();
                self.end = Some(end);
                self.col_lines.extend_from_slice(&new[..k]);
                self.carry.extend(&new[k..]);
                if !area {
                    self.carry.extend(&all);
                }
                return;
            }
            self.next_column(cx, overflow && !piece.keep_with_body, out.as_deref_mut());
            self.flush_overdue(cx, out.as_deref_mut());
        }
    }

    /// 判断に使わない記録を捨てる（動的計画法の中で、状態を軽くする）：1 段組の帯の要素の場所。
    pub fn forget(&mut self, cx: &FlowCtx<'_>) {
        if cx.g.columns == 1 {
            self.band.clear();
            self.column_first = 0;
        }
    }

    /// ページの番号と段の番号。
    pub fn spot(&self) -> (usize, usize) {
        (self.page, self.column)
    }

    /// 今の段の残り（脚注の領域を除く）。段が空なら `None`。
    pub fn room(&self, cx: &FlowCtx<'_>) -> Option<Sp> {
        let end = self.end?;
        Some(cx.g.capacity() - self.reserve(cx, self.col_lines.len()) - self.bottom_used(cx) - end)
    }

    /// 動的計画法で状態を一つにまとめるための鍵：この後の判断に効く値だけを持つ。
    /// - ページの番号は偶奇だけ（改丁・偶数ページ起こし・見開きの注の判断は偶奇だけで決まる）。
    /// - 帯の要素の場所は、段抜きの前で段をそろえる判断（[`PageState::balanced`]）にしか効かない。そろえる計算は
    ///   要素の並び（送りの指定を除く）と、そろえられないときの帯の終わりしか使わないので、その二つだけを持つ。
    ///   1 段組では帯を使わないので持たず、そろえない帯では並びを持たない。
    pub fn key(&self, cx: &FlowCtx<'_>) -> PageKey {
        let mut core = self.clone();
        // 天に置く浮動体の参照の位置は、今の見開きからの差にする。
        let spread = self.spread(cx);
        for (_, _, from) in core.float_queue.iter_mut().chain(&mut core.wrap_queue) {
            *from = spread.saturating_sub(*from);
        }
        core.float_distance = 0;
        core.figure_lines = 0;
        core.ref_cost = 0;
        for d in &mut core.dangling {
            d.spread = spread.saturating_sub(d.spread);
        }
        if cx.figure_lines == 0 {
            (core.run_lines, core.run_after_figure) = (0, false);
        }
        core.page %= 2;
        core.band.clear();
        core.column_first = 0;
        let (band, band_end) = if cx.g.columns == 1 {
            (Vec::new(), None)
        } else {
            // そろえない帯（改段のある帯、そろえない設定）では、要素の並びは要らない。
            let band = if self.band_broken || !cx.g.balance {
                Vec::new()
            } else {
                self.band.iter().map(|b| Piece { push: false, ..b.piece }).collect()
            };
            (band, self.band.iter().map(|b| b.at.start + b.piece.extent).max())
        };
        PageKey { core, band, band_end }
    }

    /// 文書の終わり：最終ページも改ページの直前のページと同じに扱い（§4.1.5）、残った脚注を置く。
    pub fn finish(&mut self, cx: &FlowCtx<'_>, mut out: Option<&mut Paginated>) {
        self.close_band_for_break(cx);
        self.flush_band(out.as_deref_mut());
        self.settle_spread(cx, false, out.as_deref_mut());
        self.flush_bottoms(cx, out.as_deref_mut());
        self.flush_foot(cx, out.as_deref_mut());
        if cx.foot.spread && !self.carry.is_empty() {
            // 見開きの注の領域にも入りきらなかった注：次のページの先頭から置く。
            (self.page, self.column, self.end, self.floor) = (self.page + 1, 0, None, None);
            self.settle_spread(cx, true, out.as_deref_mut());
        }
        self.finish_carry(cx, out.as_deref_mut());
        // 置き待ちの天の浮動体と回り込む浮動体は、後ろのページに置く。新しいページの始まりと同じに、置き待ちの全面の
        // 浮動体を先に置く（[`PageState::new_page`]）。
        while !self.float_queue.is_empty() || !self.wrap_queue.is_empty() {
            self.wraps.clear();
            self.page += 1;
            self.place_float_pages(cx, out.as_deref_mut());
            (self.column, self.end, self.floor) = (0, None, None);
            self.pull_floats(cx, out.as_deref_mut());
            self.pull_wraps(cx, out.as_deref_mut());
            self.flush_foot(cx, out.as_deref_mut());
        }
        // 置き待ちの全面の浮動体は、最後のページの後ろに置く。
        if !self.float_pages.is_empty() {
            self.page += 1;
            loop {
                self.place_float_pages(cx, out.as_deref_mut());
                if self.float_pages.is_empty() {
                    break;
                }
                // 見開きの浮動体を置くための白ページ。
                self.page += 1;
            }
        }
        self.finish_carry(cx, out);
    }

    /// 回した脚注を後ろの段・ページに置く。
    fn finish_carry(&mut self, cx: &FlowCtx<'_>, mut out: Option<&mut Paginated>) {
        while !self.carry.is_empty() {
            if self.column + 1 < cx.g.columns {
                self.column += 1;
            } else {
                (self.page, self.column) = (self.page + 1, 0);
            }
            self.pull_carry(cx);
            self.flush_foot(cx, out.as_deref_mut());
        }
    }

    /// 段抜きの要素を置く。
    fn place_span(
        &mut self,
        cx: &FlowCtx<'_>,
        n: usize,
        piece: Piece,
        next: Follow<'_>,
        mut out: Option<&mut Paginated>,
    ) {
        let g = cx.g;
        let band = self.balanced(cx);
        let band_end = band.iter().zip(&self.band).map(|(p, b)| p.start + b.piece.extent).max();
        let base = band_end.or(self.floor);
        let mut start = base.map_or(Sp::ZERO, |e| g.after(e, &piece));
        let fits = start + piece.extent <= g.capacity() && !self.leaves_no_body(cx, next, start + piece.extent);
        if base.is_some() && !fits {
            self.close_band_for_break(cx);
            self.new_page(cx, out.as_deref_mut());
            start = Sp::ZERO;
        } else {
            for (slot, p) in self.band.iter_mut().zip(band) {
                slot.at = p;
            }
            self.flush_band(out.as_deref_mut());
        }
        if let Some(o) = out {
            o.placed[n] = Placed { page: self.page, column: 0, start };
        }
        (self.floor, self.column, self.end) = (Some(start + piece.extent), 0, None);
        self.band_broken = false;
    }

    /// 帯の要素の場所を結果に移し、帯を空にする。
    fn flush_band(&mut self, out: Option<&mut Paginated>) {
        if let Some(o) = out {
            for b in &self.band {
                o.placed[b.n] = b.at;
            }
        }
        self.band.clear();
        (self.column_first, self.band_notes) = (0, false);
    }

    /// 脚注の領域に `k` 行置くときに、段の末尾から取る長さ。
    fn reserve(&self, cx: &FlowCtx<'_>, k: usize) -> Sp {
        let f = cx.foot;
        if k == 0 {
            return Sp::ZERO;
        }
        let k = k as i64;
        cx.g.leading() + f.rule + f.rule_gap + Sp(f.extent.0 * k + f.leading.0 * (k - 1))
    }

    /// 今の段の脚注の領域を、段の末尾に接して置き（結果に足し）、次の段のために、回す行を入るだけ取る。
    fn flush_foot(&mut self, cx: &FlowCtx<'_>, out: Option<&mut Paginated>) {
        let f = cx.foot;
        let capacity = cx.g.capacity();
        let lines = std::mem::take(&mut self.col_lines);
        if let (Some(n), Some(o)) = (lines.len().checked_sub(1), out) {
            let pitch = f.extent + f.leading;
            let first = capacity - f.extent - Sp(pitch.0 * n as i64);
            let at = |start| Placed { page: self.page, column: self.column, start };
            o.foot_rules.push(at(first - f.rule_gap - f.rule));
            for (k, &(note, line)) in lines.iter().enumerate() {
                o.foot_lines.push(FootLine { note, line, at: at(first + Sp(pitch.0 * k as i64)) });
            }
        }
    }

    /// 新しい段の始まりに、回した注の行を入るだけ取る（注の領域のある段だけ）。
    fn pull_carry(&mut self, cx: &FlowCtx<'_>) {
        let capacity = cx.g.capacity();
        while self.at_area(cx)
            && !self.carry.is_empty()
            && self.reserve(cx, self.col_lines.len() + 1) + self.bottom_used(cx) <= capacity
        {
            let l = self.carry.pop_front().expect("空でない");
            self.col_lines.push(l);
        }
    }

    /// すでに取った行送り方向の長さを差し引き、脚注をさらに `count` 行置けるか調べる。
    fn notes_fit(&self, cx: &FlowCtx<'_>, count: usize, occupied: Sp) -> bool {
        self.reserve(cx, self.col_lines.len() + count) <= cx.g.capacity() - occupied
    }

    /// 浮動体を置いた段に合印のある脚注を入れる。本文と同じ脚注領域を使う。
    /// 浮動体の配置が決まった後なので、注のために図を送り直さず、回り込む範囲も避けて残りを次の段へ回す。
    fn float_notes(&mut self, cx: &FlowCtx<'_>, n: usize, occupied: Sp) {
        let notes = &cx.foot.of_piece[n];
        if notes.is_empty() {
            return;
        }
        let pitch = cx.g.ja_size() + cx.g.leading();
        let wrap_end = self.wraps.iter().map(|w| Sp(pitch.0 * w.end as i64) - cx.g.leading()).max().unwrap_or(Sp::ZERO);
        let occupied = occupied.max(wrap_end);
        for &note in notes {
            for line in 0..cx.foot.lines[note] {
                if self.at_area(cx) && self.carry.is_empty() && self.notes_fit(cx, 1, occupied) {
                    // 地の浮動体の注は後から集まる。原稿順の後続の注より前に差し込む。
                    let at = self.col_lines.iter().position(|&(id, _)| id > note).unwrap_or(self.col_lines.len());
                    self.col_lines.insert(at, (note, line));
                } else {
                    self.carry.push_back((note, line));
                }
            }
        }
    }

    /// 今の段に注の領域があるか：見開きごとなら、奇数ページ（表）の最後の段だけ。
    fn at_area(&self, cx: &FlowCtx<'_>) -> bool {
        !cx.foot.spread || (self.column + 1 == cx.g.columns && cx.g.place(self.page).is_none_or(|p| p.is_recto()))
    }

    /// 見開きごとの注で、改ページの直前（と文書の末尾）：回している注を、今の段の本文の後ろに置く（空きは注の
    /// 後ろに残す）。入りきらない行は、次のページの先頭から置く。
    /// `force` なら、注の領域のある段でも置く。
    fn settle_spread(&mut self, cx: &FlowCtx<'_>, force: bool, mut out: Option<&mut Paginated>) {
        if !cx.foot.spread || (self.at_area(cx) && !force) || self.carry.is_empty() {
            return;
        }
        let (f, capacity) = (cx.foot, cx.g.capacity());
        let pitch = f.extent + f.leading;
        let mut first = self.end.or(self.floor).map(|e| e + cx.g.leading());
        while !self.carry.is_empty() {
            let start = first.unwrap_or(Sp::ZERO) + f.rule + f.rule_gap;
            let room =
                if capacity < start + f.extent { 0 } else { ((capacity - start - f.extent).0 / pitch.0) as usize + 1 };
            if room == 0 && first.is_some() {
                self.page += 1;
                (self.column, first) = (0, None);
                continue;
            }
            let at = |start| Placed { page: self.page, column: self.column, start };
            if let Some(o) = out.as_deref_mut() {
                o.foot_rules.push(at(start - f.rule_gap - f.rule));
            }
            for k in 0..room.max(1) {
                let Some((note, line)) = self.carry.pop_front() else { break };
                if let Some(o) = out.as_deref_mut() {
                    o.foot_lines.push(FootLine { note, line, at: at(start + Sp(pitch.0 * k as i64)) });
                }
            }
            if !self.carry.is_empty() {
                self.page += 1;
                (self.column, first) = (0, None);
            }
        }
        (self.end, self.floor) = (None, None);
    }

    /// 今の段の空き（`end`、なければ `floor`）の後ろに `piece` を置く位置。
    /// 行の位置に揃える要素は、回り込む浮動体が本文を置かないとした行を飛ばす。
    fn start_of(&self, cx: &FlowCtx<'_>, piece: &Piece) -> Sp {
        let g = cx.g;
        let mut start = self.end.or(self.floor).map_or(Sp::ZERO, |e| g.after(e, piece));
        if self.wraps.is_empty() {
            return start;
        }
        let pitch = g.block_extent(2) - g.block_extent(1);
        let slot = |at: Sp| (at.0 / pitch.0.max(1)) as usize;
        if piece.adjustable {
            // 本文を置かない行を飛ばす。
            while self.cut_at(slot(start)).2 && start < g.capacity() {
                start += pitch;
            }
        } else {
            // 行長を決め直せない要素は、回り込む浮動体の占める行を飛ばす。
            while let Some(w) = self.wraps.iter().find(|w| {
                let (a, b) = (slot(start), slot(start + piece.extent - Sp(1)));
                a < w.end && w.first <= b
            }) {
                start = g.after(Sp(pitch.0 * w.end as i64) - g.leading(), piece);
            }
        }
        start
    }

    /// `end` で終わる要素の後ろに、続けて掲げる `keep_with_body` の要素（続く見出し、§4.1.6）と本文の行一行が
    /// 入らないか（後ろに要素がなければ入る）。偶数ページの最後の段の末尾では、`keep_at_verso` なら入るとみなす。
    fn leaves_no_body(&self, cx: &FlowCtx<'_>, next: Follow<'_>, end: Sp) -> bool {
        let g = cx.g;
        let body = g.body_line();
        let end = next.chain.iter().fold(end, |end, p| g.after(end, p) + p.extent);
        next.more
            && g.after(end, &body) + body.extent > g.capacity()
            && !(cx.keep_at_verso && self.column + 1 == g.columns && g.place(self.page).is_some_and(|p| !p.is_recto()))
    }

    fn page_is_empty(&self) -> bool {
        self.column == 0 && self.end.is_none() && self.floor.is_none()
    }

    /// 次の段（最後の段なら次のページ）へ移る。`align` なら、今の段の末尾の揃えない要素を送る。
    fn next_column(&mut self, cx: &FlowCtx<'_>, align: bool, out: Option<&mut Paginated>) {
        if align {
            self.align_end(cx);
        }
        if self.column + 1 < cx.g.columns {
            let mut out = out;
            self.flush_bottoms(cx, out.as_deref_mut());
            self.flush_foot(cx, out.as_deref_mut());
            (self.column, self.end, self.column_first) = (self.column + 1, None, self.band.len());
            self.wraps.clear();
            self.pull_carry(cx);
            self.pull_floats(cx, out.as_deref_mut());
            self.pull_wraps(cx, out);
        } else {
            self.new_page(cx, out);
        }
    }

    fn new_page(&mut self, cx: &FlowCtx<'_>, mut out: Option<&mut Paginated>) {
        self.flush_bottoms(cx, out.as_deref_mut());
        self.flush_foot(cx, out.as_deref_mut());
        self.flush_band(out.as_deref_mut());
        self.page += 1;
        self.place_float_pages(cx, out.as_deref_mut());
        (self.column, self.floor, self.end) = (0, None, None);
        self.band_broken = false;
        self.wraps.clear();
        self.pull_carry(cx);
        self.pull_floats(cx, out.as_deref_mut());
        self.pull_wraps(cx, out);
    }

    /// 天地の浮動体を参照の位置で受け取る（JLReq §4.3.4）：地に置ける（地か天地、送りの指定がなく、今の段の
    /// 本文の後ろに入る）なら今の段の地に、天に置ける（天か天地）で今の段が空なら今の段の天に、そうでなければ
    /// 次の段の天に置く。
    fn place_float(
        &mut self,
        cx: &FlowCtx<'_>,
        n: usize,
        piece: Piece,
        area: crate::FloatArea,
        out: Option<&mut Paginated>,
    ) {
        use crate::FloatArea::{Bottom, Top, TopOrBottom};
        let g = cx.g;
        let need = piece.extent + g.leading();
        let used = self.end.or(self.floor).map_or(Sp::ZERO, |e| e + g.leading());
        let room = g.capacity() - self.reserve(cx, self.col_lines.len()) - self.bottom_used(cx) - used;
        let at_top = self.end.is_none() && self.floor.is_none();
        if matches!(area, Bottom | TopOrBottom) && !piece.push && !at_top && room >= need {
            self.bottoms.push((n, piece));
            return;
        }
        let spread = self.spread(cx);
        if matches!(area, Top | TopOrBottom) && at_top && !piece.push {
            self.put_top(cx, n, piece, spread, out);
            return;
        }
        self.float_queue.push((n, piece, spread));
    }

    /// 本文の中の浮動体 `piece` を、今の段の今の位置に置けるか（置き待ちの浮動体（全面・見開きを含む）がなく、段の
    /// 残りに入る）。
    fn here_fits(&self, cx: &FlowCtx<'_>, piece: &Piece) -> bool {
        let g = cx.g;
        if !self.float_queue.is_empty() || !self.wrap_queue.is_empty() || !self.float_pages.is_empty() || piece.push {
            return false;
        }
        let end = self.start_of(cx, piece) + piece.extent;
        end <= g.capacity() - self.reserve(cx, self.col_lines.len()) - self.bottom_used(cx)
    }

    /// 回り込む浮動体を参照の位置で受け取る。段の最初の行から占めるものは今の段が空のときだけ、最後の行まで占める
    /// ものは本文がまだその行に届いていないときだけ今の段に置き、そうでなければ次の段に置く（送りの指定があれば
    /// 次の段）。横組の天地どちらでもよいものは、今の段の地を先に試し、次の段では天に置く。
    fn place_wrap(&mut self, cx: &FlowCtx<'_>, n: usize, piece: Piece, out: Option<&mut Paginated>) {
        let g = cx.g;
        let spec = piece.float.expect("浮動体");
        let slots = self.wrap_slots(cx, &piece);
        let (first, _) = g.wrap_sides(&spec, self.page, spec.area == crate::FloatArea::Top);
        let next = self.next_slot(cx);
        let fits = if first { self.end.is_none() && self.floor.is_none() } else { next + slots <= g.lines_per_page };
        let spread = self.spread(cx);
        if fits && !piece.push {
            self.put_wrap(cx, n, piece, first, spread, out);
        } else {
            self.wrap_queue.push((n, piece, spread));
        }
    }

    /// 浮動体の占める行の数。
    fn wrap_slots(&self, cx: &FlowCtx<'_>, piece: &Piece) -> usize {
        let pitch = cx.g.block_extent(2) - cx.g.block_extent(1);
        (((piece.extent + cx.g.leading()).0 / pitch.0.max(1)) as usize).clamp(1, cx.g.lines_per_page)
    }

    /// 今の段の、次に本文の行が始まる行の位置。
    fn next_slot(&self, cx: &FlowCtx<'_>) -> usize {
        let pitch = cx.g.block_extent(2) - cx.g.block_extent(1);
        let body = cx.g.body_line();
        (self.start_of(cx, &body).0 / pitch.0.max(1)) as usize
    }

    /// 回り込む浮動体を今の段に置く（`first` なら段の最初の行から、そうでなければ最後の行まで）。
    fn put_wrap(
        &mut self,
        cx: &FlowCtx<'_>,
        n: usize,
        piece: Piece,
        first: bool,
        from: usize,
        out: Option<&mut Paginated>,
    ) {
        let g = cx.g;
        let spec = piece.float.expect("浮動体");
        let slots = self.wrap_slots(cx, &piece);
        let (_, indent_side) = g.wrap_sides(&spec, self.page, first);
        let range = if first { 0..slots } else { g.lines_per_page - slots..g.lines_per_page };
        let measure = g.measure();
        // 回り込む行の行長は、本文の字の大きさの整数倍にする（JLReq §4.3.3・§4.3.4）：余りは図版との空きに足す。
        let size = g.ja_size().0.max(1);
        let cut = measure - Sp((measure - spec.cut.min(measure)).0 / size * size);
        let blocked = measure - cut < Sp(measure.0 / 4).max(Sp(g.ja_size().0 * 9));
        let (indent, reduce) = if indent_side { (cut, Sp::ZERO) } else { (Sp::ZERO, cut) };
        self.wraps.push(Wrap { first: range.start, end: range.end, indent, reduce, blocked });
        self.float_notes(cx, n, self.end.or(self.floor).unwrap_or(Sp::ZERO) + self.bottom_used(cx));
        if let Some(o) = out {
            let pitch = g.block_extent(2) - g.block_extent(1);
            o.placed[n] = Placed { page: self.page, column: self.column, start: Sp(pitch.0 * range.start as i64) };
        }
        self.float_distance += (self.spread(cx).saturating_sub(from)) as u32;
        self.mark_float(cx, &piece, self.page);
    }

    /// 次の段に置く回り込む浮動体を、今の（新しい）段に置く。
    fn pull_wraps(&mut self, cx: &FlowCtx<'_>, mut out: Option<&mut Paginated>) {
        for (n, piece, from) in std::mem::take(&mut self.wrap_queue) {
            let spec = piece.float.expect("浮動体");
            let top = spec.area != crate::FloatArea::Bottom;
            let (first, _) = cx.g.wrap_sides(&spec, self.page, top);
            self.put_wrap(cx, n, piece, first, from, out.as_deref_mut());
        }
    }

    /// 今の段の行の位置 `slot` で、行頭・行末から削る長さと、本文を置かないか。
    fn cut_at(&self, slot: usize) -> (Sp, Sp, bool) {
        self.wraps
            .iter()
            .filter(|w| (w.first..w.end).contains(&slot))
            .fold((Sp::ZERO, Sp::ZERO, false), |acc, w| (acc.0 + w.indent, acc.1 + w.reduce, acc.2 || w.blocked))
    }

    /// 本文の一行 `piece` を次に置くときの、行頭・行末から削る長さ（回り込む浮動体の横の行）。置く段は、実際に
    /// 置いてみて決める。
    pub fn line_cut(&self, cx: &FlowCtx<'_>, piece: &Piece) -> (Sp, Sp) {
        if self.wraps.is_empty() && self.wrap_queue.is_empty() {
            return (Sp::ZERO, Sp::ZERO);
        }
        let mut probe = self.clone();
        probe.place(cx, 0, piece, &[], Follow { chain: &[], more: true }, None);
        let Some(end) = probe.end else { return (Sp::ZERO, Sp::ZERO) };
        let pitch = cx.g.block_extent(2) - cx.g.block_extent(1);
        let slot = ((end - piece.extent).0 / pitch.0.max(1)) as usize;
        let (indent, reduce, _) = probe.cut_at(slot);
        (indent, reduce)
    }

    /// 浮動体の窓：置き待ちの天・回り込む浮動体が、置いてよい最後の見開きまで来たら、本文より先に置く（なくなる
    /// まで段を進める。新しい段の天には、入らなくても一つは置くので終わる）。
    fn flush_overdue(&mut self, cx: &FlowCtx<'_>, mut out: Option<&mut Paginated>) {
        if cx.g.paged.is_some() {
            while self.overdue(cx) {
                self.next_column(cx, false, out.as_deref_mut());
            }
        }
    }

    /// 置き待ちの天・回り込む浮動体に、参照の位置の見開きから窓（[`FloatSpec::window`]）の数だけ進んだ見開きに
    /// 来たものがあるか。
    fn overdue(&self, cx: &FlowCtx<'_>) -> bool {
        let now = self.spread(cx);
        self.float_queue
            .iter()
            .chain(&self.wrap_queue)
            .any(|(_, p, from)| p.float.is_some_and(|f| now >= from + usize::from(f.window)))
    }

    /// 今のページの見開きの番号。
    fn spread(&self, cx: &FlowCtx<'_>) -> usize {
        cx.g.place(self.page).map_or(self.page, |p| p.number as usize / 2)
    }

    /// 今の段の天（前の天の浮動体の後ろ）に浮動体を置く。参照の位置の見開き `from` からの距離を数える。
    fn put_top(&mut self, cx: &FlowCtx<'_>, n: usize, piece: Piece, from: usize, out: Option<&mut Paginated>) {
        let start = self.end.or(self.floor).map_or(Sp::ZERO, |e| e + cx.g.leading());
        if let Some(o) = out {
            o.placed[n] = Placed { page: self.page, column: self.column, start };
        }
        self.end = Some(start + piece.extent);
        self.float_notes(cx, n, start + piece.extent + self.bottom_used(cx));
        self.band_broken = true;
        (self.run_lines, self.run_after_figure) = (0, true);
        self.float_distance += (self.spread(cx).saturating_sub(from)) as u32;
        self.mark_float(cx, &piece, self.page);
    }

    /// 浮動体が参照の費用の参照先なら、置いたページ `page` で数える。
    fn mark_float(&mut self, cx: &FlowCtx<'_>, piece: &Piece, page: usize) {
        if let Some(t) = piece.target.filter(|_| !cx.refs.is_empty()) {
            self.mark(cx, Mark::To(t), page);
        }
    }

    /// 次の段の天に置く浮動体を、今の（新しい）段の天に入るだけ置く。入らなくても、段の最初の一つは置く。
    fn pull_floats(&mut self, cx: &FlowCtx<'_>, mut out: Option<&mut Paginated>) {
        let queue = std::mem::take(&mut self.float_queue);
        let mut rest = Vec::new();
        for (n, piece, from) in queue {
            let start = self.end.or(self.floor).map_or(Sp::ZERO, |e| e + cx.g.leading());
            let fits = start + piece.extent <= cx.g.capacity() - self.reserve(cx, self.col_lines.len());
            if rest.is_empty() && (fits || self.end.is_none()) {
                self.put_top(cx, n, piece, from, out.as_deref_mut());
            } else {
                rest.push((n, piece, from));
            }
        }
        self.float_queue = rest;
    }

    /// 今の段の地に置く浮動体の分の長さ（浮動体と、本文との間の行間）。
    fn bottom_used(&self, cx: &FlowCtx<'_>) -> Sp {
        self.bottoms.iter().map(|(_, p)| p.extent + cx.g.leading()).sum()
    }

    /// 今の段の地の浮動体を、脚注の領域の上に、段の末尾から積んで置く。
    fn flush_bottoms(&mut self, cx: &FlowCtx<'_>, out: Option<&mut Paginated>) {
        let occupied = self.end.or(self.floor).unwrap_or(Sp::ZERO) + self.bottom_used(cx);
        let bottoms = std::mem::take(&mut self.bottoms);
        self.close_run(cx, !bottoms.is_empty());
        for (n, piece) in &bottoms {
            self.float_notes(cx, *n, occupied);
            self.mark_float(cx, piece, self.page);
        }
        if let Some(o) = out {
            let mut end = cx.g.capacity() - self.reserve(cx, self.col_lines.len());
            for (n, piece) in bottoms.iter().rev() {
                let start = end - piece.extent;
                o.placed[*n] = Placed { page: self.page, column: self.column, start };
                end = start - cx.g.leading();
            }
        }
    }

    /// 段に置いた要素で、図版の前後の本文の行を数える：図版の前に挟まった行が少なければ数え、図版の後ろから数え
    /// 直す。見出しなどは数え直すだけ。
    fn count_run(&mut self, cx: &FlowCtx<'_>, piece: &Piece) {
        if piece.figure {
            self.close_run(cx, true);
            self.run_after_figure = true;
        } else if piece.on_grid && !piece.keep_with_body {
            self.run_lines += 1;
        } else {
            (self.run_lines, self.run_after_figure) = (0, false);
        }
    }

    /// 本文の行の並びを閉じる。`figure` は、並びの後ろが図版（地の浮動体を含む）か。並びの前か後ろが図版で、行が
    /// 少なければ数える。
    fn close_run(&mut self, cx: &FlowCtx<'_>, figure: bool) {
        let few = (1..=cx.figure_lines).contains(&self.run_lines);
        if few && (figure || self.run_after_figure) {
            self.figure_lines += 1;
        }
        (self.run_lines, self.run_after_figure) = (0, false);
    }

    /// 前に呼んでから、図版の前後に本文が数行だけ挟まった回数を返し、0 に戻す。
    pub fn take_figure_lines(&mut self) -> u32 {
        std::mem::take(&mut self.figure_lines)
    }

    /// 参照の端 `m` をページ `page` に置く：もう一方の端が置いてあれば費用を足し、なければぶら下がりに足す。
    fn mark(&mut self, cx: &FlowCtx<'_>, m: Mark, page: usize) {
        let spread = cx.g.place(page).map_or(page, |p| p.number as usize / 2);
        let recto = cx.g.place(page).is_some_and(|p| p.is_recto());
        let ends: Vec<(u16, bool)> = match m {
            Mark::From(r) => vec![(r, true)],
            Mark::To(t) => {
                (0..cx.refs.len() as u16).filter(|&r| cx.refs[r as usize].target == t).map(|r| (r, false)).collect()
            }
        };
        for (r, from) in ends {
            match self.dangling.iter().position(|d| d.r == r && d.from != from) {
                Some(i) => {
                    let other = self.dangling.remove(i);
                    let spec = &cx.refs[r as usize];
                    let (from_spread, (to_spread, to_recto)) =
                        if from { (spread, (other.spread, other.recto)) } else { (other.spread, (spread, recto)) };
                    let d = to_spread as i64 - from_spread as i64;
                    if d.unsigned_abs() as usize > spec.window {
                        self.ref_invalid = true;
                    } else {
                        let i = (d + spec.window as i64) as usize;
                        self.ref_cost += u64::from(spec.by_spread[i]) + u64::from(spec.side[usize::from(to_recto)]);
                    }
                }
                // 同じ参照の同じ端（参照先の名前が二度出るなど）は最初のものだけ。
                None if self.dangling.iter().any(|d| d.r == r) => {}
                None => {
                    self.dangling.push(Dangling { r, from, spread, recto });
                    self.dangling.sort();
                }
            }
        }
        if self.dangling.len() > usize::from(cx.dangling) {
            self.ref_invalid = true;
        }
    }

    /// 窓を越えてぶら下がる参照があれば、無効にする（後ろに置くもう一方の端は、今の見開きより前に来ない）。
    fn expire_refs(&mut self, cx: &FlowCtx<'_>) {
        let now = self.spread(cx);
        if self.dangling.iter().any(|d| now.saturating_sub(d.spread) > cx.refs[d.r as usize].window) {
            self.ref_invalid = true;
        }
    }

    /// 前に呼んでから両端を置いた参照の費用の和を返し、0 に戻す。窓・宣言の数を越えた状態なら `None`。
    pub fn take_ref_cost(&mut self) -> Option<u64> {
        if self.ref_invalid {
            return None;
        }
        Some(std::mem::take(&mut self.ref_cost))
    }

    /// 前に呼んでから置いた天地の浮動体の、参照の位置の見開きからの見開きの数の和を返し、0 に戻す。
    pub fn take_float_distance(&mut self) -> u32 {
        std::mem::take(&mut self.float_distance)
    }

    /// 置き待ちの全面・見開きの浮動体を、今のページから置き、その次のページへ進む。見開きの浮動体は偶数ページから
    /// 二枚使う。今のページが奇数ページなら、後ろの全面の浮動体を先に置くか、置けるものがなければ待つ（今のページは
    /// 本文に使う）。
    fn place_float_pages(&mut self, cx: &FlowCtx<'_>, mut out: Option<&mut Paginated>) {
        let mut pending = std::mem::take(&mut self.float_pages);
        loop {
            let verso = cx.g.place(self.page).is_some_and(|p| !p.is_recto());
            let spread = |p: &Piece| p.float.is_some_and(|f| f.area == crate::FloatArea::Spread);
            let Some(k) = pending.iter().position(|(_, p)| !spread(p) || verso) else { break };
            let (n, piece) = pending.remove(k);
            if let Some(o) = out.as_deref_mut() {
                let start = (cx.g.capacity() - piece.extent).max(Sp::ZERO).half();
                o.placed[n] = Placed { page: self.page, column: 0, start };
            }
            if !cx.foot.of_piece[n].is_empty() {
                let start = (cx.g.capacity() - piece.extent).max(Sp::ZERO).half();
                self.float_notes(cx, n, start + piece.extent);
                self.flush_foot(cx, out.as_deref_mut());
            }
            self.mark_float(cx, &piece, self.page);
            self.page += if spread(&piece) { 2 } else { 1 };
        }
        self.float_pages = pending;
    }

    /// 改ページの直前（と最終ページ）の帯を整える：横組の段組では各段の行数を揃える（§4.1.5）。
    fn close_band_for_break(&mut self, cx: &FlowCtx<'_>) {
        if cx.g.direction == Direction::Yoko && cx.g.columns > 1 && !self.band.is_empty() && !self.band_notes {
            let band = self.balanced(cx);
            for (slot, p) in self.band.iter_mut().zip(band) {
                slot.at = p;
            }
        }
    }

    /// 帯の要素を、各段の末尾を揃えて置き直した場所：すべての段に入るうちで、段の末尾が最も前になる行の位置まで
    /// 詰める。半端は最後の段を空ける。揃えた置き方が見つからなければ今の場所。
    fn balanced(&self, cx: &FlowCtx<'_>) -> Vec<Placed> {
        let g = cx.g;
        let current: Vec<Placed> = self.band.iter().map(|b| b.at).collect();
        if g.columns == 1 || self.band.is_empty() || !g.balance || self.band_broken {
            return current;
        }
        let floor = self.floor;
        let lowest = floor.unwrap_or(Sp::ZERO);
        // 段の末尾 `limit` までに収まるように、先頭から詰める。
        let fill = |limit: Sp| -> Option<Vec<Placed>> {
            let mut out = Vec::with_capacity(self.band.len());
            let (mut column, mut end) = (0, None::<Sp>);
            for BandItem { piece, .. } in &self.band {
                let mut start = end.or(floor).map_or(Sp::ZERO, |e| g.after(e, piece));
                if start + piece.extent > limit {
                    // 空の段に入らない要素は、どの段にも入らない。
                    end?;
                    column += 1;
                    start = floor.map_or(Sp::ZERO, |e| g.after(e, piece));
                    if column == g.columns || start + piece.extent > limit {
                        return None;
                    }
                }
                out.push(Placed { page: self.page, column, start });
                end = Some(start + piece.extent);
            }
            Some(out)
        };
        (1..=g.lines_per_page)
            .map(|k| g.block_extent(k))
            .filter(|&limit| limit > lowest)
            .find_map(fill)
            .unwrap_or(current)
    }

    /// 今の段の末尾にある揃えない要素の並びを、段の末尾に接するまで送る（前に揃える要素がなければ送らない）。
    fn align_end(&mut self, cx: &FlowCtx<'_>) {
        let a = self.column_first;
        let capacity = cx.g.capacity() - self.reserve(cx, self.col_lines.len()) - self.bottom_used(cx);
        let column = &mut self.band[a..];
        let Some(last) = column.iter().rposition(|b| b.piece.on_grid) else { return };
        let Some(tail) = column.last() else { return };
        let shift = capacity - (tail.at.start + tail.piece.extent);
        if last + 1 == column.len() || shift <= Sp::ZERO {
            return;
        }
        for b in &mut column[last + 1..] {
            b.at.start += shift;
        }
    }
}
