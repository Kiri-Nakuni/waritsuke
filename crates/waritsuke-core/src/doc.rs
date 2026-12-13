//! 組版の入力（構造化された文書）。
//!
//! コアは原稿の記法を知らない。記法の解析と、記法の要素から組版の要素への変換は入力の層が行い、
//! この型で渡す。ここの型は利用者が自由に組み立てるデータなので、フィールドを公開する。
//! 組版の前提を満たさない値（ルビの親文字が一字でない など）は、組版のときに診断として報告する。

use crate::length::{Length, Scaled};
use crate::settings::Settings;

/// 文書。組版の結果は、この値だけから決まる（コアは入出力をしない）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub settings: Settings,
    pub blocks: Vec<Block>,
    /// カウンタの宣言（順は問わない）。
    pub counters: Vec<CounterDef>,
    /// ブロックの並びの構造の節（[`crate::BlockSpan`]。順は問わない。入れ子にできるが、交差はできない）。
    pub spans: Vec<crate::BlockSpan>,
    /// スクリプトの節（[`crate::SpecialRole::Script`]）の既定の言語の名前。
    pub script_lang: Option<String>,
}

/// カウンタの宣言。宣言のない名前は親のないカウンタとして使える。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct CounterDef {
    pub name: String,
    /// 親の名前。親が進むと子・孫以下の値がすべて 0 に戻る。
    /// `None` は親なし。宣言されていないカウンタも親なしで使える。
    pub parent: Option<String>,
}

impl CounterDef {
    pub fn new(name: impl Into<String>, parent: Option<String>) -> Self {
        Self { name: name.into(), parent }
    }
}

/// 現在のカウンタの値を組む書式。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CounterText {
    pub counter: String,
    pub format: String,
    /// 入力では `None`。組版前に `resolve_counters` が埋める。未解決のまま組むと「??」。
    pub text: Option<String>,
    /// 縦組で、組んだ文字列の中の ASCII の英数字の並びを縦中横にする（`図12` の `12`）。横組では使わない。
    pub tcy: bool,
}

/// ラベルの位置でのカウンタの値を組む書式。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CounterRefText {
    pub label: String,
    pub counter: String,
    pub format: String,
    /// 入力では `None`。組版前に `resolve_counters` が埋める。未解決のまま組むと「??」。
    pub text: Option<String>,
    /// [`CounterText::tcy`] と同じ。
    pub tcy: bool,
}

impl Document {
    /// 段落の番号（[`crate::Mode::Preview`] の `focus`）の順に並べた段落。番号は並びの位置：ブロックの順に、段落、
    /// 見出しの文字列と副題、引用の中の段落、扉の中の見出しと段落を一つずつ数える。後注・注の本文は数えない。
    pub fn numbered_paragraphs(&self) -> impl Iterator<Item = &Paragraph> {
        self.blocks.iter().flat_map(|b| -> Box<dyn Iterator<Item = &Paragraph> + '_> {
            match b {
                Block::Paragraph(p) => Box::new(std::iter::once(p)),
                Block::Heading(h) => Box::new(h.paragraphs()),
                Block::Quote(q) => q.paragraphs(),
                Block::TitlePage(t) => Box::new(t.paragraphs()),
                _ => Box::new(std::iter::empty()),
            }
        })
    }

    /// 原稿の範囲 `start..end`（[`SourceSpan`] と同じ単位）にかかる最初の段落の番号（[`Document::numbered_paragraphs`]）。
    /// 段落の範囲は、段落の要素の原稿の範囲の最初から最後まで。エディタのカーソルの行から `focus` を決めるのに使う。
    pub fn paragraph_in(&self, start: u32, end: u32) -> Option<usize> {
        self.numbered_paragraphs().position(|p| {
            let from = p.inlines.iter().map(|i| i.source.start).min();
            let to = p.inlines.iter().map(|i| i.source.end).max();
            matches!((from, to), (Some(a), Some(b)) if a <= end && start <= b)
        })
    }
}

/// ブロック。後の版で、見出し・引用・リスト等の種類を足す（PDF/UA の構造の役割もここから作る）。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Block {
    Paragraph(Paragraph),
    /// 空き行（行送りで数えた行数）。本文の行と同じ行の位置を占め、字を置かない。ページの先頭・末尾に来ても
    /// 消さない（JLReq は見出しの前後の空き以外を定めていないので、行の位置を保つ方を採る）。
    BlankLines(u32),
    /// 別行見出し（JLReq §4.1.2）。
    Heading(Heading),
    /// 別行の引用（JLReq §4.5.3）。中にブロックを入れ子にでき、囲み（[`Frame`]）にもなる。
    Quote(Quote),
    /// 区切り（[`Separator`]）：行取りの領域の中央に罫を置く。
    Separator(Separator),
    /// 目次（[`crate::Contents`]）：組む前に、文書の見出しから作ったブロックの並びに置き換える。
    Contents(crate::Contents),
    /// 索引（[`crate::IndexSpec`]）：組む前に、文書の索引の項目から作ったブロックの並びに置き換える。
    Index(crate::IndexSpec),
    /// コードブロック（[`crate::CodeBlock`]）。
    Code(crate::CodeBlock),
    /// 表（[`crate::Table`]、JLReq §4.4）。
    Table(Box<crate::Table>),
    /// 次のブロックを新しいページから始める（改ページ・改丁、JLReq §4.1.4）。直前のページの末尾は空けておく
    /// （§4.1.5）。続けて書いたものは一つにまとめ、後のものの指定を使う。後ろにブロックがなければ何もしない。
    /// ページなしのモードでは無視する。
    PageBreak(PageBreak),
    /// 中扉・半扉（JLReq §4.1.2、[`TitlePage`]）。
    TitlePage(TitlePage),
    /// 重ねて描く外部オブジェクト（[`Overlay`]）。本文の流れの中で場所を取らない。ページの領域に重ねるものは、
    /// 次のブロックの最初の行が載るページ（後ろにブロックがなければ最後のページ）に描く。
    Overlay(Overlay),
    /// この名前の、後ろの全ページに描く重ねて描くもの（[`Overlay::repeat`]）を、次のブロックの最初の行が載る
    /// ページから描かない。
    OverlayEnd(String),
    /// ブロックの外部オブジェクト（[`BlockObject`]）。
    Object(BlockObject),
    /// 次のブロックの最初の行が載るページに、組み込みのノンブルを置かない（JLReq §2.6.3：ノンブルを表示しなくても
    /// よいページ）。後ろにブロックがなければ、最後のページ。ページなしのモードでは意味がない。
    NoFolio,
    /// 次のブロックの最初の行が載るページから、ノンブルをこの数え方で数え直す（別ノンブル、JLReq §2.6.3）：その
    /// ページが `start` 番になる（前付はローマ数字、本文はアラビア数字で 1 から、など）。同じページで何度も変えれば
    /// 最後のもの。後ろにブロックがなければ、最後のページ。本の中の位置（[`crate::PagePlace`]）と、数え方を別に
    /// 持つノンブル（[`crate::FolioMark::numbering`]。通しノンブルなど）は変わらない。ページなしのモードでは意味が
    /// ない。
    Folio(crate::Numbering),
    /// 次のブロックの最初の行が載るページから、そのページと後ろのページの地の色を変える（`None` は塗らない）。
    /// 同じページで何度も変えれば最後のもの。後ろにブロックがなければ、最後のページ。組版の結果（字の位置）は
    /// 変えない。ページなしのモードでは区画ごと。
    PageColor(Option<crate::Fill>),
    /// 浮動体の強制排出：ここまでに参照された浮動体（天地・回り込み・全面）を、後ろのブロックより前にすべて置く。
    /// 置き待ちの浮動体があれば、なくなるまで段・ページを進める（改ページそのものはしない）。
    FloatBarrier,
    /// 分割禁止のまとまり（JLReq §4.5.3）の始まりと終わり。間のブロック（段落・見出し・外部オブジェクトなど）を一つの
    /// 段に置き、段・ページで分けない。今の段に入らなければ次の段（最後の段なら次のページ）から置く。まとまりの中の
    /// 段落は、文書全体最適化でも行分割を決め直さない。段より長いまとまりは普通に分ける（診断を返す）。入れ子と
    /// 対応のない始まり・終わりは無視する（診断を返す）。浮動体・改ページはまとまりの中に書いても効く。
    KeepStart,
    KeepEnd,
    /// 後注（[`NoteKind::Endnote`]）をここに置く。前の `Endnotes`（なければ文書の先頭）からの後注をまとめる。
    /// 後注がなければ何も置かない。最後の `Endnotes` の後ろに残った後注は、文書の末尾に置く。
    Endnotes,
}

/// 中扉・半扉（JLReq §4.1.2）：改丁して、中身（標題の見出し、執筆者名などの段落）を一ページに置く。
/// 中身の全体は、版面の行送りの方向の中央に置く（前に空き行を入れる。ページなしのモードでは入れない）。中身は
/// 一ページに収める前提で、収まらなければ次のページへ続く。見出しは同行見出しにできない（別行見出しとして組む）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TitlePage {
    /// 中身（空なら何も置かないページ）。
    pub content: Vec<TitleItem>,
    pub kind: TitlePageKind,
    /// 組み込みのノンブルを置くか（JLReq は中扉・半扉を、ノンブルを表示しなくてもよいページとする）。
    pub folio: bool,
}

