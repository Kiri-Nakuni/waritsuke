//! 重なりの順（[`Layer`]）を、ページごとの深さ（[`crate::PlacedObject::depth`]）に直す。

use crate::doc::{Layer, Plane};

/// ページに重ねて描くもの一つの、名前と重なりの指定。
pub(crate) struct Node<'a> {
    pub name: Option<&'a str>,
    pub layer: &'a Layer,
}

/// `nodes`（文書の順）の深さを決める。本文の層を 0 とし、下に描くものから順に、本文より下は負、上は正の
/// 連番にする。`is_text(name)` は、その名前が本文の層のもの（インライン・ブロックの外部オブジェクト）か。
///
/// 上下の関係（`plane`、`level`、`above`、`below`）を辺とする有向グラフを、位相的に並べる。並べ方が複数あれば、文書の
/// 順で前のもの（本文の層は最初）を先にする。閉路があれば（関係に矛盾があれば）、`plane` と文書の順で並べ、
/// 二つ目の値を `true` にする。
pub(crate) fn depths(nodes: &[Node<'_>], is_text: impl Fn(&str) -> bool) -> (Vec<i32>, bool) {
    const TEXT: usize = 0;
    let n = nodes.len() + 1;
    // 頂点 0 は本文の層、k + 1 は nodes[k]。辺 a → b は「a を b より先（下）に描く」。
    let resolve = |name: &str| {
        nodes.iter().position(|m| m.name == Some(name)).map(|k| k + 1).or_else(|| is_text(name).then_some(TEXT))
    };
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (k, node) in nodes.iter().enumerate() {
        let me = k + 1;
        match node.layer.plane {
            Plane::Over => edges[TEXT].push(me),
            Plane::Under => edges[me].push(TEXT),
        }
        // 同じ `plane` の中では `level` の小さいものを下に（`plane` と合わせて矛盾しない）。
        for (j, other) in nodes.iter().enumerate() {
            if other.layer.plane == node.layer.plane && node.layer.level < other.layer.level {
                edges[me].push(j + 1);
            }
        }
        for other in node.layer.above.iter().filter_map(|x| resolve(x)) {
            edges[other].push(me);
        }
        for other in node.layer.below.iter().filter_map(|x| resolve(x)) {
            edges[me].push(other);
        }
    }
    let mut indegree = vec![0usize; n];
    for &b in edges.iter().flatten() {
        indegree[b] += 1;
    }
    // 入次数 0 のうち番号の最も小さいものを取る（頂点の数はページの重ねるものの数なので、線形の探索で足りる）。
    let mut order = Vec::with_capacity(n);
    let mut done = vec![false; n];
    while let Some(v) = (0..n).find(|&v| !done[v] && indegree[v] == 0) {
        done[v] = true;
        order.push(v);
        for &b in &edges[v] {
            indegree[b] -= 1;
        }
    }
    let conflict = order.len() < n;
    if conflict {
        let under = (1..n).filter(|&v| nodes[v - 1].layer.plane == Plane::Under);
        let over = (1..n).filter(|&v| nodes[v - 1].layer.plane == Plane::Over);
        order = under.chain([TEXT]).chain(over).collect();
    }
    let text_at = order.iter().position(|&v| v == TEXT).expect("本文の層") as i32;
    let mut depth = vec![0; nodes.len()];
    for (q, &v) in order.iter().enumerate() {
        if v != TEXT {
            depth[v - 1] = q as i32 - text_at;
        }
    }
    (depth, conflict)
}
