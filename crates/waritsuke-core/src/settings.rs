//! 文書の設定（版面、字の大きさ、フォント）。
//!
//! 利用者が自由に組み立てるデータなのでフィールドを公開する。値の検査（版面がページに収まるか など）は
//! 組版の初めに行い、誤りは診断で返す。

use std::ops::RangeInclusive;

use crate::doc::RubyPosition;
use crate::font::FontData;
use crate::jlreq::{KinsokuLevel, Reduction};
use crate::length::{Length, Scaled, Sp};

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Settings {
    pub direction: Direction,
    pub fonts: FontSet,
    /// 欧文の字の大きさ。
    pub font_size: Sp,
    /// 和文の字の大きさの、欧文に対する比。
    pub ja_font_scale: Scaled,
    pub page: PageSpec,
    pub rules: Rules,
    /// プレビューの方式（`Mode::Preview`）で、`focus` の段落（書いている途中の段落）を組む行分割の方式。
    /// 貪欲法は打鍵で前の行の改行が動かない。段落最適化は他の段落と同じ組み上がりになる。
    pub focus_breaking: LineBreaking,
    /// 注の種類ごとの番号・合印・組み方（JLReq §4.2）。
    pub notes: NoteSettings,
}

/// 注の種類ごとの設定。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct NoteSettings {
    pub footnote: NoteStyle,
    pub endnote: NoteStyle,
    pub sidenote: NoteStyle,
    /// 頭注（縦組だけ）。
    pub headnote: NoteStyle,
    /// 並列注（縦組の頭注・脚注、横組の傍注。JLReq §4.2.7）の領域。文書の全体で一つ（ページごとに変えると、
    /// 行長がページ分割に依存し、文書全体の最適化を損なう）。
    pub parallel: ParallelNotes,
}

/// 並列注の領域（JLReq §4.2.7）。領域は、文書にその種類の注があるときだけ取る。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ParallelNotes {
    pub area: ParallelArea,
    /// 横組の傍注の領域の側。
    pub side: SidenoteSide,
    /// 領域の行長（注の字の大きさの字数。JLReq は 15〜20 字くらい）。
    pub chars: u32,
    /// 本文と領域の間の空き（本文の字の大きさで解決する。JLReq は本文の字の大きさの 2 倍くらい）。
    pub gap: Length,
}

/// 並列注の領域を取る場所。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParallelArea {
    /// 基本版面の中：本文の行長を、領域と空きの分だけ短くする。
    TextBlock,
    /// 基本版面の外の余白：本文の行長は変えない。
    Margin,
}

/// 横組の傍注の領域の側。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SidenoteSide {
    /// 小口側（左右のページで入れ替わる。JLReq の図の例 1）。
    ForeEdge,
    /// 常にページの右側（JLReq の図の例 2）。
    Right,
}

impl NoteSettings {
    /// 組方向の既定（JLReq §4.2.2）：番号はアラビア数字で、縦組は（1）、横組は 1)。文書の全体で通して数え、
    /// 合印は行の中に置く。注の字は本文の 0.8 倍。後注は 2 字下げ、行間は基本版面の行間を縮めたもの。脚注は字下げ
    /// なし、行間は注の字の二分。
    pub fn for_direction(direction: Direction) -> NoteSettings {
        let (prefix, suffix) = match direction {
            Direction::Tate => ("（", "）"),
            Direction::Yoko => ("", ")"),
        };
        let style = NoteStyle {
            mark: MarkPlacement::Inline,
            numbering: NoteNumbering {
                style: NoteNumberStyle::Arabic,
                prefix: prefix.into(),
                suffix: suffix.into(),
                reset: NoteReset::Document,
            },
            size: Scaled(65536 * 8 / 10),
            leading: None,
            indent: Length::Zw(Scaled(2 * 65536)),
        };
        // 脚注は字下げせず（区切りの罫で分ける）、行間は注の字の二分（JLReq §4.2.5）。
        let footnote =
            NoteStyle { leading: Some(Length::Zw(Scaled(65536 / 2))), indent: Length::Zw(Scaled(0)), ..style.clone() };
        // 並列注（縦組の頭注・脚注、横組の傍注）は天付き、行間は注の字の二分（JLReq §4.2.7）。縦組の傍注は
        // 横組の脚注と同じ形（§4.2.6）。
        let parallel = ParallelNotes {
            area: ParallelArea::TextBlock,
            side: SidenoteSide::ForeEdge,
            chars: 15,
            gap: Length::Zw(Scaled(2 * 65536)),
        };
        NoteSettings {
            footnote: footnote.clone(),
            endnote: style,
            sidenote: footnote.clone(),
            headnote: footnote,
            parallel,
        }
    }

