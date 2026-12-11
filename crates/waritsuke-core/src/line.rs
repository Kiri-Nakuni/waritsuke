//! 行分割（貪欲・段落最適化）と行の確定（調整量の配分）。
//!
//! 行は段落の箱の範囲 `start..=last`。行の幅は、先頭の空き（段落の始まりなら [`Para::start`]、そうでなければ
//! 前の字間の `head`）、箱の幅、行の途中の字間の `mid`、末尾の空き（段落の終わりなら [`Para::finish`]、
//! そうでなければ後ろの字間の `end`）の和。

use crate::doc::Align;
use crate::doc::TabAlign;
use crate::length::Sp;
use crate::para::{DISCRETE_SHRINK, Gap, GlueSpec, Para, SHRINK_STAGES, STRETCH_STAGES, Tabs};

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
pub(crate) struct Prefix {
    /// `acc[i]`：箱 `0..i` と字間 `0..i`（箱 i の前まで）の和。
    acc: Vec<Sum>,
    /// `boxes[i]`：箱 `0..i` の幅の和（段落末尾処理で、行の字数を測る）。
    boxes: Vec<Sp>,
}

impl Prefix {
    pub fn new(p: &Para) -> Prefix {
        let mut acc = Vec::with_capacity(p.units.len() + 1);
        let mut boxes = vec![Sp::ZERO];
        let mut s = Sum::default();
        acc.push(s);
        for (i, u) in p.units.iter().enumerate() {
            s.natural += u.width;
            if let Some(seam) = p.seams.get(i) {
                s.add_glue(p.glue(seam.mid), seam.mid.kern);
            }
            acc.push(s);
            boxes.push(boxes[i] + u.width);
        }
        Prefix { acc, boxes }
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

/// 箱 `last` の後ろが強制改行か。
fn forced(p: &Para, last: usize) -> bool {
    p.seams.get(last).is_some_and(|s| s.forced)
}

/// 行を空ける処理で行長に揃えるか。両端揃えの最終行と強制改行の前の行、行頭・中央・行末そろえの行、行末寄せの
/// 空きのある行は揃えない。
fn stretches(p: &Para, start: usize, last: usize) -> bool {
    if (start..last).any(|u| p.seams[u].fill) {
        return false;
    }
    match p.align {
        Align::Justify => last + 1 < p.units.len() && !forced(p, last),
        Align::Distribute => true,
        _ => false,
    }
}

/// 行の悪さと適合の組（TeX と同じ四つ：0 とても緩い、1 緩い、2 ちょうど、3 きつい）。揃えない行は、
/// 詰めるときだけ悪さがある。収まらない（詰めても行長を超える）行は `None`。
fn line_badness(s: &Sum, measure: Sp, stretch: bool) -> Option<(u64, u8)> {
    if s.min_width() > measure {
        return None;
    }
    let need = measure - s.natural;
    // 詰める段階ごとの重み。後の段階ほど大きくする（優先順位の低い調整を避ける）。空ける側は下の STRETCH_V
    // （段階 1〜4 に全量が回るときの重み 1・2・4・16 の差分）。
    const SHRINK_W: [u64; SHRINK_STAGES] = [1, 1, 1, 2, 3, 4];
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
    } else if stretch && need > Sp::ZERO {
        // 段階 k 以降に回る量（空ける量から段階 1〜k−1 の容量を引いたもの）を、重み（字の大きさ）の四分を 1 と
        // した比で測り、STRETCH_W の差分で重みを付けて足す。全量が段階 k に回る行は STRETCH_W[k] × 100 × 比³。
        // 段階ごとの容量で測ると、小さい段階を使い切るだけで 100 が付き、行を延ばすと悪さが増えることがある。
        // この形なら、行を延ばす（空ける量が減り、容量と重みが増える）と悪さは増えない。重みのない行には空け
        // られる字間がない（空けられる字間は必ず重みを足す）ので、非常に悪い。
        const STRETCH_V: [u64; STRETCH_STAGES + 1] = [1, 1, 2, 12];
        if s.weight > Sp::ZERO {
            let scale = Sp(s.weight.0 / 4);
            let mut before = Sp::ZERO;
            for (k, v) in STRETCH_V.iter().enumerate() {
                badness += v * cube_ratio((need - before).max(Sp::ZERO), scale);
                if let Some(cap) = s.stretch.get(k) {
                    before += *cap;
                }
            }
        } else {
            badness = 1_000_000;
        }
    }
    let badness = badness.min(1_000_000);
    let fitness = match (need < Sp::ZERO, badness) {
        (true, b) if b > 12 => 3,
        (false, b) if stretch && b > 99 => 0,
        (false, b) if stretch && b > 12 => 1,
        _ => 2,
    };
    Some((badness, fitness))
}

/// ハイフンで終わる行の罰（TeX の \hyphenpenalty）。
const HYPHEN_PENALTY: u64 = 50;
/// ハイフンで終わる行が続くとき（\doublehyphendemerits）。
const DOUBLE_HYPHEN_DEMERITS: u64 = 10_000;
/// 最終行の前の行がハイフンで終わるとき（\finalhyphendemerits）。
const FINAL_HYPHEN_DEMERITS: u64 = 5_000;
/// 隣り合う行の適合の組が二つ以上離れるとき（\adjdemerits）。
const ADJ_DEMERITS: u64 = 10_000;
/// 段落の最終行が、段落末尾処理の字数に満たないとき。
const WIDOW_DEMERITS: u64 = 100_000_000;

/// 行ごとの費用：TeX と同じく、行ごとの費用（10）を悪さに足して二乗し、改行の罰の二乗を足す。
fn line_demerits(badness: u64, penalty: u64) -> u64 {
    let b = badness + 10;
    b * b + penalty * penalty
}

/// 箱 `last` の後ろで改行する罰：任意の改行位置に書いた罰、なければハイフンで終わる行の罰か 0。
fn break_penalty(p: &Para, last: usize, hyphen: bool) -> u64 {
    let given = p.seams.get(last).and_then(|s| s.disc).and_then(|d| p.discs[d as usize].penalty);
    given.map_or(if hyphen { HYPHEN_PENALTY } else { 0 }, u64::from)
}

/// 行 `start..=last` の費用の内訳：（行ごとの費用、適合の組、ハイフンで終わるか）。収まらなければ `None`。
fn line_cost(p: &Para, pre: &Prefix, start: usize, last: usize, measure: Sp) -> Option<(u64, u8, bool)> {
    let s = pre.line(p, start, last, measure);
    let (badness, fitness) = line_badness(&s, measure, stretches(p, start, last))?;
    let hyphen = last + 1 < p.units.len() && p.seams[last].hyphen;
    let mut d = line_demerits(badness, if last + 1 < p.units.len() { break_penalty(p, last, hyphen) } else { 0 });
    // 段落末尾処理：最終行が短すぎる（行が二行以上のとき）。
    if last + 1 == p.units.len() && start > 0 && pre.boxes[last + 1] - pre.boxes[start] < p.widow {
        d = d.saturating_add(WIDOW_DEMERITS);
    }
    Some((d, fitness, hyphen))
}

/// 空白を残して組む段落（[`Para::verbatim`]）の行分け：行長を超える前で改行する。行の中の空白の後ろ（`soft`）
/// のうち最後のものを先に選び、なければ超える字の前で改行する。改行できない段落（折り返さない）は一行。
fn verbatim_lines(p: &Para, pre: &Prefix, soft: &[bool], measure: Sp) -> Vec<usize> {
    let n = p.units.len();
    if p.seams.iter().all(|s| !s.breakable) {
        return vec![n - 1];
    }
    let mut ends = Vec::new();
    let mut start = 0;
    while start < n {
        let m = measure - p.line_indent(ends.len());
        let mut last = n - 1;
        let mut after_space = None;
        for (k, &space) in soft.iter().enumerate().skip(start) {
            if k > start && pre.line(p, start, k, m).natural > m {
                last = after_space.unwrap_or(k - 1);
                break;
            }
            if space {
                after_space = Some(k);
            }
        }
        ends.push(last);
        start = last + 1;
    }
    ends
}

/// `100 × (used / cap)³`。
fn cube_ratio(used: Sp, cap: Sp) -> u64 {
    let (u, c) = (i128::from(used.0), i128::from(cap.0.max(1)));
    let v = 100 * u * u * u / (c * c * c);
    v.clamp(0, 1_000_000) as u64
}

/// 段落を行に分ける。戻り値は各行の最後の箱の番号。収まらない行は、はみ出したまま返す
/// （[`set_line`] の `overflow` で分かる）。行 `j` の行長は `measure` から [`Para::line_indent`] を引いたもの。
pub(crate) fn break_lines(p: &Para, measure: Sp, method: Method) -> Vec<usize> {
    let n = p.units.len();
    if n == 0 {
        return vec![];
    }
    if let Some(tabs) = &p.tabs {
        return tab_lines(p, tabs, measure).iter().map(|l| l.last).collect();
    }
    let pre = Prefix::new(p);
    if let Some(soft) = &p.verbatim {
        return verbatim_lines(p, &pre, soft, measure);
    }
    match method {
        Method::Greedy => greedy(p, &pre, measure),
        Method::Optimal => optimal(p, &pre, measure),
    }
}

/// 改行の位置 `ends` の行を確定する（行 `j` は [`Para::line_indent`] だけ下げる）。
pub(crate) fn set_lines(p: &Para, ends: &[usize], measure: Sp) -> Vec<SetLine> {
    if let Some(tabs) = &p.tabs {
        let lines = tab_lines(p, tabs, measure);
        debug_assert!(lines.iter().map(|l| l.last).eq(ends.iter().copied()), "タブの段落の行分けは一通り");
        return lines;
    }
    let mut start = 0;
    let mut out = Vec::with_capacity(ends.len());
    for (j, &last) in ends.iter().enumerate() {
        let indent = p.line_indent(j);
        let mut set = set_line(p, start, last, measure - indent);
        for x in &mut set.positions {
            *x += indent;
        }
        out.push(set);
        start = last + 1;
    }
    out
}

/// 追い込み優先：行頭から、最大まで詰めて収まる最も遠い改行の位置を選ぶ。収まる位置がなければ、最初の
/// 改行の位置で切る（はみ出す行になる）。段落末尾処理：最終行が短すぎれば、前の行から字を追い出す。
fn greedy(p: &Para, pre: &Prefix, measure: Sp) -> Vec<usize> {
    let n = p.units.len();
    let m = |j: usize| measure - p.line_indent(j);
    let mut ends = Vec::new();
    let mut start = 0;
    while start < n {
        let measure = m(ends.len());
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
            // 強制改行を越えて行を延ばさない。
            if forced(p, last) {
                break;
            }
        }
        let last = best.or(first).expect("段落の最後の箱では常に改行できる");
        ends.push(last);
        start = last + 1;
    }
    let k = ends.len();
    if p.widow > Sp::ZERO && k >= 2 {
        let prev_start = if k >= 3 { ends[k - 3] + 1 } else { 0 };
        let short = |from: usize| pre.boxes[n] - pre.boxes[from] < p.widow;
        if short(ends[k - 2] + 1) && !forced(p, ends[k - 2]) {
            // 前の行の終わりを前へずらす（前の行が空けて収まり、最終行も収まる、最も遠い位置）。
            let found = (prev_start..ends[k - 2]).rev().find(|&e| {
                can_end(p, e)
                    && line_cost(p, pre, prev_start, e, m(k - 2)).is_some()
                    && pre.line(p, e + 1, n - 1, m(k - 1)).min_width() <= m(k - 1)
                    && !short(e + 1)
            });
            if let Some(e) = found {
                ends[k - 2] = e;
            }
        }
    }
    ends
}

