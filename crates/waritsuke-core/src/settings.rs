//! 文書の設定（版面、字の大きさ、フォント）。
//!
//! 利用者が自由に組み立てるデータなのでフィールドを公開する。値の検査（版面がページに収まるか など）は
//! 組版の初めに行い、誤りは診断で返す。

use crate::doc::RubyPosition;
use crate::font::FontData;
use crate::jlreq::{KinsokuLevel, Reduction};
use crate::length::{Length, Scaled, Sp};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// 文書の言語。PDF の文書の言語（`/Lang`）だけに使い、組版の規則は変えない。
    pub lang: Lang,
    pub direction: Direction,
    pub fonts: FontSet,
    /// 欧文の字の大きさ。
    pub font_size: Sp,
    /// 和文の字の大きさの、欧文に対する比。
    pub ja_font_scale: Scaled,
    pub page: PageSpec,
    pub rules: Rules,
}

/// 組版の規則の選択（docs/jlreq-rules.md §6）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rules {
    pub kinsoku: KinsokuLevel,
    /// 段落の先頭行の字下げ。
    pub indent: Length,
    /// 行の調整で詰める処理の方法（附属書 D の表3〜5）。
    pub reduction: Reduction,
    /// ぶら下げ組（JLReq §2.5.1）。句点・読点が行頭に来るとき、前の行の末尾の版面の外に出す。既定は使わない。
    pub hanging: bool,
    pub ruby: RubyRules,
    /// 縦中横の中身が一字分より広いときの扱い。
    pub tatechuyoko: TcyFit,
    /// 段落末尾処理（JLReq §3.5.4）：段落の最終行の字数の下限（和文の字の大きさの何字分か）。最終行が
    /// これより短くなる改行を避ける。0 なら処理しない（既定。JLReq は、最終行が一字だけになるのを許容する
    /// 例が多いとする）。
    pub widow: u32,
    /// 欧文の語をハイフネーションする（英語の Liang のパターン）。
    pub hyphenate: bool,
}

/// 縦中横の中身が一字分（和文の全角）より広いときの扱い。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum TcyFit {
    /// 中身を横に縮めて一字分に収める。
    #[default]
    Compress,
    /// 縮めない。字の箱は一字分のままで、中身は前後の行に重なって描かれる（行の配置は変えない）。
    Overflow,
}

/// ルビの組み方の選択（docs/jlreq-rules.md §6 の O-4〜O-6）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RubyRules {
    /// モノルビ・熟語ルビの既定の位置（O-4）。個々のルビの [`Ruby::position`](crate::Ruby::position) が優先する。
    pub position: RubyPosition,
    /// 片仮名（小書きの片仮名を含む）にルビを掛けるか（O-5）。JLReq の原則は掛ける。JIS X 4051 は片仮名を
    /// 漢字と同じに扱い、掛けない。
    pub overhang_katakana: bool,
    /// 熟語ルビの組み方（O-6）。
    pub jukugo: JukugoMethod,
}

impl Default for RubyRules {
    fn default() -> RubyRules {
        RubyRules { position: RubyPosition::Naka, overhang_katakana: true, jukugo: JukugoMethod::default() }
    }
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
            hanging: false,
            ruby: RubyRules::default(),
            tatechuyoko: TcyFit::default(),
            widow: 0,
            hyphenate: true,
        }
    }
}

impl Settings {
    /// 和文の字の大きさ（`font_size × ja_font_scale`）。`zw`・`zh` の基準。
    ///
    /// 参照のみの値なので、フィールドに持たずに毎回ここで求める。
    pub fn ja_font_size(&self) -> Sp {
        self.font_size.scale(self.ja_font_scale)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    Ja,
    En,
}

/// 書字方向。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// 縦組。行は右から左へ、ページは右綴じ。
    Tate,
    /// 横組。行は上から下へ、ページは左綴じ。
    Yoko,
}

/// 和文と欧文のフォント。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontSet {
    pub ja: FontData,
    pub latin: FontData,
}

/// 版面。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageSpec {
    pub mode: PageMode,
    /// 字詰め（和文の字の大きさの何字分か）。行長はこれから決まる。
    pub chars_per_line: u32,
    pub line_spacing: LineSpacing,
}

/// ページのモード。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageMode {
    /// 版面に流し込む。
    Paged {
        paper: PaperSize,
        lines_per_page: u32,
        /// 天（ページの上端から版面までの距離）。
        head: Sp,
        /// ノド（綴じ側の端から版面までの距離）。
        gutter: Sp,
    },
    /// 行を途切れなく並べる（スクロール表示）。
    Unpaged,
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
