//! 文書全体最適化（と、回り込む浮動体のあるプレビュー）：一度作った要素の並びから、本文の段落の行分割と段への
//! 送りを決める（[`Engine::compile_plan`]）。

use super::flow::{FootArea, Overrides, Row, Stacked, adjustable, line_lines};
use super::sequence::Kind;
use super::*;

impl Engine {
    /// 本文の段落（行分割を決め直せるもの）の改行の位置と、要素ごとの送りの指定を決める。
    pub(super) fn compile_plan(
        &self,
        cx: &Cx<'_>,
        foot_area: &FootArea,
        stacked: &Stacked<'_>,
        keep_at_verso: bool,
        choices: crate::compile::Choices,
    ) -> (Overrides, Vec<bool>) {
        let (rows, pieces) = (stacked.flow.rows(), stacked.flow.pieces());
        let foot = foot_area.footnotes(stacked.flow.notes(), cx.s.direction);
        let figure_lines = cx.s.rules.figure_lines;
        let (refs, para_marks, object_target) = ref_tables(cx.entries, rows);
        let marks_in = |i: usize, sets: &mut dyn Iterator<Item = (usize, usize)>| -> Vec<Mark> {
            let Some(ms) = para_marks.get(&i) else { return Vec::new() };
            let ranges: Vec<_> = sets.collect();
            ms.iter().filter(|(u, _)| ranges.iter().any(|&(a, b)| (a..=b).contains(u))).map(|&(_, m)| m).collect()
        };
        let row_marks = |row: &Row<'_>| -> Vec<Mark> {
            match row {
                Row::Line(i, set) => marks_in(*i, &mut std::iter::once((set.start, set.last))),
                Row::Lines(i, sets) => marks_in(*i, &mut sets.iter().map(|s| (s.start, s.last))),
                Row::Heading { para, lines, sub } => {
                    let mut m = marks_in(*para, &mut lines.iter().map(|s| (s.start, s.last)));
                    if let Some((j, sl)) = sub {
                        m.extend(marks_in(*j, &mut sl.iter().map(|s| (s.start, s.last))));
                    }
                    m
                }
                Row::Object(_, Some(c)) => marks_in(c.para, &mut c.lines.iter().map(|s| (s.start, s.last))),
                Row::Blank | Row::Separator(_) | Row::Object(_, None) | Row::Table(_) => Vec::new(),
            }
        };
        let mut flow_cx = crate::page::FlowCtx {
            g: cx.geometry,
            foot: &foot,
            keep_at_verso,
            figure_lines: figure_lines.map_or(0, |f| f.lines),
            refs: &refs,
            dangling: self.penalties.dangling,
        };
        let eligible = |i: usize| {
            let e = &cx.entries[i];
            matches!(e.source.kind, Kind::Body) && adjustable(e.para, stacked.fixed_paras.contains(&i))
        };
        let body = cx.body();
        let mut elems: Vec<crate::compile::Elem<'_>> = Vec::new();
        let mut para_index: Vec<usize> = Vec::new();
        let mut n = 0;
        while n < pieces.len() {
            let i = match &rows[n] {
                Row::Line(i, _) if eligible(*i) => *i,
                _ => {
                    let mut piece = pieces[n];
                    if let Row::Object(o, _) = &rows[n] {
                        piece.target = object_target(o);
                    }
                    let marks = row_marks(&rows[n]);
                    elems.push(crate::compile::Elem::Fixed { index: n, piece, marks });
                    para_index.push(usize::MAX);
                    n += 1;
                    continue;
                }
            };
            let first = pieces[n];
            while matches!(&rows.get(n), Some(Row::Line(j, _)) if *j == i) {
                n += 1;
            }
            let e = &cx.entries[i];
            let (para, p) = (e.para, e.source.paragraph);
            let ids = e.source.doc_para.map_or(&[][..], |k| cx.notes.footnote_ids(k));
            let geometry = cx.geometry;
            let own_marks = para_marks.get(&i).cloned().unwrap_or_default();
            let line = move |start: usize, last: usize, measure: Sp| {
                let marks = own_marks.iter().filter(|(u, _)| (start..=last).contains(u)).map(|&(_, m)| m).collect();
                let set = line::set_line(para, start, last, measure);
                let extent = geometry.block_extent(line_lines(para, p, &set, geometry).0 as usize);
                let notes = ids
                    .iter()
                    .zip(&para.note_units)
                    .filter_map(|(id, &u)| id.filter(|_| (start..=last).contains(&(u as usize))))
                    .collect();
                (Piece { extent, adjustable: true, ..body }, notes, marks)
            };
            elems.push(crate::compile::Elem::Para(crate::compile::ParaElem {
                para,
                measure: e.measure,
                line: Box::new(line),
                first,
                optimal: e.breaks.to_vec(),
            }));
            para_index.push(i);
        }
        let figure_penalty = figure_lines.map_or(0, |f| f.penalty);
        // 参照の費用を満たす組み方がなければ、参照の費用を除いて解き直す。
        let plan = match crate::compile::solve(&flow_cx, &elems, &self.penalties, figure_penalty, choices) {
            Some(plan) => plan,
            None => {
                flow_cx.refs = &[];
                crate::compile::solve(&flow_cx, &elems, &self.penalties, figure_penalty, choices)
                    .expect("参照の費用がなければ組み方は必ずある")
            }
        };
        let ends = plan.ends.into_iter().map(|(k, ends)| (para_index[k], ends)).collect();
        (ends, plan.push)
    }
}

