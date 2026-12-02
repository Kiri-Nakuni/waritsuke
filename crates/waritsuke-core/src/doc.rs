//! 組版の入力（構造化された文書）。
//!
//! コアは原稿の記法を知らない。記法の解析と、記法の要素から組版の要素への変換は入力の層が行い、
//! この型で渡す。ここの型は利用者が自由に組み立てるデータなので、フィールドを公開する。
//! 組版の前提を満たさない値（ルビの親文字が一字でない など）は、組版のときに診断として報告する。

use crate::length::Length;
use crate::settings::Settings;

/// 文書。組版の結果は、この値だけから決まる（コアは入出力をしない）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub settings: Settings,
    pub blocks: Vec<Block>,
}

/// ブロック。後の版で、見出し・引用・リスト等の種類を足す（PDF/UA の構造の役割もここから作る）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Paragraph(Paragraph),
}

/// 段落。行分割の単位。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Paragraph {
    pub inlines: Vec<Inline>,
}

/// インライン要素。
///
/// 原稿の範囲（`source`）は表示リストと診断へ引き継ぐためだけにあり、組版の結果には影響しない。
/// 差分組版のキャッシュの鍵にも含めない。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inline {
    pub kind: InlineKind,
    pub source: SourceSpan,
}

/// インライン要素の種類。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum InlineKind {
    /// 文字列。改行を含めない（段落の中の改行の扱いは入力の層の責務）。
    Text(String),
    Ruby(Ruby),
    /// 明示的な空き。行の調整では伸び縮みしない。
    Kern(Length),
    /// 強制空白。欧文の語間と同じ伸び縮みを持ち、和欧間の空きがあればそれに足される。
    Space,
    /// 縦中横。縦組では中身を横書きにして一字分に収める。横組では普通の文字列として組む。
    /// 中身に置けるのは文字列とルビだけ（入れ子の制約を型で課す）。
    TateChuYoko(Vec<TcyPart>),
    /// 割注（JLReq §3.4）。本文の半分の大きさの字を二行に組み、行をまたいで分けられる。括弧は割注の外側に
    /// 本文の字として書く（例：`（` 割注 `）`）。
    Warichu(String),
}

/// 縦中横の中身。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TcyPart {
    Text(String),
    /// 縦中横の一部（または全体）に付くルビ。縦組では、ルビは縦中横の右に、縦中横の中央に揃えて置く。
    Ruby(Ruby),
}

/// ルビ。
///
/// モノルビと熟語ルビは、親文字一字とルビの対の列で持つ。これで「区切りの数と親文字の字数が一致する」
/// ことを型で保証する。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ruby {
    /// 親文字の全体に一つのルビ。中で改行しない。
    Group { base: String, ruby: String },
    /// 親文字一字ごとのルビ。親文字の字の間で改行できる。
    Mono(Vec<RubyPair>),
    /// 熟語ルビ。対の列はモノルビと同じで、組み方が違う（隣の親文字への掛けを許す）。
    Jukugo(Vec<RubyPair>),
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
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct SourceSpan {
    pub start: u32,
    pub end: u32,
}
