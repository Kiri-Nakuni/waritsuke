//! 色の書き方（xcolor パッケージにならう）。
//!
//! - 名前：フロントマターの `color = 名前 値` で定義した色と、CSS の名前付きの色（148 個、sRGB として読む）。
//!   定義した色が先。CSS の名前は大文字と小文字を区別しない。
//! - 色空間を指定した値：`rgb:1,0,0`、`RGB:255,0,0`、`HTML:FF0000`、`cmyk:0,1,1,0`、`gray:0.5`、
//!   `Lab:50,20,-10`、`XYZ:0.96,1,0.82`（命令の `[rgb]{1,0,0}` と同じ）。
//! - 混ぜる式：`red!30`（赤 30% と白）、`red!30!blue`（赤 30% と青）、`red!30!blue!50!green`（左から順に）。
//!   混ぜた色は、混ぜる色の外典の sRGB で求める。混ぜない名前は、定義した色空間のまま。

use std::collections::HashMap;

use waritsuke_core::{Apocrypha, Color, Scaled};

/// 名前で引ける色（フロントマターの定義）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ColorTable {
    defined: HashMap<String, Color>,
}

impl ColorTable {
    /// 名前 `name` の色を定義する（同じ名前は上書き）。
    pub fn define(&mut self, name: &str, color: Color) {
        self.defined.insert(name.to_owned(), color);
    }

    /// 色空間 `model` の値 `values`（コンマ区切り）。
    pub fn model(model: &str, values: &str) -> Result<Color, String> {
        let nums = || -> Result<Vec<f64>, String> {
            values
                .split(',')
                .map(|v| v.trim().parse::<f64>().map_err(|_| format!("色の値が数でない：`{}`", v.trim())))
                .collect()
        };
        let count = |v: Vec<f64>, n: usize| -> Result<Vec<f64>, String> {
            if v.len() == n { Ok(v) } else { Err(format!("`{model}` の色の値は {n} 個：`{values}`")) }
        };
        let unit = |v: f64| -> Result<Scaled, String> {
            if (0.0..=1.0).contains(&v) { Ok(scaled(v)) } else { Err(format!("色の値は 0〜1：`{v}`")) }
        };
        Ok(match model {
            "rgb" => {
                let v = count(nums()?, 3)?;
                Color::Srgb { r: unit(v[0])?, g: unit(v[1])?, b: unit(v[2])? }
            }
            "RGB" => {
                let v = count(nums()?, 3)?;
                let c = |x: f64| unit(x / 255.0);
                Color::Srgb { r: c(v[0])?, g: c(v[1])?, b: c(v[2])? }
            }
            "HTML" => hex(values.trim()).ok_or_else(|| format!("`HTML` の色は 16 進の 6 桁：`{values}`"))?,
            "cmyk" => {
                let v = count(nums()?, 4)?;
                Color::Cmyk { c: unit(v[0])?, m: unit(v[1])?, y: unit(v[2])?, k: unit(v[3])? }
            }
            "gray" => Color::Gray(unit(count(nums()?, 1)?[0])?),
            "Lab" => {
                let v = count(nums()?, 3)?;
                Color::Lab { l: scaled(v[0]), a: scaled(v[1]), b: scaled(v[2]) }
            }
            "XYZ" => {
                let v = count(nums()?, 3)?;
                Color::Xyz { x: scaled(v[0]), y: scaled(v[1]), z: scaled(v[2]) }
            }
            _ => return Err(format!("知らない色空間：`{model}`（rgb・RGB・HTML・cmyk・gray・Lab・XYZ）")),
        })
    }

    /// 色の式（名前・混ぜる式、または `色空間:値`）。
    pub fn parse(&self, expr: &str) -> Result<Color, String> {
        let expr = expr.trim();
        if let Some((model, values)) = expr.split_once(':') {
            return ColorTable::model(model.trim(), values);
        }
        let mut parts = expr.split('!').map(str::trim);
        let first = parts.next().unwrap_or_default();
        let mut color = self.name(first)?;
        let rest: Vec<&str> = parts.collect();
        for pair in rest.chunks(2) {
            let p = pair[0].parse::<f64>().ok().filter(|p| (0.0..=100.0).contains(p));
            let p = p.ok_or_else(|| format!("混ぜる割合は 0〜100：`{}`", pair[0]))? / 100.0;
            let other = match pair.get(1) {
                Some(name) => self.name(name)?,
                None => Color::Gray(Scaled::ONE),
            };
            color = mix(&color, &other, p);
        }
        Ok(color)
    }

