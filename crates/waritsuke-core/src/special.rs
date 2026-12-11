//! 構造の節（リンク・数式・印・スクリプトなど）：本文の範囲に役割と鍵を付け、組んだ結果でその範囲の矩形を返す。
//!
//! 節は組版の結果を変えない（付けても外しても、字の位置と行・ページの切れ目は同じ）。コアは鍵を比べもせず、
//! 中身（URL・数式の SVG・スクリプトなど）は使う側が鍵で引く。

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;

use crate::display::{Diagnostic, DiagnosticKind, Rect};
use crate::doc::{Block, BlockObject, Document, InlineKind, Paragraph, SourceSpan, TitleItem};

/// 構造の節の役割。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
pub enum SpecialRole {
    /// リンク（鍵は URL や、アンカーの名前など）。
    Link,
    /// 数式（鍵で数式の中身を引く）。
    Formula,
    /// 印（索引・注釈など、範囲を指すだけのもの）。
    Mark,
    /// スクリプト（鍵がスクリプトを指す。SVG の `<script>`、PDF の JavaScript など）。`lang` は言語の名前
    /// （Markdown のコードブロックの情報文字列と同じ流儀：`javascript`、`cpp` など）。コアは解釈しない。`None` なら
    /// 文書の既定（[`Document::script_lang`]）。組んだ結果（[`SpecialItem`]）では既定を入れる。
    Script {
        lang: Option<String>,
    },
    /// 使う側が決める役割（名前）。
    Custom(String),
    /// 表（[`crate::Table`]）。組版のエンジンが付ける：表の節の中に行の節、行の節の中にこまの節を置く。鍵は空。
    Table,
    TableRow,
    /// ヘッダー行かヘッダー列のこま。
    TableHeader,
    TableCell,
}

/// 構造の節：役割と、中身を引く鍵。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Special {
    pub role: SpecialRole,
    pub key: String,
}

impl Special {
    pub fn new(role: SpecialRole, key: impl Into<String>) -> Special {
        Special { role, key: key.into() }
    }
}

/// 段落の中の節：インライン要素の番号の範囲（`inlines[range]`）。端はインライン要素の境にしか置けない。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InlineSpan {
    pub range: Range<usize>,
    pub special: Special,
}

/// ブロックの並びの節：ブロックの番号の範囲（`blocks[range]`）。範囲の中の段落・見出し・引用の行が節になる。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BlockSpan {
    pub range: Range<usize>,
    pub special: Special,
}

/// 組んだ節（[`crate::Layout::specials`]）。並びは原稿の順（外の節が内の節より前）。
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
pub struct SpecialItem {
    pub role: SpecialRole,
    pub key: String,
    /// 包む節（[`crate::Layout::specials`] の番号）。一番外なら `None`。PDF の構造の木を作るのに使う。
    pub parent: Option<u32>,
    /// 行で分かれた断片：ページの番号と、行ごとの矩形（行の中の範囲と、行の字の大きさの枠）。ページの順。
    pub fragments: Vec<(u32, Rect)>,
}

/// 段落一つの節（[`SpecialPlan`]）。
struct ParaSpecials {
    /// 包むブロックの節で一番内側のもの。
    base: Option<u32>,
    /// インライン要素ごとの、一番内側の段落の中の節。
    inline: Vec<Option<u32>>,
}

/// 文書の節を確かめて番号を振ったもの。組版の間、段落（文書の中の位置）から節を引き、行ごとの断片を集める。
pub(crate) struct SpecialPlan {
    items: Vec<SpecialItem>,
    /// 段落の番地で引く（段落は組版の間、文書か、組版のエンジンが作った段落に借りられたまま動かない）。
    by_para: HashMap<*const Paragraph, ParaSpecials>,
    /// ブロックごとの、包む一番内側のブロックの節。
    by_block: Vec<Option<u32>>,
    /// ブロックの外部オブジェクトを包む一番内側の節（オブジェクトの番地で引く）。
    by_object: HashMap<*const BlockObject, Option<u32>>,
    /// 表のこまの節（こまの番地で引く）。
    by_cell: HashMap<*const crate::TableCell, u32>,
    /// 行ごとの断片：節の番号、ページの番号、矩形。
    fragments: RefCell<Vec<(u32, u32, Rect)>>,
}

