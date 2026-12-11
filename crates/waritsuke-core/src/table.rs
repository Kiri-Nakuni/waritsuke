//! 表（[`Table`]、JLReq §4.4）の型。
//!
//! 表は、こま（[`TableCell`]）を列と行に並べたもの。行は表の全体の組方向（[`TableStyle::direction`]）の行送り方向に、
//! 列は字詰め方向に並ぶ：横組の表では行が上から下へ、こまが左から右へ、縦組の表では行が右から左へ、こまが上から
//! 下へ並ぶ（JLReq §4.4.2）。辺の名前も表の組方向で読む：`before`・`after` は行送り方向の前・後（横組の上・下）、
//! `start`・`end` は字詰め方向の始め・終わり（横組の左・右）。

use crate::color::Fill;
use crate::doc::{Block, Caption, Float, Paragraph};
use crate::length::{Length, Scaled, Sp};
use crate::settings::Direction;

/// 表。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Table {
    /// 列ごとの指定。列の数はこれで決まる。
    pub columns: Vec<TableColumn>,
    /// ヘッダー行。分けた表の後ろの段・ページの先頭に繰り返す。
    pub head: Vec<TableRow>,
    /// 本体の行のまとまり。まとまりの間に [`TableRules::groups`] の罫を引く。
    pub body: Vec<Vec<TableRow>>,
    /// フッター行。
    pub foot: Vec<TableRow>,
    /// キャプション（表の字の大きさで、表の全体の幅で組む。既定の位置は [`crate::CaptionSide`] による）。
    pub caption: Option<Caption>,
    /// 表の注：表の後ろに、表の注の字の大きさ（[`TableStyle::note_size`]）で組む段落。
    pub notes: Vec<Paragraph>,
    pub style: TableStyle,
    pub placement: TablePlacement,
}

impl Table {
    pub fn new(columns: Vec<TableColumn>, head: Vec<TableRow>, body: Vec<Vec<TableRow>>) -> Table {
        Table { columns, head, body, ..Table::default() }
    }

    /// 行をヘッダー・本体・フッターの順に、本体のまとまりの番号（ヘッダーとフッターは `None`）と並べる。
    pub(crate) fn rows(&self) -> impl Iterator<Item = (Option<usize>, &TableRow)> {
        self.head
            .iter()
            .map(|r| (None, r))
            .chain(self.body.iter().enumerate().flat_map(|(g, rows)| rows.iter().map(move |r| (Some(g), r))))
            .chain(self.foot.iter().map(|r| (None, r)))
    }
}

/// 列の指定。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct TableColumn {
    pub width: ColumnWidth,
    /// この列のこまのそろえの既定。
    pub align: CellAlign,
    /// ヘッダー列（後ろの列との間に [`TableRules::header_column`] の罫を引く）。
    pub header: bool,
}

impl TableColumn {
    pub fn new(align: CellAlign) -> TableColumn {
        TableColumn { align, ..TableColumn::default() }
    }
}

/// 列の幅。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ColumnWidth {
    /// 中身から決める：こまの最も長い行に余白を足した幅。行長に入らなければ、改行できる所で改行して縮める。
    #[default]
    Auto,
    /// 決めた幅（こまの余白を含む）。長さの `zw` は表の字の大きさ。
    Fixed(Length),
    /// 残りの長さを比で分ける（Pandoc の表の列の幅の比）。
    Ratio(u32),
}

/// 表の行。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct TableRow {
    /// こま。上の行から行の合成でつながった列は飛ばして、字詰め方向の順に並べる（JLReq §4.4.2）。
    pub cells: Vec<TableCell>,
}

impl TableRow {
    pub fn new(cells: Vec<TableCell>) -> TableRow {
        TableRow { cells }
    }
}