    pub fn style(&self, kind: crate::NoteKind) -> &NoteStyle {
        match kind {
            crate::NoteKind::Footnote => &self.footnote,
            crate::NoteKind::Endnote => &self.endnote,
            crate::NoteKind::Sidenote => &self.sidenote,
            crate::NoteKind::Headnote => &self.headnote,
        }
    }
}

/// 一つの種類の注の設定。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NoteStyle {
    /// 合印の置き方（JLReq §4.2.3）。
    pub mark: MarkPlacement,
    pub numbering: NoteNumbering,
    /// 注の本文の字の大きさ（本文の字の大きさに対する比。JLReq は 1〜2 段階小さく）。
    pub size: Scaled,
    /// 注の本文の行間（注の字の大きさで解決する）。`None` は基本版面の行間を `size` の比で縮めたもの。
    pub leading: Option<Length>,
    /// 後注の字下げ（本文の字の大きさで解決する。JLReq §4.2.4 は本文の字の大きさの 2 倍くらい）。行長が注の字の
    /// 大きさの整数倍になり、行末が版面の端に接するように、これより少し多く下げる。
    pub indent: Length,
}

/// 合印の置き方（JLReq §4.2.3）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkPlacement {
    /// 該当項目の後ろの行の中。縦組は本文より小さい字を行の右端に揃え、横組は上付き文字にする。行の中で幅を取る。
    Inline,
    /// 該当項目（直前の字）に接して、縦組は右、横組は上の行間に、ルビの大きさで、末尾を該当項目の末尾に揃えて
    /// 置く。幅を取らず、行間も変えない。
    Interlinear,
}

/// 注の番号（JLReq §4.2.2）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NoteNumbering {
    pub style: NoteNumberStyle,
    /// 番号の前後に付ける文字列（括弧など）。合印と注の本文の番号の両方に付ける。
    pub prefix: String,
    pub suffix: String,
    pub reset: NoteReset,
}

impl NoteNumbering {
    /// `n` 番目（1 から）の番号の文字列。
    pub fn label(&self, n: u32) -> String {
        const SYMBOLS: [char; 7] = ['*', '†', '‡', '¶', '§', '‖', '#'];
        let body = match self.style {
            NoteNumberStyle::Arabic => n.to_string(),
            NoteNumberStyle::Kanji => crate::Folio { number: n, style: FolioStyle::Kanji }.label(),
            NoteNumberStyle::Asterisks => "*".repeat(n as usize),
            NoteNumberStyle::Symbols => {
                let k = n.saturating_sub(1) as usize;
                SYMBOLS[k % SYMBOLS.len()].to_string().repeat(k / SYMBOLS.len() + 1)
            }
        };
        format!("{}{body}{}", self.prefix, self.suffix)
    }
}

/// 注の番号の書き方（JLReq §4.2.2）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NoteNumberStyle {
    /// アラビア数字。縦組では縦中横にする。
    Arabic,
    /// 漢数字（一、二、…、一〇）。
    Kanji,
    /// アステリスクの個数（*、**、***）。
    Asterisks,
    /// *、†、‡、¶、§、‖、# の順。八つ目からは二つ重ねる（**、††、…）。
    Symbols,
}

/// 注の番号を 1 に戻す単位（JLReq §4.2.2）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NoteReset {
    /// 文書の全体で通して数える。
    Document,
    /// この段（1 が大見出し）以上の見出しのたびに 1 に戻す。
    Heading(u8),
}

/// 行分割の方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum LineBreaking {
    /// 追い込み優先の貪欲法（JLReq §3.8.2）。
    #[default]
    Greedy,
    /// 段落全体の費用の和を最小にする（Knuth–Plass の変形）。
    Optimal,
}

