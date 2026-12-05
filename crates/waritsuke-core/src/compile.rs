//! 文書全体最適化（コンパイルの方式、要件 §3.4）：本文の段落の行分割と、ページ・段への割り付けを、動的計画法で
//! 同時に決める。
//!
//! 状態は（次に置く要素、段落の中の次の行の始まりの箱、前の行の状態、段落の中の行の番号、ページの状態）。
//! ページの状態は先頭から詰める割り付けと同じ [`PageState`] で、遷移も同じ [`PageState::place`]。そのため、
//! ここで決めた行分割と「次の段へ送る」指定（[`Piece::push`]）を割り付けに渡せば、ここで見積もった場所に
//! そのまま置かれる。ページの通し番号は状態に持たず、偶奇だけを持つ（[`PageState::key`]。研究の D5：
//! 条件と費用はページの偶奇だけで決まる）。
//!
//! 費用は、行の費用（段落最適化と同じ demerits）、孤立行の罰、段を移ったときに残した空き行の罰（どちらも [`crate::CompilePenalties`]）の和。改ページの
//! 指定による空きと、文書の最後のページの空きには罰を課さない（JLReq §4.1.5）。費用の等しい解の中では、先に
//! 見つけたもの（行の終わりの小さい順、送らない方を先に調べる）を選ぶ。

use std::collections::{BTreeMap, HashMap};

use crate::length::Sp;
use crate::line::{self, OVERFULL};
use crate::page::{FlowCtx, Follow, PageKey, PageState, Piece};
use crate::para::Para;

/// 動的計画法の入力の要素。
pub(crate) enum Elem<'a> {
    /// 場所だけを決める要素（見出し、空き行、ブロック、行分割を決めてある段落の行など）と、合印のある脚注。
    Fixed { piece: Piece, notes: &'a [usize] },
    /// 行分割も決める段落。
    Para(ParaElem<'a>),
}

/// 行分割も決める段落。
pub(crate) struct ParaElem<'a> {
    pub para: &'a Para,
    pub measure: Sp,
    /// 行 `start..=last` の要素（最初の行の改ページの指定は含めない）と、合印のある脚注。
    pub line: Box<dyn Fn(usize, usize) -> (Piece, Vec<usize>) + 'a>,
    /// 最初の行の要素の改ページの指定。
    pub first: Piece,
}

/// 動的計画法の結果：行分割を決めた段落（要素の番号ごと）の改行の位置と、要素の並び（段落は行ごと）の
/// 「次の段へ送る」指定。
pub(crate) struct Plan {
    pub ends: HashMap<usize, Vec<usize>>,
    pub push: Vec<bool>,
}

/// 状態からの一歩。
#[derive(Clone, Copy)]
enum Action {
    Start,
    Fixed { push: bool },
    Line { last: usize, push: bool },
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
}

/// 同じ進み具合（要素の番号、行の始まりの箱）の状態の表。並びは見つけた順。
#[derive(Default)]
struct Bucket {
    index: HashMap<(usize, u8, PageKey), usize>,
    order: Vec<usize>,
}

