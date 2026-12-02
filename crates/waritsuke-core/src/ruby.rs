//! ルビの付いた親文字の並びの、行の方向の配置（JLReq §3.3.5〜§3.3.8、附属書 F）。
//!
//! 長さだけを扱う計算。字形の整形と置き場所は `para` が受け持つ。並びは、モノルビの一字か、熟語ルビ
//! （とその一部）。隣の字に掛けてよい量（`allow`）は呼ぶ側が隣の字から決めて渡す。

use crate::doc::RubyPosition;
use crate::length::Sp;
use crate::settings::{GroupRubySpacing, JukugoMethod, RubyLineEdge};

/// 親文字一字とそのルビの、字形ごとの送り幅。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PairAdv {
    pub base: Vec<Sp>,
    pub ruby: Vec<Sp>,
}

impl PairAdv {
    fn base_width(&self) -> Sp {
        self.base.iter().copied().sum()
    }

    fn ruby_width(&self) -> Sp {
        self.ruby.iter().copied().sum()
    }

    /// ルビが親文字より長い（JLReq の「ルビ文字が 3 字以上」「2 字を超える」）。
    fn long(&self) -> bool {
        self.ruby_width() > self.base_width()
    }
}

/// 組み方の選択。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Style {
    /// 解決済みの位置（横組なら常に中付き）。
    pub position: RubyPosition,
    pub jukugo: JukugoMethod,
    pub ruby_size: Sp,
    /// 方式 (b) で、熟語の中の他の親文字にルビを掛けてよい量（ルビの全角か 1.5 倍）。
    pub reach: Sp,
    pub group: GroupStyle,
    pub line_edge: RubyLineEdge,
}

/// グループルビ（と方式 (a) の熟語ルビ）の空け方。
#[derive(Clone, Copy, Debug)]
pub(crate) struct GroupStyle {
    pub spacing: GroupRubySpacing,
    /// ルビが短いときの、ルビの先頭・末尾の空きの上限。
    pub end_limit: Sp,
}

/// 行頭・行末の、版面の端までの掛けの量の代わり（ルビの端を揃えるなら、端の側はどこまで出してもよい）。
const UNBOUNDED: Sp = Sp(i64::MAX / 8);

/// 配置の結果。位置は並びの箱の始まりから測る。箱はルビと親文字の両方を含む（行頭・行末でルビを版面の外に
/// 出さないため。JLReq §3.3.8 の、はみ出したルビの先頭・末尾を行頭・行末に揃える方法）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Piece {
    pub width: Sp,
    /// 親文字一字ごとの箱の幅（和は `width`）。
    pub cells: Vec<Sp>,
    /// 字形ごとの位置（親文字一字ごとに、親文字の字形、ルビの字形の順）。
    pub pens: Vec<Sp>,
    /// 前・後ろの字に掛ける量（`allow` 以下）。箱の端の、ルビだけがある部分のうち、隣の字に重ねる分。
    pub overhang: (Sp, Sp),
}

impl Piece {
    fn append(&mut self, o: Piece) {
        if self.cells.is_empty() {
            self.overhang.0 = o.overhang.0;
        }
        self.pens.extend(o.pens.iter().map(|p| *p + self.width));
        self.cells.extend(o.cells);
        self.width += o.width;
        self.overhang.1 = o.overhang.1;
    }
}