/// 組版の規則の選択（docs/jlreq-rules.md §6）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Rules {
    pub kinsoku: KinsokuLevel,
    /// 段落の先頭行の字下げ。
    pub indent: Length,
    /// 行の調整で詰める処理の方法（附属書 D の表3〜5）。
    pub reduction: Reduction,
    /// 行の調整の方針（JLReq §3.8.2）。既定は追い込み優先。
    pub adjust: LineAdjust,
    /// 行頭に来た「々」を、前の漢字に戻す（`佐々木` を `佐`／`佐木` と分ける。[`crate::InlineKind::Discretionary`]
    /// と同じ）。漢字の直後の「々」だけを戻す（「々々」は戻さない）。「々」の前で改行してよいことになる。既定は戻さない。
    pub restore_iteration_mark: bool,
    /// ぶら下げ組（JLReq §2.5.1）。句点・読点が行頭に来るとき、前の行の末尾の版面の外に出す。既定は使わない。
    pub hanging: bool,
    pub ruby: RubyRules,
    /// 縦中横の中身が一字分より広いときの扱い。
    pub tatechuyoko: TcyFit,
    /// 段落末尾処理（JLReq §3.5.4）：段落の最終行の字数の下限（和文の字の大きさの何字分か）。最終行が
    /// これより短くなる改行を避ける。0 なら処理しない（既定。JLReq は、最終行が一字だけになるのを許容する
    /// 例が多いとする）。
    pub widow: u32,
    /// 文書全体最適化で、図版（その場に置くブロックの外部オブジェクトと、天地の浮動体）と、段の天地や別の図版との
    /// 間に、本文が数行だけ挟まるのを避ける罰（JLReq §4.3.3・§4.3.4 は一行だけを避けるとする）。`None` は課さない。
    pub figure_lines: Option<FigureLines>,
    /// 欧文の語をハイフネーションする（英語の Liang のパターン）。
    pub hyphenate: bool,
    /// 割注を括弧で囲まずに、本文との間に決まった空きを取る（JLReq §3.4.2 の注）。`None` なら空けない（括弧を
    /// 書くのは原稿の側）。割注のすぐ前・後ろに割注始め・終わり括弧類があれば、その側は空けない。空きは伸び
    /// 縮みせず、そこで改行すれば行頭・行末には残らない。
    pub warichu_gap: Option<Length>,
    /// 続けて書いたダッシュ（U+2014・U+2015）の字面をつなげて描く（JLReq §3.1.10 の 2 倍ダッシュ。活字では 2 倍角
    /// の一つの字だった）。フォントのダッシュの字形は両端に隙間を持つことが多いので、字形の墨の間を罫で埋める。
    /// 既定はつなげない（フォントの字形のまま。隙間はフォントの設計）。
    pub connect_dashes: bool,
    /// 数字・量記号と単位記号（[`crate::TextRole::Unit`]）の間で改行してよい。既定は改行してよい（JLReq の表2。
    /// 改行すれば間の四分アキは行頭・行末に取らない）。`false` で改行しない（`2 kg` を分けない）。
    pub break_before_unit: bool,
    pub heading: HeadingRules,
}

/// 行の調整の方針（JLReq §3.8.2）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum LineAdjust {
    /// 追い込み優先：字間を詰めて（[`Rules::reduction`]）収まれば詰め、収まらなければ空ける（追い出し）。
    #[default]
    PushInFirst,
    /// 追い出し限定：字間は詰めず（欧文間隔も詰めない）、空けて行長に揃える。ぶら下げ組（[`Rules::hanging`]）は
    /// 使える。
    PushOutOnly,
}

/// 見出しの組み方の選択（docs/jlreq-rules.md §6 の O-14・O-15）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct HeadingRules {
    /// 見出しを折り返したときの行間（JLReq §4.1.6：見出しの字の大きさの三分アキ又は二分アキ）。
    pub line_gap: HeadingLineGap,
    /// 縦組の偶数ページの末尾で、行取りの行数は残っているが見出しの後ろに本文が入らないとき、見出しをその
    /// ページの末尾に置く（JLReq §4.1.7：見開きで次の奇数ページが続くため。`false` なら奇数ページと同じに次の
    /// ページへ送る）。
    pub keep_at_even_page_end: bool,
}

impl Default for HeadingRules {
    fn default() -> HeadingRules {
        HeadingRules { line_gap: HeadingLineGap::Half, keep_at_even_page_end: true }
    }
}

/// 見出しを折り返したときの行間（見出しの字の大きさに対して）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum HeadingLineGap {
    /// 二分アキ。
    #[default]
    Half,
    /// 三分アキ。
    Third,
}

/// 縦中横の中身が一字分（和文の全角）より広いときの扱い。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TcyFit {
    /// 中身を横に縮めて一字分に収める。
    #[default]
    Compress,
    /// 縮めない。字の箱は一字分のままで、中身は前後の行に重なって描かれる（行の配置は変えない）。
    Overflow,
}

/// ルビの組み方の選択（docs/jlreq-rules.md §6 の O-4〜O-6）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct RubyRules {
    /// モノルビ・熟語ルビの既定の位置（O-4）。個々のルビの [`Ruby::position`](crate::Ruby::position) が優先する。
    pub position: RubyPosition,
    /// 片仮名（小書きの片仮名を含む）にルビを掛けるか（O-5）。JLReq の原則は掛ける。JIS X 4051 は片仮名を
    /// 漢字と同じに扱い、掛けない。
    pub overhang_katakana: bool,
    /// 熟語ルビの組み方（O-6）。
    pub jukugo: JukugoMethod,
    /// 前後の漢字・仮名にルビを掛ける量（JLReq §3.3.8 の注の、別の処理法）。
    pub overhang: RubyOverhang,
    /// ルビの前にある始め括弧類に掛ける量（§3.3.8 の注：始め括弧類に掛けるのは体裁がよくないという考え方）。
    pub opening_bracket: BracketOverhang,
    /// 熟語ルビの方式 (b) で、熟語の中の他の親文字にルビを掛けてよい量（§3.3.7：全角、または 1.5 倍）。
    pub jukugo_reach: RubyReach,
    /// グループルビの、短い方の字間の空け方（§3.3.6）。
    pub group: GroupRubySpacing,
    /// ルビの短いグループルビで、ルビの先頭・末尾の空きの上限（§3.3.6 の注：全角、または 1.5 倍）。
    pub group_end_limit: RubyReach,
    /// 行頭・行末に来たルビの付いた親文字の、行頭・行末への揃え方（§3.3.8）。
    pub line_edge: RubyLineEdge,
}

