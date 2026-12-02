//! 行分割（貪欲・段落最適化）と行の確定（調整量の配分）。
//!
//! 行は段落の箱の範囲 `start..=last`。行の幅は、先頭の空き（段落の始まりなら [`Para::start`]、そうでなければ
//! 前の字間の `head`）、箱の幅、行の途中の字間の `mid`、末尾の空き（段落の終わりなら [`Para::finish`]、
//! そうでなければ後ろの字間の `end`）の和。

use crate::length::Sp;
use crate::para::{DISCRETE_SHRINK, Gap, GlueSpec, Para, SHRINK_STAGES, STRETCH_STAGES};

/// 行分割の方式。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Method {
    /// 追い込み優先の貪欲法（JLReq §3.8.2）。
    Greedy,
    /// 段落全体の費用の和を最小にする（Knuth–Plass の変形）。
    Optimal,
}

/// 行の幅の合計（行の調整の前）。
#[derive(Clone, Copy, Default, Debug)]
struct Sum {
    natural: Sp,
    shrink: [Sp; SHRINK_STAGES],
    stretch: [Sp; STRETCH_STAGES],
    weight: Sp,
}

impl Sum {
    fn add_glue(&mut self, g: &GlueSpec, kern: Sp) {
        self.natural += g.natural + kern;
        for k in 0..SHRINK_STAGES {
            self.shrink[k] += g.shrink[k];
        }
        for k in 0..STRETCH_STAGES {
            self.stretch[k] += g.stretch[k];
        }
        self.weight += g.stretch_weight;
    }

    fn sub(&self, o: &Sum) -> Sum {
        let mut r = *self;
        r.natural -= o.natural;
        for k in 0..SHRINK_STAGES {
            r.shrink[k] -= o.shrink[k];
        }
        for k in 0..STRETCH_STAGES {
            r.stretch[k] -= o.stretch[k];
        }
        r.weight -= o.weight;
        r
    }

    fn min_width(&self) -> Sp {
        self.natural - self.shrink.iter().copied().sum()
    }
}

/// 行の幅を速く求めるための、箱と行の途中の字間の累積和。
struct Prefix {
    /// `acc[i]`：箱 `0..i` と字間 `0..i`（箱 i の前まで）の和。
    acc: Vec<Sum>,
}

impl Prefix {
    fn new(p: &Para) -> Prefix {
        let mut acc = Vec::with_capacity(p.units.len() + 1);
        let mut s = Sum::default();
        acc.push(s);
        for (i, u) in p.units.iter().enumerate() {
            s.natural += u.width;
            if let Some(seam) = p.seams.get(i) {
                s.add_glue(p.glue(seam.mid), seam.mid.kern);
            }
            acc.push(s);
        }
        Prefix { acc }
    }

    /// 行 `start..=last` の幅の合計。ぶら下げ（[`hangs`]）なら、最後の箱と末尾の空きを含めない。
    fn line(&self, p: &Para, start: usize, last: usize, measure: Sp) -> Sum {
        let s = self.plain(p, start, last);
        if p.units[last].hang > Sp::ZERO && s.min_width() > measure {
            let hanged = self.hanged(p, start, last, s);
            if hanged.min_width() <= measure {
                return hanged;
            }
        }
        s
    }

    /// ぶら下げたときの幅：最後の箱の幅と末尾の空きを除く。
    fn hanged(&self, p: &Para, _start: usize, last: usize, s: Sum) -> Sum {
        let mut out = Sum { natural: p.units[last].hang, ..Sum::default() };
        let (_, end) = edges(p, last, last);
        out.add_glue(p.glue(end), end.kern);
        s.sub(&out)
    }