    fn name(&self, name: &str) -> Result<Color, String> {
        if let Some(c) = self.defined.get(name) {
            return Ok(c.clone());
        }
        let lower = name.to_ascii_lowercase();
        CSS.iter()
            .find(|(n, _)| *n == lower)
            .and_then(|(_, h)| hex(h))
            .ok_or_else(|| format!("知らない色の名前：`{name}`"))
    }
}

/// `a` を割合 `p`、`b` を `1 - p` で混ぜた色（外典の sRGB で）。
fn mix(a: &Color, b: &Color, p: f64) -> Color {
    let srgb = |c: &Color| Apocrypha::from_color(c).map_or([0.0; 3], |x| x.srgb.map(|v| f64::from(v.0) / 65536.0));
    let (x, y) = (srgb(a), srgb(b));
    let m = |k: usize| scaled(x[k] * p + y[k] * (1.0 - p));
    Color::Srgb { r: m(0), g: m(1), b: m(2) }
}

fn scaled(v: f64) -> Scaled {
    Scaled((v * 65536.0).round() as i32)
}

/// 16 進の 6 桁（`#` は付けても付けなくてもよい）。
fn hex(s: &str) -> Option<Color> {
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |k: usize| u8::from_str_radix(&s[k..k + 2], 16).ok().map(|v| scaled(f64::from(v) / 255.0));
    Some(Color::Srgb { r: byte(0)?, g: byte(2)?, b: byte(4)? })
}