impl Default for RubyRules {
    fn default() -> RubyRules {
        RubyRules {
            position: RubyPosition::Naka,
            overhang_katakana: true,
            jukugo: JukugoMethod::default(),
            overhang: RubyOverhang::default(),
            opening_bracket: BracketOverhang::default(),
            jukugo_reach: RubyReach::default(),
            group: GroupRubySpacing::default(),
            group_end_limit: RubyReach::default(),
            line_edge: RubyLineEdge::default(),
        }
    }
}

/// 前後の漢字等（cl-19）・平仮名・片仮名などにルビを掛ける量（JLReq §3.3.8）。約物の空きへの掛けは、どれでも
/// JLReq の原則のとおり。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum RubyOverhang {
    /// JLReq の原則：漢字には掛けず、仮名（平仮名・片仮名・長音記号・小書きの仮名）にルビの全角まで掛ける。
    #[default]
    Jlreq,
    /// 漢字・仮名のどれにも、ルビの二分まで掛ける（§3.3.8 の注、図 139）。
    Half,
    /// 漢字・仮名のどれにも掛けない（§3.3.8 の注、図 140）。
    None,
}

/// ルビの前にある始め括弧類（cl-01）の字面に掛ける量（JLReq §3.3.8）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum BracketOverhang {
    /// JLReq の原則：ルビの全角まで。
    #[default]
    Full,
    /// ルビの二分まで。
    Half,
    /// 掛けない。
    None,
}

/// ルビの字の大きさに対する量：全角か 1.5 倍か（JLReq §3.3.6 の注、§3.3.7）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum RubyReach {
    /// 全角（ルビの字一字分）。
    #[default]
    Full,
    /// 1.5 倍。
    OneAndHalf,
}

impl RubyReach {
    /// ルビの字の大きさ `rs` のときの量。
    pub fn of(self, rs: crate::Sp) -> crate::Sp {
        match self {
            RubyReach::Full => rs,
            RubyReach::OneAndHalf => crate::Sp(rs.0 + rs.0 / 2),
        }
    }
}

/// グループルビの、短い方（ルビか親文字）の字間の空け方（JLReq §3.3.6）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum GroupRubySpacing {
    /// JIS X 4051 の方法：短い方の先頭・字間・末尾の空きを 1 : 2 : 1 にする。
    #[default]
    Ratio121,
    /// 親文字とルビの先頭・末尾を揃え、短い方の字間だけを空ける（短い方が一字なら中央に置く）。
    Justify,
}

/// 行頭・行末に来たルビの付いた親文字の揃え方（JLReq §3.3.8）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum RubyLineEdge {
    /// JLReq の原則：親文字よりはみ出したルビの先頭・末尾を行頭・行末に揃える。
    #[default]
    Ruby,
    /// 親文字の先頭・末尾を行頭・行末に揃える。ルビは版面の外に出さないので、行頭ではルビの先頭を親文字の先頭に、
    /// 行末ではルビの末尾を親文字の末尾に揃える（グループルビは、親文字の字間と残りの空きを 1 : 1 にする）。
    Base,
}

/// 熟語ルビの、ルビが親文字より長い字があるときの組み方（JLReq §3.3.7）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum JukugoMethod {
    /// JIS X 4051 の方式：熟語の全体をグループルビと同じに組む（方式 (a)）。
    #[default]
    Jis,
    /// JLReq 附属書 F の方式：各字とそのルビをできるだけ対応させ、熟語の中の他の親文字、熟語の前後の字の
    /// 順に掛け、それでも収まらなければ親文字の字間を空ける（方式 (b)）。
    Jlreq,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            kinsoku: KinsokuLevel::default(),
            indent: Length::Zw(Scaled::ONE),
            reduction: Reduction::default(),
            adjust: LineAdjust::default(),
            restore_iteration_mark: false,
            hanging: false,
            ruby: RubyRules::default(),
            tatechuyoko: TcyFit::default(),
            widow: 0,
            figure_lines: None,
            hyphenate: true,
            warichu_gap: None,
            connect_dashes: false,
            break_before_unit: true,
            heading: HeadingRules::default(),
        }
    }
}