/// こま。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TableCell {
    /// 中身：段落、引用、コードブロック、その場に置くブロックの外部オブジェクト（キャプションは、こまの行長で組む
    /// 段落として図版の前か後ろに置く）、入れ子の表。ほかのブロックは
    /// 無視して診断を返す。入れ子の表は、こまの組方向で、分けない一つの箱として組む（こまと組方向の違う表と、
    /// 表と組方向の違うこまの中の表は置かない）。中身の注は、表の注に送る（表ごとに 1 から番号を振る）。
    pub blocks: Vec<Block>,
    /// 列の合成（字詰め方向にいくつの列にわたるか）と行の合成。1 以上。行の合成はヘッダー・本体のまとまり・
    /// フッターの区分をまたげない（区分の終わりで切って診断を返す）。
    pub col_span: u32,
    pub row_span: u32,
    /// そろえ（`None` は列の既定）。
    pub align: Option<CellAlign>,
    pub v_align: CellVAlign,
    /// こまの組方向（`None` は表の全体の組方向）。一つのこまの中では混ぜない（JLReq §4.4.2）。
    pub direction: Option<Direction>,
    /// 辺の罫の上書きと斜めの線。
    pub rules: CellRules,
    pub background: Option<Fill>,
    /// 隅のこま：斜めの線（`before`・`start` の隅から `after`・`end` の隅へ）で分け、`end`・`before` の隅に列の
    /// 見出し、`start`・`after` の隅に行の見出しを置く。こまの大きさは、斜めの線が二つの見出しの間を通るように
    /// 決める。隅のこまの `blocks` は使わない。
    pub corner: Option<Corner>,
}

impl TableCell {
    pub fn new(blocks: Vec<Block>) -> TableCell {
        TableCell {
            blocks,
            col_span: 1,
            row_span: 1,
            align: None,
            v_align: CellVAlign::default(),
            direction: None,
            rules: CellRules::default(),
            background: None,
            corner: None,
        }
    }

    /// 段落一つのこま。
    pub fn paragraph(p: Paragraph) -> TableCell {
        TableCell::new(vec![Block::Paragraph(p)])
    }
}

/// 隅のこまの二つの見出し（どちらも一行で組む）。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Corner {
    /// 列の見出し（`end`・`before` の隅。横組の表の右上）。
    pub columns: Paragraph,
    /// 行の見出し（`start`・`after` の隅。横組の表の左下）。
    pub rows: Paragraph,
    /// 斜めの線（`None` は既定の表罫）。
    pub rule: Option<TableRule>,
}

impl Corner {
    pub fn new(columns: Paragraph, rows: Paragraph) -> Corner {
        Corner { columns, rows, rule: None }
    }
}

/// こまの中身の字詰め方向のそろえ。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum CellAlign {
    #[default]
    Start,
    Center,
    End,
    /// 均等割り（ヘッダーの「合　計」など。段落のそろえ [`crate::Align::Distribute`]）。
    Distribute,
    /// 列の中で、この字（小数点など）の位置をそろえる。字のない行は末尾をその位置にそろえる。そろえた全体は
    /// こまの中央に置く。ヘッダー行のこまは、こまの指定がなければ中央にそろえる（`Figures` も）。
    Char(char),
    /// 数値：列の中で最も長い行をこまのほぼ中央に置き（後ろの空きを前の空きより大きくしない）、ほかの行はその
    /// 末尾にそろえる（JLReq §4.4.3）。
    Figures,
}

/// こまの中身の行送り方向のそろえ。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum CellVAlign {
    Start,
    #[default]
    Center,
    End,
}

/// 罫の太さ。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum RuleWeight {
    /// 引かない（見えない罫。こまの余白は [`CellPadding::invisible`]）。
    #[default]
    None,
    /// 表罫（0.12 mm、JIS X 4051 の参考値）。
    Thin,
    /// 中細罫（0.25 mm）。
    Medium,
    /// 裏罫（0.4 mm）。
    Thick,
    /// 太さを決める（`zw` は表の字の大きさ）。
    Width(Length),
}

impl RuleWeight {
    /// 表罫の太さ（0.12 mm）。
    pub(crate) const THIN: Sp = Sp(22377);
    pub(crate) const MEDIUM: Sp = Sp(46619);
    pub(crate) const THICK: Sp = Sp(74590);
}