/// 文書全体最適化を解く。`elems` は文書の順の要素。
pub(crate) fn solve(cx: &FlowCtx<'_>, elems: &[Elem<'_>], penalties: &crate::CompilePenalties) -> Plan {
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
    let mut lines: HashMap<(usize, usize, usize), (Piece, Vec<usize>)> = HashMap::new();
    let mut nodes: Vec<Node> = vec![Node {
        cost: 0,
        parent: usize::MAX,
        action: Action::Start,
        state: Some(PageState::default()),
        prev: line::FIRST_STATE,
        line_no: 0,
    }];
    let mut buckets: BTreeMap<(usize, usize), Bucket> = BTreeMap::new();
    buckets.entry((0, 0)).or_default().order.push(0);
    let mut best: Option<usize> = None;
    while let Some(((k, b), bucket)) = buckets.pop_first() {
        for id in bucket.order {
            let (cost, state, prev, line_no) = {
                let n = &mut nodes[id];
                (n.cost, n.state.take().expect("展開していない"), n.prev, n.line_no)
            };
            let Some(elem) = elems.get(k) else {
                if best.is_none_or(|b| cost < nodes[b].cost) {
                    best = Some(id);
                }
                continue;
            };
            let mut push_node = |nodes: &mut Vec<Node>, to: (usize, usize), node: Node| {
                let key = (node.prev, node.line_no, node.state.as_ref().expect("新しい状態").key(cx));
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
                Elem::Fixed { piece, notes } => {
                    // 天地の浮動体は、今の段の地に置くか、次の段の天へ送るかを選ぶ。
                    let choices: &[bool] = if piece.float.is_some() { &[false, true] } else { &[false] };
                    for &push in choices {
                        let mut st = state.clone();
                        let piece = Piece { push, ..*piece };
                        let extra = step(cx, &mut st, &piece, notes, follow(true), (false, false), penalties);
                        let node = Node {
                            cost: cost + extra,
                            parent: id,
                            action: Action::Fixed { push },
                            state: Some(st),
                            prev: line::FIRST_STATE,
                            line_no: 0,
                        };
                        push_node(&mut nodes, (k + 1, 0), node);
                    }
                }
                Elem::Para(pe) => {
                    let n = pe.para.units.len();
                    let pre = prefixes.entry(k).or_insert_with(|| line::Prefix::new(pe.para));
                    for c in line::candidates(pe.para, pre, b, pe.measure) {
                        let final_line = c.last + 1 == n;
                        let demerits = if c.demerits == OVERFULL {
                            OVERFULL
                        } else {
                            c.demerits + line::transition(prev, c.state, final_line)
                        };
                        let (mut piece, notes) =
                            lines.entry((k, b, c.last)).or_insert_with(|| (pe.line)(b, c.last)).clone();
                        if b == 0 {
                            (piece.break_before, piece.column_breaks) = (pe.first.break_before, pe.first.column_breaks);
                        }
                        let to = if final_line { (k + 1, 0) } else { (k, c.last + 1) };
                        // 送るのは、段の残りが本文三行分より少ないときだけ（それより前で送ると空き行の罰が大きく、
                        // 選ばれない）。
                        let can_push = piece.break_before.is_none()
                            && state.room(cx).is_some_and(|r| r < cx.g.block_extent(3) + cx.g.leading());
                        for push in [false, true] {
                            if push && !can_push {
                                continue;
                            }
                            let mut st = state.clone();
                            let piece = Piece { push, ..piece };
                            let tail = (line_no >= 1 && final_line, line_no == 1);
                            let extra = step(cx, &mut st, &piece, &notes, follow(final_line), tail, penalties);
                            let node = Node {
                                cost: cost.saturating_add(demerits).saturating_add(extra),
                                parent: id,
                                action: Action::Line { last: c.last, push },
                                state: Some(st),
                                prev: if final_line { line::FIRST_STATE } else { c.state },
                                line_no: if final_line { 0 } else { (line_no + 1).min(2) },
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
    let mut id = best.expect("要素を置き終えた状態がある");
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
            Action::Line { last, push } => {
                plan.push.push(push);
                plan.ends.entry(k).or_default().push(last);
                if let Elem::Para(pe) = &elems[k]
                    && last + 1 == pe.para.units.len()
                {
                    k += 1;
                }
            }
        }
    }
    plan
}

/// 要素を置き、置いたことで生じる罰を返す。`tail` は（段落の最終行で、前に行があるか、段落の 2 行目か）。
fn step(
    cx: &FlowCtx<'_>,
    st: &mut PageState,
    piece: &Piece,
    notes: &[usize],
    follow: Follow<'_>,
    (last_line, second_line): (bool, bool),
    penalties: &crate::CompilePenalties,
) -> u64 {
    let before = st.spot();
    let room = st.room(cx);
    st.place(cx, 0, piece, notes, follow, None);
    st.forget(cx);
    let away = u64::from(st.take_float_distance()) * u64::from(penalties.float_away);
    let Some(room) = room else { return away };
    if st.spot() == before || piece.break_before.is_some() {
        return away;
    }
    // 段を移った：残した空き行と孤立行。
    let pitch = cx.g.block_extent(2) - cx.g.block_extent(1);
    let empty = if pitch > Sp::ZERO { (room.0 / pitch.0).max(0) as u64 } else { 0 };
    let mut cost = away + u64::from(penalties.empty_line) * empty;
    if last_line {
        cost += u64::from(penalties.lone_last);
    }
    if second_line {
        cost += u64::from(penalties.lone_first);
    }
    cost
}