impl TitlePage {
    /// 中身の段落を並びの順に：見出しは [`Heading::paragraphs`]。
    pub fn paragraphs(&self) -> impl Iterator<Item = &Paragraph> {
        self.content.iter().flat_map(|i| {
            let (h, p) = match i {
                TitleItem::Heading(h) => (Some(h), None),
                TitleItem::Paragraph(p) => (None, Some(p)),
                TitleItem::BlankLines(_) | TitleItem::Object(_) | TitleItem::Overlay(_) => (None, None),
            };
            h.into_iter().flat_map(Heading::paragraphs).chain(p)
        })
    }
}

/// 扉の中身の一つ。画像（全面の画像を含む）は外部オブジェクトと一緒に足す。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TitleItem {
    Heading(Heading),
    Paragraph(Paragraph),
    /// 空き行。
    BlankLines(u32),
    /// ブロックの外部オブジェクト（扉の図版）。
    Object(BlockObject),
    /// 重ねて描くもの（扉のページに描く。全面の画像は紙の領域に重ねる）。
    Overlay(Overlay),
}

/// 外部オブジェクト（JLReq §3.7）：画像・数式など、コアが中身を知らないもの。コアは大きさと置き場所だけを
/// 決め、表示リストに `key` を渡す（[`crate::DisplayItem::Object`]）。描くのは表示の層。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "cache", derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub struct Object {
    /// 表示の層が中身を引く鍵（画像のパス、数式の原稿など）。
    pub key: String,
    /// 代替テキスト（PDF/UA の `Alt`）。
    pub alt: String,
    /// 名前。重ねて描くものの置き場所（[`Anchor::Object`]）と重なりの順（[`Layer`]）で、このオブジェクトを
    /// 指すのに使う。文書の中で一意にする（重なれば最初のもの）。
    pub name: Option<String>,
    /// 原稿の範囲（診断に使う）。
    pub source: SourceSpan,
    /// 中身の種類（MIME の型。`"image/png"`、`"application/mathml+xml"` など）。表示の層が、中身を描けるかを
    /// 見分けるのに使う（[`crate::PlacedObject::media`]）。`None` は、表示の層が鍵から決める。コアは使わない。
    pub media: Option<String>,
}

/// ブロックの外部オブジェクト（その場に置く図版・別行の数式、JLReq §3.7）：基本版面の行取り（`lines`）を
/// 占める、分割しない要素。行の方向には `length`（`None` は行長）を取り、行長の中で `align` に揃える
/// （両端そろえ・均等割りは行頭）。行長より長ければ行長にする（診断を返す）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BlockObject {
    /// 図版と一緒に置くキャプション。
    pub caption: Option<Caption>,
    pub object: Object,
    /// 行取り。
    pub lines: BlockLines,
    pub length: Option<Length>,
    pub align: Align,
    /// 浮動させる（JLReq §4.3）。`None` はその場に置く。浮動させるとき、このブロックを書いた位置が参照の位置。
    pub float: Option<Float>,
}

/// 図版と一緒に置く段落。本文の字の大きさで組み、図版の行取りと回り込みの範囲に含める。
/// 行長は図版の [`BlockObject::length`]。省略時は段の行長を使い、回り込みではその半分、全面では段抜きの
/// 行長、見開きでは左右の版面とノドを合わせた矩形の行方向の長さを使う。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Caption {
    pub paragraph: Paragraph,
    /// 図版の行送り方向の前（横組では上、縦組では右）か後。既定は [`CaptionSide::After`]。
    pub side: CaptionSide,
    /// 図版との間の行送り方向の空き。既定は 0。長さの `zw` は本文の和文の字の大きさ。
    pub gap: Length,
}

impl Caption {
    pub fn new(paragraph: Paragraph) -> Self {
        Self { paragraph, side: CaptionSide::After, gap: Length::default() }
    }
}

/// 行送り方向に見て図版のどちら側に置くか。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum CaptionSide {
    Before,
    #[default]
    After,
}

/// ブロックの外部オブジェクトの行取り。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockLines {
    /// 行数（0 は 1）。オブジェクトは行取りの全体を占める。
    Lines(u32),
    /// 行送り方向の長さ。これが収まる最小の行数の行取りに切り上げ、オブジェクトは行取りの中央に置く。長さの
    /// `zw` は本文の和文の字の大きさ。
    Length(Length),
}

/// 浮動体の置き方（JLReq §4.3）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Float {
    pub area: FloatArea,
    /// 参照の位置の見開きから何見開き後まで置いてよいか（研究の宣言 D8 の窓）。天地・回り込む浮動体が置き待ちの
    /// まま（前の浮動体で段の天が埋まっているなど）この見開きに来たら、本文より先に段を進めて置く（後ろの本文は
    /// 浮動体の後ろの段へ送る）。全面・見開きの浮動体は次のページ・見開きに置くので使わない。
    pub window: u8,
    /// 本文を回り込ませる（JLReq §4.3.3・§4.3.4）。横組では、天地の何行かを占める浮動体を行のこの側に寄せ、横の行を
    /// 短くする。縦組の天地の浮動体は常に回り込みで、これはどの行（右・左・小口・のど）に寄せるか（`None` は小口）。
    /// 浮動体の字詰め方向の長さは [`BlockObject::length`]（`None` は行長の半分）、本文との空きは本文の字の大きさの
    /// 全角。回り込む行の行長は本文の字の大きさの整数倍に切り下げ、余りは浮動体との空きに足す。回り込む行の行長が
    /// 行長の 1/4 か 9 字より短くなるなら、その行には本文を置かない（JLReq §4.3.3）。
    pub wrap: Option<WrapSide>,
    /// 天地の浮動体の、版面の辺からの位置（JLReq §4.3.5 の絶対位置指定）。全面・見開きの浮動体には効かない。
    pub offset: FloatOffset,
}

impl Default for Float {
    fn default() -> Float {
        Float { area: FloatArea::TopOrBottom, window: 1, wrap: None, offset: FloatOffset::default() }
    }
}

/// 天地の浮動体を、接する版面の辺からずらす長さ。正なら版面の内側へ、負なら外側（裁ち切りの側）へずらす。本文が
/// 避ける範囲もずらした分だけ変わる（内側へずらせば広く、外側へずらせば狭く）。長さの `zw` は本文の和文の字の
/// 大きさ。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FloatOffset {
    /// 天か地の辺から。浮動体が段の天・地の端にあるときに効く（前の天の浮動体の後ろに積んだものにはずれだけが効く）。
    pub head: Length,
    /// 寄せた側の辺（[`Float::wrap`] の左右・小口・のど）から。回り込む浮動体だけ。
    pub side: Length,
}

/// 回り込む浮動体を寄せる側。小口・のどは、置いたページの左右で決まる。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WrapSide {
    Left,
    Right,
    ForeEdge,
    Gutter,
}

/// 浮動体を置く場所。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum FloatArea {
    /// 全面：参照の位置のページの次のページを一枚使い、版面の中央に置く（ページなしのモードではその場に置く）。
    Page,
    /// 見開き（JLReq §4.4.4）：参照の位置より後ろの最初の見開き（偶数ページと次の奇数ページ）を二枚使い、二ページの
    /// 版面とノドの間にわたる矩形の中央に置く。描くときは同じ図版を両方のページに置き、それぞれのページの紙の中だけを
    /// 描く（[`crate::PlacedObject::clip`]）。行の方向の長さは [`BlockObject::length`]、行送り方向は
    /// [`BlockObject::lines`]（縦組では見開きの横幅まで）で、`length` を省けば見開きの行の方向の全体。参照の位置の
    /// ページが奇数ページなら、そのページは本文を続け、次の偶数ページから置く。ページなしのモードではその場に置く。
    Spread,
    /// 版面（段組なら段）の天・地・どちらでも（横組。縦組の天地は行長を変える浮動体で【未実装：その場に置く】）。参照の位置で今の段
    /// の本文の後ろに入れば地に（`Bottom`・`TopOrBottom`）、今の段が空なら天に（`Top`・`TopOrBottom`）、そうで
    /// なければ次の段の天に置く。本文と浮動体の間は基本版面の行間。文書全体最適化では、地に置くか次の段の天へ送るか
    /// を選び、参照の位置の見開きより後ろに置いた見開きの数に罰（[`crate::CompilePenalties::float_away`]）を課す。
    Top,
    Bottom,
    #[default]
    TopOrBottom,
    /// 本文の中（中央の浮動体）：参照の位置の段に入るなら、その位置（ブロックの間）にそのまま置き、本文を回り込ませ
    /// ない。入らなければ、置き待ちの浮動体として次の段の天に置く（後ろの本文は先に流す）。前に置き待ちの浮動体が
    /// あれば、それを追い越さない。プレビューのページ分割（先頭から詰める）でだけ扱い、文書全体最適化
    /// （[`crate::Mode::Compile`]）では `TopOrBottom` として組んで [`crate::Message::HereFloatInCompile`] を返す。
    Here,
}

