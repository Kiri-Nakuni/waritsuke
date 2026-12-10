//! 長さと数の解析。TeX82 の `scan_dimen` と同じ手順で sp に直す。
//!
//! 受け付ける形：符号（省略可）、整数部分、小数点（`.` か `,`）と小数部分（省略可）、空白（省略可）、単位。
//! 単位は TeX82 の `pt`・`pc`・`in`・`bp`・`cm`・`mm`・`dd`・`cc`・`sp`、pTeX の `Q`・`H`、
//! 相対単位の `zw`・`zh`・`em`・`ex`。大文字・小文字を区別しない（TeX と同じ）。

use waritsuke_core::{Length, Scaled, Sp};

/// 単位の換算の分数（TeX82 §458、pTeX）。`None` は `sp`。
fn physical_unit(unit: &str) -> Option<Option<(i64, i64)>> {
    let r = match unit.to_ascii_lowercase().as_str() {
        "pt" => Some((1, 1)),
        "in" => Some((7227, 100)),
        "pc" => Some((12, 1)),
        "cm" => Some((7227, 254)),
        "mm" => Some((7227, 2540)),
        "bp" => Some((7227, 7200)),
        "dd" => Some((1238, 1157)),
        "cc" => Some((14856, 1157)),
        "q" | "h" => Some((7227, 10160)),
        "sp" => None,
        _ => return None,
    };
    Some(r)
}

/// 数の部分：符号、整数部分、小数部分（1/65536 単位、TeX の `round_decimals` で丸めたもの）。
struct Number {
    negative: bool,
    int: i64,
    frac: i64,
}

/// 数と、その後ろの単位の文字列に分ける。
fn split_number(s: &str) -> Result<(Number, &str), String> {
    let s = s.trim();
    let (negative, rest) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let int_len = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (int_str, rest) = rest.split_at(int_len);
    let (frac_str, rest) = match rest.as_bytes().first() {
        Some(b'.' | b',') => {
            let rest = &rest[1..];
            let n = rest.bytes().take_while(u8::is_ascii_digit).count();
            rest.split_at(n)
        }
        _ => ("", rest),
    };
    if int_str.is_empty() && frac_str.is_empty() {
        return Err(format!("数がない：`{s}`"));
    }
    let int = if int_str.is_empty() {
        0
    } else {
        int_str.parse::<i64>().map_err(|_| format!("数が大きすぎる：`{s}`"))?
    };
    Ok((Number { negative, int, frac: round_decimals(frac_str) }, rest.trim_start()))
}

/// 十進の小数部分を 1/65536 単位に丸める（TeX82 §102 `round_decimals`）。TeX と同じく先頭の 17 桁だけを使う。
fn round_decimals(digits: &str) -> i64 {
    let mut a: i64 = 0;
    for d in digits.bytes().take(17).rev() {
        a = (a + i64::from(d - b'0') * 131072) / 10;
    }
    (a + 1) / 2
}

/// 長さを解析する。相対単位も受け付ける。
pub(crate) fn parse_length(s: &str) -> Result<Length, String> {
    let (n, unit) = split_number(s)?;
    let rel = |make: fn(Scaled) -> Length| -> Result<Length, String> {
        let v = scaled_value(&n).ok_or_else(|| format!("係数が大きすぎる：`{s}`"))?;
        Ok(make(v))
    };
    match unit.to_ascii_lowercase().as_str() {
        "zw" => rel(Length::Zw),
        "zh" => rel(Length::Zh),
        "em" => rel(Length::Em),
        "ex" => rel(Length::Ex),
        _ => Ok(Length::Abs(absolute(&n, unit, s)?)),
    }
}

/// 絶対単位の長さを解析する。
pub(crate) fn parse_abs(s: &str) -> Result<Sp, String> {
    let (n, unit) = split_number(s)?;
    absolute(&n, unit, s)
}

/// 単位のない数（比）を解析する。
pub(crate) fn parse_scaled(s: &str) -> Result<Scaled, String> {
    let (n, rest) = split_number(s)?;
    if !rest.is_empty() {
        return Err(format!("数の後ろに余計な文字がある：`{s}`"));
    }
    scaled_value(&n).ok_or_else(|| format!("数が大きすぎる：`{s}`"))
}

fn scaled_value(n: &Number) -> Option<Scaled> {
    let v = i32::try_from(n.int.checked_mul(65536)? + n.frac).ok()?;
    Some(Scaled(if n.negative { -v } else { v }))
}

/// TeX82 §458 の換算。整数部分を `xn_over_d` で換算し、その余りを小数部分に繰り込む。
fn absolute(n: &Number, unit: &str, whole: &str) -> Result<Sp, String> {
    let ratio = physical_unit(unit).ok_or_else(|| format!("単位が分からない：`{whole}`"))?;
    let v = match ratio {
        None => n.int,
        Some((num, denom)) => {
            let (mut int, mut frac) = (n.int, n.frac);
            if (num, denom) != (1, 1) {
                let x = i128::from(int) * i128::from(num);
                let remainder = (x % i128::from(denom)) as i64;
                int = (x / i128::from(denom)) as i64;
                frac = (num * frac + 65536 * remainder) / denom;
                int += frac / 65536;
                frac %= 65536;
            }
            int.checked_mul(65536)
                .and_then(|v| v.checked_add(frac))
                .ok_or_else(|| format!("長さが大きすぎる：`{whole}`"))?
        }
    };
    Ok(Sp(if n.negative { -v } else { v }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 期待値は TeX（tex -ini）と pTeX（ptex -ini）で `\dimen0=<指定>` の値を出したもの。
    #[test]
    fn matches_tex_and_ptex() {
        let cases = [
            ("1pt", 65536),
            ("1in", 4736286),
            ("1pc", 786432),
            ("1cm", 1864679),
            ("1mm", 186467),
            ("1bp", 65781),
            ("1dd", 70124),
            ("1cc", 841489),
            ("1sp", 1),
            ("12.5sp", 12),
            ("0.1pt", 6554),
            ("0.3pt", 19661),
            ("3.14159pt", 205887),
            ("-2.5mm", -466169),
            ("105mm", 19579138),
            ("173mm", 32258960),
            ("9.25bp", 608481),
            ("0.123456789012345678pt", 8091),
            ("16383.99999pt", 1073741823),
            ("7.5in", 35522150),
            ("2,5cm", 4661699),
            ("1.1dd", 77136),
            ("0.7cc", 589039),
            ("99.99mm", 18644934),
            ("13Q", 606020),
            ("22H", 1025573),
            ("1Q", 46616),
            ("1H", 46616),
            ("9.25Q", 431207),
            ("-0.5Q", -23308),
        ];
        for (src, sp) in cases {
            assert_eq!(parse_abs(src), Ok(Sp(sp)), "{src}");
        }
    }

    #[test]
    fn relative_and_scaled() {
        assert_eq!(parse_length("0.25zw"), Ok(Length::Zw(Scaled(16384))));
        assert_eq!(parse_length("1 zh"), Ok(Length::Zh(Scaled(65536))));
        assert_eq!(parse_length("-.5em"), Ok(Length::Em(Scaled(-32768))));
        assert_eq!(parse_length("2ex"), Ok(Length::Ex(Scaled(131072))));
        assert_eq!(parse_length("1PT"), Ok(Length::Abs(Sp(65536))));
        assert_eq!(parse_scaled("0.962216"), Ok(Scaled(63060)));
        assert!(parse_abs("1zw").is_err());
        assert!(parse_abs("pt").is_err());
        assert!(parse_scaled("1pt").is_err());
    }
}