impl SpecialPlan {
    /// 文書の節を確かめる。範囲が空か外れている節と、前の節と交差する節は外し、診断を足す。
    pub fn new(doc: &Document, diagnostics: &mut Vec<Diagnostic>) -> SpecialPlan {
        let mut plan = SpecialPlan {
            items: Vec::new(),
            by_para: HashMap::new(),
            by_object: HashMap::new(),
            by_cell: HashMap::new(),
            by_block: Vec::new(),
            fragments: RefCell::new(Vec::new()),
        };
        let mut blocks: Vec<&BlockSpan> = doc.spans.iter().collect();
        blocks.sort_by_key(|s| (s.range.start, std::cmp::Reverse(s.range.end)));
        let mut blocks = blocks.into_iter().peekable();
        // 開いているブロックの節（番号と終わり）。
        let mut open: Vec<(u32, usize)> = Vec::new();
        for (bi, b) in doc.blocks.iter().enumerate() {
            open.retain(|&(_, end)| end > bi);
            while let Some(s) = blocks.next_if(|s| s.range.start <= bi) {
                if s.range.start >= s.range.end || s.range.end > doc.blocks.len() {
                    invalid(&s.special, false, diagnostics);
                } else if open.last().is_some_and(|&(_, end)| end < s.range.end) {
                    invalid(&s.special, true, diagnostics);
                } else {
                    let id = plan.push(&s.special, open.last().map(|o| o.0), doc);
                    open.push((id, s.range.end));
                }
            }
            let base = open.last().map(|o| o.0);
            plan.by_block.push(base);
            plan.block(b, base, doc, diagnostics);
        }
        plan
    }

    /// ブロックの段落・外部オブジェクト・表の節（引用の中は入れ子のブロックも）。
    fn block(&mut self, b: &Block, base: Option<u32>, doc: &Document, diagnostics: &mut Vec<Diagnostic>) {
        let paragraphs: Box<dyn Iterator<Item = &Paragraph>> = match b {
            Block::Paragraph(p) => Box::new(std::iter::once(p)),
            Block::Heading(h) => Box::new(h.paragraphs()),
            Block::TitlePage(t) => Box::new(t.paragraphs()),
            _ => Box::new(std::iter::empty()),
        };
        for p in paragraphs {
            self.paragraph(p, base, doc, diagnostics);
        }
        let objects: Box<dyn Iterator<Item = &BlockObject>> = match b {
            Block::Object(o) => Box::new(std::iter::once(o)),
            Block::TitlePage(t) => Box::new(t.content.iter().filter_map(|i| match i {
                TitleItem::Object(o) => Some(o),
                _ => None,
            })),
            _ => Box::new(std::iter::empty()),
        };
        for o in objects {
            self.by_object.insert(o as *const BlockObject, base);
            if let Some(c) = &o.caption {
                self.paragraph(&c.paragraph, base, doc, diagnostics);
            }
        }
        match b {
            Block::Table(t) => self.table(t, base, doc, diagnostics),
            Block::Quote(q) => q.blocks.iter().for_each(|b| self.block(b, base, doc, diagnostics)),
            _ => {}
        }
    }

