//! JLReq の文字クラスと、附属書の表（空き量・分割の可否・詰める処理・空ける処理）。
//!
//! 表のデータは `data/jlreq/*.tsv`（附属書の PDF から抽出したもの）を正とし、ここではそれを読んで引く関数を
//! 持つ。セルの「注 n）」は、注記の本文（docs/jlreq-rules.md）に従ってこのファイルで解釈する。
//! 量の単位は、字の大きさの 1/8（eighths）。

use std::sync::LazyLock;

/// 文字クラス（cl-01〜cl-30）。値はクラスの番号。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Class(u8);

// 名前の一覧として、まだ使わないクラスの定数も持つ。
#[allow(dead_code)]
impl Class {
    pub const OPENING: Class = Class(1);
    pub const CLOSING: Class = Class(2);
    pub const HYPHEN: Class = Class(3);
    pub const DIVIDING: Class = Class(4);
    pub const MIDDLE_DOT: Class = Class(5);
    pub const FULL_STOP: Class = Class(6);
    pub const COMMA: Class = Class(7);
    pub const INSEPARABLE: Class = Class(8);
    pub const ITERATION: Class = Class(9);
    pub const PROLONGED: Class = Class(10);
    pub const SMALL_KANA: Class = Class(11);
    pub const IDEOGRAPHIC_SPACE: Class = Class(14);
    pub const HIRAGANA: Class = Class(15);
    pub const KATAKANA: Class = Class(16);
    pub const MATH_SYMBOL: Class = Class(17);
    pub const MATH_OPERATOR: Class = Class(18);
    pub const IDEOGRAPHIC: Class = Class(19);
    /// 合印中の文字（注の番号）。
    pub const REFERENCE_MARK: Class = Class(20);
    /// 親文字群中の文字（添え字付き）。
    pub const SCRIPTED: Class = Class(21);
    pub const RUBY_BASE: Class = Class(22);
    pub const JUKUGO_RUBY_BASE: Class = Class(23);
    pub const GROUPED_NUMERAL: Class = Class(24);
    /// 単位記号中の文字（[`crate::TextRole::Unit`]）。
    pub const UNIT: Class = Class(25);
    pub const WESTERN_SPACE: Class = Class(26);
    pub const WESTERN: Class = Class(27);
    pub const WARICHU_OPENING: Class = Class(28);
    pub const WARICHU_CLOSING: Class = Class(29);
    pub const TATECHUYOKO: Class = Class(30);
    /// 量記号（[`crate::TextRole::Quantity`]。JLReq のクラスではない）：表は欧文用文字（cl-27）として引き、
    /// 附属書 C.2 の注 11・附属書 E.2 の注 10 で欧文用文字と分ける。
    pub const QUANTITY: Class = Class(31);

    /// 附属書 B〜E の表の行・列として使うクラス。cl-17・cl-18 は表にないので cl-19 として引く
    /// （JLReq §3.7.4 は全角で扱うとする。v0.1.0 の簡略化）。
    fn table_index(self) -> usize {
        match self.0 {
            17 | 18 => 19,
            31 => 27,
            n => n as usize,
        }
    }

    /// 半角の字形として扱い、字の外側に空きを足すクラス（JLReq §2.5.3）。全角の字形の中の墨の位置
    /// （字送りの方向の、全角の枠の始まりからの距離。単位は 1/8 字）を返す。
    pub fn half_width_ink_offset(self) -> Option<u8> {
        match self.0 {
            1 => Some(4),         // 始め括弧：墨は後ろ半分
            2 | 6 | 7 => Some(0), // 終わり括弧・句点・読点：墨は前半分
            5 => Some(2),         // 中点類：墨は中央
            _ => None,
        }
    }

    /// 句読点・括弧類などの約物（cl-01〜cl-08）と和字間隔（cl-14）。圏点を付けない（JLReq §3.3.9 の慣行）。
    pub fn is_punctuation_or_space(self) -> bool {
        matches!(self.0, 1..=8 | 14)
    }

    /// 欧文の字のクラス（欧文のフォントで組み、縦組では 90° 回転する）。
    pub fn is_western(self) -> bool {
        matches!(self.0, 24..=27 | 31)
    }

    /// 欧文用文字（cl-27。量記号を含む）。
    pub fn is_latin_letter(self) -> bool {
        matches!(self.0, 27 | 31)
    }
}

/// 禁則の段階（JLReq 附属書 C.3）。既定は 3（JLReq の既定）。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum KinsokuLevel {
    /// 新聞など。
    Level1,
    /// 雑誌など。
    Level2,
    /// 一般の書籍（JLReq の既定）。々・ー・小書きの仮名の前後での分割を許す。
    #[default]
    Level3,
    /// 一般の書籍（表2 のとおり）。
    Level4,
}