    fn plain(&self, p: &Para, start: usize, last: usize) -> Sum {
        // 箱 start..=last と、その間の字間 start..last。
        let mut s = self.acc[last + 1].sub(&self.acc[start]);
        if let Some(seam) = p.seams.get(last) {
            // acc[last + 1] は字間 last（行の外）を含むので除く。
            let mut out = Sum::default();
            out.add_glue(p.glue(seam.mid), seam.mid.kern);
            s = s.sub(&out);
        }
        // 最後の箱の前の字間は、行末の形（`before_end`）にする。
        if last > start {
            let seam = &p.seams[last - 1];
            let mut out = Sum::default();
            out.add_glue(p.glue(seam.mid), seam.mid.kern);
            s = s.sub(&out);
            s.add_glue(p.glue(seam.before_end), seam.before_end.kern);
        }
        let (head, end) = edges(p, start, last);
        s.add_glue(p.glue(head), head.kern);
        s.add_glue(p.glue(end), end.kern);
        // 割注の部分は、二行に分けた幅で数える。
        for (id, a, b) in p.warichu_segments(start, last) {
            let ends_line = p.warichu[id].first + b - 1 == last;
            s.natural += p.warichu_extra(id, a, b, ends_line);
        }
        s
    }
}

/// 行 `start..=last` の末尾の句点・読点をぶら下げるか（JLReq §2.5.1）。ぶら下げ組で、末尾の箱がぶら下げて
/// よい字であり、ぶら下げないと収まらず、ぶら下げれば収まるとき。
fn hangs(p: &Para, pre: &Prefix, start: usize, last: usize, measure: Sp) -> bool {
    if p.units[last].hang == Sp::ZERO {
        return false;
    }
    let s = pre.plain(p, start, last);
    s.min_width() > measure && pre.hanged(p, start, last, s).min_width() <= measure
}

/// 行の先頭と末尾の空き。
fn edges(p: &Para, start: usize, last: usize) -> (Gap, Gap) {
    let head = if start == 0 { p.start } else { p.seams[start - 1].head };
    let end = if last + 1 == p.units.len() { p.finish } else { p.seams[last].end };
    (head, end)
}

/// 箱 `last` の後ろで改行してよいか（段落の最後の箱は常によい）。
fn can_end(p: &Para, last: usize) -> bool {
    last + 1 == p.units.len() || p.seams[last].breakable
}

/// 行の費用。最終行は行長に揃えない（延ばさない）ので、詰めるときだけ費用がかかる。
/// 収まらない（詰めても行長を超える）行は `None`。
fn line_cost(s: &Sum, measure: Sp, last_line: bool) -> Option<u64> {
    if s.min_width() > measure {
        return None;
    }
    let need = measure - s.natural;
    // 段階ごとの重み。後の段階ほど大きくする（優先順位の低い調整を避ける）。
    const SHRINK_W: [u64; SHRINK_STAGES] = [1, 1, 1, 2, 3, 4];
    const STRETCH_W: [u64; STRETCH_STAGES + 1] = [1, 2, 4, 16];
    let mut badness: u64 = 0;
    if need < Sp::ZERO {
        let mut rest = -need;
        for k in 0..SHRINK_STAGES {
            if rest <= Sp::ZERO {
                break;
            }
            let cap = s.shrink[k];
            if cap == Sp::ZERO {
                continue;
            }
            let used = if DISCRETE_SHRINK[k] { cap } else { rest.min(cap) };
            badness += SHRINK_W[k] * cube_ratio(used, cap);
            rest -= used;
        }
    } else if !last_line && need > Sp::ZERO {
        let mut rest = need;
        for k in 0..STRETCH_STAGES {
            let cap = s.stretch[k];
            if rest <= Sp::ZERO || cap == Sp::ZERO {
                continue;
            }
            let used = rest.min(cap);
            badness += STRETCH_W[k] * cube_ratio(used, cap);
            rest -= used;
        }
        if rest > Sp::ZERO {
            // 第 4 段階：重み（字の大きさ）の四分を 1 とした比で測る。空ける所がなければ非常に悪い。
            badness +=
                if s.weight > Sp::ZERO { STRETCH_W[3] * cube_ratio(rest, Sp(s.weight.0 / 4)) } else { 1_000_000 };
        }
    }
    // TeX と同じく、行ごとの費用（10）を足して二乗する（行数の少ない方を好む）。
    let b = badness.min(1_000_000) + 10;
    Some(b * b)
}