impl Settings {
    /// 既定の設定。既定のない値（フォント、書字方向、字詰めと行の間隔・ページのモード）だけを受け取る。ほかは：
    /// 欧文の字の大きさ 10 pt、和文の比 1、規則は [`Rules::default`]、プレビューの方式は
    /// [`LineBreaking::default`]、注は [`NoteSettings::for_direction`]。
    pub fn new(fonts: FontSet, direction: Direction, page: PageSpec) -> Settings {
        Settings {
            direction,
            fonts,
            font_size: Sp::PT.scale(Scaled(10 * 65536)),
            ja_font_scale: Scaled::ONE,
            page,
            rules: Rules::default(),
            focus_breaking: LineBreaking::default(),
            notes: NoteSettings::for_direction(direction),
        }
    }

    /// 和文の字の大きさ（`font_size × ja_font_scale`）。`zw`・`zh` の基準。
    ///
    /// 参照のみの値なので、フィールドに持たずに毎回ここで求める。
    pub fn ja_font_size(&self) -> Sp {
        self.font_size.scale(self.ja_font_scale)
    }
}

/// 書字方向。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// 縦組。行は右から左へ、ページは右綴じ。
    Tate,
    /// 横組。行は上から下へ、ページは左綴じ。
    Yoko,
}

/// 文書のフォント。
///
/// 字ごとのフォントは、次の候補の並びのうち、その字の字形を持つ最初のものにする：`overrides` のうちその字を
/// 範囲に含むもの（書いた順）、主のフォント（和文の部分は `ja`、欧文の部分は `latin`）、`fallback` のうち
/// その字を範囲に含むもの（書いた順）。どれにも字形がなければ、主のフォントの字形（.notdef）を置き、
/// [`crate::DiagnosticKind::MissingGlyph`] を返す。
///
/// 字の大きさは、和文の部分か欧文の部分かで決まる（上書き・代替のフォントで変わらない）。行の基準線や
/// `ex` などの寸法は、主のフォントで決まる。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontSet {
    /// 数式のフォント。
    pub math: Option<FontData>,
    pub ja: FontData,
    pub latin: FontData,
    /// 主のフォントより先に使うフォント（仮名だけをかな書体にする、など）。
    pub overrides: Vec<FontRule>,
    /// 主のフォントに字形がないときに使うフォント。
    pub fallback: Vec<FontRule>,
    /// 書体を変えた部分（[`crate::InlineStyle`]）のフォント。`ja`・`latin` は、ファミリー `""`、ウェイト 400、
    /// 幅 100、立体の書体として、ここに並べなくても候補に入る。
    pub faces: Vec<StyledFont>,
    /// 従属フォント：ファミリーにない部分（和文・欧文）を組むファミリー。
    pub links: Vec<FamilyLink>,
}

/// 従属フォント：ファミリー `family` に `script` の部分の書体がないとき、その部分をファミリー `to` の書体で組む
/// （欧文のファミリー `sans` の和文をファミリー `gothic` で組む、など）。たどるのは一段だけ。`to` が `""` なら
/// 主のファミリー（従属の指定がないときと同じ）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FamilyLink {
    pub family: String,
    pub script: Script,
    pub to: String,
}

/// 書体の一つ：ファミリー・ウェイト・幅・シェイプ（NFSS のファミリー・シリーズ・シェイプに当たる。シリーズは
/// ウェイトと幅に分ける）と、和文・欧文のどちらの部分に使うか。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyledFont {
    pub family: String,
    pub weight: FontWeight,
    pub width: FontWidth,
    pub shape: FontShape,
    pub script: Script,
    pub font: FontData,
}

/// 書体のウェイト（OpenType の `usWeightClass`：400 が標準、700 が太字）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub struct FontWeight(pub u16);

impl FontWeight {
    pub const REGULAR: FontWeight = FontWeight(400);
    pub const BOLD: FontWeight = FontWeight(700);
}

impl Default for FontWeight {
    fn default() -> Self {
        FontWeight::REGULAR
    }
}

/// 書体の幅（標準に対する百分率。OpenType の `usWidthClass` の 5 が 100）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub struct FontWidth(pub u16);

impl FontWidth {
    pub const NORMAL: FontWidth = FontWidth(100);
}

impl Default for FontWidth {
    fn default() -> Self {
        FontWidth::NORMAL
    }
}

/// 書体のシェイプ。和文の部分では使わない（和文の書体にイタリックはない）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub enum FontShape {
    #[default]
    Upright,
    Italic,
    /// 斜体（立体を傾けたもの）。
    Oblique,
}

/// 字の部分：和文か欧文か。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub enum Script {
    Ja,
    Latin,
}

impl FontSet {
    /// 和文と欧文のフォントだけで、上書き・代替のフォントはない。
    pub fn new(ja: FontData, latin: FontData) -> FontSet {
        FontSet {
            ja,
            latin,
            math: None,
            overrides: Vec::new(),
            fallback: Vec::new(),
            faces: Vec::new(),
            links: Vec::new(),
        }
    }
}

