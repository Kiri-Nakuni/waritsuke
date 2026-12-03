//! ページ：版面の寸法、ページの左右とノンブル（JLReq §2.6）、行送り方向に積む要素のページへの割り付け（§4.5）。
//!
//! 版面の中の位置は、版面の行送り方向の始まり（縦組は右端、横組は上端）からの距離で表す。基本版面の行の位置
//! （行の枠）は、`k` 行目の字の外側の始まりが `k × 行送り` の位置。

use crate::display::{Folio, PagePlace, PageSide, Rect};
use crate::doc::PageBreak;
use crate::length::Sp;
use crate::settings::{Binding, Direction, LineSpacing, PageMode, Pagination, Settings};

/// ページなしのモードで、一つの区画に入れる行の数。
const UNPAGED_CHUNK_LINES: usize = 20;

/// 版面の寸法と、ページ・行の置き場所。
pub(crate) struct Geometry<'a> {
    direction: Direction,
    /// 行長。
    measure: Sp,
    /// 基本版面の行送り。
    pitch: Sp,
    /// 基本版面の和文の字の大きさ。
    ja_size: Sp,
    /// 一ページ（ページなしのモードでは一区画）の行数。
    lines_per_page: usize,
    paged: Option<Paged<'a>>,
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
#[derive(Clone, Copy, Debug)]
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
    /// この要素から新しいページを始める（§4.1.4）。
    pub break_before: Option<PageBreak>,
}

/// 要素を置いた場所：ページの番号（0 始まり）と、版面の始まりから要素の始まりまでの距離。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Placed {
    pub page: usize,
    pub start: Sp,
}

impl<'a> Geometry<'a> {
    pub fn new(s: &'a Settings, latin_ex: Sp) -> Geometry<'a> {
        let ja_size = s.ja_font_size();
        let resolve = |l| crate::para::resolve_length(l, ja_size, s.font_size, latin_ex);
        let pitch = match s.page.line_spacing {
            LineSpacing::Pitch(l) => resolve(l),
            LineSpacing::Leading(l) => ja_size + resolve(l),
        };
        let measure = Sp(ja_size.0 * i64::from(s.page.chars_per_line));
        let (lines_per_page, paged) = match &s.page.mode {
            PageMode::Paged { paper, lines_per_page, head, gutter, pagination } => (
                (*lines_per_page as usize).max(1),
                Some(Paged { width: paper.width, height: paper.height, head: *head, gutter: *gutter, pagination }),
            ),
            PageMode::Unpaged => (UNPAGED_CHUNK_LINES, None),
        };
        Geometry { direction: s.direction, measure, pitch, ja_size, lines_per_page, paged }
    }

    pub fn measure(&self) -> Sp {
        self.measure
    }

    /// 基本版面の行間（行送りから字の大きさを引いたもの）。
    pub fn leading(&self) -> Sp {
        self.pitch - self.ja_size
    }

    /// 基本版面の `n` 行分の行送り方向の大きさ（行取りの領域）。
    pub fn block_extent(&self, n: usize) -> Sp {
        Sp(self.pitch.0 * (n.max(1) as i64 - 1)) + self.ja_size
    }

    /// 版面（ページなしのモードでは区画）の行送り方向の大きさ。
    fn capacity(&self) -> Sp {
        self.block_extent(self.lines_per_page)
    }

    /// 版面がページに収まらなければ、その旨。
    pub fn check(&self) -> Option<String> {
        let p = self.paged.as_ref()?;
        let block = self.capacity();
        let (need_w, need_h) = match self.direction {
            Direction::Yoko => (p.gutter + self.measure, p.head + block),
            Direction::Tate => (p.gutter + block, p.head + self.measure),
        };
        (need_w > p.width || need_h > p.height).then(|| "版面がページに収まらない".to_owned())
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
            Direction::Yoko => (self.measure, self.capacity()),
            Direction::Tate => (self.capacity(), self.measure),
        };
        let x = if left { p.width - p.gutter - w } else { p.gutter };
        Some(Rect { x, y: p.head, width: w, height: h })
    }

    /// ページ `page_no` で、版面の始まりから `center` の位置に中心線のある行の、行頭の行の方向の位置と、
    /// 中心線の位置（ページの座標）。
    pub fn line_origin(&self, page_no: usize, center: Sp) -> (Sp, Sp) {
        match (self.text_block(page_no), self.direction) {
            (Some(b), Direction::Yoko) => (b.x, b.y + center),
            (Some(b), Direction::Tate) => (b.y, b.x + b.width - center),
            // ページなしのモード：区画の端に行間の半分を空ける。
            (None, Direction::Yoko) => (Sp::ZERO, self.leading().half() + center),
            (None, Direction::Tate) => (Sp::ZERO, self.unpaged_width() - self.leading().half() - center),
        }
    }