/// 段落最適化の状態の数：適合の組 4 × ハイフン 2。
const STATES: usize = 8;

fn state(fitness: u8, hyphen: bool) -> usize {
    usize::from(fitness) * 2 + usize::from(hyphen)
}

/// 段落最適化の表の一行：前の行の状態ごとの、箱 `start` から始まる残りの（費用、次の行の最後の箱、その行の
/// 状態）。
type Row = [(u64, usize, usize); STATES];

/// 段落全体の費用の和を最小にする（Knuth–Plass の変形）。後ろから動的計画法で求める。状態は前の行の
/// （適合の組、ハイフンで終わるか）で、隣り合う行の適合の差とハイフンの連続に費用を足す。費用の等しい解の
/// 中では、改行の位置の列が辞書式で最小のものを選ぶ（正準な解。差分組版と全体組版の結果を一致させるため）。
///
/// 行長が行ごとに違う最初の行（[`Para::line_indent`]、本文を回り込ませる行）は、行の番号ごとに表を作る：行 `j`
/// の表は行 `j + 1` の表（その先は行長の同じ行の表）を引く。
fn optimal(p: &Para, pre: &Prefix, measure: Sp) -> Vec<usize> {
    let n = p.units.len();
    // 行長の同じ行の表。
    let mut base: Vec<Row> = vec![[(0, n, 0); STATES]; n + 1];
    for start in (0..n).rev() {
        let row = optimal_row(p, pre, start, measure, |i, s| base[i][s].0);
        base[start] = row;
    }
    // 行長の違う行の表（行 0 から）。
    let shaped = p.run_around.map_or(0, |(k, _)| k);
    let mut layers: Vec<Vec<Row>> = Vec::with_capacity(shaped);
    for j in (0..shaped).rev() {
        let next = layers.last().unwrap_or(&base);
        let mut t: Vec<Row> = vec![[(0, n, 0); STATES]; n + 1];
        for (start, slot) in t.iter_mut().enumerate().take(n) {
            *slot = optimal_row(p, pre, start, measure - p.line_indent(j), |i, s| next[i][s].0);
        }
        layers.push(t);
    }
    layers.reverse();
    let mut ends = Vec::new();
    let mut start = 0;
    let mut s = FIRST_STATE;
    while start < n {
        let table = layers.get(ends.len()).unwrap_or(&base);
        let (_, last, next) = table[start][s];
        ends.push(last);
        start = last + 1;
        s = next;
    }
    ends
}