/// 罫の太さと色（`fill` が `None` なら不透明の黒）。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub struct TableRule {
    pub weight: RuleWeight,
    pub fill: Option<Fill>,
}

impl TableRule {
    pub const NONE: TableRule = TableRule { weight: RuleWeight::None, fill: None };
    pub const THIN: TableRule = TableRule { weight: RuleWeight::Thin, fill: None };
    pub const MEDIUM: TableRule = TableRule { weight: RuleWeight::Medium, fill: None };
    pub const THICK: TableRule = TableRule { weight: RuleWeight::Thick, fill: None };

    pub fn new(weight: RuleWeight, fill: Option<Fill>) -> TableRule {
        TableRule { weight, fill }
    }
}

/// こまの辺の罫の上書き（`None` は表の既定）と斜めの線。隣のこまと接する辺は、太い方を使う。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub struct CellRules {
    pub before: Option<TableRule>,
    pub after: Option<TableRule>,
    pub start: Option<TableRule>,
    pub end: Option<TableRule>,
    /// `before`・`start` の隅から `after`・`end` の隅への斜めの線（横組の `╲`）。
    pub down: Option<TableRule>,
    /// `before`・`end` の隅から `after`・`start` の隅への斜めの線（横組の `╱`）。
    pub up: Option<TableRule>,
}

/// 表の罫の既定。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct TableRules {
    /// 表の外枠：行送り方向の前・後、字詰め方向の始め・終わり。
    pub before: TableRule,
    pub after: TableRule,
    pub start: TableRule,
    pub end: TableRule,
    /// ヘッダー行の後ろ、フッター行の前、本体の行のまとまりの間。
    pub head: TableRule,
    pub foot: TableRule,
    pub groups: TableRule,
    /// 本体の行の間、列の間、ヘッダー列の後ろ。
    pub rows: TableRule,
    pub columns: TableRule,
    pub header_column: TableRule,
}

impl Default for TableRules {
    /// JLReq §4.4.3 の例：表の上の辺は中細罫、ヘッダー行の後ろ・まとまりの間・フッター行の前・表の下の辺は表罫、
    /// 縦の罫と本体の行の間は引かない。
    fn default() -> TableRules {
        TableRules {
            before: TableRule::MEDIUM,
            after: TableRule::THIN,
            start: TableRule::NONE,
            end: TableRule::NONE,
            head: TableRule::THIN,
            foot: TableRule::THIN,
            groups: TableRule::THIN,
            rows: TableRule::NONE,
            columns: TableRule::NONE,
            header_column: TableRule::NONE,
        }
    }
}

impl TableRules {
    /// すべての罫を表罫にする（格子の表）。
    pub fn grid() -> TableRules {
        TableRules {
            before: TableRule::THIN,
            after: TableRule::THIN,
            start: TableRule::THIN,
            end: TableRule::THIN,
            head: TableRule::THIN,
            foot: TableRule::THIN,
            groups: TableRule::THIN,
            rows: TableRule::THIN,
            columns: TableRule::THIN,
            header_column: TableRule::THIN,
        }
    }

    /// 罫を引かない。
    pub fn none() -> TableRules {
        TableRules {
            before: TableRule::NONE,
            after: TableRule::NONE,
            start: TableRule::NONE,
            end: TableRule::NONE,
            head: TableRule::NONE,
            foot: TableRule::NONE,
            groups: TableRule::NONE,
            rows: TableRule::NONE,
            columns: TableRule::NONE,
            header_column: TableRule::NONE,
        }
    }
}

/// こまの余白（`zw` は表の字の大きさ）。行送り方向の余白は、接する罫が見えるか（太さがあるか）で選ぶ。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct CellPadding {
    /// 字詰め方向（既定は二分）。
    pub inline: Length,
    /// 行送り方向：見える罫との間（既定は二分）と、見えない罫との間（既定は四分）。
    pub visible: Length,
    pub invisible: Length,
}

impl Default for CellPadding {
    fn default() -> CellPadding {
        CellPadding {
            inline: Length::Zw(Scaled(65536 / 2)),
            visible: Length::Zw(Scaled(65536 / 2)),
            invisible: Length::Zw(Scaled(65536 / 4)),
        }
    }
}