    fn unpaged_width(&self) -> Sp {
        Sp(self.pitch.0 * self.lines_per_page as i64)
    }

    /// ページ（区画）の大きさ。`used` は版面の始まりから最後の要素の終わりまで。
    pub fn page_size(&self, used: Sp) -> (Sp, Sp) {
        match (&self.paged, self.direction) {
            (Some(p), _) => (p.width, p.height),
            (None, Direction::Yoko) => (self.measure, used + self.leading()),
            (None, Direction::Tate) => (self.unpaged_width(), self.measure),
        }
    }

    /// 要素を先頭から詰めてページに割り付ける。
    ///
    /// - 前の要素の終わりに `gap` を足した位置に置く。基本版面の行の位置に揃える要素は、その位置から次の行の
    ///   位置まで送る。
    /// - 版面に収まらなければ次のページの先頭に置く（ページの先頭の要素は、収まらなくても置く）。
    /// - `keep_with_body` の要素の後ろに本文の行が入らなければ、次のページへ送る。ただし `keep_at_verso` なら、
    ///   偶数ページ（紙葉の裏）では送らない（縦組の別行見出し、§4.1.7）。この送りで空いた版面の末尾は空けておく。
    /// - `break_before` の要素は新しいページの先頭に置き、改丁・偶数ページ起こしでは偶奇が合うまで白ページを
    ///   入れる（ページなしのモードでは無視する）。直前のページの末尾は空けておく（§4.1.5）。
    /// - それ以外の理由で次のページへ移るとき、版面の末尾にある揃えない要素の並び（前に揃える要素があるもの）を、
    ///   版面の末尾に接するまで送る（行送り方向の領域の調整、§4.5.3。半端はその要素の前に取る）。
    pub fn paginate(&self, pieces: &[Piece], keep_at_verso: bool) -> Vec<Placed> {
        let capacity = self.capacity();
        let snap = |s: Sp| Sp((s.0 + self.pitch.0 - 1).div_euclid(self.pitch.0.max(1)) * self.pitch.0);
        let after = |end: Sp, piece: &Piece| {
            let s = end + piece.gap;
            if piece.on_grid { snap(s) } else { s }
        };
        let body = Piece {
            extent: self.ja_size,
            gap: self.leading(),
            on_grid: true,
            keep_with_body: false,
            break_before: None,
        };
        let mut placed: Vec<Placed> = Vec::with_capacity(pieces.len());
        // 今のページの、最初の要素の番号と、最後の要素の終わり。
        let mut page = 0;
        let mut first = 0;
        let mut end: Option<Sp> = None;
        for (n, piece) in pieces.iter().enumerate() {
            if let Some(b) = piece.break_before.filter(|_| self.paged.is_some()) {
                let mut target = if end.is_some() { page + 1 } else { page };
                while !self.parity_fits(target, b) {
                    target += 1;
                }
                if end.is_some() || target != page {
                    (page, first) = (target, n);
                    placed.push(Placed { page, start: Sp::ZERO });
                    end = Some(piece.extent);
                    continue;
                }
            }
            let mut start = end.map_or(Sp::ZERO, |e| after(e, piece));
            let mut next_page = end.is_some() && start + piece.extent > capacity;
            let pushed = !next_page
                && end.is_some()
                && piece.keep_with_body
                && n + 1 < pieces.len()
                && after(start + piece.extent, &body) + body.extent > capacity
                && !(keep_at_verso && self.place(page).is_some_and(|p| !p.is_recto()));
            if next_page && !piece.keep_with_body {
                self.align_end(&pieces[first..n], &mut placed[first..n], capacity);
            }
            next_page |= pushed;
            if next_page {
                (page, first, start) = (page + 1, n, Sp::ZERO);
            }
            placed.push(Placed { page, start });
            end = Some(start + piece.extent);
        }
        placed
    }

    /// ページ `page_no` が、改ページ `b` で始めてよいページか。
    fn parity_fits(&self, page_no: usize, b: PageBreak) -> bool {
        let recto = self.place(page_no).is_some_and(|p| p.is_recto());
        match b {
            PageBreak::Page => true,
            PageBreak::Recto => recto,
            PageBreak::Verso => !recto,
        }
    }

    /// 版面の末尾にある揃えない要素の並びを、版面の末尾に接するまで送る（前に揃える要素がなければ送らない）。
    fn align_end(&self, pieces: &[Piece], placed: &mut [Placed], capacity: Sp) {
        let Some(last) = pieces.iter().rposition(|p| p.on_grid) else { return };
        let (Some(tail), Some(end)) = (placed.last(), pieces.last()) else { return };
        let shift = capacity - (tail.start + end.extent);
        if last + 1 == pieces.len() || shift <= Sp::ZERO {
            return;
        }
        for p in &mut placed[last + 1..] {
            p.start += shift;
        }
    }
}