/// 重ねて描く外部オブジェクト（オーバーレイ・アンダーレイ）。`anchor` の矩形に描き、本文の流れの中で場所を
/// 取らない。扉の全面の画像、柱の画像（[`crate::Canvas::object`]）など。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Overlay {
    pub object: Object,
    pub anchor: Anchor,
    pub layer: Layer,
    /// `anchor` の矩形の中の位置と大きさ。既定は `anchor` の矩形そのもの。
    pub place: Placement,
    /// 後ろの全ページにも描く（領域の `anchor` だけ）。同じ名前（[`Object::name`]）の次の重ねて描くものか
    /// [`Block::OverlayEnd`] のページの前のページまで。
    pub repeat: bool,
}

/// 重ねて描くものの矩形。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Anchor {
    /// ページの領域（[`crate::Region`]）。そのページにその領域がなければ描かない（診断を返す）。
    Region(crate::Region),
    /// 名前の付いたインライン・ブロックの外部オブジェクトの箱（[`Object::name`]）。その箱のあるページに描く。
    Object(String),
}

impl Default for Anchor {
    fn default() -> Self {
        Anchor::Region(crate::Region::Paper)
    }
}

/// 重ねて描くものの矩形を、ページの領域（公開情報、[`crate::Region`]）の辺から決める。横は `left`・`right`・
/// `width`、縦は `top`・`bottom`・`height` のうち二つまでを指定する。指定しない辺は基準の矩形（[`Overlay::anchor`]）
/// の辺。一方の辺と大きさを指定すれば、もう一方の辺は大きさから決める。座標はページの物理的な向き（左・上）。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Placement {
    pub left: Option<Edge>,
    pub right: Option<Edge>,
    pub width: Option<Length>,
    pub top: Option<Edge>,
    pub bottom: Option<Edge>,
    pub height: Option<Length>,
}

/// 領域の辺（または中央）から `offset` だけ右・下（負なら左・上）の位置。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Edge {
    pub region: crate::Region,
    pub side: Side,
    pub offset: Length,
}

/// 矩形の辺。`Center` は、横の指定（`left`・`right`）では左右の中央、縦の指定では上下の中央。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
    Center,
}

impl Placement {
    /// 矩形を決める。`base` は基準の矩形、`regions` はページの領域、`len` は長さを sp に直す。辺の領域がページに
    /// なければ、その領域を返す（`Err`）。
    pub fn resolve(
        &self,
        base: crate::Rect,
        regions: &[(crate::Region, crate::Rect)],
        len: impl Fn(Length) -> crate::Sp,
    ) -> Result<crate::Rect, crate::Region> {
        let at = |e: &Edge, horizontal: bool| -> Result<crate::Sp, crate::Region> {
            let r = regions.iter().find(|(k, _)| *k == e.region).map(|(_, r)| *r).ok_or_else(|| e.region.clone())?;
            let v = match (e.side, horizontal) {
                (Side::Left, _) => r.x,
                (Side::Right, _) => r.x + r.width,
                (Side::Top, _) => r.y,
                (Side::Bottom, _) => r.y + r.height,
                (Side::Center, true) => r.x + r.width.half(),
                (Side::Center, false) => r.y + r.height.half(),
            };
            Ok(v + len(e.offset))
        };
        // 一つの向き：（始めの辺、終わりの辺、大きさ）から（位置、大きさ）。
        let axis = |start: &Option<Edge>,
                    end: &Option<Edge>,
                    size: Option<Length>,
                    (b0, b1): (crate::Sp, crate::Sp),
                    horizontal: bool|
         -> Result<(crate::Sp, crate::Sp), crate::Region> {
            let s = start.as_ref().map(|e| at(e, horizontal)).transpose()?;
            let e = end.as_ref().map(|e| at(e, horizontal)).transpose()?;
            let size = size.map(&len);
            let (a, b) = match (s, e, size) {
                (Some(a), _, Some(w)) => (a, a + w),
                (None, Some(b), Some(w)) => (b - w, b),
                (None, None, Some(w)) => (b0, b0 + w),
                (s, e, None) => (s.unwrap_or(b0), e.unwrap_or(b1)),
            };
            Ok((a, b - a))
        };
        let (x, width) = axis(&self.left, &self.right, self.width, (base.x, base.x + base.width), true)?;
        let (y, height) = axis(&self.top, &self.bottom, self.height, (base.y, base.y + base.height), false)?;
        Ok(crate::Rect { x, y, width, height })
    }
}

/// 重なりの順。本文（字・罫と、インライン・ブロックの外部オブジェクト）を一つの層とし、重ねて描くものを、その
/// 上か下に置く。`above`・`below` で、名前の付いた重ねて描くもの・外部オブジェクト（[`Object::name`]）との
/// 上下を決める。インライン・ブロックの外部オブジェクトの名前は、本文の層を指す。同じページにない名前は無視する。
/// 決めた上下に矛盾があれば、`plane` と文書の順で描く（診断を返す）。上下の決まらないものは文書の順に描く。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Layer {
    pub plane: Plane,
    /// 同じ `plane` の中での大まかな高さ。小さいものを下に描く。`above`・`below` と違い、矛盾しない。
    pub level: i32,
    /// この名前のものより上に描く。
    pub above: Vec<String>,
    /// この名前のものより下に描く。
    pub below: Vec<String>,
}

/// 本文の上か下か。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Plane {
    /// 本文の上（オーバーレイ）。
    #[default]
    Over,
    /// 本文の下（アンダーレイ）。
    Under,
}

/// 中扉か半扉か。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum TitlePageKind {
    /// 中扉：裏面を白ページにし、後ろは次の奇数ページから始める。
    #[default]
    Full,
    /// 半扉：裏面から後ろを始める。
    Half,
}

/// 新しいページの始め方（JLReq §4.1.4）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PageBreak {
    /// 改ページ：左右・偶奇に関わらず新しいページから。ページの先頭にあれば何もしない。
    Page,
    /// 改丁：奇数ページ（紙葉の表。右綴じは左ページ、左綴じは右ページ）から。前のページが奇数ページなら、
    /// 間に白ページを一つ入れる。
    Recto,
    /// 偶数ページ（見開きの最初のページ）から。前のページが偶数ページなら、間に白ページを一つ入れる。
    Verso,
    /// 改段：新しい段から（最後の段なら次のページから）。段の先頭にあれば何もしない。1 段組では改ページと同じ。
    Column,
}

/// 段組での見出しの占める幅（JLReq §4.1.11）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum HeadingSpan {
    /// 一つの段の中に置く。
    #[default]
    Column,
    /// 段抜き：すべての段にわたって置く。前の本文は見出しの前で折り返し、各段の行数を揃える（半端は最後の段を
    /// 空ける）。見出しの後ろに本文が一行も入らなければ、次のページの先頭に置く。1 段組では `Column` と同じ。
    All,
}

/// 別行の引用：本文より字を小さくし、行間を狭めて組むブロックの並び（JLReq §4.5.3。行の配置は後注 §4.2.4 と
/// 同じ）。字下げした入れ物として、箇条書きの項目の中のブロック（Markdown の入れ子）や囲みにも使う。
///
/// 引用の行は基本版面の行の位置に揃えない。前後の本文との間には、少なくとも基本版面の行間を取る。引用の後ろの
/// 本文は基本版面の行の位置に戻し、行送り方向の半端は引用の後ろに取る。引用が版面の末尾に来たときは、末尾に
/// 接するように送り、半端は引用の前に取る。
///
/// 中に置けるのは段落・引用（入れ子。字の大きさは掛け合わせ、字下げ・字上げは足し合わせる）・コードブロック・
/// その場に置く表と外部オブジェクト（引用の字下げ・字上げの間に置く。字の大きさは変えない）・区切り・空き行。
/// 浮動体はふつうの浮動体として置く。見出しは見出しの段落を引用の段落として組み、ほかのブロックは無視する
/// （どちらも [`crate::Message::BlockInQuote`] を返す）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    pub blocks: Vec<Block>,
    /// 字の大きさ（本文の字の大きさに対する比。和文・欧文とも）。
    pub size: Scaled,
    /// 引用の中の行間（引用の字の大きさで解決する。段落の間も同じ）。`None` は基本版面の行間を `size` の比で
    /// 縮めたもの。
    pub leading: Option<Length>,
    /// 引用の全体の字下げ・字上げ（本文の字の大きさで解決する）。段落の `style.start_indent`・`end_indent` は
    /// これに足す。
    pub start_indent: Length,
    pub end_indent: Length,
    /// 段抜き：段組のとき、すべての段にわたって置く（論文の要旨・著者の欄など）。前の本文は引用の前で折り返し、
    /// 各段の行数を揃える（[`HeadingSpan::All`] の見出しと同じ）。引用の中の注は、引用の後ろの段の脚注の領域に
    /// 置く。1 段組では使わない。
    pub span: bool,
    /// 囲み：引用の字下げ・字上げの間を罫で囲み、背景を塗る。
    pub frame: Option<Frame>,
}