/// 行の調整で詰める処理の方法（附属書 D）。既定は JLReq の方法（表3）。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Reduction {
    /// JLReq の方法（表3）。
    #[default]
    Jlreq,
    /// JIS X 4051 の規定に従った方法（表4）。行末の終わり括弧類・読点類・中点類の後ろはベタ。
    Jis,
    /// 書籍などで行われている方法（表5）。
    Books,
}

/// 字のクラスを決める（docs/jlreq-rules.md R-1.6 の手順のうち、字だけで決まる部分）。
///
/// 文脈で決まるクラス（ルビの親文字、連数字）は呼び出し側が決める。禁則の段階で扱いの変わる字
/// （々・ー・小書きの仮名）は、ここでは元のクラスを返し、[`relax`] で読み替える。
pub(crate) fn classify(c: char) -> Class {
    let u = c as u32;
    if c == ' ' {
        return Class::WESTERN_SPACE;
    }
    if c.is_ascii_digit() {
        return Class::GROUPED_NUMERAL;
    }
    if let Some(&class) = TABLES.proportional_of.get(&u) {
        return class;
    }
    if (0x21..=0x7E).contains(&u) || (0xA0..=0x24F).contains(&u) {
        return Class::WESTERN;
    }
    // 全角の互換文字は、対応する ASCII の字が cl-01〜cl-19 に挙がっていればそのクラス。
    let key = match u {
        0xFF01..=0xFF5E => u - 0xFEE0,
        0xFFE0 => 0xA2,
        0xFFE1 => 0xA3,
        0xFFE5 => 0xA5,
        _ => u,
    };
    TABLES.class_of.get(&key).copied().unwrap_or(Class::IDEOGRAPHIC)
}

/// 禁則の段階による読み替え（附属書 C.2）。段階 3 以下では 々 を cl-19、ー を cl-16、小書きの仮名を
/// cl-15・cl-16 として扱う。段階 1・2 の追加の許容（cl-03 など）は v0.1.0 では扱わない。
pub(crate) fn relax(c: char, class: Class, level: KinsokuLevel) -> Class {
    if level == KinsokuLevel::Level4 {
        return class;
    }
    match class {
        Class::ITERATION if c == '々' => Class::IDEOGRAPHIC,
        Class::PROLONGED => Class::KATAKANA,
        Class::SMALL_KANA if ('\u{3041}'..='\u{309F}').contains(&c) => Class::HIRAGANA,
        Class::SMALL_KANA => Class::KATAKANA,
        c => c,
    }
}

/// 字の前後の位置。行頭・行末と、字のクラス。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Side {
    /// 行頭（行の始まりの前）。
    Head,
    /// 行末（行の終わりの後ろ）。
    End,
    Char(Class),
}

impl Side {
    fn index(self) -> usize {
        match self {
            Side::Head | Side::End => 0,
            Side::Char(c) => c.table_index(),
        }
    }
}

/// 空きの基準（前の字の大きさか、後ろの字の大きさか）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Basis {
    Before,
    After,
}

/// 二つの字の間の空きの一つの成分と、行の調整での扱い。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Space {
    /// 原則の空き（1/8 字）。
    pub amount: u8,
    pub basis: Basis,
    /// 詰める処理：（最小の空き、段階、段階的でなく 0 か元の量かのどちらか）。`None` は詰めない。
    pub shrink: Option<Shrink>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Shrink {
    pub min: u8,
    /// 優先順位の段階（2〜6。第 1 段階は欧文間隔で、表の外で扱う）。
    pub stage: u8,
    /// `1/2=0` のように、中間の量を取らないもの。
    pub discrete: bool,
}

/// 空ける処理（附属書 E 表6）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Stretch {
    /// 空けてよい最大の空き（1/8 字）。`None` は限度なし（段階 4）。
    pub max: Option<u8>,
    pub stage: u8,
}