/// 行の候補：行の最後の箱、行ごとの費用、行の状態（[`state`]：適合の組とハイフン）。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Candidate {
    pub last: usize,
    pub demerits: u64,
    pub state: usize,
}

/// 箱 `start` から始まる行の候補（行の最後の箱の小さい順）。収まる行がなければ、最初の改行の位置で切る
/// はみ出す行一つ（費用は [`OVERFULL`]、状態は「ちょうど」）。段落最適化と文書全体最適化が使う。
pub(crate) fn candidates(p: &Para, pre: &Prefix, start: usize, measure: Sp) -> Vec<Candidate> {
    let n = p.units.len();
    let mut out = Vec::new();
    let mut first = None;
    for last in start..n {
        if !can_end(p, last) {
            continue;
        }
        first.get_or_insert(last);
        match line_cost(p, pre, start, last, measure) {
            Some((demerits, fitness, hyphen)) => out.push(Candidate { last, demerits, state: state(fitness, hyphen) }),
            None if pre.line(p, start, last, measure).min_width() > measure => break,
            None => {}
        }
        if forced(p, last) {
            break;
        }
    }
    if out.is_empty() {
        let last = first.expect("段落の最後の箱では常に改行できる");
        out.push(Candidate { last, demerits: OVERFULL, state: state(2, false) });
    }
    out
}