impl Quote {
    /// 段落だけの引用（ほかは既定）。
    pub fn of_paragraphs(paragraphs: Vec<Paragraph>) -> Quote {
        Quote { blocks: paragraphs.into_iter().map(Block::Paragraph).collect(), ..Quote::default() }
    }

    /// 段落の番号（[`Document::numbered_paragraphs`]）を持つ段落を並びの順に：段落、見出しの段落、入れ子の引用の
    /// 段落。
    pub fn paragraphs(&self) -> Box<dyn Iterator<Item = &Paragraph> + '_> {
        Box::new(self.blocks.iter().flat_map(|b| -> Box<dyn Iterator<Item = &Paragraph> + '_> {
            match b {
                Block::Paragraph(p) => Box::new(std::iter::once(p)),
                Block::Heading(h) => Box::new(h.paragraphs()),
                Block::Quote(q) => q.paragraphs(),
                _ => Box::new(std::iter::empty()),
            }
        }))
    }

    /// [`Quote::paragraphs`] と同じ段落を `f` に渡す。
    pub(crate) fn paragraphs_mut(&mut self, f: &mut dyn FnMut(&mut Paragraph)) {
        for b in &mut self.blocks {
            match b {
                Block::Paragraph(p) => f(p),
                Block::Heading(h) => {
                    f(&mut h.paragraph);
                    if let Some(s) = &mut h.subtitle {
                        f(&mut s.paragraph);
                    }
                }
                Block::Quote(q) => q.paragraphs_mut(f),
                _ => {}
            }
        }
    }
}

/// 囲み（[`Quote::frame`]）：引用の字下げ・字上げの間を、罫で囲む矩形。罫の内側に `padding` を空けて中身を置く
/// （行送り方向の前後の空きは前後の要素との間に足す）。段・ページで分かれたら、分かれたそれぞれを四辺の罫で
/// 閉じ、分かれた後ろの部分の先頭にも罫と空きを取る（JLReq に定めがないので処理系定義）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// 罫（太さは本文の字の大きさで解決する）。`None` は罫を引かない（背景だけ）。
    pub rule: Option<crate::Stroke>,
    /// 背景の塗り。
    pub background: Option<crate::Fill>,
    /// 罫と中身の間（本文の字の大きさで解決する。四辺とも）。
    pub padding: Length,
}

impl Default for Frame {
    /// 0.1 mm の黒の罫で囲み、二分空ける。
    fn default() -> Frame {
        Frame {
            rule: Some(crate::Stroke::new(crate::Color::BLACK, Length::Abs(crate::Sp(18647)))),
            background: None,
            padding: Length::Zw(Scaled(32768)),
        }
    }
}

/// 区切り（Markdown の thematic break、JLReq の「区切り」）：本文の `lines` 行分の行取りの領域を占め、その中央に
/// 罫を置く。罫がなければ空き行と同じ。「＊」などの字の区切りは、中央そろえの段落で書く。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Separator {
    /// 行取りの行数（0 は 1 と同じ）。
    pub lines: u32,
    /// 罫（太さは本文の字の大きさで解決する）。
    pub rule: Option<crate::Stroke>,
    /// 罫の長さ（本文の字の大きさで解決する）。行長より長ければ行長。罫は行長の中央に置く。
    pub length: Length,
}

impl Default for Separator {
    /// 1 行取りの中央に、行長の 1/3（ここでは 10 字）の 0.1 mm の罫。
    fn default() -> Separator {
        Separator {
            lines: 1,
            rule: Some(crate::Stroke::new(crate::Color::BLACK, Length::Abs(crate::Sp(18647)))),
            length: Length::Zw(Scaled(10 * 65536)),
        }
    }
}

impl Default for Quote {
    /// 本文と同じ大きさ・行間の、字下げのない引用。
    fn default() -> Quote {
        Quote {
            blocks: Vec::new(),
            size: Scaled::ONE,
            leading: None,
            start_indent: Length::default(),
            end_indent: Length::default(),
            span: false,
            frame: None,
        }
    }
}

/// 別行見出し（JLReq §4.1）。行取り（§4.1.6）で組む：本文の `lines` 行分の領域を占め、見出しの行をその中央に
/// 置く。見出しが `lines` 行の領域に収まらなくても行取りは増やさず、行取りの始めにそろえて後ろに重ねる。
///
/// 見出しの文字列は段落と同じに組む（字の大きさだけ違う）。字下げ・字上げ（`style.start_indent`・`end_indent`）は
/// 本文の字の大きさで解決する（JLReq は見出しの字下げを本文の字の大きさの整数倍にするのを勧める）。
/// `style.first_indent` の既定は 0（本文の段落の字下げ [`crate::Rules::indent`] は使わない）。見出しが二行以上に
/// なったときの行間は [`crate::HeadingRules::line_gap`]。
///
/// ページ（または区画）の末尾に行取りの行数が残っていなければ、見出しを次のページの先頭に送り、前のページの
/// 末尾は空けたままにする。行数は残っていても、見出しの後ろに本文が一行も入らないときも送る（縦組の偶数ページ
/// を除く。[`crate::HeadingRules::keep_at_even_page_end`]）。JLReq §4.1.7。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub paragraph: Paragraph,
    /// 見出しの階層（1 が最上位。PDF/UA の `H1`… に使う。組版には影響しない）。
    pub level: u8,
    /// 字の大きさ（本文の字の大きさに対する比。和文・欧文とも）。
    pub size: Scaled,
    /// 行取りの行数（本文の行で数える。0 は 1 と同じ）。見出しの行が収まらなくても増やさず、行取りの始め
    /// （横組は上、縦組は右）にそろえて後ろに重ねる。
    pub lines: u32,
    /// 段組での幅（段抜きにするか）。
    pub span: HeadingSpan,
    /// 副題（JLReq §4.1.6）。
    pub subtitle: Option<Subtitle>,
    /// 見出しの形（別行見出しか同行見出しか）。
    pub form: HeadingForm,
    /// 見出しの中の約物の空き（JLReq §4.1.2）。同行見出しでは使わない。
    pub punctuation: HeadingPunctuation,
    /// すぐ前が別行見出しのときの行取りの行数（JLReq §4.1.6：レベルの異なる見出しを続けて掲げるとき、単独の
    /// ときと見た目の空きを揃えるために行取りを変える）。`None` は [`Heading::lines`] と同じ。
    pub lines_after_heading: Option<u32>,
    /// 窓見出しの見出しの行数（[`HeadingForm::CutIn`]）。`None` は字数から決める。ほかの形では使わない。
    pub cut_in_lines: Option<u32>,
    /// 別行見出しの、行取りの領域の始め（横組は上、縦組は右）から、見出し（副題を含む全体）の始めまでの距離。
    /// `None` は行取りの中央に置く（収まらなければ始めにそろえる）。見出しが行取りからはみ出すなら、はみ出させて
    /// 後ろに重ねる（行取りは増やさない）。長さの `zw` は本文の字の大きさ。ほかの形では使わない。
    pub offset: Option<Length>,
    /// 目次（[`Block::Contents`]）に載せるか。
    pub contents: bool,
}

/// 見出しの中の、始め括弧類（cl-01）の前と、終わり括弧類（cl-02）・読点類（cl-07）の後ろの空き。見出しは字が
/// 大きいので、二分の空きを四分かベタにすることがある（JLReq §4.1.2）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum HeadingPunctuation {
    /// 本文と同じ（二分）。
    #[default]
    Normal,
    /// 四分。
    Quarter,
    /// ベタ。
    Solid,
}

/// 見出しの形（JLReq §4.1.1）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum HeadingForm {
    /// 別行見出し：行取りの領域を占める。
    #[default]
    Block,
    /// 同行見出し（JLReq §4.1.9）：すぐ後ろの段落の先頭に置き、本文との間を本文の字の大きさの全角空ける。
    /// 字の大きさ（[`Heading::size`]）は見出しの字の大きさを変えるだけで、行送りは変えない。行取り
    /// （[`Heading::lines`]）・段抜き・副題は使わない。ページ・段の末尾に置いてよい。すぐ後ろが段落でなければ、
    /// 見出しだけの段落にする。
    RunIn,
    /// 窓見出し（JLReq §4.1.10）：すぐ後ろの段落の先頭に、本文の [`Heading::lines`] 行を取る領域を作って置き、
    /// 本文をその分下げる。見出しの行数は [`Heading::cut_in_lines`]、なければ字数で決める（6 字までは 1 行、
    /// 20 字までは 2 行、それより多ければ 3 行。JIS X 4051 の既定）。行数分の字数の位置（2 行なら 1/2、3 行なら
    /// 1/3 と 2/3）に最も近い改行できる所で折り返し、行の間は見出しの字の大きさの四分。見出しの行は行取りの中央
    /// に置く。行取りに収まらなければ、行取りの始め（横組は上、縦組は右）にそろえ、後ろの本文に重ねる
    /// （行取りは指定どおり）。字下げは本文の字の大きさの二分、領域の
    /// 字詰め方向の幅は本文の字の大きさの整数倍、本文との間は全角。領域はページ・段をまたがない。字の大きさは
    /// [`Heading::size`]、書体は見出しの要素の書体（ゴシック体にするなど）。段抜き・副題は使わない。すぐ後ろが
    /// 段落でなければ、見出しだけの段落にする。
    CutIn,
}