/// `100 × (used / cap)³`。
fn cube_ratio(used: Sp, cap: Sp) -> u64 {
    let (u, c) = (i128::from(used.0), i128::from(cap.0.max(1)));
    let v = 100 * u * u * u / (c * c * c);
    v.clamp(0, 1_000_000) as u64
}

/// 段落を行に分ける。戻り値は各行の最後の箱の番号。収まらない行は、はみ出したまま返す
/// （[`set_line`] の `overflow` で分かる）。
pub(crate) fn break_lines(p: &Para, measure: Sp, method: Method) -> Vec<usize> {
    let n = p.units.len();
    if n == 0 {
        return vec![];
    }
    let pre = Prefix::new(p);
    match method {
        Method::Greedy => greedy(p, &pre, measure),
        Method::Optimal => optimal(p, &pre, measure),
    }
}

/// 追い込み優先：行頭から、最大まで詰めて収まる最も遠い改行の位置を選ぶ。収まる位置がなければ、最初の
/// 改行の位置で切る（はみ出す行になる）。
fn greedy(p: &Para, pre: &Prefix, measure: Sp) -> Vec<usize> {
    let n = p.units.len();
    let mut ends = Vec::new();
    let mut start = 0;
    while start < n {
        let mut best = None;
        let mut first = None;
        for last in start..n {
            if !can_end(p, last) {
                continue;
            }
            first.get_or_insert(last);
            if pre.line(p, start, last, measure).min_width() <= measure {
                best = Some(last);
            } else if best.is_some() {
                break;
            }
        }
        let last = best.or(first).expect("段落の最後の箱では常に改行できる");
        ends.push(last);
        start = last + 1;
    }
    ends
}

/// 段落全体の費用の和を最小にする。後ろから動的計画法で求め、費用の等しい解の中では改行の位置の列が
/// 辞書式で最小のものを選ぶ（正準な解。差分組版と全体組版の結果を一致させるため）。
fn optimal(p: &Para, pre: &Prefix, measure: Sp) -> Vec<usize> {
    let n = p.units.len();
    // best[i]：箱 i から始まる残りの、（費用、次の行の最後の箱）。
    let mut best: Vec<(u64, usize)> = vec![(0, 0); n + 1];
    for start in (0..n).rev() {
        let mut choice: Option<(u64, usize)> = None;
        let mut first = None;
        for last in start..n {
            if !can_end(p, last) {
                continue;
            }
            first.get_or_insert(last);
            let s = pre.line(p, start, last, measure);
            let Some(c) = line_cost(&s, measure, last + 1 == n) else {
                if s.min_width() > measure {
                    break;
                }
                continue;
            };
            let total = c.saturating_add(best[last + 1].0);
            if choice.is_none_or(|(b, _)| total < b) {
                choice = Some((total, last));
            }
        }
        // 収まる行がなければ、最初の改行の位置で切る（はみ出す行）。
        best[start] = choice.unwrap_or_else(|| {
            let last = first.expect("段落の最後の箱では常に改行できる");
            (u64::MAX / 4 + best[last + 1].0.min(u64::MAX / 4), last)
        });
    }
    let mut ends = Vec::new();
    let mut start = 0;
    while start < n {
        let last = best[start].1;
        ends.push(last);
        start = last + 1;
    }
    ends
}

/// 行 `start..=last` の費用（改行できない位置や収まらない行は `None`）。試験で、段落最適化の結果を
/// 全数探索と比べるのに使う。
#[cfg(test)]
pub(crate) fn single_line_cost(p: &Para, measure: Sp, start: usize, last: usize) -> Option<u64> {
    if !can_end(p, last) {
        return None;
    }
    line_cost(&Prefix::new(p).line(p, start, last, measure), measure, last + 1 == p.units.len())
}

/// 確定した行：各箱の行の方向の位置と、行がはみ出したかどうか。
#[derive(Debug)]
pub(crate) struct SetLine {
    pub start: usize,
    pub last: usize,
    /// 箱 `start..=last` の、行頭からの位置。
    pub positions: Vec<Sp>,
    /// 行長を超えた量（はみ出し）。0 なら収まっている。
    pub overflow: Sp,
}