/// 並びを組む。`allow` は前・後ろの字に掛けてよい量（掛けられない字の隣なら 0）。`edges` は、並びの先頭が
/// 行頭か、末尾が行末か。行頭・行末の側は、`Style::line_edge` に従い、ルビの端を揃える（ルビは親文字の外へ
/// 出してよく、掛けの量に上限がない）か、親文字の端を揃える（ルビを親文字の外へ出さない）。
pub(crate) fn layout(pairs: &[PairAdv], st: Style, allow: (Sp, Sp), edges: (bool, bool)) -> Piece {
    assert!(!pairs.is_empty(), "親文字のない並び");
    let base = st.line_edge == RubyLineEdge::Base;
    let side = |a: Sp, edge: bool| match (edge, base) {
        (false, _) => a,
        (true, true) => Sp::ZERO,
        (true, false) => UNBOUNDED,
    };
    let allow = (side(allow.0, edges.0), side(allow.1, edges.1));
    let base_edges = if base { edges } else { (false, false) };
    if pairs.len() == 1 {
        return mono(&pairs[0], st, allow, base_edges);
    }
    // 熟語のどの親文字もルビが親文字の長さ以下なら、各字をモノルビとして組む（§3.3.7）。
    if !pairs.iter().any(PairAdv::long) {
        let mut out = Piece::default();
        for p in pairs {
            out.append(mono(p, st, (Sp::ZERO, Sp::ZERO), (false, false)));
        }
        return out;
    }
    match st.jukugo {
        JukugoMethod::Jis => group_jukugo(pairs, st, base_edges),
        JukugoMethod::Jlreq => structured(pairs, st, allow),
    }
}

/// 親文字一字のルビ（§3.3.5）。ルビが短ければ、中付きは中央、肩付きは先頭に揃える。長ければ、中付きは中央に
/// 揃えてはみ出しを両側に出し、掛けられない分は親文字の前後の空きにする。肩付きは、はみ出しを後ろに優先して
/// 出す（附属書 F と同じ手順を一字に使う）。`base_edges`（親文字の端を行頭・行末に揃える）なら、行頭では
/// ルビの先頭を、行末ではルビの末尾を親文字に揃える（§3.3.8 の a・b。両方なら行頭の方）。
fn mono(p: &PairAdv, st: Style, allow: (Sp, Sp), base_edges: (bool, bool)) -> Piece {
    let (b, r) = (p.base_width(), p.ruby_width());
    if r > b && st.position == RubyPosition::Kata {
        return structured(std::slice::from_ref(p), st, allow);
    }
    let (width, base_at, ruby_at, overhang) = if r <= b {
        let at = match st.position {
            RubyPosition::Kata => Sp::ZERO,
            RubyPosition::Naka => half(b - r),
        };
        (b, Sp::ZERO, at, (Sp::ZERO, Sp::ZERO))
    } else {
        let before = match base_edges {
            (true, _) => Sp::ZERO,
            (false, true) => r - b,
            _ => half(r - b),
        };
        let after = r - b - before;
        (r, before, Sp::ZERO, (before.min(allow.0), after.min(allow.1)))
    };
    let mut pens = run(base_at, &p.base);
    pens.extend(run(ruby_at, &p.ruby));
    Piece { width, cells: vec![width], pens, overhang }
}

/// 熟語の全体をグループルビと同じに組む（方式 (a)、JIS X 4051）。
fn group_jukugo(pairs: &[PairAdv], st: Style, base_edges: (bool, bool)) -> Piece {
    let bases: Vec<Sp> = pairs.iter().map(PairAdv::base_width).collect();
    let rubies: Vec<Sp> = pairs.iter().flat_map(|p| p.ruby.iter().copied()).collect();
    let (width, base_at, ruby_at) = group(&bases, &rubies, st.group, base_edges);
    let mut pens = Vec::new();
    let mut k = 0;
    for (i, p) in pairs.iter().enumerate() {
        pens.extend(run(base_at[i], &p.base));
        pens.extend(ruby_at[k..k + p.ruby.len()].iter().copied());
        k += p.ruby.len();
    }
    let ends: Vec<Sp> = base_at.iter().zip(&bases).map(|(x, b)| *x + *b).collect();
    Piece { width, cells: cells(&base_at, &ends, Sp::ZERO, width), pens, overhang: (Sp::ZERO, Sp::ZERO) }
}