impl Default for Heading {
    /// 本文と同じ大きさの一行取りの、階層 1 の、段抜きにしない、副題のない見出し。
    fn default() -> Heading {
        Heading {
            paragraph: Paragraph::default(),
            level: 1,
            size: Scaled::ONE,
            lines: 1,
            span: HeadingSpan::Column,
            subtitle: None,
            form: HeadingForm::Block,
            punctuation: HeadingPunctuation::Normal,
            lines_after_heading: None,
            cut_in_lines: None,
            offset: None,
            contents: true,
        }
    }
}

impl Heading {
    /// 見出しの段落：見出しの文字列と、副題があれば副題（この順）。
    pub fn paragraphs(&self) -> impl Iterator<Item = &Paragraph> {
        std::iter::once(&self.paragraph).chain(self.subtitle.as_ref().map(|s| &s.paragraph))
    }
}

/// 見出しの副題（JLReq §4.1.6）。主見出しの後ろに、主見出しの字の大きさの二分（[`Subtitle::gap`]）を空けて置き、主見出しと
/// 一体として行取りの領域の中央に置く（ページ・段をまたいで分けない）。そろえと字下げは副題の段落の整形で決める
/// （JLReq は、行頭そろえなら主見出しより下げ、中央そろえなら中央そろえとする）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Subtitle {
    pub paragraph: Paragraph,
    /// 字の大きさ（本文の字の大きさに対する比。JLReq は主見出しの 2/3 くらいとする）。
    pub size: Scaled,
    /// 主見出しの終わり（横組は下端、縦組は左端）から副題の始めまでの距離。`None` は主見出しの字の大きさの
    /// 二分。長さの `zw` は本文の字の大きさ。
    pub gap: Option<Length>,
}

/// 段落。行分割の単位。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Paragraph {
    pub inlines: Vec<Inline>,
    pub style: ParagraphStyle,
    /// タブ位置（JLReq §3.6）。段落の中のタブ記号（[`InlineKind::Tab`]）の直後の文字列を、行頭から順に対応させて
    /// そろえる。並びはタブ位置の順（位置の小さい順）にする。
    pub tabs: Vec<TabStop>,
    /// 段落の中の構造の節（[`crate::InlineSpan`]。順は問わない。入れ子にできるが、交差はできない）。組版の結果は
    /// 変えない。
    pub spans: Vec<crate::InlineSpan>,
}

impl Paragraph {
    /// 先頭の箇条書きのラベル（[`InlineKind::ListLabel`]）。
    pub fn label(&self) -> Option<&ListLabel> {
        match &self.inlines.first()?.kind {
            InlineKind::ListLabel(l) => Some(l),
            _ => None,
        }
    }
}

/// ページ参照：アンカー（[`InlineKind::Anchor`]、名前の付いた外部オブジェクト）の置かれたページのノンブルを、幅
/// `width` の箱に入れる。箱の幅は番号によらず決まっているので、番号は行分割・ページ分割に影響しない（研究の D5：
/// ページ番号を印字する文言は幅を固定する）。番号の字はノンブルと同じ数字の種類で、箱より長ければ字幅を縮める。
/// 縦組では欧文と同じく回して組み、`tcy` なら縦中横（一字分の箱、`width` は使わない）。参照先がなければ「??」
/// （診断を返す）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PageRef {
    pub name: String,
    pub width: Length,
    pub align: LabelAlign,
    pub tcy: bool,
    /// 番号の書式（[`crate::format_number`]：`第1頁`・`p.i` など）。番号はノンブルの番号（ノンブルのないページは
    /// 先頭からの順）。`None` ならノンブルの字をそのまま使う。
    pub format: Option<String>,
    /// 入れる番号の字。組版のエンジンが参照を解決して入れる（入力では `None`）。
    pub text: Option<String>,
}

/// 位置に依存する文言（JLReq の要件 §3.7.1：「上図」「下図」「右図」「左図」「次ページの図」など）：参照先
/// （アンカー、名前の付いた外部オブジェクト）が、この参照の位置から見てどこに置かれたかで、候補の文言から一つを
/// 選んで本文の字として組む。
///
/// - 同じページ：版面の行送り方向の位置で、参照の位置より前（横組は上、縦組は右）なら `before`、後ろなら `after`。
/// - 同じ見開きの別のページ：参照の位置より前のページなら `spread_before`、後ろなら `spread_after`。
/// - 別の見開き：前なら `earlier`、後ろなら `later`。
///
/// 省いた候補は、見開きの候補は別の見開きの候補に、別の見開きの候補は同じページの候補に代える。参照先がなければ
/// `after`（診断を返す）。この参照の位置は名前 `name` のアンカーになる（[`crate::Layout::anchors`]）。
///
/// 組版のエンジンは、一度組んだ結果から文言を選び、選んだ文言で組み直す。候補の幅が違えば行分割と参照先の位置が
/// 変わりうるので、選び直して組み直すのは二度まで。それでも選んだ文言と組んだ結果が合わなければ、診断を返す。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PlaceRef {
    pub name: String,
    pub target: String,
    pub before: String,
    pub after: String,
    pub spread_before: Option<String>,
    pub spread_after: Option<String>,
    pub earlier: Option<String>,
    pub later: Option<String>,
    /// 組む文言。組版のエンジンが選んで入れる（入力では `None`、そのときは `after` で組む）。
    pub text: Option<String>,
}

/// 参照の費用（研究の宣言 D2 の (b) 型）：書いた位置（参照の位置）と参照先（アンカー、名前の付いた外部オブジェクト）
/// の置かれた見開きの差とページで決まる費用を、文書全体最適化（[`crate::Mode::Compile`]）で課す。組版では何も置かない。
///
/// - 見開きの差 `d`（参照先の見開き − 参照の位置の見開き）の費用は `by_spread[d + w]`（`by_spread` の長さは
///   `2w + 1`、`w` が窓）。`|d| > w` の置き方は作らない。偶奇・打ち切った距離・距離の二乗などはこの表で書ける。
/// - 参照先が偶数ページなら `side[0]`、奇数ページなら `side[1]` を足す。
///
/// 同時にぶら下がる（片方の端だけを置いた）参照の数は、どの位置でも [`crate::CompilePenalties::dangling`] 個まで
/// （宣言）。それを超える置き方は作らないので、超えなければ組めない文書では、ほかの費用で選べる置き方が減る（解が
/// なくなれば、参照の費用を課さずに組む）。プレビューでは使わない。時間・空間の計算量は保証しない：参照が多い・窓が
/// 広い文書では文書全体最適化が大きく重くなるので、余程こだわるのでなければ勧めない。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reference {
    pub target: String,
    pub by_spread: Vec<u32>,
    pub side: [u32; 2],
}

/// 箇条書きのラベル（「・」「1.」「(a)」、画像など）。段落の全行を、字下げ（[`ParagraphStyle::start_indent`]）に
/// 加えて `width + gap` だけ下げ、1 行目の前の、幅 `width` の欄にラベルを置く。ラベルが欄より長ければ、ラベルの
/// 後ろに `gap` を空けて 1 行目の本文を後ろへ送る（2 行目以降は変えない）。ラベルの中では改行せず、ラベルだけを
/// 行に残さない。先頭行の字下げ（[`ParagraphStyle::first_indent`]・[`crate::Rules::indent`]）は効かない。長さの
/// `zw` は段落の和文の字の大きさ。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ListLabel {
    pub content: LabelContent,
    pub width: Length,
    pub gap: Length,
    pub align: LabelAlign,
}

/// ラベルの中身。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LabelContent {
    /// 文字列（[`LabelPart`] の並び）。字の書体と大きさは、このインライン要素のもの。
    Text(Vec<LabelPart>),
    /// 外部オブジェクト：字詰め方向の長さ `length`、行送り方向は和文の字の大きさ。
    Object { object: Object, length: Length },
}

/// ラベルの文字列の部分。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LabelPart {
    /// 文字列・ルビ・添え字。
    Plain(TcyPart),
    /// 縦中横（[`InlineKind::TateChuYoko`] と同じ。横組では普通の文字列）。番号だけを縦中横にするのに使う。
    TateChuYoko(Vec<TcyPart>),
}

impl LabelPart {
    /// 本文の文字列（ルビは親文字、添え字は [`ScriptedBase::text`]）。
    pub fn text(&self) -> String {
        match self {
            LabelPart::Plain(p) => p.text(),
            LabelPart::TateChuYoko(parts) => parts.iter().map(TcyPart::text).collect(),
        }
    }
}