/// 上書き・代替のフォント一つと、それを使う字の範囲。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontRule {
    pub font: FontData,
    /// 使う字の範囲。`None` なら全部の字。
    pub chars: Option<Vec<RangeInclusive<char>>>,
}

impl FontRule {
    /// 全部の字に使う。
    pub fn all(font: FontData) -> FontRule {
        FontRule { font, chars: None }
    }

    /// `c` がこのフォントを使う範囲にあるか。
    pub fn covers(&self, c: char) -> bool {
        self.chars.as_ref().is_none_or(|r| r.iter().any(|r| r.contains(&c)))
    }
}

/// 版面。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageSpec {
    pub mode: PageMode,
    /// 字詰め（和文の字の大きさの何字分か）。行長はこれから決まる。
    pub chars_per_line: u32,
    pub line_spacing: LineSpacing,
    /// ページの地の色（`None` は塗らない：白い紙）。[`crate::Block::PageColor`] でページごとに変えられる。
    pub color: Option<crate::Fill>,
}

/// ページのモード。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PageMode {
    /// 版面に流し込む。
    Paged {
        paper: PaperSize,
        lines_per_page: u32,
        /// 天（ページの上端から版面までの距離）。
        head: Sp,
        /// ノド（綴じ側の端から版面までの距離）。
        gutter: Sp,
        /// ページの左右とノンブル。
        pagination: Pagination,
        /// 段組（JLReq §2.2.4）。`lines_per_page` は一段の行数、`PageSpec::chars_per_line` は一段の字詰め。
        columns: Columns,
    },
    /// 行を途切れなく並べる（スクロール表示）。出力はブロックごとの区画（[`crate::Page`]）。改ページ・改段の
    /// 指定は区画を改めるだけ。
    Unpaged,
}

/// 段組の段数と段間（JLReq §2.2.4、§2.4.2）。
///
/// 横組は段を左から右へ、縦組は上から下へ並べる。基本版面の行の方向の大きさは
/// `字詰め × 段数 ＋ 段間 × (段数 − 1)`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Columns {
    /// 段数（0 は 1 と同じ）。
    pub count: u32,
    /// 段間（本文の字の大きさで解決する）。
    pub gap: Length,
    /// 横組で、改ページの前と最後のページの各段の行数をそろえるか（JLReq §4.1.5）。改段（[`crate::PageBreak::Column`]）
    /// のある帯は、これに関わらずそろえない。
    pub balance: bool,
}

impl Default for Columns {
    /// 1 段組。段間は JLReq §2.4.2 の例と同じ本文の字の大きさの 2 倍。
    fn default() -> Columns {
        Columns { count: 1, gap: Length::Zw(Scaled(2 * 65536)), balance: true }
    }
}

/// ページの左右とノンブルの決め方（JLReq §2.6）。
///
/// ページには二つの番号がある。一つは本の中の物理的な位置（紙葉の表を奇数とする通し番号。左右はこれと
/// 綴じ方で決まる）で、もう一つはノンブル（ページに印刷する番号）。ノンブルは物理的な位置とは別に数える
/// （別ノンブル、逆ノンブル、ノンブルを付けないページなどのため）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Pagination {
    pub binding: Binding,
    /// 最初のページの、本の中の物理的な位置（1 は最初の紙葉の表）。奇数なら表（おもて）のページ。
    pub first_page: u32,
    /// ページのノンブル（[`crate::Page::folio`]）の数え方。途中で変えるのは [`crate::Block::Folio`]。
    pub folio: Numbering,
    /// ノンブルを印刷する位置（JLReq §2.6.1）。空なら印刷しない。一つのページに複数置ける（逆ノンブルと通し
    /// ノンブル、隠しノンブルなど。§2.6.3）。これ以外の飾り（柱、罫、画像など）は
    /// [`crate::Engine::layout_with`] の [`crate::Decorate`] で置く。
    pub folio_marks: Vec<FolioMark>,
    /// 行番号（投稿原稿などの、本文の行の外に置く番号）。`None` は置かない。
    pub line_numbers: Option<LineNumbers>,
}

/// 行番号：本文の流れに置いた字の行（段落・見出し・引用・コードの行）を数え、`step` 行ごとに番号を置く。浮動体・
/// 注・表の中・キャプション・空き行・区切りは数えない。横組は段の左（二段以上の組の最後の段は右）に、縦組は段の
/// 上に横書きで、行の中心に番号の中心を合わせて置く。番号は算用数字。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct LineNumbers {
    /// 何行ごとに番号を置くか（1 は全部の行。0 は 1 と同じ）。
    pub step: u32,
    /// ページごとに 1 から数え直すか（`false` は文書の通し）。
    pub per_page: bool,
    /// 字の大きさ（本文の字の大きさに対する比）。
    pub size: Scaled,
    /// 版面（段）との空き。`zw` は本文の字の大きさ。
    pub gap: crate::Length,
}