/// `a` の後ろに `b` を置くときの空き（表1）と詰める処理（`method` の表）。`None` はその並びが起きない（×）。
///
/// `a` が `Side::Head` なら `b` を行頭に置くときの前の空き、`b` が `Side::End` なら `a` を行末に置くときの
/// 後ろの空き。等号類・演算記号（cl-17・cl-18）は JLReq §3.7.4 に従う（表にないので、ここで決める）。
pub(crate) fn spacing(a: Side, b: Side, method: Reduction) -> Option<Vec<Space>> {
    if let Some(spaces) = math_spacing(a, b) {
        return Some(spaces);
    }
    let t = &*TABLES;
    let (i, j) = (a.index(), b.index());
    let cell = t.spacing[i][j].as_str();
    let (red, stage) = match method {
        Reduction::Jlreq => (t.reduce[i][j].as_str(), t.reduce_stage[i][j]),
        Reduction::Jis => (t.reduce_jis[i][j].as_str(), t.reduce_jis_stage[i][j]),
        Reduction::Books => (t.reduce_books[i][j].as_str(), t.reduce_books_stage[i][j]),
    };
    if cell == "×" {
        return None;
    }
    let one = |amount, basis| Space { amount, basis, shrink: parse_shrink(red, stage) };
    let at = |stage| Some(Shrink { min: 0, stage, discrete: false });
    let quarter = |basis, shrink| Space { amount: 2, basis, shrink };
    let half = |basis, shrink| Space { amount: 4, basis, shrink };
    let spaces = match (note_number(cell), method) {
        (None, _) => match parse_space(cell) {
            Some((amount, basis)) => vec![one(amount, basis)],
            None => vec![],
        },
        // 注2・注6：行末の終わり括弧・句点・読点の後ろ。JLReq・書籍は二分（段階 2 でベタにしてよい）。
        // JIS X 4051 は終わり括弧・読点の後ろをベタ、句点の後ろを二分（詰めない）とする。
        (Some(2 | 6), Reduction::Jis) => {
            if a == Side::Char(Class::FULL_STOP) {
                vec![half(Basis::Before, None)]
            } else {
                vec![]
            }
        }
        (Some(2 | 6), _) => vec![one(4, Basis::Before)],
        // 注4：行末の中点類の後ろ。JLReq は四分（段階 3 で、前の四分と一緒にベタにしてよい。前の四分は
        // `line_end_middle_dot` で扱う）。書籍は四分（詰めない）。JIS X 4051 はベタ。
        (Some(4), Reduction::Jlreq) => vec![quarter(Basis::Before, Some(Shrink { min: 0, stage: 3, discrete: true }))],
        (Some(4), Reduction::Books) => vec![quarter(Basis::Before, None)],
        (Some(4), Reduction::Jis) => vec![],
        // 注3：中点類と中点類の間は、前の四分＋後ろの四分。JLReq は段階 4、JIS は段階 2 でベタまで。書籍は詰めない。
        (Some(3), m) => {
            let s = match m {
                Reduction::Jlreq => at(4),
                Reduction::Jis => at(2),
                Reduction::Books => None,
            };
            vec![quarter(Basis::Before, s), quarter(Basis::After, s)]
        }
        // 注5：句点類・読点類の後ろに中点類。前の二分＋後ろの四分。
        // JLReq：中点の四分は段階 4 でベタまで、読点の二分は段階 5 でベタまで、句点の二分は詰めない。
        // JIS：読点は終わり括弧類に含めるので、読点の後ろは中点の四分だけ（段階 2）。句点は二分（詰めない）＋四分（段階 2）。
        // 書籍：読点の二分は段階 3 で四分まで。中点の四分は詰めない。
        (Some(5), m) => {
            let comma = a == Side::Char(Class::COMMA);
            match m {
                Reduction::Jlreq => {
                    vec![half(Basis::Before, if comma { at(5) } else { None }), quarter(Basis::After, at(4))]
                }
                Reduction::Jis if comma => vec![quarter(Basis::After, at(2))],
                Reduction::Jis => vec![half(Basis::Before, None), quarter(Basis::After, at(2))],
                Reduction::Books => {
                    let first = comma.then_some(Shrink { min: 2, stage: 3, discrete: false });
                    vec![half(Basis::Before, first), quarter(Basis::After, None)]
                }
            }
        }
        // 注12：単位記号中の文字の後ろの中点類は、後ろの四分。
        (Some(12), _) => vec![quarter(Basis::After, parse_shrink("1/4-0", stage.max(4)))],
        // 注13：行頭・行末の欧文間隔は 0。
        // 注14〜16：々・ー・小書きの仮名を行頭に置くこと（禁則の段階で読み替えてから引く）。
        // 注17：行頭の始め括弧の前はベタ。
        // 注1・7・8・9・10・11：ルビの掛けやルビの親文字の間の扱い。空きはベタ（掛けはルビの側で扱う）。
        (Some(_), _) => vec![],
    };
    Some(spaces)
}