/// 行 `start..=last` の字間に調整量を配り、箱の位置を決める。
pub(crate) fn set_line(p: &Para, start: usize, last: usize, measure: Sp) -> SetLine {
    let last_line = last + 1 == p.units.len();
    // 字間の列：先頭、行の途中、末尾。
    let (head, end) = edges(p, start, last);
    // ぶら下げるときは、末尾の空きを 0 にし、最後の箱の幅を行長に数えない。
    let hang = hangs(p, &Prefix::new(p), start, last, measure);
    let mut gaps: Vec<Gap> = Vec::with_capacity(last - start + 2);
    gaps.push(head);
    gaps.extend(
        p.seams[start..last].iter().enumerate().map(|(k, s)| if start + k + 1 == last { s.before_end } else { s.mid }),
    );
    gaps.push(if hang { Gap { glue: p.zero_glue(), kern: Sp::ZERO } } else { end });
    let mut widths: Vec<Sp> = gaps.iter().map(|g| p.glue(*g).natural + g.kern).collect();
    // 割注の部分は、二行に分けた幅との差を、部分の後ろの字間に足す（`para::warichu_layout` と同じ値）。
    for (id, a, b) in p.warichu_segments(start, last) {
        let end_unit = p.warichu[id].first + b - 1;
        widths[end_unit - start + 1] += p.warichu_extra(id, a, b, end_unit == last);
    }
    let hanged = if hang { p.units[last].hang } else { Sp::ZERO };
    let natural: Sp =
        widths.iter().copied().sum::<Sp>() + p.units[start..=last].iter().map(|u| u.width).sum::<Sp>() - hanged;
    let mut rest = measure - natural;
    // 詰める。
    if rest < Sp::ZERO {
        let mut need = -rest;
        for (k, discrete) in DISCRETE_SHRINK.iter().enumerate() {
            if need <= Sp::ZERO {
                break;
            }
            let caps: Vec<Sp> = gaps.iter().map(|g| p.glue(*g).shrink[k]).collect();
            let total: Sp = caps.iter().copied().sum();
            if total == Sp::ZERO {
                continue;
            }
            let used = if *discrete { total } else { need.min(total) };
            distribute(&mut widths, &caps, total, -used);
            need -= used;
        }
        rest = -need;
    }
    // 空ける（最終行は空けない）。
    if rest > Sp::ZERO && !last_line {
        let mut need = rest;
        for k in 0..STRETCH_STAGES {
            let caps: Vec<Sp> = gaps.iter().map(|g| p.glue(*g).stretch[k]).collect();
            let total: Sp = caps.iter().copied().sum();
            if need <= Sp::ZERO || total == Sp::ZERO {
                continue;
            }
            let used = need.min(total);
            distribute(&mut widths, &caps, total, used);
            need -= used;
        }
        if need > Sp::ZERO {
            let caps: Vec<Sp> = gaps.iter().map(|g| p.glue(*g).stretch_weight).collect();
            let total: Sp = caps.iter().copied().sum();
            if total > Sp::ZERO {
                distribute(&mut widths, &caps, total, need);
                need = Sp::ZERO;
            }
        }
        rest = need;
    }
    let mut positions = Vec::with_capacity(last - start + 1);
    let mut pen = widths[0];
    for (k, u) in p.units[start..=last].iter().enumerate() {
        positions.push(pen);
        pen += u.width + widths[k + 1];
    }
    SetLine { start, last, positions, overflow: (-rest).max(Sp::ZERO) }
}

/// `amount` を `caps` に比例して `widths` に配る（端数は最後の字間へ）。
fn distribute(widths: &mut [Sp], caps: &[Sp], total: Sp, amount: Sp) {
    let mut given = Sp::ZERO;
    let last = caps.iter().rposition(|c| *c != Sp::ZERO).expect("配り先がある");
    for (k, c) in caps.iter().enumerate() {
        if *c == Sp::ZERO {
            continue;
        }
        let share = if k == last {
            amount - given
        } else {
            Sp((i128::from(amount.0) * i128::from(c.0) / i128::from(total.0)) as i64)
        };
        widths[k] += share;
        given += share;
    }
}