impl Default for LineNumbers {
    /// 5 行ごと、ページごとに数え直し、字の大きさは 0.7、空きは 1zw。
    fn default() -> LineNumbers {
        LineNumbers { step: 5, per_page: true, size: Scaled(65536 * 7 / 10), gap: crate::Length::Zw(Scaled(65536)) }
    }
}

impl Pagination {
    /// 書字方向に合う既定：縦組は右綴じ、横組は左綴じ。最初のページは 1 ページ目で、ノンブルは 1 から
    /// アラビア数字で数え、印刷しない。
    pub fn for_direction(direction: crate::Direction) -> Pagination {
        let binding = match direction {
            crate::Direction::Tate => Binding::Right,
            crate::Direction::Yoko => Binding::Left,
        };
        Pagination { binding, first_page: 1, folio: Numbering::default(), folio_marks: Vec::new(), line_numbers: None }
    }
}

/// ノンブルの数え方。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Numbering {
    /// 数え始めるページ（文書の最初のページか、[`crate::Block::Folio`] のページ）の番号。
    pub start: u32,
    pub style: FolioStyle,
    pub order: FolioOrder,
}

impl Default for Numbering {
    /// 1 から、アラビア数字で、増える順。
    fn default() -> Numbering {
        Numbering { start: 1, style: FolioStyle::Arabic, order: FolioOrder::Ascending }
    }
}

impl Numbering {
    /// 数え始めてから `index` 番目（0 始まり）のページの番号。減る順で 0 より小さくなるページは `None`（印刷しない）。
    pub fn number(self, index: usize) -> Option<u32> {
        let i = u32::try_from(index).ok()?;
        match self.order {
            FolioOrder::Ascending => self.start.checked_add(i),
            FolioOrder::Descending => self.start.checked_sub(i),
        }
    }
}

/// ノンブルの増え方。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum FolioOrder {
    /// ページを進むごとに 1 増える。
    #[default]
    Ascending,
    /// ページを進むごとに 1 減る（逆ノンブル：本の流れと逆に数える部分。JLReq §2.6.3 の注）。
    Descending,
}

/// 印刷するノンブル一つ（JLReq §2.6.1）。位置は版面からの相対で決める。字は文書のフォントで組む。
///
/// 天・地に置くもの（`*Top`・`*Bottom`）は横組にする。版面と天地方向に `distance` だけ空け、小口側・ノド側
/// のものは、版面の小口側・ノド側の端の延長線から `indent`（入り）だけ内側に先頭（左ページの小口側）または
/// 末尾を揃える。小口の余白に置くもの（`ForeEdgeSide*`）は縦組にする。版面と左右方向に `distance` だけ
/// 空け、版面の天・地の端から `indent` だけ内側に先頭・末尾を揃える。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct FolioMark {
    pub position: FolioPosition,
    /// 字の大きさ（本文の和文の字の大きさに対する比）。
    pub size: Scaled,
    /// 版面との空き。`None` は JLReq の目安：天・地は基本版面の字の大きさの全角、小口の余白は基本版面の行間。
    pub distance: Option<Length>,
    /// 入り（版面の端の延長線からの寄せ）。中央に置くものには効かない。
    pub indent: Length,
    /// 番号の前後に付ける文字列（括弧、章の接頭辞など）。
    pub prefix: String,
    pub suffix: String,
    /// 数え方。`None` はページのノンブル（[`Pagination::folio`]）。逆ノンブルと通しノンブルを両方付けるとき
    /// などに、別の数え方を指定する。
    pub numbering: Option<Numbering>,
}

impl FolioMark {
    /// `position` に、本文と同じ大きさで、ページのノンブルを置く（空きは JLReq の目安、入りなし）。
    pub fn new(position: FolioPosition) -> FolioMark {
        FolioMark {
            position,
            size: Scaled::ONE,
            distance: None,
            indent: Length::default(),
            prefix: String::new(),
            suffix: String::new(),
            numbering: None,
        }
    }
}

/// ノンブルの位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FolioPosition {
    /// 天の小口側（横組）。
    ForeEdgeTop,
    /// 地の小口側（横組）。
    ForeEdgeBottom,
    /// 天の中央（横組）。
    CenterTop,
    /// 地の中央（横組）。
    CenterBottom,
    /// 天のノド側（横組）。
    GutterTop,
    /// 地のノド側（横組。隠しノンブルの位置）。
    GutterBottom,
    /// 小口の余白の天寄り（縦組）。
    ForeEdgeSideTop,
    /// 小口の余白の地寄り（縦組。JLReq §2.6.1 の (e)）。
    ForeEdgeSideBottom,
}

/// 綴じ方。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Binding {
    /// 右綴じ（縦組の本）。表のページは左ページ。
    Right,
    /// 左綴じ（横組の本）。表のページは右ページ。
    Left,
}