/// はみ出す行の費用（どの収まる組み方よりも大きい）。
pub(crate) const OVERFULL: u64 = u64::MAX / 4;

/// 段落の最初の行の前の状態（前の行がないとき）。
pub(crate) const FIRST_STATE: usize = 4; // state(2, false)

/// 前の行の状態 `prev` から状態 `next` の行へ移るときに足す費用（隣り合う行の適合の差とハイフンの連続）。
/// `final_line` はその行が段落の最終行か。
pub(crate) fn transition(prev: usize, next: usize, final_line: bool) -> u64 {
    let (prev_fitness, prev_hyphen) = ((prev / 2) as u8, prev % 2 == 1);
    let (fitness, hyphen) = ((next / 2) as u8, next % 2 == 1);
    let mut t = 0;
    if prev_fitness.abs_diff(fitness) > 1 {
        t += ADJ_DEMERITS;
    }
    if prev_hyphen && hyphen {
        t += DOUBLE_HYPHEN_DEMERITS;
    }
    if prev_hyphen && final_line {
        t += FINAL_HYPHEN_DEMERITS;
    }
    t
}

/// 段落最適化の表の、箱 `start` から始まる行の一行。`rest(i, s)` は、状態 `s` の行の後ろの、箱 `i` から始まる
/// 残りの費用。
fn optimal_row(p: &Para, pre: &Prefix, start: usize, measure: Sp, rest: impl Fn(usize, usize) -> u64) -> Row {
    let n = p.units.len();
    // 揃えない段落（行頭・中央・行末そろえ）は、行の悪さが詰めたときにしかないので、同じ費用の改行が多い。
    // そのときは後ろの改行（前の行を長くする。行頭から詰める）を選ぶ。
    let fill = !matches!(p.align, Align::Justify | Align::Distribute);
    let mut row: Row = [(u64::MAX, n, 0); STATES];
    for c in candidates(p, pre, start, measure) {
        let after = rest(c.last + 1, c.state);
        for (prev, slot) in row.iter_mut().enumerate() {
            let total = if c.demerits == OVERFULL {
                OVERFULL + after.min(OVERFULL)
            } else {
                (c.demerits + transition(prev, c.state, c.last + 1 == n)).saturating_add(after)
            };
            if slot.0 == u64::MAX || total < slot.0 || (fill && total == slot.0) {
                *slot = (total, c.last, c.state);
            }
        }
    }
    row
}