/// 行末に中点類を置くとき、その前の四分を、後ろの四分と一緒に段階 3 でベタにしてよい（JLReq の方法の
/// 第 3 段階）。`spaces` は中点類の前の字間（行の途中のときの空き）。中点類の前の四分（後ろの字の基準）の
/// 詰め方を段階 3 の「ベタか元のままか」に変えたものを返す。JLReq 以外の方法では変えない。
pub(crate) fn line_end_middle_dot(spaces: &[Space], method: Reduction) -> Vec<Space> {
    let mut out = spaces.to_vec();
    if method == Reduction::Jlreq {
        for s in out.iter_mut().filter(|s| s.basis == Basis::After && s.amount == 2) {
            s.shrink = Some(Shrink { min: 0, stage: 3, discrete: true });
        }
    }
    out
}

/// 等号類・演算記号（cl-17・cl-18）の空き（JLReq §3.7.4、行の途中の式）。全角の字として、前後の連数字・
/// 欧文・添え字付きの親文字・漢字・仮名・ほかの等号類・演算記号とはベタ。それ以外（約物など）は漢字と同じに
/// 表を引く（`None` を返す）。演算記号の前の四分（「これは−5」）は呼び出し側が足す。
fn math_spacing(a: Side, b: Side) -> Option<Vec<Space>> {
    let math = |s: Side| matches!(s, Side::Char(c) if c == Class::MATH_SYMBOL || c == Class::MATH_OPERATOR);
    let plain = |s: Side| matches!(s, Side::Char(c) if matches!(c.0, 15 | 16 | 17 | 18 | 19 | 21 | 24 | 25 | 27 | 31));
    ((math(a) && plain(b)) || (plain(a) && math(b))).then(Vec::new)
}

/// `a` と `b` の間（行の途中）を空ける処理（表6）。`None` は空けない。
///
/// `same_group` は、二つの字が同じ親文字群（ルビ）・同じ種類の分離禁止文字の並び などのとき。
pub(crate) fn stretch(a: Class, b: Class, same_group: bool) -> Option<Stretch> {
    // 等号類・演算記号と、連数字・欧文の間：分離禁止ではないので、段階 3 で四分まで（漢字と同じ扱い）。
    let math = |c: Class| c == Class::MATH_SYMBOL || c == Class::MATH_OPERATOR;
    if (math(a) || math(b)) && [a, b].iter().all(|c| matches!(c.0, 17 | 18 | 21 | 24 | 25 | 27 | 31)) {
        return Some(Stretch { max: Some(2), stage: 3 });
    }
    let t = &*TABLES;
    let (i, j) = (a.table_index(), b.table_index());
    let cell = t.expand[i][j].as_str();
    let stage = t.expand_stage[i][j];
    // 注10：量記号の後ろの後置省略記号の前は空けない。
    if a == Class::QUANTITY && note_number(cell) == Some(10) {
        return None;
    }
    if note_number(cell).is_some() {
        // 注4・5・6(10)・7・12：別の群なら段階 3 で四分まで、同じ群なら空けない。
        // 注8・9・10(cl-27→cl-13)・11：空けない、または段階 3（量記号・数字の後ろは空けない）。
        // v0.1.0 では、群が別なら段階 3 で四分まで、それ以外は空けない。
        return (!same_group && stage != 0).then_some(Stretch { max: Some(2), stage: 3 });
    }
    match (cell, stage) {
        (_, 0) => None,
        ("1/4-1/2", s) => Some(Stretch { max: Some(4), stage: s }),
        ("1/4", s) => Some(Stretch { max: Some(2), stage: s }),
        ("", s) => Some(Stretch { max: None, stage: s }),
        (other, _) => panic!("表6 の知らない値：{other}"),
    }
}

/// 字間の片側の字。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Char {
    pub c: char,
    pub class: Class,
}

/// `a` と `b` の間で改行してよいか（表2 と、禁則の段階による許容。附属書 C.2・C.3）。
///
/// 禁則の段階 3 以下の、々・ー・小書きの仮名の読み替え（[`relax`]）は、クラスを決めるときに済ませておく。
pub(crate) fn can_break(a: Char, b: Char, level: KinsokuLevel) -> bool {
    // どの段階でも、始め括弧の後ろ、終わり括弧・句点・読点の前では分割しない。
    if matches!(a.class.0, 1 | 28) || matches!(b.class.0, 2 | 6 | 7 | 29) {
        return false;
    }
    // 欧文用の括弧と約物（cl-27 として組むもの）も同じ：JLReq は `(`・`)` を cl-01・cl-02 にも挙げる。和字と欧文の
    // 間は表2 で分割できるので、ここで止める（`す)` の間や `(す` の間で改行しない）。
    if matches!(a.c, '(' | '[' | '{') || matches!(b.c, ')' | ']' | '}' | ',' | '.' | ';' | ':' | '!' | '?') {
        return false;
    }
    // 同じ種類の分離禁止文字の並び（——、……、‥‥、〳〵、〴〵）。
    if a.class == Class::INSEPARABLE && b.class == Class::INSEPARABLE {
        let same = a.c == b.c && a.c != '〳' && a.c != '〴' || matches!((a.c, b.c), ('〳' | '〴', '〵'));
        return !same || level == KinsokuLevel::Level1 || level == KinsokuLevel::Level2 && matches!(a.c, '…' | '‥');
    }
    table_break(a.class, b.class) || allowed_by_level(a, level) || allowed_by_level(b, level)
}