/// ノンブルの数字の書き方（JLReq §2.6.2）。
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FolioStyle {
    /// アラビア数字（1, 2, 3）。
    Arabic,
    /// 漢数字の位取り（一、二、…、一〇、一一）。縦に組むノンブル向け。
    Kanji,
    /// ローマ数字の小文字（i, ii, iii）。前付けの別ノンブル向け。
    RomanLower,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct PaperSize {
    pub width: Sp,
    pub height: Sp,
}

/// 行の間隔の指定。行送りと行間のどちらか一方だけを指定する。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineSpacing {
    /// 行送り（隣り合う行の、字の中心線の間の距離）。
    Pitch(Length),
    /// 行間（隣り合う行の、字面の外側の間の距離。行送り＝和文の字の大きさ＋行間）。
    Leading(Length),
}

/// 図版の前後に挟まる本文の行が `lines` 行以下のときの罰（[`Rules::figure_lines`]）。罰は行の費用と同じ尺度。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FigureLines {
    pub lines: u32,
    pub penalty: u32,
}

/// ページ参照・位置に依存する文言の組み直し（[`crate::Engine::layout_with`]）の打ち切り方。組み直しは文書の
/// 設定によらないので、エンジンに持たせる（[`crate::Engine::set_relayout`]）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Relayout {
    /// 組み直す回数の上限（最初の組版を除く）。既定は 3。
    pub passes: u8,
    /// 振動したら打ち切るか：決め直した文言が、前に組んだどれかの組版の文言と同じになったら、組み直さずにその
    /// 組版を返す（文言は定まっていないので診断を足す）。`false` なら上限まで組み直す。既定は `false`。
    pub stop_on_cycle: bool,
}

impl Default for Relayout {
    fn default() -> Relayout {
        Relayout { passes: 3, stop_on_cycle: false }
    }
}

/// 文書全体最適化（[`crate::Mode::Compile`]）の罰。エンジンを作るときに決め（[`crate::Engine::with_penalties`]）、
/// 文書の設定からは変えない。値は行の費用（段落最適化の demerits：調整のない行で 100、悪い行で 1 万程度）と同じ
/// 尺度。既定は [`CompileStyle::Loose`]。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct CompilePenalties {
    /// 段落の最初の行だけが段の末尾に残るとき。
    pub lone_first: u32,
    /// 段落の最終行だけが次の段へ出るとき。
    pub lone_last: u32,
    /// 段を移るときに残した空き行一行（改ページの指定による空きと、最後のページには課さない）。
    pub empty_line: u32,
    /// 天地の浮動体を、参照の位置の見開きより一つ後ろの見開きに置くごと。
    pub float_away: u32,
    /// 段落の変種の制限：段落の行数を、段落最適化の行数から何行まで増やし・減らしてよいか（TeX の looseness に
    /// 当たる。回り込む浮動体に行長を削られた行の数だけ広げる）。大きいほど調べる組み方が増え、時間がかかる。
    pub looseness: u8,
    /// 参照の費用（[`crate::Reference`]）で、同時にぶら下がってよい参照の数（研究の宣言 D2 の `k`）。
    pub dangling: u8,
}

impl Default for CompilePenalties {
    fn default() -> CompilePenalties {
        CompileStyle::Loose.penalties()
    }
}

/// 文書全体最適化の罰の既定の組み合わせ。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompileStyle {
    /// 孤立行を避ける：孤立行の罰 3250、空き行の罰 3000、浮動体を次の見開きへ送る罰 5000、段落の行数の増減 2 行まで（孤立行一つより、空き行一つを残す方を選ぶ）。短い最終行が
    /// 出ないよう、段落末尾処理を [`CompileStyle::widow`]（4 字）にして使う。
    Strict,
    /// 孤立行を避けない：孤立行の罰 0、空き行の罰 150、浮動体を次の見開きへ送る罰 5000、段落の行数の増減 1 行まで。段落を一行増やすと行の費用が 100 以上増えるので、空き行を
    /// 埋めるための組み直しはほとんど起きず、改行は段落最適化とほぼ同じになる。段落末尾処理は 0。
    Loose,
}

impl CompileStyle {
    pub fn penalties(self) -> CompilePenalties {
        match self {
            CompileStyle::Strict => CompilePenalties {
                lone_first: 3250,
                lone_last: 3250,
                empty_line: 3000,
                float_away: 5000,
                looseness: 2,
                dangling: 2,
            },
            CompileStyle::Loose => CompilePenalties {
                lone_first: 0,
                lone_last: 0,
                empty_line: 150,
                float_away: 5000,
                looseness: 1,
                dangling: 2,
            },
        }
    }

    /// この組み合わせで使う、段落末尾処理の字数（[`Rules::widow`] の値）。
    pub fn widow(self) -> u32 {
        match self {
            CompileStyle::Strict => 4,
            CompileStyle::Loose => 0,
        }
    }
}