/// 行 `start..=last` の費用の内訳（行ごとの費用、適合の組、ハイフンで終わるか）。改行できない位置や収まらない
/// 行は `None`。試験で、段落最適化の結果を全数探索と比べるのに使う。
#[cfg(test)]
pub(crate) fn single_line_cost(p: &Para, measure: Sp, start: usize, last: usize) -> Option<(u64, u8, bool)> {
    if !can_end(p, last) || (start..last).any(|u| forced(p, u)) {
        return None;
    }
    line_cost(p, &Prefix::new(p), start, last, measure)
}

/// 行 `start..=last` の悪さと、空ける量（負なら詰める量）。揃えない行・改行できない位置・収まらない行は
/// `None`（試験用：悪さの単調性を確かめる）。
#[cfg(test)]
pub(crate) fn single_line_badness(p: &Para, measure: Sp, start: usize, last: usize) -> Option<(u64, Sp)> {
    if !can_end(p, last) || (start..last).any(|u| forced(p, u)) || !stretches(p, start, last) {
        return None;
    }
    let s = Prefix::new(p).line(p, start, last, measure);
    line_badness(&s, measure, true).map(|(b, _)| (b, measure - s.natural))
}

/// 前の行の状態（適合の組、ハイフン）から、次の行の状態と最終行かどうかで足す費用（試験用）。
#[cfg(test)]
pub(crate) fn transition_demerits(prev: (u8, bool), next: (u8, bool), final_line: bool) -> u64 {
    let mut t = 0;
    if prev.0.abs_diff(next.0) > 1 {
        t += ADJ_DEMERITS;
    }
    if prev.1 && next.1 {
        t += DOUBLE_HYPHEN_DEMERITS;
    }
    if prev.1 && final_line {
        t += FINAL_HYPHEN_DEMERITS;
    }
    t
}

