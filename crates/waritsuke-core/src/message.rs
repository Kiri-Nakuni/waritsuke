//! 診断の文（[`Message`]）と、その言語を変える口（[`Localize`]）。

use std::fmt;

use crate::{FontShape, FontWeight, FontWidth, Region, Script, Sp};

/// 診断の中身。変種ごとに一つの文で、文に埋める値を持つ。
///
/// 文にするには [`Message::text`]（言語を選ぶ）か `Display`（既定の ja-JP）を使う。使う側は変種で `match` して、
/// 自分の言語の文を作れる（[`Localize`]）。変種は後の版で増えるので、`match` には `_` の腕を置き、そこでは
/// [`Message::text`] の既定の文に任せる。
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub enum Message {
    /// 数式の組み手かフォントがない。
    FormulaUnavailable,
    /// 数式を組めなかった。
    FormulaFailed { why: String },
    /// 数式を組んだときの問題。
    FormulaProblem(crate::FormulaProblem),
    /// フォントを読み込めない（組版を打ち切る）。
    FontUnreadable,
    /// 版面がページに収まらない。
    TextBlockTooLarge,
    /// 書体のファミリーがない（文書の主のファミリーで組む）。
    FamilyMissing { family: String },
    /// 求めた書体がない（近い書体で組む）。`wanted` は求めた書体、`used` は組んだ書体。
    FaceMissing { script: Script, wanted: FaceRequest, used: FaceRequest },
    /// フォント（上書き・代替のフォントを含む）に字形がない。
    MissingGlyph { script: Script, ch: char },
    /// モノルビ・熟語ルビの親文字が一字でない。
    RubyBaseNotSingle { base: String },
    /// 箇条書きのラベルが段落の先頭にない（無視した）。
    ListLabelNotAtStart,
    /// タブ位置のない段落のタブ記号（全角アキにする）。
    TabWithoutStops,
    /// 回り込ませる外部オブジェクトが段落の先頭にない（行送りを広げる）。
    RunAroundNotAtStart,
    /// 大きさ・位置を変えた字が隣の行に掛かる（行送りは変えない）。
    RaisedOverlapsLine,
    /// 行が行長を超えた。
    Overfull { overflow: Sp },
    /// 横組の頭注（合印だけを置く）。
    HeadnoteInYoko,
    /// 注の本文の中の注（無視する）。
    NestedNote,
    /// 分割禁止のまとまりの入れ子（内側を無視する）。
    NestedKeep,
    /// 文書全体最適化では、本文の中の浮動体（[`crate::FloatArea::Here`]）を天地どちらでもよい浮動体として組む。
    HereFloatInCompile,
    /// 表の行のこまが列の数を超えた（`count` 個を捨てた）。
    TableCellsDropped { count: usize },
    /// 行の合成が、ヘッダー・本体のまとまり・フッターの区分をまたいだ（`count` 個のこまを区分の終わりで切った）。
    TableSpanClipped { count: usize },
    /// 表のこまに入れられないブロック（見出し・浮動体・改ページなど。無視した）。
    BlockInTableCell,
    /// 引用（[`crate::Quote`]）の中に置けないブロック（見出しは段落として組み、ほかは無視した）。
    BlockInQuote,
    /// 表の幅が行長を超えた（列を最小の幅まで縮めても入らない）。
    TableTooWide { overflow: Sp },
    /// 表の分けられない部分（繰り返すヘッダー行を含む）が、段の行送り方向の大きさを超えた。そのまま置くので、版面から出る。
    TableTooTall { overflow: Sp },
    /// 入れ子の表を置けない組方向（こまと組方向の違う表、表と組方向の違うこまの中の表）。置かない。
    NestedTableDirection,
    /// 分割禁止のまとまりの終わりに始まりがない。
    KeepEndWithoutStart,
    /// 分割禁止のまとまりの終わりがない（無視する）。
    KeepWithoutEnd,
    /// 分割禁止のまとまりが段より長い（分けて置く）。
    KeepTooLong,
    /// 外部オブジェクトが行長より長い（行長にする）。
    ObjectTooLong,
    /// 重ねて描くものの置き場所がない。
    OverlayAnchorMissing { key: String },
    /// 重ねて描くものの領域がページにない。
    OverlayRegionMissing { key: String },
    /// 重ねて描くものの位置の領域がページにない。
    OverlayPlaceRegionMissing { key: String, region: Region },
    /// ページ（0 始まり）の重なりの順に矛盾がある。
    LayerOrderConflict { page: usize },
    /// 参照先がない。
    ReferenceMissing { kind: ReferenceKind, name: String },
    /// 位置に依存する文言が定まらない。`stopped` は、振動したので組み直しを打ち切ったか。
    PlaceTextUnsettled { stopped: bool },
    /// カウンタの宣言が重複している。
    CounterDuplicate { name: String },
    /// カウンタの親がない。
    CounterParentMissing { name: String, parent: String },
    /// カウンタの親が循環している。
    CounterCycle { name: String },
    /// カウンタのラベルが重複している。
    CounterLabelDuplicate { label: String },
    /// カウンタの参照先がない。
    CounterLabelMissing { label: String },
    /// 独自の色空間の色を言い換えられず、代わりの色もない（黒で描く）。
    ColorUnresolved { space: String },
    /// 構造の節の範囲が空か、段落・文書の外に出ている（節を外す）。
    SpecialOutOfRange { key: String },
    /// 構造の節の範囲が、前の節の範囲と交差する（後の節を外す）。
    SpecialCrossing { key: String },
}

