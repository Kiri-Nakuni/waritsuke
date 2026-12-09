//! 文書全体最適化（コンパイルの方式、要件 §3.4）：本文の段落の行分割と、ページ・段への割り付けを、動的計画法で
//! 同時に決める。
//!
//! 状態は（次に置く要素、段落の中の次の行の始まりの箱、前の行の状態、段落の中の行の番号、ページの状態）。
//! ページの状態は先頭から詰める割り付けと同じ [`PageState`] で、遷移も同じ [`PageState::place`]。そのため、
//! ここで決めた行分割と「次の段へ送る」指定（[`Piece::push`]）を割り付けに渡せば、ここで見積もった場所に
//! そのまま置かれる。ページの通し番号は状態に持たず、偶奇だけを持つ（[`PageState::key`]。研究の D5：
//! 条件と費用はページの偶奇だけで決まる）。
//!
//! 段落の行数は、段落最適化の行数から [`crate::CompilePenalties::looseness`] 行までしか増減させない（段落の変種の
//! 制限）。制限しないと、和文はほぼどの字の後ろでも改行でき、詰め・空けで収まる行末も多いので、段落ごとの行数の
//! 揺れが積み重なって、同じ箱の位置に段の中のほぼすべての行の位置の状態ができる（状態の数が行数倍になる）。
//!
//! 費用は、行の費用（段落最適化と同じ demerits）、孤立行の罰、段を移ったときに残した空き行の罰（どちらも [`crate::CompilePenalties`]）の和。改ページの
//! 指定による空きと、文書の最後のページの空きには罰を課さない（JLReq §4.1.5）。費用の等しい解の中では、先に
//! 見つけたもの（行の終わりの小さい順、送らない方を先に調べる）を選ぶ。

use std::collections::{BTreeMap, HashMap};

use crate::length::Sp;
use crate::line::{self, OVERFULL};
use crate::page::{FlowCtx, Follow, Mark, PageKey, PageState, Piece};
use crate::para::Para;

/// 動的計画法の入力の要素。
pub(crate) enum Elem<'a> {
    /// 場所だけを決める要素（見出し、空き行、ブロック、行分割を決めてある段落の行など）と、合印のある脚注、参照の
    /// 端。
    Fixed { index: usize, piece: Piece, marks: Vec<Mark> },
    /// 行分割も決める段落。
    Para(ParaElem<'a>),
}

/// 行分割も決める段落。
pub(crate) struct ParaElem<'a> {
    pub para: &'a Para,
    pub measure: Sp,
    /// 行 `start..=last` を行長 `measure` で組んだ要素（最初の行の改ページの指定は含めない）と、合印のある脚注。
    pub line: Box<dyn Fn(usize, usize, Sp) -> LinePiece + 'a>,
    /// 最初の行の要素の改ページの指定。
    pub first: Piece,
    /// 段落最適化の改行の位置（[`Choices::Preview`] で、行長が変わらない行に使う）。
    pub optimal: Vec<usize>,
}

/// 組んだ行の要素と、合印のある脚注、参照の端。
pub(crate) type LinePiece = (Piece, Vec<usize>, Vec<Mark>);

/// 調べる選択肢。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choices {
    /// すべて（コンパイルの方式）。
    All,
    /// 一通りだけ（行長を変える浮動体のある文書のプレビュー）：行長が段落の行長のままの行は段落最適化の改行、
    /// 回り込む浮動体の横の行は追い込み優先で最も長い行。送りの指定は使わない。
    Preview,
}

/// 決めた行：行の最後の箱、行頭の下げ、行長（回り込む浮動体の横では、段落の行長より短い）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineEnd {
    pub last: usize,
    pub indent: Sp,
    pub measure: Sp,
}

/// 動的計画法の結果：行分割を決めた段落（要素の番号ごと）の改行の位置と、要素の並び（段落は行ごと）の
/// 「次の段へ送る」指定。
pub(crate) struct Plan {
    pub ends: HashMap<usize, Vec<LineEnd>>,
    pub push: Vec<bool>,
}