/// 数字・量記号（欧文用文字）と単位記号の間か（[`crate::Rules::break_before_unit`]）。
pub(crate) fn before_unit(a: Class, b: Class) -> bool {
    b == Class::UNIT && matches!(a.0, 24 | 27 | 31)
}

/// 禁則の段階 1・2 で、表2 で禁止でも前後での分割を許す字（附属書 C.3）。
pub(crate) fn allowed_by_level(x: Char, level: KinsokuLevel) -> bool {
    match level {
        KinsokuLevel::Level1 => matches!(x.class.0, 3 | 4 | 5 | 9 | 10 | 11 | 12 | 13),
        KinsokuLevel::Level2 => {
            x.class == Class::HYPHEN || matches!(x.c, '・' | '々' | '%' | '％') || matches!(x.class.0, 10 | 11)
        }
        KinsokuLevel::Level3 | KinsokuLevel::Level4 => false,
    }
}

/// 表2 だけによる分割の可否。
fn table_break(a: Class, b: Class) -> bool {
    let cell = TABLES.linebreak[a.table_index()][b.table_index()].as_str();
    // 注11：欧文用文字と後置省略記号の間は分割可、量記号の後ろは分割不可（数字の後ろは注9）。
    if note_number(cell) == Some(11) {
        return a != Class::QUANTITY;
    }
    // 注6〜8（同じ親文字群）・注13（同じ縦中横）は、群の判定とともに呼び出し側が扱う。ここでは別の群として
    // 分割可にする。注5（分離禁止文字）は `can_break` で扱う。
    // 注9（連数字と後置省略記号）・注12（欧文と欧文）は分割不可。
    // 注4（区切り約物と和字間隔）・注10（連数字と欧文）は分割可。
    match cell {
        "" => true,
        "not" | "×" => false,
        c => !matches!(note_number(c), Some(9 | 11 | 12)),
    }
}

fn note_number(cell: &str) -> Option<u8> {
    let rest = cell.strip_prefix("注 ")?;
    rest.trim_end_matches('）').parse().ok()
}

/// `1/2 be` などを（量、基準）にする。`hang` の印は無視する（ルビの側で扱う）。
fn parse_space(cell: &str) -> Option<(u8, Basis)> {
    let mut it = cell.split_whitespace();
    let amount = match it.next()? {
        "1/2" => 4,
        "1/4" => 2,
        "ruby" => return None,
        other => panic!("表1 の知らない値：{other}"),
    };
    let basis = match it.next() {
        Some("be") => Basis::Before,
        Some("af") => Basis::After,
        other => panic!("表1 の知らない基準：{other:?}"),
    };
    Some((amount, basis))
}

fn parse_shrink(cell: &str, stage: u8) -> Option<Shrink> {
    let (min, discrete) = match cell {
        "1/2-0" | "1/4-0" => (0, false),
        "1/2=0" => (0, true),
        "1/4-1/8" => (1, false),
        "1/2-1/4" => (2, false),
        _ => return None,
    };
    (stage != 0).then_some(Shrink { min, stage, discrete })
}

/// 表のデータ。添字はクラスの番号（0 は行頭・行末）。
struct Tables {
    class_of: std::collections::HashMap<u32, Class>,
    /// プロポーショナルの字形で cl-01〜cl-19 に挙がる字（[`classify`] は欧文用文字より先に引く）。
    proportional_of: std::collections::HashMap<u32, Class>,
    spacing: Grid<String>,
    linebreak: Grid<String>,
    reduce: Grid<String>,
    reduce_stage: Grid<u8>,
    reduce_jis: Grid<String>,
    reduce_jis_stage: Grid<u8>,
    reduce_books: Grid<String>,
    reduce_books_stage: Grid<u8>,
    expand: Grid<String>,
    expand_stage: Grid<u8>,
}