/// ラベルの欄の中のそろえ。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum LabelAlign {
    /// 欄の始め（行頭の側）にそろえる。
    #[default]
    Start,
    /// 欄の中央にそろえる。
    Center,
    /// 欄の終わりにそろえる（「9.」と「10.」の点がそろう）。
    End,
}

/// タブ位置とタブ種（JLReq §3.6.2）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TabStop {
    /// 行頭（字下げ [`ParagraphStyle::start_indent`] の前の、行の始まり）からの距離。
    pub position: Length,
    pub align: TabAlign,
    /// タブ位置の前の空きを埋めるリーダー。`None` は空けるだけ。
    pub leader: Option<Leader>,
}

/// タブ種：タブ処理の対象の文字列のどこをタブ位置に合わせるか。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "cache", derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub enum TabAlign {
    /// 左（上）そろえ：先頭を合わせる。
    #[default]
    Start,
    /// 右（下）そろえ：末尾を合わせる。
    End,
    /// 中央そろえ。
    Center,
    /// 指定文字そろえ：文字列の中の最初のこの字の先頭を合わせる。字がなければ右（下）そろえ。
    Char(char),
}

/// リーダー：タブで空いたところを埋める繰り返し。繰り返しの位置は行頭からの一単位の倍数にそろえる（上下の
/// 行で点がそろう）。空きの両端に一単位が収まらない分は置かない（画像の末尾は [`Leader::Image::cut`] による）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Leader {
    /// 字を繰り返す（字の送り幅が一単位）。字の書体と大きさは、タブ記号の位置の書体と大きさ。
    Char(char),
    /// 外部オブジェクトを繰り返す。一単位の字詰め方向の長さは `length`、行送り方向は和文の字の大きさ。
    Image {
        object: Object,
        length: Length,
        /// 空きの末尾で一単位が収まらないときに、途中で断つ位置（一単位の始まりからの距離）。`Some(c)` なら、
        /// 残りが `c` 以上のとき始まりから `c` までを描き（[`crate::PlacedObject::clip`]）、`c` 未満なら描かない。
        /// `None` なら残りの長さで断つ。
        cut: Option<Length>,
    },
}

/// 段落の整形（JLReq §3.5）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub struct ParagraphStyle {
    /// そろえ（§3.5.3）。
    pub align: Align,
    /// 字下げ（§3.5.2）：段落のすべての行の行頭を下げる量。
    pub start_indent: Length,
    /// 字上げ（§3.5.2）：段落のすべての行の行末を上げる量。
    pub end_indent: Length,
    /// 段落の先頭行の字下げ（§3.5.1。字下げ `start_indent` からの量。負にすると、2 行目以下を下げた形になる）。
    /// `None` なら文書の既定（[`crate::Rules::indent`]）。
    pub first_indent: Option<Length>,
    /// 空白をそのまま残し、和文の組版の規則をかけずに組む（コードの行。[`crate::Verbatim`]）。`None` は普通の段落。
    pub verbatim: Option<crate::Verbatim>,
}

/// そろえの処理（JLReq §3.5.3）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "cache", derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub enum Align {
    /// 両端揃え（普通の段落）：行の調整で行長に揃え、最終行は行頭に揃える。
    #[default]
    Justify,
    /// 行頭そろえ：字間はベタ（表1 の空き）で、行頭に揃える。
    Start,
    /// 中央そろえ。
    Center,
    /// 行末そろえ。
    End,
    /// 均等割り：最終行も含めて、空ける処理で行長に揃える。
    Distribute,
}

/// インライン要素。
///
/// 原稿の範囲（`source`）は表示リストと診断へ引き継ぐためだけにあり、組版の結果には影響しない。
/// 差分組版のキャッシュの鍵にも含めない。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Inline {
    pub kind: InlineKind,
    pub source: SourceSpan,
    pub style: InlineStyle,
}

/// 添え字の付いた親文字。添え字は列（[`ScriptColumn`]）の並びで、親文字の前（左）と後ろ（右）に、それぞれ
/// 親文字に近い列から順に並べる。添え字の大きさと位置は、親文字の最初の字のフォントの OS/2 の値（なければ
/// 大きさ 60%、上付きは 0.35 字上げ、下付きは 0.075 字下げ）。前の列は親文字の側（右）に、後ろの列は親文字の側
/// （左）に揃える。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct ScriptedBase {
    pub base: String,
    /// 親文字の前の列。先頭が親文字に最も近い。
    pub before: Vec<ScriptColumn>,
    /// 親文字の後ろの列。先頭が親文字に最も近い。
    pub after: Vec<ScriptColumn>,
}

impl ScriptedBase {
    /// 字の並び：前の列（外側から）、親文字、後ろの列（内側から）。一つの列は上付き・下付きの順。
    pub fn text(&self) -> String {
        fn col(c: &ScriptColumn) -> impl Iterator<Item = &str> {
            c.sup.iter().chain(&c.sub).map(String::as_str)
        }
        let mut t: String = self.before.iter().rev().flat_map(col).collect();
        t.push_str(&self.base);
        t.extend(self.after.iter().flat_map(col));
        t
    }
}

/// 添え字の一列。上付きと下付きを両方持てば、上下に重ねる。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct ScriptColumn {
    pub sup: Option<String>,
    pub sub: Option<String>,
}

impl ScriptColumn {
    /// 上付きだけの列。
    pub fn sup(text: impl Into<String>) -> ScriptColumn {
        ScriptColumn { sup: Some(text.into()), sub: None }
    }

    /// 下付きだけの列。
    pub fn sub(text: impl Into<String>) -> ScriptColumn {
        ScriptColumn { sup: None, sub: Some(text.into()) }
    }
}

impl Inline {
    /// 本文の書体（[`InlineStyle::default`]）の要素。
    pub fn new(kind: InlineKind, source: SourceSpan) -> Inline {
        Inline { kind, source, style: InlineStyle::default() }
    }
}

/// インライン要素の書体と大きさ・位置（NFSS のファミリー・シリーズ・シェイプ・サイズに当たる。シリーズは
/// ウェイトと幅に分ける）。フォントは [`crate::FontSet::faces`] から、和文・欧文の部分ごとに引く。合うものが
/// なければ、シェイプ、ウェイトと幅、ファミリーの順に近いものに替え、診断を返す。
///
/// 大きさと位置を変えても、行送りと行取りは変えない（行が隣の行に掛かれば診断を返す）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct InlineStyle {
    /// ファミリーの名前。`""` は文書の主のフォント（[`crate::FontSet::ja`]・`latin`）のファミリー。
    pub family: String,
    pub weight: crate::FontWeight,
    pub width: crate::FontWidth,
    pub shape: crate::FontShape,
    /// 字の大きさ（段落の字の大きさに対する比）。
    pub size: Scaled,
    /// 行送りの方向に動かす量（横組は上、縦組は右が正。TeX のロゴの E を下げる、など）。`zw`・`em` は、この
    /// 要素の字の大きさで解決する。
    pub raise: Length,
    /// 中で改行しない（TeX の `\mbox`）。続く要素がどれもこれなら、その間でも改行しない。強制改行は効く。
    pub no_break: bool,
    /// 傍線（横組は字の下、縦組は字の右に引く下線・傍線）。続く要素が同じ線なら、間も続けて引く。
    pub side_line: Option<LineStyle>,
    /// 打ち消し線（字の中央を通す線）。続く要素が同じ線なら、間も続けて引く。
    pub strike: Option<LineStyle>,
    /// 字の塗り（`None` は不透明の黒）。字に付く飾り（傍線・打ち消し線、続けたダッシュの間の罫、ルビ、圏点）も
    /// この色で描く。
    pub fill: Option<crate::Fill>,
    /// 字の輪郭の線（`None` は引かない）。太さは本文の字の大きさで解決する。
    pub stroke: Option<crate::Stroke>,
    /// 背景のベタ塗り（`None` は塗らない）。行の中の範囲（字の送りの全体）を、行の和文の字の大きさの枠で、字の下に
    /// 塗る。続く要素が同じ塗りなら一つの矩形にする。網や枠などの込み入った背景は、重ねて描くもの
    /// （[`crate::Overlay`]）や表示の層に任せる。
    pub background: Option<crate::Fill>,
    /// 字を整形するときに当てる OpenType の機能（前のものを後のものが上書きする）。和文の字間の指定
    /// （ベタ組の `kern` を切るなど）の後に当てる。
    pub features: Vec<crate::FontFeature>,
    /// 欧字の役割：単位記号（`kg`・`km/h` など）か量記号（量を示す欧字。`m`・`v` など）か（JLReq 附属書 A の cl-25、
    /// 附属書 C.2 の注 11・附属書 E.2 の注 10）。字だけでは決まらないので、書き手が付ける。
    pub role: TextRole,
}