/// 表の書式。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct TableStyle {
    /// 表の全体の組方向（`None` は本文と同じ）。本文と違えば、表は分けない一つの箱にする。
    pub direction: Option<Direction>,
    /// 本文の字の大きさに対する表の字の大きさの比（既定 8/9）。
    pub size: Scaled,
    /// 本文の字の大きさに対する表の注の字の大きさの比（既定 7/9）。
    pub note_size: Scaled,
    /// こまの中の行間（`None` は表の字の大きさの二分）。`zw` は表の字の大きさ。
    pub leading: Option<Length>,
    pub padding: CellPadding,
    /// `Auto` の列の幅を、表の字の大きさの整数倍に切り上げる（JLReq §4.4.3 の例）。
    pub snap: bool,
    pub rules: TableRules,
    /// 本体の行を何行ごとに区切って、行間に表の字の大きさの四分を足すか（大きな表を読みやすくする）。
    pub group_every: Option<u32>,
    /// 分けた表の後ろの段・ページの先頭に、いつもヘッダー行を繰り返す。`false` なら、縦組の本文では偶数ページの
    /// 先頭だけに繰り返す（JLReq §4.4.6）。横組の本文ではいつも繰り返す。
    pub repeat_head_always: bool,
}

impl Default for TableStyle {
    fn default() -> TableStyle {
        TableStyle {
            direction: None,
            size: Scaled(65536 * 8 / 9),
            note_size: Scaled(65536 * 7 / 9),
            leading: None,
            padding: CellPadding::default(),
            snap: true,
            rules: TableRules::default(),
            group_every: None,
            repeat_head_always: false,
        }
    }
}

/// 表のページへの置き方（JLReq §4.4.4）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TablePlacement {
    /// その場に置き、行の境で段・ページに分けてよい（行の合成でつながった行は分けない）。キャプション・ヘッダー
    /// 行・最初の本体の行の間では分けない。表の組方向が本文と違えば `Keep` として組む。
    #[default]
    Split,
    /// その場に置き、分けない（今の段に入らなければ次の段から）。
    Keep,
    /// 浮動体（図版と同じ）。分けない。
    Float(Float),
}

/// こまの並べ方を決めたもの：こまごとの行と列の位置と大きさ（行の合成・列の合成）。
#[derive(Clone, Copy, Debug)]
pub(crate) struct GridCell<'t> {
    pub row: usize,
    pub col: usize,
    pub rows: usize,
    pub cols: usize,
    pub cell: &'t TableCell,
    /// ヘッダー行のこまか。
    pub head: bool,
}

impl GridCell<'_> {
    /// こまのそろえ：こまの指定、なければ列の既定。ヘッダー行のこまは、字の位置・数値でそろえる列でも中央にする。
    pub fn align(&self, t: &Table) -> CellAlign {
        self.cell.align.unwrap_or_else(|| match t.columns[self.col].align {
            CellAlign::Char(_) | CellAlign::Figures if self.head => CellAlign::Center,
            a => a,
        })
    }
}

/// 表の行の区分（罫の既定を選ぶ）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowPart {
    Head,
    Body(usize),
    Foot,
}

/// 表のこまを、JLReq §4.4.2 の順（HTML の表と同じ）に並べたもの。
pub(crate) struct Grid<'t> {
    pub cells: Vec<GridCell<'t>>,
    /// 行ごとの区分。
    pub parts: Vec<RowPart>,
    pub columns: usize,
    /// 列の数を超えて捨てたこまの数。
    pub dropped: usize,
    /// 行の合成を、区分（ヘッダー・本体のまとまり・フッター）の終わりで切ったこまの数。
    pub clipped: usize,
}