/// 状態からの一歩。
#[derive(Clone, Copy)]
enum Action {
    Start,
    Fixed { push: bool },
    Line { line: LineEnd, push: bool },
}

struct Node {
    cost: u64,
    parent: usize,
    action: Action,
    /// 置き終えたページの状態。展開した後は要らないので捨てる（`None`）。
    state: Option<PageState>,
    /// 前の行の状態（段落の中だけ）と、段落の中の行の番号（2 以上は 2）。
    prev: usize,
    line_no: u8,
    /// 段落の中で置いた行の数と、そのうち回り込む浮動体に行長を削られた行の数（段落の変種の制限に使う）。
    para_lines: u16,
    cut_lines: u16,
}

/// 同じ進み具合（要素の番号、行の始まりの箱）の状態の表。並びは見つけた順。
#[derive(Default)]
struct Bucket {
    /// 状態を一つにまとめる鍵：前の行の状態、段落の中の行（孤立行の罰）、段落の行数と行長を削られた行の数（段落の
    /// 変種の制限の枝刈りに使うので、違えば別の状態）、ページの状態。
    index: HashMap<(usize, u8, u16, u16, PageKey), usize>,
    order: Vec<usize>,
}

/// 文書全体最適化を解く。`elems` は文書の順の要素。
pub(crate) fn solve(
    cx: &FlowCtx<'_>,
    elems: &[Elem<'_>],
    penalties: &crate::CompilePenalties,
    figure_penalty: u32,
    choices: Choices,
) -> Option<Plan> {
    let penalties = &Penalties { fixed: *penalties, figure: figure_penalty };
    // 要素 `k` の後ろの先読み（続けて掲げる見出しの並びと、その後ろの有無）。
    let follows: Vec<(Vec<Piece>, bool)> = (0..elems.len())
        .map(|k| {
            let mut chain = Vec::new();
            let mut m = k + 1;
            while let Some(Elem::Fixed { piece, .. }) = elems.get(m) {
                if !(piece.keep_with_body && piece.break_before.is_none()) {
                    break;
                }
                chain.push(*piece);
                m += 1;
            }
            (chain, m < elems.len())
        })
        .collect();
    let mut prefixes: HashMap<usize, line::Prefix> = HashMap::new();
    let mut lines: HashMap<(usize, usize, usize, Sp), LinePiece> = HashMap::new();
    let mut nodes: Vec<Node> = vec![Node {
        cost: 0,
        parent: usize::MAX,
        action: Action::Start,
        state: Some(PageState::default()),
        prev: line::FIRST_STATE,
        line_no: 0,
        para_lines: 0,
        cut_lines: 0,
    }];
    let mut buckets: BTreeMap<(usize, usize), Bucket> = BTreeMap::new();
    buckets.entry((0, 0)).or_default().order.push(0);
    let mut best: Option<usize> = None;
    while let Some(((k, b), bucket)) = buckets.pop_first() {
        for id in bucket.order {
            let (cost, state, prev, line_no, para_lines, cut_lines) = {
                let n = &mut nodes[id];
                (n.cost, n.state.take().expect("展開していない"), n.prev, n.line_no, n.para_lines, n.cut_lines)
            };
            let Some(elem) = elems.get(k) else {
                // 文書の終わり：置き待ちの浮動体を置き、参照からの距離の罰を足す。
                let mut st = state;
                st.finish(cx, None);
                let Some(refs) = st.take_ref_cost() else { continue };
                let cost = cost
                    + refs
                    + u64::from(st.take_float_distance()) * u64::from(penalties.fixed.float_away)
                    + u64::from(st.take_figure_lines()) * u64::from(penalties.figure);
                nodes[id].cost = cost;
                if best.is_none_or(|b| cost < nodes[b].cost) {
                    best = Some(id);
                }
                continue;
            };
            let mut push_node = |nodes: &mut Vec<Node>, to: (usize, usize), node: Node| {
                let key = (
                    node.prev,
                    node.line_no,
                    node.para_lines,
                    node.cut_lines,
                    node.state.as_ref().expect("新しい状態").key(cx),
                );
                let bucket = buckets.entry(to).or_default();
                match bucket.index.get(&key) {
                    Some(&old) if nodes[old].cost <= node.cost => {}
                    Some(&old) => nodes[old] = node,
                    None => {
                        nodes.push(node);
                        bucket.index.insert(key, nodes.len() - 1);
                        bucket.order.push(nodes.len() - 1);
                    }
                }
            };
            let follow = |end_of_elem: bool| {
                if end_of_elem {
                    let (chain, more) = &follows[k];
                    Follow { chain, more: *more }
                } else {
                    Follow { chain: &[], more: true }
                }
            };
            match elem {
                Elem::Fixed { index, piece, marks } => {
                    // 天地の浮動体は、今の段の地に置くか、次の段の天へ送るかを選ぶ。
                    let pushes: &[bool] =
                        if piece.float.is_some() && choices == Choices::All { &[false, true] } else { &[false] };
                    for &push in pushes {
                        let mut st = state.clone();
                        let piece = Piece { push, ..*piece };
                        let Some(extra) = step(
                            cx,
                            &mut st,
                            (*index, &cx.foot.of_piece[*index]),
                            &piece,
                            marks,
                            follow(true),
                            (false, false),
                            penalties,
                        ) else {
                            continue;
                        };
                        let node = Node {
                            cost: cost + extra,
                            parent: id,
                            action: Action::Fixed { push },
                            state: Some(st),
                            prev: line::FIRST_STATE,
                            line_no: 0,
                            para_lines: 0,
                            cut_lines: 0,
                        };
                        push_node(&mut nodes, (k + 1, 0), node);
                    }
                }
                Elem::Para(pe) => {
                    let n = pe.para.units.len();
                    let pre = prefixes.entry(k).or_insert_with(|| line::Prefix::new(pe.para));
                    // 行を置く位置で、回り込む浮動体に削られる長さ。
                    let mut template = pe.first;
                    if b > 0 {
                        (template.break_before, template.column_breaks) = (None, 0);
                    }
                    let (indent, reduce) = state.line_cut(cx, &template);
                    let measure = pe.measure - indent - reduce;
                    let mut candidates = line::candidates(pe.para, pre, b, measure);
                    if choices == Choices::Preview {
                        let optimal = (measure == pe.measure)
                            .then(|| {
                                let i = pe.optimal.iter().position(|&e| e + 1 == b).map_or(0, |i| i + 1);
                                (b == 0 || i > 0).then(|| pe.optimal.get(i).copied()).flatten()
                            })
                            .flatten();
                        let pick = optimal
                            .and_then(|e| candidates.iter().find(|c| c.last == e).copied())
                            .or_else(|| candidates.iter().rev().find(|c| c.demerits != OVERFULL).copied())
                            .unwrap_or(candidates[0]);
                        candidates = vec![pick];
                    }
                    let cut = cut_lines + u16::from(measure != pe.measure);
                    for c in candidates {
                        let final_line = c.last + 1 == n;
                        // 段落の変種：この行までの行数が、段落最適化でこの箱を含む行までの行数から `looseness` 行
                        // （と行長を削られた行の数）より離れる行は調べない。
                        if choices == Choices::All && !pe.optimal.is_empty() {
                            let m = i64::from(para_lines) + 1;
                            let j =
                                pe.optimal.iter().position(|&e| e >= c.last).unwrap_or(pe.optimal.len() - 1) as i64 + 1;
                            let j = if final_line { pe.optimal.len() as i64 } else { j };
                            if (m - j).abs() > i64::from(penalties.fixed.looseness) + i64::from(cut) {
                                continue;
                            }
                        }
                        let demerits = if c.demerits == OVERFULL {
                            OVERFULL
                        } else {
                            c.demerits + line::transition(prev, c.state, final_line)
                        };
                        let (mut piece, notes, marks) = lines
                            .entry((k, b, c.last, measure))
                            .or_insert_with(|| (pe.line)(b, c.last, measure))
                            .clone();
                        if b == 0 {
                            (piece.break_before, piece.column_breaks) = (pe.first.break_before, pe.first.column_breaks);
                        }
                        let to = if final_line { (k + 1, 0) } else { (k, c.last + 1) };
                        // 送るのは、段の残りが本文三行分より少ないときだけ（それより前で送ると空き行の罰が大きく、
                        // 選ばれない）。
                        let can_push = choices == Choices::All
                            && piece.break_before.is_none()
                            && state.room(cx).is_some_and(|r| r < cx.g.block_extent(3) + cx.g.leading());
                        for push in [false, true] {
                            if push && !can_push {
                                continue;
                            }
                            let mut st = state.clone();
                            let piece = Piece { push, ..piece };
                            let tail = (line_no >= 1 && final_line, line_no == 1);
                            let Some(extra) =
                                step(cx, &mut st, (0, &notes), &piece, &marks, follow(final_line), tail, penalties)
                            else {
                                continue;
                            };
                            let node = Node {
                                cost: cost.saturating_add(demerits).saturating_add(extra),
                                parent: id,
                                action: Action::Line { line: LineEnd { last: c.last, indent, measure }, push },
                                state: Some(st),
                                prev: if final_line { line::FIRST_STATE } else { c.state },
                                line_no: if final_line { 0 } else { (line_no + 1).min(2) },
                                para_lines: if final_line { 0 } else { para_lines + 1 },
                                cut_lines: if final_line { 0 } else { cut },
                            };
                            push_node(&mut nodes, to, node);
                        }
                    }
                }
            }
        }
    }
    // 最もよい終わりの状態から、行の終わりと送りの指定をたどる。
    let mut actions = Vec::new();
    let mut id = best?;
    while nodes[id].parent != usize::MAX {
        actions.push(nodes[id].action);
        id = nodes[id].parent;
    }
    actions.reverse();
    let mut plan = Plan { ends: HashMap::new(), push: Vec::new() };
    let mut k = 0;
    for a in actions {
        match a {
            Action::Start => {}
            Action::Fixed { push } => {
                plan.push.push(push);
                k += 1;
            }
            Action::Line { line, push } => {
                plan.push.push(push);
                plan.ends.entry(k).or_default().push(line);
                if let Elem::Para(pe) = &elems[k]
                    && line.last + 1 == pe.para.units.len()
                {
                    k += 1;
                }
            }
        }
    }
    Some(plan)
}

/// 罰：エンジンの罰と、文書の設定の図版の前後の行の罰。
struct Penalties {
    fixed: crate::CompilePenalties,
    figure: u32,
}

/// 要素を置き、置いたことで生じる罰を返す。`tail` は（段落の最終行で、前に行があるか、段落の 2 行目か）。参照の
/// 費用の窓・宣言の数を越える置き方なら `None`。
#[allow(clippy::too_many_arguments)]
fn step(
    cx: &FlowCtx<'_>,
    st: &mut PageState,
    (index, notes): (usize, &[usize]),
    piece: &Piece,
    marks: &[Mark],
    follow: Follow<'_>,
    (last_line, second_line): (bool, bool),
    penalties: &Penalties,
) -> Option<u64> {
    let before = st.spot();
    let room = st.room(cx);
    st.place_marked(cx, index, piece, notes, marks, follow);
    st.forget(cx);
    let away = st.take_ref_cost()?
        + u64::from(st.take_float_distance()) * u64::from(penalties.fixed.float_away)
        + u64::from(st.take_figure_lines()) * u64::from(penalties.figure);
    let Some(room) = room else { return Some(away) };
    if st.spot() == before || piece.break_before.is_some() {
        return Some(away);
    }
    // 段を移った：残した空き行と孤立行。
    let pitch = cx.g.block_extent(2) - cx.g.block_extent(1);
    let empty = if pitch > Sp::ZERO { (room.0 / pitch.0).max(0) as u64 } else { 0 };
    let mut cost = away + u64::from(penalties.fixed.empty_line) * empty;
    if last_line {
        cost += u64::from(penalties.fixed.lone_last);
    }
    if second_line {
        cost += u64::from(penalties.fixed.lone_first);
    }
    Some(cost)
}