/// グループルビの配置（§3.3.6）。短い方の項目（字）の間と前後を 1 : 2 : 1 で空ける（ルビが短いときは、
/// 前後の空きを `end_limit` までにする）か、両端を揃えて字間だけを空ける。`base_edges`（親文字の端を行頭・
/// 行末に揃える）でルビが長ければ、行頭ではルビと親文字の先頭を、行末では末尾を揃え、親文字の字間と残りの
/// 空きを 1 : 1 にする（§3.3.8 の c・d）。戻り値は（幅、親文字の項目の位置、ルビの項目の位置）。
pub(crate) fn group(base: &[Sp], ruby: &[Sp], gs: GroupStyle, base_edges: (bool, bool)) -> (Sp, Vec<Sp>, Vec<Sp>) {
    let bw: Sp = base.iter().copied().sum();
    let rw: Sp = ruby.iter().copied().sum();
    let width = bw.max(rw);
    let ruby_short = rw <= bw;
    let (short, long) = if ruby_short { (ruby, base) } else { (base, ruby) };
    let long_at = run(Sp::ZERO, long);
    let n = short.len().max(1) as i64;
    let slack = (bw - rw).0.abs();
    let unit = slack / (2 * n);
    let cap = gs.end_limit.0;
    let (ends, inner) = if !ruby_short && (base_edges.0 || base_edges.1) {
        // 字間 n - 1 か所と残りの空き一か所を同じ量に（端数は残りの空きに）。
        let unit = slack / n;
        if base_edges.0 { (0, unit) } else { (slack - unit * (n - 1), unit) }
    } else if gs.spacing == GroupRubySpacing::Justify {
        if n == 1 { (slack / 2, 0) } else { (0, slack / (n - 1)) }
    } else if ruby_short && unit > cap && n > 1 {
        (cap, (slack - 2 * cap) / (n - 1))
    } else if n == 1 {
        (slack / 2, 0)
    } else {
        (unit, 2 * unit)
    };
    let mut short_at = Vec::with_capacity(short.len());
    let mut pen = Sp(ends);
    for a in short {
        short_at.push(pen);
        pen += *a + Sp(inner);
    }
    if ruby_short { (width, long_at, short_at) } else { (width, short_at, long_at) }
}