    /// 表の節：表の中に行、行の中にこま。キャプションと表の注は表の節の中に置く。
    fn table(&mut self, t: &crate::Table, base: Option<u32>, doc: &Document, diagnostics: &mut Vec<Diagnostic>) {
        let table = self.push(&Special::new(SpecialRole::Table, ""), base, doc);
        if let Some(c) = &t.caption {
            self.paragraph(&c.paragraph, Some(table), doc, diagnostics);
        }
        let grid = crate::table::Grid::new(t);
        let mut rows: Vec<Option<u32>> = vec![None; grid.parts.len()];
        for g in &grid.cells {
            let row = *rows[g.row]
                .get_or_insert_with(|| self.push(&Special::new(SpecialRole::TableRow, ""), Some(table), doc));
            let role =
                if g.head || t.columns[g.col].header { SpecialRole::TableHeader } else { SpecialRole::TableCell };
            let id = self.push(&Special::new(role, ""), Some(row), doc);
            self.by_cell.insert(g.cell as *const crate::TableCell, id);
            for b in &g.cell.blocks {
                match b {
                    Block::Paragraph(p) => self.paragraph(p, Some(id), doc, diagnostics),
                    Block::Quote(q) => q.paragraphs().for_each(|p| self.paragraph(p, Some(id), doc, diagnostics)),
                    Block::Object(o) => {
                        self.by_object.insert(o as *const BlockObject, Some(id));
                        if let Some(c) = &o.caption {
                            self.paragraph(&c.paragraph, Some(id), doc, diagnostics);
                        }
                    }
                    Block::Table(inner) => self.table(inner, Some(id), doc, diagnostics),
                    _ => {}
                }
            }
            if let Some(k) = &g.cell.corner {
                self.paragraph(&k.columns, Some(id), doc, diagnostics);
                self.paragraph(&k.rows, Some(id), doc, diagnostics);
            }
        }
        for p in &t.notes {
            self.paragraph(p, Some(table), doc, diagnostics);
        }
    }

    /// 表のこま `cell` の節。
    pub fn of_cell(&self, cell: &crate::TableCell) -> Option<u32> {
        self.by_cell.get(&(cell as *const crate::TableCell)).copied()
    }

    /// 組版のエンジンがこま `cell` の中身から作った段落 `made`（コードブロックの行）の節：こまの節。
    pub fn adopt_in_cell(&mut self, made: &Paragraph, cell: &crate::TableCell) {
        let base = self.of_cell(cell);
        self.by_para.insert(made as *const Paragraph, ParaSpecials { base, inline: vec![None; made.inlines.len()] });
    }

    /// 節 `id` とそれを包む節に、矩形 `rect` の断片を足す（表のこまの矩形）。
    pub fn rect_fragment(&self, id: u32, page: usize, rect: Rect) {
        for a in self.with_ancestors(id) {
            self.add_fragment(a, page, rect);
        }
    }

    /// 段落 `p` の節を確かめて番号を振る。注の本文の段落は、合印の節（なければ `base`）の中に置く。
    fn paragraph(&mut self, p: &Paragraph, base: Option<u32>, doc: &Document, diagnostics: &mut Vec<Diagnostic>) {
        let mut spans: Vec<&InlineSpan> = p.spans.iter().collect();
        spans.sort_by_key(|s| (s.range.start, std::cmp::Reverse(s.range.end)));
        let mut inline = vec![None; p.inlines.len()];
        let mut inner: Vec<(u32, usize)> = Vec::new();
        for s in spans {
            inner.retain(|&(_, end)| end > s.range.start);
            if s.range.start >= s.range.end || s.range.end > p.inlines.len() {
                invalid(&s.special, false, diagnostics);
            } else if inner.last().is_some_and(|&(_, end)| end < s.range.end) {
                invalid(&s.special, true, diagnostics);
            } else {
                let id = self.push(&s.special, inner.last().map(|o| o.0).or(base), doc);
                inline[s.range.clone()].fill(Some(id));
                inner.push((id, s.range.end));
            }
        }
        for (i, x) in p.inlines.iter().enumerate() {
            if let InlineKind::Note(note) = &x.kind {
                for body in &note.body {
                    self.paragraph(body, inline[i].or(base), doc, diagnostics);
                }
            }
        }
        self.by_para.insert(p as *const Paragraph, ParaSpecials { base, inline });
    }

