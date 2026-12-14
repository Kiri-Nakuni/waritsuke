//! XDV（ID 7）のバイト列を書く。命令の形は XeTeX の書き出しと同じ（DVItype と XeTeX の `xetex.web`）。
//!
//! 位置の命令は 4 バイトの形だけを使い、文字の命令（`set_char` など）は使わない。

/// XDV の版（XeTeX 0.99995 以降）。
const ID: u8 = 7;
/// 1 DVI 単位を 1 sp にする分子・分母（XeTeX と同じ）。
const NUM: i32 = 25_400_000;
const DEN: i32 = 473_628_672;
const MAG: i32 = 1000;

/// XDV のバイト列の書き手。ページの中の命令は、[`Dvi::bop`] と [`Dvi::eop`] の間に書く。
pub(crate) struct Dvi {
    buf: Vec<u8>,
    /// 直前のページの `bop` の位置（なければ -1）。
    last_bop: i32,
    pages: u32,
    depth: u16,
    max_depth: u16,
    max_h: i32,
    max_v: i32,
    /// 定義したフォントの定義の命令（後置部で書き直す）。
    font_defs: Vec<Vec<u8>>,
}

impl Dvi {
    pub(crate) fn new() -> Dvi {
        let mut d = Dvi {
            buf: Vec::new(),
            last_bop: -1,
            pages: 0,
            depth: 0,
            max_depth: 0,
            max_h: 0,
            max_v: 0,
            font_defs: Vec::new(),
        };
        let comment = b" Waritsuke";
        d.buf.push(247);
        d.buf.push(ID);
        d.i32(NUM);
        d.i32(DEN);
        d.i32(MAG);
        d.buf.push(comment.len() as u8);
        d.buf.extend_from_slice(comment);
        d
    }

    fn i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    /// ページを始める。`width`・`height` は紙の大きさ（後置部の最大の幅・高さに使う）。
    pub(crate) fn bop(&mut self, width: i32, height: i32) {
        let at = self.buf.len() as i32;
        self.pages += 1;
        self.buf.push(139);
        self.i32(self.pages as i32);
        for _ in 1..10 {
            self.i32(0);
        }
        self.i32(self.last_bop);
        self.last_bop = at;
        self.max_h = self.max_h.max(width);
        self.max_v = self.max_v.max(height);
    }

    pub(crate) fn eop(&mut self) {
        debug_assert_eq!(self.depth, 0, "push と pop の数が合わない");
        self.buf.push(140);
    }

    pub(crate) fn push(&mut self) {
        self.buf.push(141);
        self.depth += 1;
        self.max_depth = self.max_depth.max(self.depth);
    }

    pub(crate) fn pop(&mut self) {
        self.buf.push(142);
        self.depth -= 1;
    }

    /// `right4`。
    pub(crate) fn right(&mut self, h: i32) {
        if h != 0 {
            self.buf.push(146);
            self.i32(h);
        }
    }

    /// `down4`。
    pub(crate) fn down(&mut self, v: i32) {
        if v != 0 {
            self.buf.push(160);
            self.i32(v);
        }
    }

    /// `put_rule`：今の位置を左下に、高さ `height`・幅 `width` の矩形を置く（位置は変えない）。
    pub(crate) fn put_rule(&mut self, height: i32, width: i32) {
        self.buf.push(137);
        self.i32(height);
        self.i32(width);
    }

    /// `xxx1`・`xxx4`（special）。
    pub(crate) fn special(&mut self, text: &str) {
        let b = text.as_bytes();
        match u8::try_from(b.len()) {
            Ok(n) => {
                self.buf.push(239);
                self.buf.push(n);
            }
            Err(_) => {
                self.buf.push(242);
                self.i32(b.len() as i32);
            }
        }
        self.buf.extend_from_slice(b);
    }

    /// 252：ファイルのフォントの定義（色・伸縮などの付加なし）。`path` は 255 バイトまで。`vertical` なら縦書き
    /// （xdvipdfmx は Identity-V で埋め込み、字形を反時計回りに 90° 回して描く）。
    pub(crate) fn define_font(&mut self, number: i32, size: i32, path: &[u8], face: u32, vertical: bool) {
        let mut d = vec![252];
        d.extend_from_slice(&number.to_be_bytes());
        d.extend_from_slice(&size.to_be_bytes());
        d.extend_from_slice(&(if vertical { 0x0100u16 } else { 0 }).to_be_bytes());
        d.push(u8::try_from(path.len()).expect("フォントのパスは 255 バイトまで"));
        d.extend_from_slice(path);
        d.extend_from_slice(&face.to_be_bytes());
        self.buf.extend_from_slice(&d);
        self.font_defs.push(d);
    }

    /// フォントを選ぶ（`fnt_num_0`〜`fnt_num_63`・`fnt4`）。
    pub(crate) fn select_font(&mut self, number: i32) {
        match number {
            0..=63 => self.buf.push(171 + number as u8),
            _ => {
                self.buf.push(238);
                self.i32(number);
            }
        }
    }

    /// 字形の並び。`text` があれば 254 で文字列（UTF-16。PDF の ActualText になる。空も可）を付け、なければ 253。
    /// 字形 `glyphs` は（今の位置からの dx・dy、字形の番号）。位置は進めない（前進の幅を 0 にする）。
    pub(crate) fn glyphs(&mut self, text: Option<&[u16]>, glyphs: &[(i32, i32, u16)]) {
        match text {
            Some(text) => {
                self.buf.push(254);
                self.u16(text.len() as u16);
                for &u in text {
                    self.u16(u);
                }
            }
            None => self.buf.push(253),
        }
        self.i32(0);
        self.u16(glyphs.len() as u16);
        for &(dx, dy, _) in glyphs {
            self.i32(dx);
            self.i32(dy);
        }
        for &(.., id) in glyphs {
            self.u16(id);
        }
    }

    /// 後置部を書いて、バイト列を返す。
    pub(crate) fn finish(mut self) -> Vec<u8> {
        let post = self.buf.len() as i32;
        self.buf.push(248);
        self.i32(self.last_bop);
        self.i32(NUM);
        self.i32(DEN);
        self.i32(MAG);
        self.i32(self.max_v);
        self.i32(self.max_h);
        self.u16(self.max_depth);
        self.u16(self.pages as u16);
        for d in std::mem::take(&mut self.font_defs) {
            self.buf.extend_from_slice(&d);
        }
        self.buf.push(249);
        self.i32(post);
        self.buf.push(ID);
        // 0xDF を 4 個以上、全体の長さが 4 の倍数になるまで。
        self.buf.extend_from_slice(&[0xDF; 4]);
        while !self.buf.len().is_multiple_of(4) {
            self.buf.push(0xDF);
        }
        self.buf
    }
}