/// 箱 `start..=last` を一行に組んだときの、調整しない長さ（行頭・行末の空きを含む）。
pub(crate) fn range_natural_width(p: &Para, start: usize, last: usize) -> Sp {
    Prefix::new(p).line(p, start, last, Sp(i64::MAX / 4)).natural
}

/// 段落を、`cut` が真の字間ですべて改行したときの、最も長い行の調整しない長さ（表の列の幅を決める）。強制改行
/// だけで切れば中身の自然な幅、改行できる所すべてで切れば、それより縮められない幅。
pub(crate) fn widest_segment(p: &Para, cut: impl Fn(&crate::para::Seam) -> bool) -> Sp {
    let n = p.units.len();
    let prefix = Prefix::new(p);
    let (mut start, mut widest) = (0, Sp::ZERO);
    for k in 0..n {
        if k + 1 == n || p.seams.get(k).is_some_and(&cut) {
            widest = widest.max(prefix.line(p, start, k, Sp(i64::MAX / 4)).natural);
            start = k + 1;
        }
    }
    widest
}

/// 強制改行だけで分けた行の終わり（[`break_lines`] と同じ形。折り返さない行の並び）。
pub(crate) fn forced_ends(p: &Para) -> Vec<usize> {
    let n = p.units.len();
    (0..n).filter(|&k| k + 1 == n || p.seams.get(k).is_some_and(|s| s.forced)).collect()
}

/// 段落を強制改行だけで分けて組んだ行ごとの、字 `c` の前と後ろの長さ（`c` がない行、`c` が `None` なら全体が前）。
/// 表の字の位置・数値でそろえる列の幅を決める（そろえたときに要る長さは、前の最大と後ろの最大の和）。
pub(crate) fn aligned_segments(p: &Para, c: Option<char>) -> Vec<(Sp, Sp)> {
    if p.units.is_empty() {
        return Vec::new();
    }
    let measure = widest_segment(p, |seam| seam.forced);
    set_lines(p, &forced_ends(p), measure)
        .iter()
        .map(|set| {
            let w = set_width(p, set);
            let o = c.and_then(|c| char_position(p, set, c)).unwrap_or(w);
            (o, w - o)
        })
        .collect()
}

/// 確定した行 `set` の、行頭から最後の字の終わりまでの長さ。
pub(crate) fn set_width(p: &Para, set: &SetLine) -> Sp {
    set.positions.last().map_or(Sp::ZERO, |&x| x + p.units[set.last].width)
}

/// 確定した行 `set` の中の最初の字 `c` の、行頭からの位置。
pub(crate) fn char_position(p: &Para, set: &SetLine, c: char) -> Option<Sp> {
    char_offset(p, set.start..set.last + 1, &set.positions, c)
}

/// 段落の全体を一行に組んだときの、調整しない長さ（割注・ぶら下げは考えない。ページの飾りの短い文字列用）。
pub(crate) fn natural_width(p: &Para) -> Sp {
    let n = p.units.len();
    if n == 0 {
        return Sp::ZERO;
    }
    let inner = p.seams[..n - 1].iter().enumerate().map(|(k, s)| if k + 2 == n { s.before_end } else { s.mid });
    let gaps: Sp = std::iter::once(p.start)
        .chain(inner)
        .chain(std::iter::once(p.finish))
        .map(|g| p.glue(g).natural + g.kern)
        .sum();
    gaps + p.units.iter().map(|u| u.width).sum::<Sp>()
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
    /// タブのリーダーで埋める範囲（行頭からの位置）。
    pub fills: Vec<Fill>,
}

/// タブのリーダーで埋める範囲：行頭からの `from..to` を、タブ位置 `stop`（[`Tabs::stops`] の番号）のリーダーで
/// 埋める。
#[derive(Debug)]
pub(crate) struct Fill {
    pub from: Sp,
    pub to: Sp,
    pub stop: usize,
}

/// タブ処理の対象の文字列：箱 `a..b`（空もある）と、前のタブ記号の有無と、前の強制改行の有無。
struct Segment {
    a: usize,
    b: usize,
    tabbed: bool,
    newline: bool,
}