/// 書体の求め（[`Message::FaceMissing`]）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub struct FaceRequest {
    pub weight: FontWeight,
    pub width: FontWidth,
    pub shape: FontShape,
}

/// 参照の種類（[`Message::ReferenceMissing`]）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub enum ReferenceKind {
    /// ページ参照（[`crate::PageRef`]）。
    Page,
    /// 位置に依存する文言（[`crate::PlaceRef`]）。
    Place,
}

/// 診断の文の言語を変える口。`None` を返した文は、既定の ja-JP の文になる。
pub trait Localize {
    fn message(&self, message: &Message) -> Option<String>;
}

impl Message {
    /// `localize` の文。`None` なら既定の ja-JP の文。
    pub fn text(&self, localize: Option<&dyn Localize>) -> String {
        localize.and_then(|l| l.message(self)).unwrap_or_else(|| self.to_string())
    }
}

fn script_ja(s: Script) -> &'static str {
    match s {
        Script::Ja => "和文",
        Script::Latin => "欧文",
    }
}

/// 既定の ja-JP の文。
impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Message::*;
        match self {
            FontUnreadable => f.write_str("フォントを読み込めない"),
            TextBlockTooLarge => f.write_str("版面がページに収まらない"),
            FamilyMissing { family } => write!(f, "書体のファミリー「{family}」がない（文書の主のファミリーで組む）"),
            FaceMissing { script, wanted: w, used: u } => write!(
                f,
                "{}の書体（ウェイト {}、幅 {}、{:?}）がない（ウェイト {}、幅 {}、{:?} で組む）",
                script_ja(*script),
                w.weight.0,
                w.width.0,
                w.shape,
                u.weight.0,
                u.width.0,
                u.shape
            ),
            FormulaUnavailable => write!(f, "数式の組み手かフォントがないので代替テキストを組みます"),
            FormulaFailed { why } => write!(f, "数式を組めないので代替テキストを組みます（{why}）"),
            FormulaProblem(problem) => match problem {
                crate::FormulaProblem::MissingGlyph(ch) => write!(f, "数式のフォントに「{ch}」の字形がありません"),
                crate::FormulaProblem::UnknownElement(name) => write!(f, "数式に未知の要素「{name}」があります"),
                crate::FormulaProblem::InvalidStructure { element, detail } => {
                    write!(f, "数式の要素「{element}」の構造に誤りがあります（{detail}）")
                }
                crate::FormulaProblem::Mirrored => write!(f, "数式の反転が必要な字形を反転せずに置きました"),
            },
            MissingGlyph { script, ch } => write!(
                f,
                "{}のフォントと上書き・代替のフォントに字形がない：`{ch}`（U+{:04X}）",
                script_ja(*script),
                *ch as u32
            ),
            RubyBaseNotSingle { base } => write!(f, "モノルビ・熟語ルビの親文字が一字でない：`{base}`"),
            ListLabelNotAtStart => f.write_str("箇条書きのラベルは段落の先頭に置く（無視した）"),
            TabWithoutStops => f.write_str("タブ位置がない段落のタブ記号は全角アキにする"),
            RunAroundNotAtStart => f.write_str("回り込ませる外部オブジェクトは段落の先頭に置く（行送りを広げる）"),
            RaisedOverlapsLine => f.write_str("大きさ・位置を変えた字が隣の行に掛かる（行送りは変えない）"),
            Overfull { overflow } => write!(f, "行が行長を {:.2} pt 超えた", overflow.0 as f64 / 65536.0),
            HeadnoteInYoko => f.write_str("横組には頭注がない（合印だけを置く）"),
            NestedNote => f.write_str("注の本文の中の注は無視する"),
            NestedKeep => f.write_str("分割禁止のまとまりは入れ子にできない（内側を無視する）"),
            HereFloatInCompile => {
                f.write_str("文書全体最適化では、本文の中の浮動体を天地どちらでもよい浮動体として組む")
            }
            TableCellsDropped { count } => write!(f, "表の行のこまが列の数を超えた（{count} 個を捨てた）"),
            TableSpanClipped { count } => {
                write!(
                    f,
                    "行の合成がヘッダー・本体のまとまり・フッターの区分をまたいだ（{count} 個のこまを区分の終わりで切った）"
                )
            }
            BlockInTableCell => f.write_str("表のこまには見出し・浮動体・改ページなどを入れられない（無視した）"),
            BlockInQuote => f.write_str(
                "引用の中には見出し・改ページ・扉などを入れられない（見出しは段落として組み、ほかは無視した）",
            ),
            TableTooWide { overflow } => {
                write!(f, "表の幅が行長を {:.2} pt 超えた", overflow.0 as f64 / 65536.0)
            }
            TableTooTall { overflow } => {
                write!(
                    f,
                    "表の分けられない部分が段の大きさを {:.2} pt 超えた（版面から出る）",
                    overflow.0 as f64 / 65536.0
                )
            }
            NestedTableDirection => {
                f.write_str("入れ子の表は、表と同じ組方向のこまに、こまと同じ組方向でだけ置ける（この表は置かない）")
            }
            KeepEndWithoutStart => f.write_str("分割禁止のまとまりの終わりに始まりがない"),
            KeepWithoutEnd => f.write_str("分割禁止のまとまりの終わりがない（無視する）"),
            KeepTooLong => f.write_str("分割禁止のまとまりが段より長い（分けて置く）"),
            ObjectTooLong => f.write_str("外部オブジェクトが行長より長い（行長にする）"),
            OverlayAnchorMissing { key } => write!(f, "重ねて描くもの `{key}` の置き場所がない"),
            OverlayRegionMissing { key } => write!(f, "重ねて描くもの `{key}` の領域がページにない"),
            OverlayPlaceRegionMissing { key, region } => {
                write!(f, "重ねて描くもの `{key}` の位置の領域 {region:?} がページにない")
            }
            LayerOrderConflict { page } => write!(f, "{} ページ目の重なりの順に矛盾がある", page + 1),
            ReferenceMissing { kind, name } => {
                let kind = match kind {
                    ReferenceKind::Page => "ページ参照",
                    ReferenceKind::Place => "位置に依存する文言",
                };
                write!(f, "{kind}の参照先 `{name}` がない")
            }
            PlaceTextUnsettled { stopped: true } => f.write_str(
                "位置に依存する文言が振動するので、組み直しを打ち切った（選んだ文言で組むと、参照先の位置が変わる）",
            ),
            PlaceTextUnsettled { stopped: false } => {
                f.write_str("位置に依存する文言が定まらない（選んだ文言で組むと、参照先の位置が変わる）")
            }
            CounterDuplicate { name } => write!(f, "カウンタ `{name}` の宣言が重複している"),
            CounterParentMissing { name, parent } => write!(f, "カウンタ `{name}` の親 `{parent}` がない"),
            CounterCycle { name } => write!(f, "カウンタ `{name}` の親が循環している"),
            CounterLabelDuplicate { label } => write!(f, "カウンタのラベル `{label}` が重複している"),
            CounterLabelMissing { label } => write!(f, "カウンタの参照先 `{label}` がない"),
            ColorUnresolved { space } => {
                write!(f, "色空間 `{space}` の色を言い換えられず、代わりの色もない（黒で描く）")
            }
            SpecialOutOfRange { key } => write!(f, "構造の節 `{key}` の範囲が空か、範囲の外に出ている（節を外す）"),
            SpecialCrossing { key } => write!(f, "構造の節 `{key}` の範囲が前の節と交差する（節を外す）"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一つの変種だけを英語にする口：ほかは既定の ja-JP の文になる。
    #[test]
    fn localize_falls_back_to_japanese() {
        struct En;
        impl Localize for En {
            fn message(&self, m: &Message) -> Option<String> {
                match m {
                    Message::MissingGlyph { ch, .. } => Some(format!("no glyph for `{ch}`")),
                    _ => None,
                }
            }
        }
        let glyph = Message::MissingGlyph { script: Script::Ja, ch: '𠮷' };
        assert_eq!(glyph.text(Some(&En)), "no glyph for `𠮷`");
        assert_eq!(glyph.text(None), "和文のフォントと上書き・代替のフォントに字形がない：`𠮷`（U+20BB7）");
        assert_eq!(Message::NestedNote.text(Some(&En)), "注の本文の中の注は無視する");
        assert_eq!(Message::LayerOrderConflict { page: 0 }.to_string(), "1 ページ目の重なりの順に矛盾がある");
    }
}