impl<'t> Grid<'t> {
    /// 行の中のこまを、上の行から行の合成でつながった列を飛ばして並べる。列の数を超えるこまは捨て、行の合成は表の
    /// 終わりで切る。足りない所は空のこまのまま（[`Grid::cells`] に入らない）。
    pub fn new(t: &'t Table) -> Grid<'t> {
        let columns = t.columns.len();
        let parts: Vec<RowPart> = t.rows().map(|(g, _)| g.map_or(RowPart::Head, RowPart::Body)).collect();
        let n_head = t.head.len();
        let parts: Vec<RowPart> = parts
            .into_iter()
            .enumerate()
            .map(|(r, p)| if p == RowPart::Head && r >= n_head { RowPart::Foot } else { p })
            .collect();
        let n_rows = parts.len();
        // 行の合成で埋まった列：列ごとの、埋まっている最後の行の次。
        let mut filled = vec![0usize; columns];
        let mut cells = Vec::new();
        let (mut dropped, mut clipped) = (0, 0);
        for (r, (_, row)) in t.rows().enumerate() {
            let mut col = 0;
            for cell in &row.cells {
                while col < columns && filled[col] > r {
                    col += 1;
                }
                if col >= columns {
                    dropped += 1;
                    continue;
                }
                // 列の合成は、埋まった列か表の端で切る。
                let mut cols = 1;
                while cols < cell.col_span.max(1) as usize && col + cols < columns && filled[col + cols] <= r {
                    cols += 1;
                }
                // 行の合成は、ヘッダー・本体・フッターの区分の終わりで切る。
                let mut rows = 1;
                while rows < cell.row_span.max(1) as usize && r + rows < n_rows && parts[r + rows] == parts[r] {
                    rows += 1;
                }
                if rows < cell.row_span.max(1) as usize && r + rows < n_rows {
                    clipped += 1;
                }
                for f in &mut filled[col..col + cols] {
                    *f = r + rows;
                }
                cells.push(GridCell { row: r, col, rows, cols, cell, head: parts[r] == RowPart::Head });
                col += cols;
            }
        }
        Grid { cells, parts, columns, dropped, clipped }
    }
}

impl Table {
    /// 表の段落（キャプション、こまの段落・引用の段落・隅の見出し、表の注）。コードブロックの行は含まない。
    pub(crate) fn paragraphs(&self) -> Box<dyn Iterator<Item = &crate::Paragraph> + '_> {
        let cells = self.rows().flat_map(|(_, r)| &r.cells).flat_map(|c| {
            let blocks = c.blocks.iter().flat_map(|b| -> Box<dyn Iterator<Item = &crate::Paragraph> + '_> {
                match b {
                    Block::Paragraph(p) => Box::new(std::iter::once(p)),
                    Block::Quote(q) => Box::new(q.paragraphs.iter()),
                    Block::Object(o) => Box::new(o.caption.iter().map(|c| &c.paragraph)),
                    Block::Table(t) => t.paragraphs(),
                    _ => Box::new(std::iter::empty()),
                }
            });
            blocks.chain(c.corner.iter().flat_map(|k| [&k.columns, &k.rows]))
        });
        Box::new(self.caption.iter().map(|c| &c.paragraph).chain(cells).chain(&self.notes))
    }

    /// [`Table::paragraphs`] と同じ段落を `f` に渡す。
    pub(crate) fn paragraphs_mut(&mut self, f: &mut dyn FnMut(&mut crate::Paragraph)) {
        if let Some(c) = &mut self.caption {
            f(&mut c.paragraph);
        }
        let rows = self.head.iter_mut().chain(self.body.iter_mut().flatten()).chain(self.foot.iter_mut());
        for c in rows.flat_map(|r| &mut r.cells) {
            for b in &mut c.blocks {
                match b {
                    Block::Paragraph(p) => f(p),
                    Block::Quote(q) => q.paragraphs.iter_mut().for_each(&mut *f),
                    Block::Object(o) => {
                        if let Some(c) = &mut o.caption {
                            f(&mut c.paragraph);
                        }
                    }
                    Block::Table(t) => t.paragraphs_mut(f),
                    _ => {}
                }
            }
            if let Some(k) = &mut c.corner {
                f(&mut k.columns);
                f(&mut k.rows);
            }
        }
        self.notes.iter_mut().for_each(f);
    }
}