/// タブ記号のある段落を、行頭から順に詰めて組む（JLReq §3.6.3）。字間はベタ（字間の空きの自然の幅）で、行を
/// 伸ばさない。
///
/// - タブ記号の後ろの文字列を、まだ使っていないタブ位置のうち、行頭からの位置がそこまで組んだ末尾以降の最初の
///   ものに合わせる（はみ出した文字列の後ろは、その末尾以降の最初のタブ位置）。
/// - 合わせた結果が前の文字列と重なるなら、前の文字列の末尾に続ける。
/// - 合わせるタブ位置が残っていなければ、次の行の最初のタブ位置から合わせる。
/// - 文字列が行長を超えるなら、文字列の中の改行できる字間で次の行へ送る（次の行は行頭から）。
fn tab_lines(p: &Para, tabs: &Tabs, measure: Sp) -> Vec<SetLine> {
    let n = p.units.len();
    if n == 0 {
        return vec![];
    }
    let mut segments = Vec::new();
    let push = |segments: &mut Vec<Segment>, tabs: u16, a: usize, b: usize, newline: bool| {
        for t in 1..tabs {
            segments.push(Segment { a, b: a, tabbed: true, newline: newline && t == 1 });
        }
        segments.push(Segment { a, b, tabbed: tabs > 0, newline: newline && tabs <= 1 });
    };
    let (mut before, mut newline, mut a) = (tabs.lead, false, 0);
    for k in 0..n {
        let seam = p.seams.get(k);
        if k + 1 == n || seam.is_some_and(|s| s.tabs > 0 || s.forced) {
            push(&mut segments, before, a, k + 1, newline);
            if let Some(s) = seam {
                (before, newline, a) = (s.tabs, s.forced, k + 1);
            }
        }
    }
    for _ in 0..tabs.trail {
        segments.push(Segment { a: n, b: n, tabbed: true, newline: false });
    }
    let gap = |k: usize| {
        let g = p.seams[k].mid;
        p.glue(g).natural + g.kern
    };
    let mut lines = Vec::new();
    let mut line = SetLine { start: 0, last: 0, positions: Vec::new(), overflow: Sp::ZERO, fills: Vec::new() };
    let mut pen = p.glue(p.start).natural + p.start.kern;
    let mut next = 0;
    let end_line = |line: &mut SetLine, lines: &mut Vec<SetLine>, pen: Sp, last: usize| {
        let mut done = std::mem::replace(
            line,
            SetLine { start: last + 1, last: 0, positions: Vec::new(), overflow: Sp::ZERO, fills: Vec::new() },
        );
        done.last = last;
        done.overflow = (pen - measure).max(Sp::ZERO);
        lines.push(done);
    };
    for seg in segments {
        if seg.newline && !line.positions.is_empty() {
            end_line(&mut line, &mut lines, pen, seg.a - 1);
            (pen, next) = (Sp::ZERO, 0);
        }
        // 文字列の中の各箱の、文字列の始まりからの位置。
        let mut rel = Vec::with_capacity(seg.b - seg.a);
        let mut w = Sp::ZERO;
        for (k, u) in p.units[seg.a..seg.b].iter().enumerate() {
            if k > 0 {
                w += gap(seg.a + k - 1);
            }
            rel.push(w);
            w += u.width;
        }
        if seg.tabbed {
            let anchor = |stop: &crate::para::Stop| match stop.align {
                TabAlign::Start => Sp::ZERO,
                TabAlign::End => w,
                TabAlign::Center => w.half(),
                TabAlign::Char(c) => char_offset(p, seg.a..seg.b, &rel, c).unwrap_or(w),
            };
            let mut found = tabs.stops.iter().enumerate().skip(next).find(|(_, s)| s.position >= pen);
            if found.is_none() && !line.positions.is_empty() {
                // タブの前で改行できなければ（行頭禁則・行末禁則）、行の中の改行できる最後の字間まで戻り、その後ろの
                // 箱を次の行へ送る。改行できる字間がなければ、タブの前で改行する。
                let back = (line.start..seg.a - 1).rev().find(|&m| p.seams[m].breakable);
                match back.filter(|_| !p.seams[seg.a - 1].breakable) {
                    Some(m) => {
                        let moved = line.positions.split_off(m + 1 - line.start);
                        let shift = moved[0];
                        let fills = line.fills.iter().filter(|f| f.from >= shift).count();
                        let mut fills = line.fills.split_off(line.fills.len() - fills);
                        let end = line.positions.last().copied().unwrap_or_default() + p.units[m].width;
                        end_line(&mut line, &mut lines, end, m);
                        line.positions = moved.into_iter().map(|x| x - shift).collect();
                        for f in &mut fills {
                            (f.from, f.to) = (f.from - shift, f.to - shift);
                        }
                        line.fills = fills;
                        pen -= shift;
                    }
                    None => {
                        end_line(&mut line, &mut lines, pen, seg.a - 1);
                        pen = Sp::ZERO;
                    }
                }
                found = tabs.stops.iter().enumerate().find(|(_, s)| s.position >= pen);
            }
            if let Some((j, stop)) = found {
                let x = (stop.position - anchor(stop)).max(pen);
                if stop.leader.is_some() && x > pen {
                    line.fills.push(Fill { from: pen, to: x, stop: j });
                }
                (pen, next) = (x, j + 1);
            }
        }
        let mut base = pen;
        for k in seg.a..seg.b {
            let mut at = base + rel[k - seg.a];
            if k > seg.a && at + p.units[k].width > measure && !line.positions.is_empty() && p.seams[k - 1].breakable {
                // 次の行は行頭から。
                end_line(&mut line, &mut lines, pen, k - 1);
                next = 0;
                base = -rel[k - seg.a];
                at = Sp::ZERO;
            }
            line.positions.push(at);
            pen = at + p.units[k].width;
        }
    }
    end_line(&mut line, &mut lines, pen, n - 1);
    lines
}