/// 欧字の役割（[`InlineStyle::role`]）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TextRole {
    /// ふつうの字。
    #[default]
    Plain,
    /// 単位記号中の文字（cl-25）：前の数字（cl-24）・量記号との間は四分アキ（そこで改行すれば行頭・行末には
    /// 取らない）。単位記号の中では改行せず、ハイフネーションもしない。横組の中点（`N・m`）の前後はベタ。
    Unit,
    /// 量記号（量を示す欧文用文字）：後ろの後置省略記号（`%`・`°` など）との間で改行せず、そこを空けない。
    /// ハイフネーションもしない。
    Quantity,
    /// URL・メールアドレス・DOI など：ハイフネーションをせず、ハイフンを足さずに次の位置で改行してよい（The Chicago
    /// Manual of Style にならう）。コロン・`//` の後ろ、一つの `/`・`~`・`.`・`,`・`-`・`_`・`?`・`#`・`%` の前、
    /// `=`・`&` の前と後ろ。
    Url,
}

/// 傍線・打ち消し線の線の形。太さは本文の字の大きさの 1/20。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LineStyle {
    /// 直線。
    Solid,
    /// 波線（[`crate::DisplayItem::Wave`]）。
    Wavy,
}

impl Default for InlineStyle {
    fn default() -> Self {
        InlineStyle {
            family: String::new(),
            weight: crate::FontWeight::REGULAR,
            width: crate::FontWidth::NORMAL,
            shape: crate::FontShape::Upright,
            size: Scaled::ONE,
            raise: Length::Abs(crate::Sp::ZERO),
            no_break: false,
            side_line: None,
            strike: None,
            fill: None,
            stroke: None,
            background: None,
            features: Vec::new(),
            role: TextRole::Plain,
        }
    }
}

/// インライン要素の種類。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum InlineKind {
    /// 行中の数式。
    Formula(crate::Formula),
    /// 文字列。改行を含めない（段落の中の改行の扱いは入力の層の責務）。
    Text(String),
    Ruby(Ruby),
    /// アンカー：直後の字（なければ段落の最後の字）の位置に名前を付ける。組版では何も置かない。組んだ後、名前の
    /// ページは [`crate::Layout::anchors`] で分かる。
    Anchor(String),
    /// カウンタを一つ進め、ラベルがあれば進めた直後の全系列の値を記録する。組版には何も置かない。
    Step {
        counter: String,
        label: Option<String>,
    },
    /// 現在の値（初期値は 0）を [`crate::format_number`] の書式で組む。
    Counter(CounterText),
    /// ラベルの位置の値を指定の書式で組む。前方参照もできる。参照先がなければ診断を返し、「??」を組む。
    CounterRef(CounterRefText),
    /// ページ参照（[`PageRef`]）。
    PageRef(PageRef),
    /// 位置に依存する文言（[`PlaceRef`]）。
    PlaceRef(PlaceRef),
    /// 参照の費用（[`Reference`]）。
    Reference(Reference),
    /// 箇条書きのラベル（[`ListLabel`]）。段落の先頭に置く（ほかの位置では無視して診断を返す）。
    ListLabel(ListLabel),
    /// タブ記号（JLReq §3.6）：直後の文字列を、段落のタブ位置（[`Paragraph::tabs`]）にそろえる。タブ記号のある
    /// 段落は、先頭から順に詰めて行に分け、行を伸ばさない（ベタで組む）。タブ位置がなければ全角アキ一つ。
    Tab,
    /// 明示的な空き。行の調整では伸び縮みしない。
    Kern(Length),
    /// 強制空白。欧文の語間と同じ伸び縮みを持ち、和欧間の空きがあればそれに足される。
    Space,
    /// 行末寄せの空き（TeX の `\hfill`）：この字間に、行の残りの空きをすべて入れる（後ろの字を行末にそろえる）。
    /// ここでは改行しない。この空きのある行は、ほかの字間を伸ばさない（詰めはする）。一行に二つあれば等分する。
    /// 段落の先頭・末尾に書いたものは無視する。証明の終わりの印（∎）を行末に置くのに使う。
    Fill,
    /// 索引の項目（[`crate::IndexEntry`]）：組版では何も置かず、置いた位置のページを索引のページ番号にする。
    IndexEntry(crate::IndexEntry),
    /// ページ番号の並び（[`crate::PageList`]）。
    PageList(crate::PageList),
    /// 縦中横。縦組では中身を横書きにして一字分に収める。横組では普通の文字列として組む。
    /// 中身に置けるのは [`TcyPart`]（文字列、ルビ、添え字）だけ（入れ子の制約を型で課す）。
    TateChuYoko(Vec<TcyPart>),
    /// 割注（JLReq §3.4）。本文の半分の大きさの字を二行に組み、行をまたいで分けられる。括弧は割注の外側に
    /// 書く（例：`（` 割注 `）`）。割注のすぐ前の始め括弧類・すぐ後ろの終わり括弧類は、割注始め・終わり括弧類
    /// （cl-28・cl-29）として組む（文脈で決まるクラス）。
    Warichu(String),
    /// 圏点（JLReq §3.3.9）。親文字の半分の大きさの記号を、縦組では右、横組では上に、親文字に接して中央に
    /// 揃えて置く。`mark` が `None` なら、縦組はゴマ（﹅）、横組はビュレット（•）。句読点・括弧類など
    /// （cl-01〜cl-08）と欧文には付けない。
    Emphasis {
        text: String,
        mark: Option<char>,
    },
    /// 字取り（JLReq §3.7.3）：文字列を、字間を均等に空けて `width` の長さにする。中で改行しない。文字列が
    /// `width` より長ければベタで組む。
    Jidori {
        text: String,
        width: Length,
    },
    /// 任意の改行位置（TeX の `\discretionary`）。ここで改行しなければ `nobreak` を組み、改行すれば、前の行の
    /// 末尾に `pre`、次の行の先頭に `post` を組む。行頭の「々」を元の漢字に戻す（`nobreak` が `々`、`post` が
    /// 元の漢字）、字の増えるハイフネーション（`Zu` ＋ `ck`／`k-`／`k` ＋ `er`）に使う。
    ///
    /// ここでは禁則によらず改行してよく、直前（`nobreak` の前）では改行しない。各文字列は一つの箱にまとめて組む
    /// （中の字間の空きは数えない。空白を含めない）。`nobreak` の前後の字間は、`nobreak` の最初・最後の字で決める
    /// （空なら前の字で決める）。タブ記号のある段落では、改行しても `pre`・`post` の幅を数えない。
    Discretionary {
        pre: Vec<DiscPart>,
        post: Vec<DiscPart>,
        nobreak: String,
        /// 改行の罰（行の費用に二乗して足す。TeX の `\penalty` と同じ尺度）。`None` は、`pre` が空でなければ
        /// ハイフンで終わる行の罰（50）、空なら 0。[`InlineKind::FORBID_BREAK`] 以上なら改行しない。
        penalty: Option<u32>,
    },
    /// 強制改行（段落の中で行を終える）。前の行は、両端そろえの段落の最終行と同じに組む（空けない）。段落の
    /// 先頭・末尾の強制改行と、続けて書いた強制改行の二つ目以降は無視する（空の行は作らない）。
    LineBreak,
    /// 添え字（JLReq §3.7.1、[`ScriptedBase`]）。親文字と添え字は一つの箱（親文字群中の文字（添え字付き）、cl-21）で、
    /// 中で改行せず、行の調整で字間を空けない。縦組では全体を時計回りに 90° 回して置く。
    Scripted(ScriptedBase),
    /// 注（JLReq §4.2）。ここに合印（注の番号、cl-20）を置き、注の本文は注の種類の場所に置く。番号と合印の
    /// 置き方は [`crate::Settings::notes`] の、その種類の設定で決まる。注の本文の中の注は無視する（診断を返す）。
    Note(Note),
    /// インラインの外部オブジェクト（[`InlineObject`]）。
    Object(InlineObject),
    /// 振分け（JLReq §3.7.2、[`Furiwake`]）。
    Furiwake(Furiwake),
}

impl InlineKind {
    /// 任意の改行位置（[`InlineKind::Discretionary`]）の罰がこの値以上なら、そこでは改行しない（TeX の 10000）。
    pub const FORBID_BREAK: u32 = 10_000;
}

/// 振分け（JLReq §3.7.2）：項目（振分け行）を行送りの方向に重ねて、一つの箱にする。字間は漢字等（cl-19）と
/// 同じに扱い、中で改行しない。
///
/// 項目の数と行の数は別：項目は行の並びで、一つの項目が何行にもなる。行は、縦中横の中身と同じ要素
/// （[`TcyPart`]：文字列、ルビ、添え字）の並び。行は行頭にそろえる。ルビは行の字の大きさの半分で、行の前
/// （横組は上、縦組は右）に置き、親文字とルビの長い方の幅を取る。全体の
/// 中央を本文の行の中心に合わせ、置いた行の行送りを、全体が収まる行数（[`Furiwake::lines`] があればその
/// 行数）に広げ、本文の行はその中央に置く。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Furiwake {
    pub items: Vec<Vec<Vec<TcyPart>>>,
    /// 和文の字の大きさ（`zw` は本文の字の大きさに対する比）。欧文の字は、本文の欧文の字の大きさを同じ比で
    /// 変えたもの。
    pub size: Length,
    /// 項目の間と、項目の中の行の間の空き。
    pub item_gap: Length,
    pub line_gap: Length,
    /// 行の字詰め方向の長さ（括弧を除く）。`None` は最も長い行の長さ。
    pub measure: Option<Length>,
    /// 行取りの行数（本文の行で数える）。`None` は全体が収まる行数。全体が収まらなくても増やさず、前後の行に
    /// 重ねる（指定どおり）。
    pub lines: Option<u32>,
    /// 前と後ろの括弧（[`Bracket`]）。`None` の側には括弧を付けない（幅も取らない）。
    pub brackets: [Option<Bracket>; 2],
}

