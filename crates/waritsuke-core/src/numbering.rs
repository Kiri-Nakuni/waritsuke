//! 番号の書式（箇条書きの番号・ページ参照の番号）。

/// 書式の中で、番号に替える字。
pub const NUMBER_TOKENS: [char; 7] = ['1', 'a', 'A', 'i', 'I', '一', '①'];

/// 書式を、番号の前・番号・番号の後ろに分ける。番号の字は、その種類の `n` に替える（1：算用数字、a・A：欧字、i・I：ローマ数字、一：漢数字、
/// ①：丸数字（1〜50、ほかは算用数字））。
pub fn format_number(format: &str, n: u32) -> (&str, String, &str) {
    let Some((at, token)) = format.char_indices().find(|(_, c)| NUMBER_TOKENS.contains(c)) else {
        return (format, String::new(), "");
    };
    let number = match token {
        'a' | 'A' => {
            let base = if token == 'a' { b'a' } else { b'A' };
            let mut k = n;
            let mut out = Vec::new();
            while k > 0 {
                k -= 1;
                out.push((base + (k % 26) as u8) as char);
                k /= 26;
            }
            out.iter().rev().collect()
        }
        'i' | 'I' => {
            const TABLE: [(u32, &str); 13] = [
                (1000, "m"),
                (900, "cm"),
                (500, "d"),
                (400, "cd"),
                (100, "c"),
                (90, "xc"),
                (50, "l"),
                (40, "xl"),
                (10, "x"),
                (9, "ix"),
                (5, "v"),
                (4, "iv"),
                (1, "i"),
            ];
            let mut k = n;
            let mut out = String::new();
            for (v, s) in TABLE {
                while k >= v {
                    out.push_str(s);
                    k -= v;
                }
            }
            if token == 'I' { out.to_uppercase() } else { out }
        }
        '一' => kanji(n),
        '①' => {
            let c = match n {
                1..=20 => char::from_u32(0x2460 + n - 1),
                21..=35 => char::from_u32(0x3251 + n - 21),
                36..=50 => char::from_u32(0x32B1 + n - 36),
                _ => None,
            };
            c.map_or_else(|| n.to_string(), String::from)
        }
        _ => n.to_string(),
    };
    (&format[..at], number, &format[at + token.len_utf8()..])
}

/// 漢数字（99 までは「二十三」、100 以上は位取りの「一〇三」）。
fn kanji(n: u32) -> String {
    const D: [&str; 10] = ["〇", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    if n >= 100 {
        return n.to_string().chars().map(|c| D[c.to_digit(10).unwrap_or(0) as usize]).collect();
    }
    let (tens, ones) = (n / 10, n % 10);
    let mut out = String::new();
    if tens > 1 {
        out.push_str(D[tens as usize]);
    }
    if tens > 0 {
        out.push('十');
    }
    if ones > 0 || n == 0 {
        out.push_str(D[ones as usize]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::format_number;

    #[test]
    fn numbers() {
        let f = |fmt, n| {
            let (a, b, c) = format_number(fmt, n);
            format!("{a}{b}{c}")
        };
        assert_eq!(
            [f("1.", 12), f("(a)", 28), f("I.", 14), f("第一", 23), f("①", 21), f("p.i", 4)],
            ["12.", "(ab)", "XIV.", "第二十三", "㉑", "p.iv"]
        );
    }
}