type Grid<T> = Vec<Vec<T>>;

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let mut class_of = std::collections::HashMap::new();
    let mut proportional_of = std::collections::HashMap::new();
    for line in data_lines(include_str!("../data/jlreq/classes.tsv")) {
        let mut f = line.split('\t');
        let class = parse_class(f.next().expect("クラス"));
        let code: Vec<u32> =
            f.next().expect("符号位置").split(' ').map(|h| u32::from_str_radix(h, 16).expect("16 進")).collect();
        // 一字のものだけを引く（結合文字の列は、先頭の字のクラスに従う）。cl-01〜cl-19 だけを字から引く
        // （cl-20 以降は文脈で決まるか、ASCII の字形違い）。ASCII の符号位置は全角の互換文字を表す
        // （`classify` が全角の互換文字を ASCII に読み替えて引く）。最初に現れたクラスを使う。
        if code.len() == 1 && class.0 <= 19 {
            class_of.entry(code[0]).or_insert(class);
            // プロポーショナルの字形のまま cl-01〜cl-19 に挙がる字（° は cl-13）は、欧文用文字より先に引く。
            if f.next().is_some_and(|note| note.contains("プロポーショナル")) {
                proportional_of.entry(code[0]).or_insert(class);
            }
        }
    }
    let (spacing, _) = grid(include_str!("../data/jlreq/spacing.tsv"));
    let (linebreak, _) = grid(include_str!("../data/jlreq/linebreak.tsv"));
    let (reduce, reduce_stage) = grid(include_str!("../data/jlreq/reduce-jlreq.tsv"));
    let (reduce_jis, reduce_jis_stage) = grid(include_str!("../data/jlreq/reduce-jis.tsv"));
    let (reduce_books, reduce_books_stage) = grid(include_str!("../data/jlreq/reduce-books.tsv"));
    let (expand, expand_stage) = grid(include_str!("../data/jlreq/expand.tsv"));
    Tables {
        class_of,
        proportional_of,
        spacing,
        linebreak,
        reduce,
        reduce_stage,
        reduce_jis,
        reduce_jis_stage,
        reduce_books,
        reduce_books_stage,
        expand,
        expand_stage,
    }
});

fn data_lines(src: &str) -> impl Iterator<Item = &str> {
    src.lines().filter(|l| !l.starts_with('#') && !l.is_empty())
}

fn parse_class(s: &str) -> Class {
    match s {
        "head" | "end" => Class(0),
        s => Class(s.strip_prefix("cl-").and_then(|n| n.parse().ok()).expect("cl-NN")),
    }
}