impl Default for Furiwake {
    fn default() -> Furiwake {
        Furiwake {
            items: Vec::new(),
            size: Length::Zw(Scaled(Scaled::ONE.0 / 2)),
            item_gap: Length::Abs(crate::Sp::ZERO),
            line_gap: Length::Abs(crate::Sp::ZERO),
            measure: None,
            lines: None,
            brackets: [None, None],
        }
    }
}

/// 振分けの括弧。行送りの方向に、振分けの全体の長さまで伸ばす。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Bracket {
    pub kind: BracketKind,
    /// 字詰め方向の幅（本文の字の大きさに対する比）。字なら字形をこの比で伸縮する（行送りの方向だけ伸ばすと
    /// 字が細く見えるため）。
    pub width: Scaled,
}

/// 振分けの括弧の中身。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BracketKind {
    /// 字（和文のフォント。縦組では縦書きの字形）。
    Char(char),
    /// 外部オブジェクト（[`Bracket::width`] × 振分けの全体の長さの箱）。
    Object(Object),
}

/// 任意の改行位置（[`InlineKind::Discretionary`]）の `pre`・`post` の部分。部分ごとに組んで順に並べ、部分の
/// 間の字間の空きは数えない。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DiscPart {
    /// 文字列（一つの箱にまとめて組む。空白を含めない）。
    Text(String),
    /// インラインの外部オブジェクト（改行したところで演算子を繰り返す数式など）。`lines` は行送りを決めるのに
    /// 数え、[`ObjectWrap::RunAround`] は `Expand` と同じに扱う。
    Object(InlineObject),
}

impl DiscPart {
    /// 文字列だけの `pre`・`post`（空なら部分なし）。
    pub fn from_text(text: &str) -> Vec<DiscPart> {
        if text.is_empty() { Vec::new() } else { vec![DiscPart::Text(text.to_owned())] }
    }
}

/// インラインの外部オブジェクト（インラインの数式・画像、JLReq §3.7）：行の方向に `length`、行送り方向に基本
/// 版面の `lines` 行分（行取り）の大きさを取る箱。箱の行送り方向の後ろの端（横組は下、縦組は左）を、置いた行の
/// 字の枠の後ろの端に揃え、前の行の側へ広げる。字間は漢字等（cl-19）と同じに扱い、中で改行しない。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InlineObject {
    pub object: Object,
    pub length: Length,
    /// 行送り方向に取る行数（0 は 1）。
    pub lines: u32,
    pub wrap: ObjectWrap,
    /// 基準線より後ろに出す長さ（数式の深さ）。`Some` なら、箱の後ろの端を字の枠の後ろの端ではなく、基準線から
    /// この長さだけ後ろに置く。基準線は、横組は和文のフォントの基準線、縦組は行の中心線。箱の大きさと行送りは
    /// `None` と同じに `lines` で決まり、字の枠の後ろの端より後ろに出た分は、後ろの行の側にはみ出す。
    /// [`ObjectWrap::RunAround`] では使わない。
    pub descent: Option<Length>,
}

/// 2 行以上のインラインの外部オブジェクトの、行送り方向の扱い。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ObjectWrap {
    /// 置いた行の行送りを広げる（前の行との間を `lines - 1` 行分空ける）。
    #[default]
    Expand,
    /// 本文を回り込ませる（窓見出し、JLReq §4.1.10）：段落の先頭に置き、段落の最初の行から後ろへ `lines` 行分を
    /// 占め、2 行目から `lines` 行目までを、1 行目の箱の後ろの位置まで下げる。この行は一つにまとめてページ・段を
    /// 分けない。段落の先頭でなければ `Expand` と同じに扱う（診断を返す）。
    RunAround,
}

/// 注。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Note {
    pub kind: NoteKind,
    /// 注の本文の段落。最初の段落の先頭に注の番号が付く。
    pub body: Vec<Paragraph>,
}

/// 注の種類（JLReq §4.2.1）。置き場所は組方向で決まる。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub enum NoteKind {
    /// 脚注：横組はページ（段）の地側（§4.2.5）、縦組は版面の地側の注の領域（§4.2.7）。
    Footnote,
    /// 後注（§4.2.4）：[`Block::Endnotes`] の位置（なければ文書の末尾）に、前の `Endnotes` からの注をまとめて置く。
    Endnote,
    /// 傍注：縦組は見開きの奇数ページの左端（§4.2.6）、横組は小口側（または右側）の注の領域（§4.2.7）。
    Sidenote,
    /// 頭注：縦組の版面の天側の注の領域（§4.2.7）。横組にはない（合印だけを置く）。
    Headnote,
}

/// 縦中横の中身。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TcyPart {
    Text(String),
    /// 縦中横の一部（または全体）に付くルビ。縦組では、ルビは縦中横の右に、縦中横の中央に揃えて置く。
    Ruby(Ruby),
    /// 添え字の付いた親文字（JLReq §3.7.1 の注：縦組で、短い添え字付きの文字列は縦中横にしてもよい）。縦組では
    /// 横組と同じに組み、ほかの部分と一緒に縦中横にする。
    Scripted(ScriptedBase),
}

impl TcyPart {
    /// 本文の文字列（ルビは親文字、添え字は [`ScriptedBase::text`]）。
    pub fn text(&self) -> String {
        match self {
            TcyPart::Text(t) => t.clone(),
            TcyPart::Ruby(r) => r.base_text(),
            TcyPart::Scripted(s) => s.text(),
        }
    }
}

/// ルビ。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ruby {
    pub kind: RubyKind,
    /// このルビの位置（中付き・肩付き）。`None` なら文書の既定（[`crate::RubyRules::position`]）。
    /// モノルビと熟語ルビ（と親文字一字のグループルビ）にだけ効く。二字以上のグループルビは親文字の全体に
    /// 揃えるので、位置の選択がない。
    pub position: Option<RubyPosition>,
}

impl Ruby {
    /// 位置を文書の既定に任せるルビ。
    pub fn new(kind: RubyKind) -> Ruby {
        Ruby { kind, position: None }
    }

    /// 親文字の文字列。
    pub fn base_text(&self) -> String {
        match &self.kind {
            RubyKind::Group { base, .. } => base.clone(),
            RubyKind::Mono(v) | RubyKind::Jukugo(v) => v.iter().map(|p| p.base.as_str()).collect(),
        }
    }
}

/// ルビの種類。
///
/// モノルビと熟語ルビは、親文字一字とルビの対の列で持つ。これで「区切りの数と親文字の字数が一致する」
/// ことを型で保証する。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RubyKind {
    /// 親文字の全体に一つのルビ。中で改行しない。親文字が一字なら、モノルビと同じに組む。
    Group { base: String, ruby: String },
    /// 親文字一字ごとのルビ。親文字の字の間で改行できる。
    Mono(Vec<RubyPair>),
    /// 熟語ルビ（JLReq §3.3.7）。対の列はモノルビと同じで、組み方が違う（熟語の中の他の親文字への掛けを
    /// 許す）。親文字の字の間で改行でき、分けた部分はそれぞれ熟語ルビ（一字ならモノルビ）として組み直す。
    Jukugo(Vec<RubyPair>),
}

/// モノルビ（と熟語ルビの各字）のルビの、行の方向の位置（JLReq §3.3.5）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum RubyPosition {
    /// 中付き：ルビの中央を親文字の中央に揃える。
    #[default]
    Naka,
    /// 肩付き：ルビの先頭を親文字の先頭に揃える。ルビが親文字より長いときは、はみ出しを後ろ（縦組の下）に
    /// 優先して出す。縦組だけで使い、横組では中付きとして組む（JLReq は横組で肩付きにしない）。
    Kata,
}

/// 親文字一字とそのルビ。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RubyPair {
    /// 書記素クラスタ一つ（IVS 付きの字などを一字として扱うため `String`）。
    /// 一つでなければ、組版のときに診断を出す。
    pub base: String,
    pub ruby: String,
}

/// 原稿の範囲。コアは中身を解釈しない。
///
/// 単位（バイトか文字か）と原点は入力の層が決める。コアはそのまま表示リストと診断へ引き継ぐ。
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub struct SourceSpan {
    pub start: u32,
    pub end: u32,
}