/// 行 `start..=last` の字間に調整量を配り、箱の位置を決める。
pub(crate) fn set_line(p: &Para, start: usize, last: usize, measure: Sp) -> SetLine {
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
    // 行末寄せの空き：残りをすべて入れる（そろえより先）。
    let fills: Vec<usize> = (start..last).filter(|&u| p.seams[u].fill).map(|u| u - start + 1).collect();
    if rest > Sp::ZERO && !fills.is_empty() {
        let each = Sp(rest.0 / fills.len() as i64);
        for &k in &fills {
            widths[k] += each;
        }
        widths[*fills.last().expect("空でない")] += rest - Sp(each.0 * fills.len() as i64);
        rest = Sp::ZERO;
    }
    // 空ける（両端揃えの最終行と、行頭・中央・行末そろえの行は空けない）。
    if rest > Sp::ZERO && stretches(p, start, last) {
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
    // そろえ：残った空きを行頭側に置く。
    let offset = match p.align {
        Align::Center => Sp(rest.max(Sp::ZERO).0 / 2),
        Align::End => rest.max(Sp::ZERO),
        _ => Sp::ZERO,
    };
    let mut positions = Vec::with_capacity(last - start + 1);
    let mut pen = widths[0] + offset;
    for (k, u) in p.units[start..=last].iter().enumerate() {
        positions.push(pen);
        pen += u.width + widths[k + 1];
    }
    SetLine { start, last, positions, overflow: (-rest).max(Sp::ZERO), fills: Vec::new() }
}

/// 箱 `units` の中の最初の字 `c` の、文字列の始まりからの位置（`rel` は箱の位置）。
fn char_offset(p: &Para, units: std::ops::Range<usize>, rel: &[Sp], c: char) -> Option<Sp> {
    let first = units.start;
    units.into_iter().find_map(|k| {
        p.units[k].glyphs.clone().find_map(|gi| {
            let (a, b) = p.glyph_text[gi as usize];
            p.text[a as usize..b as usize].contains(c).then(|| rel[k - first] + p.glyphs[gi as usize].inline)
        })
    })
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