/// CSS の名前付きの色（CSS Color Module Level 4）。
const CSS: &[(&str, &str)] = &[
    ("aliceblue", "f0f8ff"),
    ("antiquewhite", "faebd7"),
    ("aqua", "00ffff"),
    ("aquamarine", "7fffd4"),
    ("azure", "f0ffff"),
    ("beige", "f5f5dc"),
    ("bisque", "ffe4c4"),
    ("black", "000000"),
    ("blanchedalmond", "ffebcd"),
    ("blue", "0000ff"),
    ("blueviolet", "8a2be2"),
    ("brown", "a52a2a"),
    ("burlywood", "deb887"),
    ("cadetblue", "5f9ea0"),
    ("chartreuse", "7fff00"),
    ("chocolate", "d2691e"),
    ("coral", "ff7f50"),
    ("cornflowerblue", "6495ed"),
    ("cornsilk", "fff8dc"),
    ("crimson", "dc143c"),
    ("cyan", "00ffff"),
    ("darkblue", "00008b"),
    ("darkcyan", "008b8b"),
    ("darkgoldenrod", "b8860b"),
    ("darkgray", "a9a9a9"),
    ("darkgreen", "006400"),
    ("darkgrey", "a9a9a9"),
    ("darkkhaki", "bdb76b"),
    ("darkmagenta", "8b008b"),
    ("darkolivegreen", "556b2f"),
    ("darkorange", "ff8c00"),
    ("darkorchid", "9932cc"),
    ("darkred", "8b0000"),
    ("darksalmon", "e9967a"),
    ("darkseagreen", "8fbc8f"),
    ("darkslateblue", "483d8b"),
    ("darkslategray", "2f4f4f"),
    ("darkslategrey", "2f4f4f"),
    ("darkturquoise", "00ced1"),
    ("darkviolet", "9400d3"),
    ("deeppink", "ff1493"),
    ("deepskyblue", "00bfff"),
    ("dimgray", "696969"),
    ("dimgrey", "696969"),
    ("dodgerblue", "1e90ff"),
    ("firebrick", "b22222"),
    ("floralwhite", "fffaf0"),
    ("forestgreen", "228b22"),
    ("fuchsia", "ff00ff"),
    ("gainsboro", "dcdcdc"),
    ("ghostwhite", "f8f8ff"),
    ("gold", "ffd700"),
    ("goldenrod", "daa520"),
    ("gray", "808080"),
    ("green", "008000"),
    ("greenyellow", "adff2f"),
    ("grey", "808080"),
    ("honeydew", "f0fff0"),
    ("hotpink", "ff69b4"),
    ("indianred", "cd5c5c"),
    ("indigo", "4b0082"),
    ("ivory", "fffff0"),
    ("khaki", "f0e68c"),
    ("lavender", "e6e6fa"),
    ("lavenderblush", "fff0f5"),
    ("lawngreen", "7cfc00"),
    ("lemonchiffon", "fffacd"),
    ("lightblue", "add8e6"),
    ("lightcoral", "f08080"),
    ("lightcyan", "e0ffff"),
    ("lightgoldenrodyellow", "fafad2"),
    ("lightgray", "d3d3d3"),
    ("lightgreen", "90ee90"),
    ("lightgrey", "d3d3d3"),
    ("lightpink", "ffb6c1"),
    ("lightsalmon", "ffa07a"),
    ("lightseagreen", "20b2aa"),
    ("lightskyblue", "87cefa"),
    ("lightslategray", "778899"),
    ("lightslategrey", "778899"),
    ("lightsteelblue", "b0c4de"),
    ("lightyellow", "ffffe0"),
    ("lime", "00ff00"),
    ("limegreen", "32cd32"),
    ("linen", "faf0e6"),
    ("magenta", "ff00ff"),
    ("maroon", "800000"),
    ("mediumaquamarine", "66cdaa"),
    ("mediumblue", "0000cd"),
    ("mediumorchid", "ba55d3"),
    ("mediumpurple", "9370db"),
    ("mediumseagreen", "3cb371"),
    ("mediumslateblue", "7b68ee"),
    ("mediumspringgreen", "00fa9a"),
    ("mediumturquoise", "48d1cc"),
    ("mediumvioletred", "c71585"),
    ("midnightblue", "191970"),
    ("mintcream", "f5fffa"),
    ("mistyrose", "ffe4e1"),
    ("moccasin", "ffe4b5"),
    ("navajowhite", "ffdead"),
    ("navy", "000080"),
    ("oldlace", "fdf5e6"),
    ("olive", "808000"),
    ("olivedrab", "6b8e23"),
    ("orange", "ffa500"),
    ("orangered", "ff4500"),
    ("orchid", "da70d6"),
    ("palegoldenrod", "eee8aa"),
    ("palegreen", "98fb98"),
    ("paleturquoise", "afeeee"),
    ("palevioletred", "db7093"),
    ("papayawhip", "ffefd5"),
    ("peachpuff", "ffdab9"),
    ("peru", "cd853f"),
    ("pink", "ffc0cb"),
    ("plum", "dda0dd"),
    ("powderblue", "b0e0e6"),
    ("purple", "800080"),
    ("rebeccapurple", "663399"),
    ("red", "ff0000"),
    ("rosybrown", "bc8f8f"),
    ("royalblue", "4169e1"),
    ("saddlebrown", "8b4513"),
    ("salmon", "fa8072"),
    ("sandybrown", "f4a460"),
    ("seagreen", "2e8b57"),
    ("seashell", "fff5ee"),
    ("sienna", "a0522d"),
    ("silver", "c0c0c0"),
    ("skyblue", "87ceeb"),
    ("slateblue", "6a5acd"),
    ("slategray", "708090"),
    ("slategrey", "708090"),
    ("snow", "fffafa"),
    ("springgreen", "00ff7f"),
    ("steelblue", "4682b4"),
    ("tan", "d2b48c"),
    ("teal", "008080"),
    ("thistle", "d8bfd8"),
    ("tomato", "ff6347"),
    ("turquoise", "40e0d0"),
    ("violet", "ee82ee"),
    ("wheat", "f5deb3"),
    ("white", "ffffff"),
    ("whitesmoke", "f5f5f5"),
    ("yellow", "ffff00"),
    ("yellowgreen", "9acd32"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_names_and_models() {
        assert_eq!(CSS.len(), 148);
        let t = ColorTable::default();
        assert_eq!(t.parse("Red"), ColorTable::model("rgb", "1,0,0"));
        assert_eq!(t.parse("rgb:1,0,0"), t.parse("HTML:FF0000"));
        assert_eq!(t.parse("RGB:255,0,0"), t.parse("red"));
        assert_eq!(t.parse("gray:0.5"), Ok(Color::Gray(Scaled(32768))));
        assert!(t.parse("nosuch").is_err());
        assert!(t.parse("rgb:1,0").is_err());
    }

    #[test]
    fn mixing_and_definitions() {
        let mut t = ColorTable::default();
        // 赤 50% と白。
        let Ok(Color::Srgb { r, g, b }) = t.parse("red!50") else { panic!() };
        assert_eq!((r, g), (Scaled::ONE, Scaled(32768)));
        assert_eq!(g, b);
        // 赤 30% と青。
        let Ok(Color::Srgb { r, b, .. }) = t.parse("red!30!blue") else { panic!() };
        assert_eq!((r, b), (scaled(0.3), scaled(0.7)));
        // 定義した色は CSS の名前より先で、色空間を保つ。
        t.define("red", Color::Cmyk { c: Scaled(0), m: Scaled::ONE, y: Scaled::ONE, k: Scaled(0) });
        assert!(matches!(t.parse("red"), Ok(Color::Cmyk { .. })));
    }
}