fn grid(src: &str) -> (Grid<String>, Grid<u8>) {
    let mut values = vec![vec![String::new(); 31]; 31];
    let mut stages = vec![vec![0u8; 31]; 31];
    for line in data_lines(src) {
        let mut f = line.split('\t');
        let (a, b) = (parse_class(f.next().expect("行")), parse_class(f.next().expect("列")));
        values[a.0 as usize][b.0 as usize] = f.next().unwrap_or("").to_owned();
        stages[a.0 as usize][b.0 as usize] = f.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    }
    (values, stages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes() {
        assert_eq!(classify('「'), Class::OPENING);
        assert_eq!(classify('（'), Class::OPENING); // 全角の互換文字
        assert_eq!(classify('」'), Class::CLOSING);
        assert_eq!(classify('、'), Class::COMMA);
        assert_eq!(classify('。'), Class::FULL_STOP);
        assert_eq!(classify('・'), Class::MIDDLE_DOT);
        assert_eq!(classify('！'), Class::DIVIDING);
        assert_eq!(classify('…'), Class::INSEPARABLE);
        assert_eq!(classify('あ'), Class::HIRAGANA);
        assert_eq!(classify('ア'), Class::KATAKANA);
        assert_eq!(classify('ー'), Class::PROLONGED);
        assert_eq!(classify('っ'), Class::SMALL_KANA);
        assert_eq!(classify('漢'), Class::IDEOGRAPHIC);
        assert_eq!(classify('Ａ'), Class::IDEOGRAPHIC); // 全角の英字は cl-19
        assert_eq!(classify('＝'), Class::MATH_SYMBOL);
        assert_eq!(classify('A'), Class::WESTERN);
        assert_eq!(classify('1'), Class::GROUPED_NUMERAL);
        assert_eq!(classify(' '), Class::WESTERN_SPACE);
        // ° はプロポーショナルの字形のまま cl-13（附属書 A）。
        assert_eq!(classify('°'), Class(13));
        assert_eq!(classify('±'), Class::WESTERN);
        assert_eq!(classify('\u{3000}'), Class::IDEOGRAPHIC_SPACE);
        assert_eq!(classify('한'), Class::IDEOGRAPHIC);
    }

    #[test]
    fn relaxing() {
        assert_eq!(relax('々', Class::ITERATION, KinsokuLevel::Level3), Class::IDEOGRAPHIC);
        assert_eq!(relax('ゝ', Class::ITERATION, KinsokuLevel::Level3), Class::ITERATION);
        assert_eq!(relax('ー', Class::PROLONGED, KinsokuLevel::Level3), Class::KATAKANA);
        assert_eq!(relax('っ', Class::SMALL_KANA, KinsokuLevel::Level3), Class::HIRAGANA);
        assert_eq!(relax('ッ', Class::SMALL_KANA, KinsokuLevel::Level3), Class::KATAKANA);
        assert_eq!(relax('っ', Class::SMALL_KANA, KinsokuLevel::Level4), Class::SMALL_KANA);
    }

    /// 表1・表3 の抜き取り（PDF の画像と照合したもの）。
    #[test]
    fn spacing_samples() {
        let c = Side::Char;
        // 読点の後ろの平仮名：前の字の二分、段階 5 でベタまで。
        assert_eq!(
            spacing(c(Class::COMMA), c(Class::HIRAGANA), Reduction::Jlreq),
            Some(vec![Space {
                amount: 4,
                basis: Basis::Before,
                shrink: Some(Shrink { min: 0, stage: 5, discrete: false })
            }])
        );
        // 平仮名の後ろの始め括弧：後ろの字の二分。
        assert_eq!(spacing(c(Class::HIRAGANA), c(Class::OPENING), Reduction::Jlreq).unwrap()[0].amount, 4);
        // 行末の句点：二分、段階 2 で 0 か二分か。
        assert_eq!(
            spacing(c(Class::FULL_STOP), Side::End, Reduction::Jlreq),
            Some(vec![Space {
                amount: 4,
                basis: Basis::Before,
                shrink: Some(Shrink { min: 0, stage: 2, discrete: true })
            }])
        );
        // 行頭の始め括弧の前はベタ。
        assert_eq!(spacing(Side::Head, c(Class::OPENING), Reduction::Jlreq), Some(vec![]));
        // 行頭の読点は禁則。
        assert_eq!(spacing(Side::Head, c(Class::COMMA), Reduction::Jlreq), None);
        // 平仮名と欧文：後ろの四分、段階 6 で八分まで。
        assert_eq!(
            spacing(c(Class::HIRAGANA), c(Class::WESTERN), Reduction::Jlreq),
            Some(vec![Space {
                amount: 2,
                basis: Basis::Before,
                shrink: Some(Shrink { min: 1, stage: 6, discrete: false })
            }])
        );
        // 漢字と漢字はベタ。
        assert_eq!(spacing(c(Class::IDEOGRAPHIC), c(Class::IDEOGRAPHIC), Reduction::Jlreq), Some(vec![]));
    }

    /// 方法ごとの、行末の空き（附属書 D の表3〜5 と注記）。
    #[test]
    fn reduction_methods() {
        let c = Side::Char;
        let end = |cl, m| spacing(c(cl), Side::End, m).unwrap();
        // 行末の読点：JLReq・書籍は二分（段階 2 でベタか二分か）、JIS はベタ。
        assert_eq!(end(Class::COMMA, Reduction::Jlreq)[0].shrink, Some(Shrink { min: 0, stage: 2, discrete: true }));
        assert_eq!(end(Class::COMMA, Reduction::Books)[0].shrink, Some(Shrink { min: 0, stage: 2, discrete: true }));
        assert_eq!(end(Class::COMMA, Reduction::Jis), vec![]);
        // 行末の句点：JIS は二分で詰めない。
        assert_eq!(
            end(Class::FULL_STOP, Reduction::Jis),
            vec![Space { amount: 4, basis: Basis::Before, shrink: None }]
        );
        // 行中の読点の後ろ：JLReq は段階 5 でベタまで、JIS は段階 3、書籍は段階 3 で四分まで。
        let mid = |m| spacing(c(Class::COMMA), c(Class::HIRAGANA), m).unwrap()[0].shrink;
        assert_eq!(mid(Reduction::Jlreq), Some(Shrink { min: 0, stage: 5, discrete: false }));
        assert_eq!(mid(Reduction::Jis), Some(Shrink { min: 0, stage: 3, discrete: false }));
        assert_eq!(mid(Reduction::Books), Some(Shrink { min: 2, stage: 3, discrete: false }));
    }

    /// 単位記号と量記号（附属書 A の cl-25、附属書 C.2 の注 11、附属書 E.2 の注 10）。
    #[test]
    fn units_and_quantities() {
        let l3 = KinsokuLevel::Level3;
        let unit = |c| Char { c, class: Class::UNIT };
        let digit = Char { c: '2', class: Class::GROUPED_NUMERAL };
        let degree = Char { c: '°', class: classify('°') };
        assert_eq!(degree.class, Class(13));
        // 数字と単位記号の間は四分アキで分割可、単位記号の中は分割不可。
        assert_eq!(
            spacing(Side::Char(Class::GROUPED_NUMERAL), Side::Char(Class::UNIT), Reduction::Jlreq).map(|v| v.len()),
            Some(1)
        );
        assert!(can_break(digit, unit('k'), l3));
        assert!(!can_break(unit('k'), unit('g'), l3));
        assert!(before_unit(Class::GROUPED_NUMERAL, Class::UNIT) && !before_unit(Class::UNIT, Class::UNIT));
        // 欧文用文字と後置省略記号の間は分割可・空けられる、量記号の後ろは分割不可・空けない。
        assert!(can_break(Char { c: 'a', class: Class::WESTERN }, degree, l3));
        assert!(!can_break(Char { c: 'm', class: Class::QUANTITY }, degree, l3));
        assert!(stretch(Class::WESTERN, degree.class, false).is_some());
        assert_eq!(stretch(Class::QUANTITY, degree.class, false), None);
    }

    /// 等号類・演算記号（JLReq §3.7.4）。
    #[test]
    fn math_symbols() {
        let c = Side::Char;
        assert_eq!(spacing(c(Class::WESTERN), c(Class::MATH_SYMBOL), Reduction::Jlreq), Some(vec![]));
        assert_eq!(spacing(c(Class::MATH_OPERATOR), c(Class::GROUPED_NUMERAL), Reduction::Jlreq), Some(vec![]));
        assert_eq!(spacing(c(Class::HIRAGANA), c(Class::MATH_SYMBOL), Reduction::Jlreq), Some(vec![]));
        // 約物との間は漢字と同じ（始め括弧の前の二分）。
        assert_eq!(spacing(c(Class::MATH_SYMBOL), c(Class::OPENING), Reduction::Jlreq).unwrap()[0].amount, 4);
    }

    #[test]
    fn break_and_stretch_samples() {
        let ch = |c: char| Char { c, class: classify(c) };
        let l3 = KinsokuLevel::Level3;
        assert!(can_break(ch('あ'), ch('漢'), l3));
        assert!(!can_break(ch('あ'), ch('、'), l3)); // 読点の前
        assert!(!can_break(ch('「'), ch('あ'), l3)); // 始め括弧の後ろ
        assert!(!can_break(ch('a'), ch('b'), l3)); // 欧文の語の中
        // 欧文用の括弧・約物：終わりの前、始めの後ろで分割しない（和字との間も）。
        assert!(!can_break(ch('す'), ch(')'), l3));
        assert!(!can_break(ch('('), ch('よ'), l3));
        assert!(!can_break(ch('す'), ch('!'), l3));
        assert!(can_break(ch(')'), ch('あ'), l3));
        // 同じ種類の分離禁止文字の間は分割しない。段階 2 では三点リーダの間だけ許す。段階 1 は全部許す。
        assert!(!can_break(ch('…'), ch('…'), l3));
        assert!(can_break(ch('—'), ch('…'), l3));
        assert!(can_break(ch('…'), ch('…'), KinsokuLevel::Level2));
        assert!(!can_break(ch('—'), ch('—'), KinsokuLevel::Level2));
        assert!(can_break(ch('—'), ch('—'), KinsokuLevel::Level1));
        // 段階 1 は区切り約物・中点類の前でも分割してよい。読点の前はどの段階でも分割しない。
        assert!(!can_break(ch('あ'), ch('？'), l3));
        assert!(can_break(ch('あ'), ch('？'), KinsokuLevel::Level1));
        assert!(!can_break(ch('あ'), ch('、'), KinsokuLevel::Level1));
        assert_eq!(stretch(Class::HIRAGANA, Class::IDEOGRAPHIC, false), Some(Stretch { max: Some(2), stage: 3 }));
        assert_eq!(stretch(Class::CLOSING, Class::OPENING, false), Some(Stretch { max: None, stage: 4 }));
        assert_eq!(stretch(Class::HIRAGANA, Class::WESTERN, false), Some(Stretch { max: Some(4), stage: 2 }));
    }
}