/// 参照の費用の表：参照（[`crate::Reference`]）ごとの [`RefSpec`]、段落の番号ごとの、参照の端の印と単位の位置、
/// ブロックの外部オブジェクトの参照先の番号。参照先は、参照の参照先の名前を、文書中に現れる順に番号にしたもの。
/// 文書にない名前への参照は数えない。
#[allow(clippy::type_complexity)]
fn ref_tables<'p>(
    entries: &[Entry<'p>],
    rows: &[Row<'p>],
) -> (Vec<RefSpec>, HashMap<usize, Vec<(usize, Mark)>>, impl Fn(&crate::BlockObject) -> Option<u16> + 'p) {
    let kinds = |i: usize| {
        let (p, para) = (entries[i].source.paragraph, entries[i].para);
        para.anchors.iter().map(move |&(idx, u)| (&p.inlines[idx as usize].kind, u))
    };
    // 文書にある参照先の名前（アンカー・位置に依存する文言・名前の付いたオブジェクト）。
    let mut defined: HashSet<&str> = HashSet::new();
    for i in 0..entries.len() {
        for (k, _) in kinds(i) {
            match k {
                InlineKind::Anchor(name) => _ = defined.insert(name),
                InlineKind::PlaceRef(r) => _ = defined.insert(&r.name),
                _ => {}
            }
        }
    }
    for row in rows {
        if let Row::Object(o, _) = row
            && let Some(name) = &o.object.name
        {
            defined.insert(name);
        }
    }
    let mut names: Vec<String> = Vec::new();
    let mut refs = Vec::new();
    let mut marks: HashMap<usize, Vec<(usize, Mark)>> = HashMap::new();
    for i in 0..entries.len() {
        for (k, u) in kinds(i) {
            let InlineKind::Reference(r) = k else { continue };
            if !defined.contains(r.target.as_str()) || refs.len() >= usize::from(u16::MAX) {
                continue;
            }
            let target = names.iter().position(|n| *n == r.target).unwrap_or_else(|| {
                names.push(r.target.clone());
                names.len() - 1
            }) as u16;
            let window = r.by_spread.len().saturating_sub(1) / 2;
            let mut by_spread = r.by_spread.clone();
            by_spread.resize(2 * window + 1, 0);
            marks.entry(i).or_default().push((u, Mark::From(refs.len() as u16)));
            refs.push(RefSpec { target, by_spread, window, side: r.side });
        }
    }
    let id = move |name: &str| names.iter().position(|n| n == name).map(|t| t as u16);
    for i in 0..entries.len() {
        for (k, u) in kinds(i) {
            let name = match k {
                InlineKind::Anchor(name) => name,
                InlineKind::PlaceRef(r) => &r.name,
                _ => continue,
            };
            if let Some(t) = id(name) {
                marks.entry(i).or_default().push((u, Mark::To(t)));
            }
        }
    }
    let object_target = move |o: &crate::BlockObject| o.object.name.as_deref().and_then(&id);
    (refs, marks, object_target)
}
