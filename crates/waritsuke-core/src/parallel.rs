//! 並列注（縦組の頭注・脚注、横組の傍注。JLReq §4.2.7）を、ページごとに、領域の中で合印の位置に揃えて置く。
//!
//! 本文のページ分割が済んでから置く（並列注は本文の行の数を変えない）。

use crate::length::Sp;

/// 一つの領域の大きさと、注の行の大きさ。
pub(crate) struct Area {
    /// 領域の行送り方向の大きさ（基本版面の本文部分と同じ）。
    pub capacity: Sp,
    /// 注の一行の大きさ（注の字の大きさ）と行間。異なる注の間も行間だけ空ける。
    pub extent: Sp,
    pub leading: Sp,
}

/// 置いた注の一行：ページ、注の番号、注の中の行の番号、領域の始まりからの位置（行の始まり）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub page: usize,
    pub note: usize,
    pub line: usize,
    pub start: Sp,
}

/// `marks` はページごとの、その領域に置く注（注の番号、合印のある行の始まりの位置）を出てくる順に並べたもの。
/// `lines` は注ごとの行数。
///
/// 各注は合印の行の始まりに揃え、前の注と重なるなら後ろへずらす（§4.2.7 c, d）。領域の末尾からはみ出すなら
/// 末尾から前へ詰め直し、それでも先頭からはみ出すなら、先頭から詰めて入らない行を次のページの領域の先頭に
/// 回す。回した注の後ろに行間を空けた残りが、次のページの注の領域になる。最後のページで回る行は、その後ろの
/// ページに置く。
pub(crate) fn place(area: &Area, marks: &[Vec<(usize, Sp)>], lines: &[usize]) -> Vec<Line> {
    let pitch = area.extent + area.leading;
    let size = |n: usize| Sp(pitch.0 * n as i64) - area.leading;
    let mut out = Vec::new();
    // 回した注（注の番号、最初の行）。
    let mut carry: Vec<(usize, usize)> = Vec::new();
    let mut page = 0;
    while page < marks.len() || !carry.is_empty() {
        // 注（番号、最初の行、行数、揃える位置）。回した注は領域の先頭に揃える。
        let mut items: Vec<(usize, usize, usize, Sp)> =
            carry.drain(..).map(|(note, from)| (note, from, lines[note] - from, Sp::ZERO)).collect();
        items.extend(marks.get(page).into_iter().flatten().map(|&(note, at)| (note, 0, lines[note], at.max(Sp::ZERO))));
        items.retain(|i| i.2 > 0);
        // 前から：揃える位置か、前の注の後ろ。
        let mut starts = Vec::with_capacity(items.len());
        let mut end: Option<Sp> = None;
        for &(_, _, n, at) in &items {
            let s = end.map_or(at, |e| at.max(e + area.leading));
            starts.push(s);
            end = Some(s + size(n));
        }
        // 末尾からはみ出すなら、後ろから前へ詰める。
        if end.is_some_and(|e| e > area.capacity) {
            let mut limit = area.capacity;
            for (s, &(_, _, n, _)) in starts.iter_mut().zip(&items).rev() {
                *s = (*s).min(limit - size(n));
                limit = *s - area.leading;
            }
        }
        // 先頭からもはみ出すなら、先頭から詰めて、入らない行を回す。
        if starts.first().is_some_and(|&s| s < Sp::ZERO) {
            let mut s = Sp::ZERO;
            for (k, &(note, from, n, _)) in items.iter().enumerate() {
                let room = if area.capacity < s + area.extent {
                    0
                } else {
                    ((area.capacity - s - area.extent).0 / pitch.0) as usize + 1
                };
                let fit = room.min(n);
                out.extend((0..fit).map(|j| Line { page, note, line: from + j, start: s + Sp(pitch.0 * j as i64) }));
                if fit < n {
                    carry.push((note, from + fit));
                    carry.extend(items[k + 1..].iter().map(|&(note, from, ..)| (note, from)));
                    break;
                }
                s = s + size(n) + area.leading;
            }
        } else {
            for (&s, &(note, from, n, _)) in starts.iter().zip(&items) {
                out.extend((0..n).map(|j| Line { page, note, line: from + j, start: s + Sp(pitch.0 * j as i64) }));
            }
        }
        page += 1;
    }
    out
}
