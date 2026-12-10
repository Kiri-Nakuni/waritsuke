//! 長さと比。
//!
//! 組版の判定に浮動小数点を使わないため、長さはすべて sp（1/65536 pt）単位の整数で持つ。
//! 丸めは TeX と同じ規則にそろえ、同じ指定から TeX と同じ値が出るようにする。

use std::iter::Sum;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

/// 長さ。単位は sp（1/65536 pt）。
///
/// TeX の 32 bit と違って 64 bit なので、桁あふれは実用上起きない（上限は約 1.4 × 10¹⁴ pt）。
/// そのため算術は検査なしの整数演算にし、debug ビルドの桁あふれの検査に任せる。
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub struct Sp(pub i64);

impl Sp {
    pub const ZERO: Sp = Sp(0);

    /// 1 pt。
    pub const PT: Sp = Sp(65536);

    /// `self × s`。
    ///
    /// TeX の係数付きの長さ（`1.5\dimen0` など）と同じ丸めで求める：係数の整数部分 i と小数部分 f
    /// （1/65536 単位）について `self × i + xn_over_d(self, f, 65536)`。係数の符号は最後に付ける。
    pub fn scale(self, s: Scaled) -> Sp {
        let a = i64::from(s.0.unsigned_abs());
        let (int, frac) = (a >> 16, a & 0xFFFF);
        let v = self.0 * int + xn_over_d(self.0, frac, 65536);
        Sp(if s.0 < 0 { -v } else { v })
    }
}

/// `x × n / d` を 0 の方向へ切り捨てて求める（TeX の `xn_over_d`）。`n`、`d` は正。
///
/// TeX の `xn_over_d` は `x` の絶対値で計算して符号を戻すので、切り捨ての向きは 0 の方向になる。
pub(crate) fn xn_over_d(x: i64, n: i64, d: i64) -> i64 {
    debug_assert!(n >= 0 && d > 0);
    let q = i128::from(x.unsigned_abs()) * i128::from(n) / i128::from(d);
    let q = i64::try_from(q).expect("長さが i64 の範囲を超えた");
    if x < 0 { -q } else { q }
}

impl Sp {
    /// 半分（0 の方へ丸める）。
    pub(crate) fn half(self) -> Sp {
        Sp(self.0 / 2)
    }
}

impl Add for Sp {
    type Output = Sp;
    fn add(self, rhs: Sp) -> Sp {
        Sp(self.0 + rhs.0)
    }
}

impl Sub for Sp {
    type Output = Sp;
    fn sub(self, rhs: Sp) -> Sp {
        Sp(self.0 - rhs.0)
    }
}

impl Neg for Sp {
    type Output = Sp;
    fn neg(self) -> Sp {
        Sp(-self.0)
    }
}

impl AddAssign for Sp {
    fn add_assign(&mut self, rhs: Sp) {
        self.0 += rhs.0;
    }
}

impl SubAssign for Sp {
    fn sub_assign(&mut self, rhs: Sp) {
        self.0 -= rhs.0;
    }
}

impl Sum for Sp {
    fn sum<I: Iterator<Item = Sp>>(iter: I) -> Sp {
        Sp(iter.map(|x| x.0).sum())
    }
}

/// 16.16 の固定小数点の数（TeX の scaled と同じ）。比や、相対単位の係数に使う。
///
/// 値は `self.0 / 65536`。整数部分は ±32767 まで。
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub struct Scaled(pub i32);

impl Scaled {
    pub const ONE: Scaled = Scaled(65536);

    /// 二つの比の積。
    pub(crate) fn scale_by(self, k: Scaled) -> Scaled {
        Scaled((i64::from(self.0) * i64::from(k.0) / 65536) as i32)
    }
}

/// 組版の入力で使う長さ。
///
/// 相対単位は、コアが文書の設定とフォントから sp に直す（`zw`・`zh` は和文の全角の幅・高さ、`em`・`ex` は
/// 欧文のフォントによる）。換算は [`Sp::scale`] と同じ丸めで行う。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Length {
    Abs(Sp),
    Zw(Scaled),
    Zh(Scaled),
    Em(Scaled),
    Ex(Scaled),
}

impl std::ops::Neg for Length {
    type Output = Length;

    /// 向きを逆にした長さ（単位はそのまま）。
    fn neg(self) -> Length {
        match self {
            Length::Abs(s) => Length::Abs(Sp(-s.0)),
            Length::Zw(k) => Length::Zw(Scaled(-k.0)),
            Length::Zh(k) => Length::Zh(Scaled(-k.0)),
            Length::Em(k) => Length::Em(Scaled(-k.0)),
            Length::Ex(k) => Length::Ex(Scaled(-k.0)),
        }
    }
}

impl Default for Length {
    /// 0。
    fn default() -> Length {
        Length::Abs(Sp::ZERO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_matches_tex() {
        // TeX: \dimen0=10pt \dimen1=0.962216\dimen0 → 630600sp（0.962216 → 63060）
        assert_eq!(Sp(655360).scale(Scaled(63060)), Sp(630600));
        assert_eq!(Sp(655360).scale(Scaled::ONE), Sp(655360));
        // pTeX: \dimen0=13Q \dimen1=1.75\dimen0 → 1060535sp
        assert_eq!(Sp(606020).scale(Scaled(114688)), Sp(1060535));
        // TeX: \dimen0=-3sp \dimen1=0.5\dimen0 → -1sp（0 の方向へ切り捨て）
        assert_eq!(Sp(-3).scale(Scaled(32768)), Sp(-1));
        assert_eq!(Sp(3).scale(Scaled(-32768)), Sp(-1));
    }
}