    fn push(&mut self, s: &Special, parent: Option<u32>, doc: &Document) -> u32 {
        let role = match &s.role {
            SpecialRole::Script { lang: None } => SpecialRole::Script { lang: doc.script_lang.clone() },
            r => r.clone(),
        };
        self.items.push(SpecialItem { role, key: s.key.clone(), parent, fragments: Vec::new() });
        (self.items.len() - 1) as u32
    }

    /// 組版のエンジンが作った段落 `made`（同行見出し・注の本文など）の節を、インライン要素ごとの元（元の段落と
    /// その中の番号。`None` は元のない要素）から作る。
    pub fn derive<'p>(&mut self, made: &Paragraph, from: impl IntoIterator<Item = Option<(&'p Paragraph, usize)>>) {
        let mut inline = Vec::with_capacity(made.inlines.len());
        let mut base = None;
        for f in from {
            let s = f.and_then(|(p, i)| Some((self.by_para.get(&(p as *const Paragraph))?, i)));
            if let Some((s, _)) = s {
                base = base.or(s.base);
            }
            inline.push(s.and_then(|(s, i)| s.inline.get(i).copied().flatten().or(s.base)));
        }
        inline.resize(made.inlines.len(), None);
        self.by_para.insert(made as *const Paragraph, ParaSpecials { base, inline });
    }

    /// 組版のエンジンが `bi` 番目のブロックから作った段落 `made`（コードブロックの行）の節：ブロックを包む節。
    pub fn adopt(&mut self, made: &Paragraph, bi: usize) {
        let base = self.by_block.get(bi).copied().flatten();
        self.by_para.insert(made as *const Paragraph, ParaSpecials { base, inline: vec![None; made.inlines.len()] });
    }

    /// ブロックの外部オブジェクト `o` を包む一番内側の節。
    pub fn of_object(&self, o: &BlockObject) -> Option<u32> {
        self.by_object.get(&(o as *const BlockObject)).copied().flatten()
    }

    /// 段落 `p` のインライン要素 `inline` の一番内側の節。
    pub fn of(&self, p: &Paragraph, inline: u32) -> Option<u32> {
        let s = self.by_para.get(&(p as *const Paragraph))?;
        s.inline.get(inline as usize).copied().flatten().or(s.base)
    }

    /// ブロックの外部オブジェクト `o` の矩形を、それを包む節の断片に足す。
    pub fn object_fragment(&self, o: &BlockObject, page: usize, rect: Rect) {
        if let Some(id) = self.of_object(o) {
            for a in self.with_ancestors(id) {
                self.add_fragment(a, page, rect);
            }
        }
    }

    /// 節 `id` と、それを包む節。
    pub fn with_ancestors(&self, id: u32) -> impl Iterator<Item = u32> + '_ {
        std::iter::successors(Some(id), |&i| self.items[i as usize].parent)
    }

    /// 行の断片を足す。
    pub fn add_fragment(&self, id: u32, page: usize, rect: Rect) {
        self.fragments.borrow_mut().push((id, page as u32, rect));
    }

    /// 断片をページの順に節へ入れて、組んだ節の並びを返す。
    pub fn finish(self) -> Vec<SpecialItem> {
        let mut items = self.items;
        let mut fragments = self.fragments.into_inner();
        fragments.sort_by_key(|f| f.1);
        for (id, page, rect) in fragments {
            items[id as usize].fragments.push((page, rect));
        }
        items
    }
}

/// 範囲が空か外れている節（`crossing` なら前の節と交差する節）の診断を足す。
fn invalid(s: &Special, crossing: bool, diagnostics: &mut Vec<Diagnostic>) {
    diagnostics.push(Diagnostic {
        kind: DiagnosticKind::Input,
        source: SourceSpan::default(),
        message: if crossing {
            crate::Message::SpecialCrossing { key: s.key.clone() }
        } else {
            crate::Message::SpecialOutOfRange { key: s.key.clone() }
        },
    })
}