/// 字の構成と前後の字から組む（方式 (b)、附属書 F）。肩付き・長いルビのモノルビにも使う。
///
/// 各字のルビの理想の位置（肩付きなら親文字の先頭、中付きなら中央）から、次の順に収まる配置を探す
/// （F.2）：熟語の中の他の親文字にルビの字一字分（設定で 1.5 字分）まで掛ける → 後ろの字にも掛ける → 前の字にも掛ける →
/// 親文字の字間を空ける（F.3）。どの段階でも、はみ出しは後ろへ押し出してから、収まらない分を前へ戻す
/// （後ろを優先）。
fn structured(pairs: &[PairAdv], st: Style, allow: (Sp, Sp)) -> Piece {
    let f = Fit::new(pairs, st);
    let zero = Sp::ZERO;
    for a in [(zero, zero), (zero, allow.1), allow] {
        if let Some(s) = f.place(zero, a) {
            return f.piece(pairs, zero, &s);
        }
    }
    // 親文字の字間を空ける量の合計の、収まる最小の値を二分探索で求める。
    let mut hi = st.ruby_size.max(Sp(1));
    while f.place(hi, allow).is_none() {
        hi = Sp(hi.0 * 2);
    }
    let mut lo = Sp::ZERO; // 収まらない
    while hi.0 - lo.0 > 1 {
        let mid = Sp((lo.0 + hi.0) / 2);
        if f.place(mid, allow).is_some() {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let s = f.place(hi, allow).expect("収まる");
    f.piece(pairs, hi, &s)
}

/// 附属書 F の配置の探索。
struct Fit {
    bases: Vec<Sp>,
    rubies: Vec<Sp>,
    /// ルビの理想の始まり（親文字の始まりから）。
    ideal: Vec<Sp>,
    /// 字間を空けるときの配分の重み（ルビが親文字より長い字は、ルビの長さ。F.3）。
    weight: Vec<Sp>,
    /// 熟語の中の他の親文字に掛けてよい量。
    reach: Sp,
}

impl Fit {
    fn new(pairs: &[PairAdv], st: Style) -> Fit {
        let bases: Vec<Sp> = pairs.iter().map(PairAdv::base_width).collect();
        let rubies: Vec<Sp> = pairs.iter().map(PairAdv::ruby_width).collect();
        let ideal = bases
            .iter()
            .zip(&rubies)
            .map(|(b, r)| match st.position {
                RubyPosition::Kata => Sp::ZERO,
                RubyPosition::Naka => half(*b - *r),
            })
            .collect();
        let weight = pairs.iter().map(|p| if p.long() { p.ruby_width() } else { Sp::ZERO }).collect();
        Fit { bases, rubies, ideal, weight, reach: st.reach }
    }

    /// 字間を合計 `spread` 空けたときの、親文字の位置と並びの箱の幅（ルビのはみ出しを除く）。
    fn bases_at(&self, spread: Sp) -> (Vec<Sp>, Sp) {
        let total: i128 = self.weight.iter().map(|w| i128::from(w.0)).sum();
        let mut at = Vec::with_capacity(self.bases.len());
        let mut pen = Sp::ZERO;
        for (b, w) in self.bases.iter().zip(&self.weight) {
            let share = if total == 0 { Sp::ZERO } else { Sp((i128::from(spread.0) * i128::from(w.0) / total) as i64) };
            let before = half(share);
            at.push(pen + before);
            pen += before + *b + (share - before);
        }
        (at, pen)
    }

    /// ルビの始まりの位置。収まらなければ `None`。`allow` は並びの前・後ろの字に掛けてよい量。
    fn place(&self, spread: Sp, allow: (Sp, Sp)) -> Option<Vec<Sp>> {
        let n = self.bases.len();
        let (x, width) = self.bases_at(spread);
        // ルビ i の始まりの下限と、終わりの上限。熟語の中の他の親文字にはルビの字一字分まで掛けてよい。
        let lo = |i: usize| if i == 0 { -allow.0 } else { x[i - 1] + self.bases[i - 1] - self.reach };
        let hi = |i: usize| if i + 1 == n { width + allow.1 } else { x[i + 1] + self.reach };
        let mut s = vec![Sp::ZERO; n];
        for i in 0..n {
            let mut v = (x[i] + self.ideal[i]).max(lo(i));
            if i > 0 {
                v = v.max(s[i - 1] + self.rubies[i - 1]);
            }
            s[i] = v;
        }
        for i in (0..n).rev() {
            let mut v = s[i].min(hi(i) - self.rubies[i]);
            if i + 1 < n {
                v = v.min(s[i + 1] - self.rubies[i]);
            }
            s[i] = v;
        }
        (0..n).all(|i| s[i] >= lo(i)).then_some(s)
    }

    fn piece(&self, pairs: &[PairAdv], spread: Sp, s: &[Sp]) -> Piece {
        let n = pairs.len();
        let (x, inner) = self.bases_at(spread);
        let start = s[0].min(Sp::ZERO);
        let ruby_end = s[n - 1] + self.rubies[n - 1];
        let end = inner.max(ruby_end);
        let shift = -start;
        let mut pens = Vec::new();
        for (i, p) in pairs.iter().enumerate() {
            pens.extend(run(x[i] + shift, &p.base));
            pens.extend(run(s[i] + shift, &p.ruby));
        }
        let at: Vec<Sp> = x.iter().map(|v| *v + shift).collect();
        let ends: Vec<Sp> = at.iter().zip(&self.bases).map(|(v, b)| *v + *b).collect();
        let width = end + shift;
        Piece {
            width,
            cells: cells(&at, &ends, Sp::ZERO, width),
            pens,
            overhang: ((-s[0]).max(Sp::ZERO), (ruby_end - inner).max(Sp::ZERO)),
        }
    }
}

/// 親文字一字ごとの箱の幅。境目は、隣り合う親文字の間の空きの中央。
fn cells(starts: &[Sp], ends: &[Sp], first: Sp, last: Sp) -> Vec<Sp> {
    let n = starts.len();
    let mut bounds = vec![first];
    for i in 0..n - 1 {
        bounds.push(half(ends[i] + starts[i + 1]));
    }
    bounds.push(last);
    bounds.windows(2).map(|w| w[1] - w[0]).collect()
}

/// `start` から送り幅を足していった位置。
fn run(start: Sp, adv: &[Sp]) -> Vec<Sp> {
    let mut pen = start;
    adv.iter()
        .map(|a| {
            let p = pen;
            pen += *a;
            p
        })
        .collect()
}

fn half(s: Sp) -> Sp {
    Sp(s.0.div_euclid(2))
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Sp = Sp(1000); // ルビの字の大きさ
    const B: Sp = Sp(2000); // 親文字の大きさ

    fn pair(rubies: usize) -> PairAdv {
        PairAdv { base: vec![B], ruby: vec![R; rubies] }
    }

    fn style(position: RubyPosition, jukugo: JukugoMethod) -> Style {
        Style {
            position,
            jukugo,
            ruby_size: R,
            reach: R,
            group: GroupStyle { spacing: GroupRubySpacing::Ratio121, end_limit: R },
            line_edge: RubyLineEdge::Ruby,
        }
    }

    fn layout(pairs: &[PairAdv], st: Style, allow: (Sp, Sp)) -> Piece {
        super::layout(pairs, st, allow, (false, false))
    }

    /// ルビの字形の位置だけを取り出す（親文字ごとに、最初のルビの字の位置）。
    fn ruby_starts(pairs: &[PairAdv], p: &Piece) -> Vec<Sp> {
        let mut k = 0;
        let mut out = Vec::new();
        for q in pairs {
            k += q.base.len();
            out.push(p.pens[k]);
            k += q.ruby.len();
        }
        out
    }

    fn base_starts(pairs: &[PairAdv], p: &Piece) -> Vec<Sp> {
        let mut k = 0;
        let mut out = Vec::new();
        for q in pairs {
            out.push(p.pens[k]);
            k += q.base.len() + q.ruby.len();
        }
        out
    }

    #[test]
    fn kata_short_and_long() {
        let k = style(RubyPosition::Kata, JukugoMethod::Jis);
        // 一字のルビは親文字の先頭に揃える。
        let p = layout(&[pair(1)], k, (R, R));
        assert_eq!(p.pens, vec![Sp(0), Sp(0)]);
        // 三字のルビは、後ろに掛けられれば後ろへ出す。
        let p = layout(&[pair(3)], k, (R, R));
        assert_eq!((p.width, p.overhang), (Sp(3000), (Sp(0), R)));
        assert_eq!(p.pens[0], Sp(0));
        // 後ろが漢字（掛けられない）なら前へ。
        let p = layout(&[pair(3)], k, (R, Sp(0)));
        assert_eq!((p.overhang, p.pens[0]), ((R, Sp(0)), R));
        // どちらにも掛けられなければ、はみ出しを前後に半分ずつ空ける。
        let p = layout(&[pair(3)], k, (Sp(0), Sp(0)));
        assert_eq!((p.overhang, p.pens[0]), ((Sp(0), Sp(0)), Sp(500)));
    }

    #[test]
    fn naka_long_is_centered() {
        let p = layout(&[pair(3)], style(RubyPosition::Naka, JukugoMethod::Jis), (R, Sp(0)));
        assert_eq!((p.width, p.pens[0], p.overhang), (Sp(3000), Sp(500), (Sp(500), Sp(0))));
    }

    /// 附属書 F.2 の例：ルビ 3・2・1 字。2 番目の下の一字を 3 番目に、1 番目のはみ出しを 2 番目に掛ける。
    #[test]
    fn annex_f_inner() {
        let pairs = [pair(3), pair(2), pair(1)];
        let p = layout(&pairs, style(RubyPosition::Kata, JukugoMethod::Jlreq), (Sp(0), Sp(0)));
        assert_eq!(p.width, Sp(6000));
        assert_eq!(ruby_starts(&pairs, &p), vec![Sp(0), Sp(3000), Sp(5000)]);
        assert_eq!(base_starts(&pairs, &p), vec![Sp(0), Sp(2000), Sp(4000)]);
        assert_eq!(p.cells, vec![Sp(2000); 3]);
    }

    /// F.2 の例：ルビ 3・2 字で後ろが平仮名。1 番目の下の一字を 2 番目に掛け、2 番目を後ろの字へ出す。
    #[test]
    fn annex_f_outer_after() {
        let pairs = [pair(3), pair(2)];
        let st = style(RubyPosition::Kata, JukugoMethod::Jlreq);
        let p = layout(&pairs, st, (R, R));
        assert_eq!(ruby_starts(&pairs, &p), vec![Sp(0), Sp(3000)]);
        assert_eq!((p.width, p.overhang), (Sp(5000), (Sp(0), R)));
        // 後ろが漢字なら前へ。
        let p = layout(&pairs, st, (R, Sp(0)));
        assert_eq!((p.width, p.overhang), (Sp(5000), (R, Sp(0))));
        assert_eq!(base_starts(&pairs, &p), vec![R, Sp(3000)]);
    }

    /// F.4 の例 1：ルビ 1・3 字（峻険の類）で前後が漢字。3 字の親文字の前後を親文字の四分ずつ空ける。
    #[test]
    fn annex_f_spread() {
        let pairs = [pair(1), pair(3)];
        let p = layout(&pairs, style(RubyPosition::Kata, JukugoMethod::Jlreq), (Sp(0), Sp(0)));
        // 熟語の中で前の親文字に一字掛けると収まる（1 + 3 = 4 字 = 親文字二字）。
        assert_eq!((p.width, p.overhang), (Sp(4000), (Sp(0), Sp(0))));
        let pairs = [pair(2), pair(3)];
        let p = layout(&pairs, style(RubyPosition::Kata, JukugoMethod::Jlreq), (Sp(0), Sp(0)));
        // ルビ 5 字に親文字二字：一字分を、3 字の親文字の前後に半分ずつ空けて吸収する。
        assert_eq!(p.width, Sp(5000));
        assert_eq!(base_starts(&pairs, &p), vec![Sp(0), Sp(2500)]);
    }

    #[test]
    fn jis_is_group() {
        let pairs = [pair(1), pair(3)];
        let p = layout(&pairs, style(RubyPosition::Naka, JukugoMethod::Jis), (R, R));
        // ルビ 4 字 = 親文字二字。ベタで揃う。
        assert_eq!((p.width, p.overhang), (Sp(4000), (Sp(0), Sp(0))));
        let pairs = [pair(1), pair(4)];
        let p = layout(&pairs, style(RubyPosition::Naka, JukugoMethod::Jis), (R, R));
        // ルビ 5 字：親文字の前・間・後ろを 1:2:1（0.25 : 0.5 : 0.25 字）。
        assert_eq!(base_starts(&pairs, &p), vec![Sp(250), Sp(2750)]);
        assert_eq!(p.cells, vec![Sp(2500), Sp(2500)]);
    }

    #[test]
    fn fits_is_mono() {
        let pairs = [pair(2), pair(1)];
        let p = layout(&pairs, style(RubyPosition::Naka, JukugoMethod::Jlreq), (R, R));
        assert_eq!(ruby_starts(&pairs, &p), vec![Sp(0), Sp(2500)]);
    }

    fn gs(spacing: GroupRubySpacing, end_limit: Sp) -> GroupStyle {
        GroupStyle { spacing, end_limit }
    }

    /// グループルビの、両端を揃えて字間だけを空ける方法（§3.3.6、図 125・128）。
    #[test]
    fn group_justify() {
        let j = gs(GroupRubySpacing::Justify, R);
        // ルビ二字・親文字三字：ルビの先頭と末尾を親文字に揃え、間を空ける。
        let (w, base, ruby) = group(&[B; 3], &[R; 2], j, (false, false));
        assert_eq!((w, base, ruby), (Sp(6000), vec![Sp(0), Sp(2000), Sp(4000)], vec![Sp(0), Sp(5000)]));
        // ルビ五字・親文字二字：親文字の先頭と末尾をルビに揃える。
        let (_, base, _) = group(&[B; 2], &[R; 5], j, (false, false));
        assert_eq!(base, vec![Sp(0), Sp(3000)]);
        // 1 : 2 : 1 で、ルビの前後の空きの上限を 1.5 倍に。
        let (_, _, ruby) = group(&[B; 4], &[R; 2], gs(GroupRubySpacing::Ratio121, Sp(1500)), (false, false));
        assert_eq!(ruby, vec![Sp(1500), Sp(5500)]);
    }

    /// 行頭・行末に親文字の端を揃える方法（§3.3.8 の a〜d）。
    #[test]
    fn base_line_edges() {
        let mut st = style(RubyPosition::Naka, JukugoMethod::Jis);
        st.line_edge = RubyLineEdge::Base;
        // モノルビ：行頭はルビの先頭を、行末は末尾を親文字に揃える。
        let p = super::layout(&[pair(3)], st, (R, R), (true, false));
        assert_eq!((p.pens.clone(), p.overhang), (vec![Sp(0), Sp(0), Sp(1000), Sp(2000)], (Sp(0), R)));
        let p = super::layout(&[pair(3)], st, (R, R), (false, true));
        assert_eq!((p.pens[0], p.overhang), (R, (R, Sp(0))));
        // グループルビ：行頭は先頭を揃え、親文字の字間と残りの空きを 1 : 1。
        let g = gs(GroupRubySpacing::Ratio121, R);
        assert_eq!(group(&[B; 2], &[R; 6], g, (true, false)).1, vec![Sp(0), Sp(3000)]);
        assert_eq!(group(&[B; 2], &[R; 6], g, (false, true)).1, vec![Sp(1000), Sp(4000)]);
        // ルビの端を揃える方法（原則）では、行頭・行末の側はルビを親文字の外へ出してよい。
        let k = style(RubyPosition::Kata, JukugoMethod::Jis);
        let p = super::layout(&[pair(3)], k, (Sp(0), Sp(0)), (false, true));
        assert_eq!(p.pens[0], Sp(0));
    }

    /// 方式 (b) で熟語の中の他の親文字に 1.5 字まで掛ける。ルビ 3.5・0.5 字：一つ目のルビは二つ目の親文字に
    /// 1.5 字掛かるので、一字分までなら字間を空け、1.5 字分までなら空けずに収まる。
    #[test]
    fn annex_f_reach() {
        let pairs =
            [PairAdv { base: vec![B], ruby: vec![R, R, R, Sp(500)] }, PairAdv { base: vec![B], ruby: vec![Sp(500)] }];
        let mut st = style(RubyPosition::Naka, JukugoMethod::Jlreq);
        let p = layout(&pairs, st, (Sp(0), Sp(0)));
        assert!(p.width > Sp(4000));
        st.reach = Sp(1500);
        let p = layout(&pairs, st, (Sp(0), Sp(0)));
        assert_eq!(p.width, Sp(4000));
    }
}
