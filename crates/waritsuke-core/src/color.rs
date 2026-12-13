//! 色（`docs/design-v0.12-color.md`）：使う側が指定した色（正典、[`Color`]）と、コアが決まった規則で作る形
//! （外典、[`Apocrypha`]）。

use crate::{Length, Scaled, Sp};

/// 使う側が指定した色（正典）。意味を落とさずに表示の層まで運ぶ。成分は 16.16 の固定小数点。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
#[non_exhaustive]
pub enum Color {
    /// 灰色（0 が黒、1 が白）。
    Gray(Scaled),
    /// sRGB（IEC 61966-2-1。各成分 0〜1、ガンマ込みの値）。
    Srgb { r: Scaled, g: Scaled, b: Scaled },
    /// プロセスの CMYK（各成分 0〜1）。プロファイルを指定しない（PDF の DeviceCMYK）。
    Cmyk { c: Scaled, m: Scaled, y: Scaled, k: Scaled },
    /// CIE L*a*b*（D50）。L は 0〜100、a・b は符号付き。
    Lab { l: Scaled, a: Scaled, b: Scaled },
    /// CIE XYZ（D50、Y が 1 で白）。
    Xyz { x: Scaled, y: Scaled, z: Scaled },
    /// ICC プロファイルの色。`profile` は表示の層がプロファイルを引く鍵。コアはプロファイルを読まないので、外典は
    /// `fallback` から作る。
    Icc { profile: String, components: Vec<Scaled>, fallback: Box<Color> },
    /// 特色（PDF の Separation）。`tint` は網の濃さ（0〜1）。外典は、白と `fallback` を `tint` で混ぜて作る。名前
    /// `All` は全版に出す色。
    Spot { name: String, tint: Scaled, fallback: Box<Color> },
    /// 独自の色空間。言い換えの関数（[`crate::Engine::set_custom_colors`]）が正典の色に直してから外典を作る。直せ
    /// なければ `fallback` から作り、`fallback` もなければ作れない（診断を返して黒にする）。
    Custom { space: String, components: Vec<Scaled>, fallback: Option<Box<Color>> },
}

impl Color {
    pub const BLACK: Color = Color::Gray(Scaled(0));
}

/// 塗りの色と不透明度（0〜1）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[cfg_attr(feature = "cache", derive(serde::Serialize, serde::Deserialize))]
pub struct Fill {
    pub color: Color,
    pub alpha: Scaled,
}

impl Fill {
    /// 不透明の塗り。
    pub fn new(color: Color) -> Fill {
        Fill { color, alpha: Scaled::ONE }
    }
}

/// 線（字の輪郭など）の色・不透明度（0〜1）・太さ。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Stroke {
    pub color: Color,
    pub alpha: Scaled,
    pub width: Length,
}

impl Stroke {
    /// 不透明の線。
    pub fn new(color: Color, width: Length) -> Stroke {
        Stroke { color, alpha: Scaled::ONE, width }
    }
}

/// 正典からコアが決まった規則で作る、決まった形の色（外典）。四つの形をすべて埋める。手を抜く表示の層は、扱える
/// 形を一つだけ読む。色の管理はしない近似なので、装置に合わせた色が要る出力は、正典か `xyz` から自分で作る。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
pub struct Apocrypha {
    /// 灰色（0〜1）。
    pub gray: Scaled,
    /// sRGB（各 0〜1）。
    pub srgb: [Scaled; 3],
    /// CMYK（各 0〜1）。
    pub cmyk: [Scaled; 4],
    /// XYZ（D50）。範囲で切らない。
    pub xyz: [Scaled; 3],
}

/// 色の表の番号（[`crate::Layout::colors`]）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
pub struct ColorId(pub u32);

/// 色の表の項目：指定のままの正典と、そこから作った外典。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
pub struct ColorEntry {
    pub canon: Color,
    pub apocrypha: Apocrypha,
}

/// 表示リストの塗り・線：色の表の番号と不透明度（0〜1）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
pub struct Paint {
    pub color: ColorId,
    pub alpha: Scaled,
}

impl Paint {
    pub(crate) fn new(color: ColorId, alpha: Scaled) -> Paint {
        Paint { color, alpha }
    }
}

fn f(s: Scaled) -> f64 {
    f64::from(s.0) / 65536.0
}

fn s(v: f64) -> Scaled {
    Scaled((v * 65536.0).round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32)
}

fn unit(v: f64) -> Scaled {
    s(v.clamp(0.0, 1.0))
}

/// sRGB（線形）から XYZ（D50）へ（Bradford で D50 に移した行列。Lindbloom の値）。
const RGB_TO_XYZ: [[f64; 3]; 3] =
    [[0.4360747, 0.3850649, 0.1430804], [0.2225045, 0.7168786, 0.0606169], [0.0139322, 0.0971045, 0.7141733]];
const XYZ_TO_RGB: [[f64; 3]; 3] =
    [[3.1338561, -1.6168667, -0.4906146], [-0.9787684, 1.9161415, 0.0334540], [0.0719453, -0.2289914, 1.4052427]];
/// D50 の白。
const WHITE: [f64; 3] = [0.96422, 1.0, 0.82521];

fn mul(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

fn decode(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn encode(c: f64) -> f64 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn srgb_to_xyz(rgb: [f64; 3]) -> [f64; 3] {
    mul(&RGB_TO_XYZ, rgb.map(decode))
}

fn xyz_to_srgb(xyz: [f64; 3]) -> [f64; 3] {
    mul(&XYZ_TO_RGB, xyz).map(|c| encode(c.clamp(0.0, 1.0)))
}

fn lab_to_xyz(l: f64, a: f64, b: f64) -> [f64; 3] {
    let fy = (l + 16.0) / 116.0;
    let (fx, fz) = (fy + a / 500.0, fy - b / 200.0);
    let inv = |t: f64| if t > 6.0 / 29.0 { t.powi(3) } else { 3.0 * (6.0f64 / 29.0).powi(2) * (t - 4.0 / 29.0) };
    [inv(fx) * WHITE[0], inv(fy) * WHITE[1], inv(fz) * WHITE[2]]
}

fn cmyk_to_srgb([c, m, y, k]: [f64; 4]) -> [f64; 3] {
    [c, m, y].map(|v| (1.0 - v) * (1.0 - k))
}

fn srgb_to_cmyk(rgb: [f64; 3]) -> [f64; 4] {
    let k = 1.0 - rgb.into_iter().fold(0.0, f64::max);
    if k >= 1.0 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let [c, m, y] = rgb.map(|v| (1.0 - v - k) / (1.0 - k));
    [c, m, y, k]
}

/// 外典を作るときの途中の形：XYZ と、正典で決まっている形。
struct Parts {
    xyz: [f64; 3],
    srgb: Option<[f64; 3]>,
    cmyk: Option<[f64; 4]>,
    gray: Option<f64>,
}

impl Parts {
    fn from_srgb(rgb: [f64; 3]) -> Parts {
        Parts { xyz: srgb_to_xyz(rgb), srgb: Some(rgb), cmyk: None, gray: None }
    }

    fn finish(self) -> Apocrypha {
        let srgb = self.srgb.unwrap_or_else(|| xyz_to_srgb(self.xyz)).map(|v| v.clamp(0.0, 1.0));
        let cmyk = self.cmyk.unwrap_or_else(|| srgb_to_cmyk(srgb));
        // 灰色は輝度（Y を sRGB のガンマに戻したもの）。
        let gray = self.gray.unwrap_or_else(|| encode(self.xyz[1].clamp(0.0, 1.0)));
        Apocrypha { gray: unit(gray), srgb: srgb.map(unit), cmyk: cmyk.map(unit), xyz: self.xyz.map(s) }
    }
}

/// 外典の途中の形を作る。`fallback` は入れ子でもたどる（`Box` の木なので必ず終わる）。どの深さの `Custom` も、
/// まず言い換えの関数（`custom`）で直し、直せなければその `fallback` から作る。言い換えた色が `Custom` なら
/// 使わない（言い換えが終わらなくなるため）。作れなかった `Custom` の空間を `unresolved` に足す。
fn parts(color: &Color, custom: Option<&CustomColors>, unresolved: &mut Vec<String>) -> Option<Parts> {
    let mut sub = |c: &Color| parts(c, custom, unresolved);
    Some(match color {
        Color::Gray(g) => {
            let g = f(*g);
            Parts { gray: Some(g), cmyk: Some([0.0, 0.0, 0.0, 1.0 - g]), ..Parts::from_srgb([g; 3]) }
        }
        Color::Srgb { r, g, b } => Parts::from_srgb([f(*r), f(*g), f(*b)]),
        Color::Cmyk { c, m, y, k } => {
            let cmyk = [f(*c), f(*m), f(*y), f(*k)];
            Parts { cmyk: Some(cmyk), ..Parts::from_srgb(cmyk_to_srgb(cmyk)) }
        }
        Color::Lab { l, a, b } => Parts { xyz: lab_to_xyz(f(*l), f(*a), f(*b)), srgb: None, cmyk: None, gray: None },
        Color::Xyz { x, y, z } => Parts { xyz: [f(*x), f(*y), f(*z)], srgb: None, cmyk: None, gray: None },
        Color::Icc { fallback, .. } => sub(fallback)?,
        Color::Spot { tint, fallback, .. } => {
            // 白と代わりの色を、sRGB と CMYK のそれぞれで濃さの比に混ぜる。
            let t = f(*tint).clamp(0.0, 1.0);
            let a = sub(fallback)?.finish();
            let rgb = a.srgb.map(|v| 1.0 - t * (1.0 - f(v)));
            Parts { cmyk: Some(a.cmyk.map(|v| t * f(v))), ..Parts::from_srgb(rgb) }
        }
        Color::Custom { space, components, fallback } => {
            let said = custom.and_then(|f| f(space, components)).filter(|c| !matches!(c, Color::Custom { .. }));
            match said.as_ref().and_then(&mut sub).or_else(|| fallback.as_deref().and_then(&mut sub)) {
                Some(p) => p,
                None => {
                    if !unresolved.contains(space) {
                        unresolved.push(space.clone());
                    }
                    return None;
                }
            }
        }
    })
}

impl Apocrypha {
    /// 決まった規則で正典から外典を作る。正典の空間の形は指定の値のまま使い（CMYK の色の `cmyk` は指定した値）、
    /// ほかの形を色の管理をしない近似で埋める。`Custom` は `fallback` から作り、なければ `None`（言い換えは
    /// [`crate::Engine::set_custom_colors`] で、組版のときにする）。
    pub fn from_color(color: &Color) -> Option<Apocrypha> {
        parts(color, None, &mut Vec::new()).map(Parts::finish)
    }

    /// 黒。
    pub(crate) fn black() -> Apocrypha {
        Apocrypha::from_color(&Color::BLACK).expect("黒")
    }
}

/// 独自の色空間の言い換え（[`crate::Engine::set_custom_colors`]）。
pub(crate) type CustomColors = dyn Fn(&str, &[Scaled]) -> Option<Color> + Send + Sync;

/// 表示リストを作るときの色の表。正典を最初に使った順に並べる。
#[derive(Default)]
pub(crate) struct Palette {
    entries: Vec<ColorEntry>,
    unresolved: Vec<String>,
}

impl Palette {
    /// `color` の番号（なければ外典を作って足す）。
    pub fn id(&mut self, color: &Color, custom: Option<&CustomColors>) -> ColorId {
        if let Some(k) = self.entries.iter().position(|e| e.canon == *color) {
            return ColorId(k as u32);
        }
        let mut unresolved = Vec::new();
        // 途中で直せなかった空間も、外側の代わりの色で作れたなら知らせない。
        let apocrypha = match parts(color, custom, &mut unresolved) {
            Some(p) => p.finish(),
            None => {
                for space in unresolved {
                    if !self.unresolved.contains(&space) {
                        self.unresolved.push(space);
                    }
                }
                Apocrypha::black()
            }
        };
        self.entries.push(ColorEntry { canon: color.clone(), apocrypha });
        ColorId(self.entries.len() as u32 - 1)
    }

    pub fn fill(&mut self, fill: &Fill, custom: Option<&CustomColors>) -> Paint {
        Paint::new(self.id(&fill.color, custom), fill.alpha)
    }

    pub fn stroke(&mut self, stroke: &Stroke, width: Sp, custom: Option<&CustomColors>) -> (Paint, Sp) {
        (Paint::new(self.id(&stroke.color, custom), stroke.alpha), width)
    }

    /// 色の表と、外典を作れなかった独自の色空間。
    pub fn finish(self) -> (Vec<ColorEntry>, Vec<String>) {
        (self.entries, self.unresolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(v: f64) -> Scaled {
        s(v)
    }

    fn near(a: Scaled, b: f64) -> bool {
        (f(a) - b).abs() < 2e-3
    }

    #[test]
    fn white_black_and_primaries() {
        let white = Apocrypha::from_color(&Color::Srgb { r: sc(1.0), g: sc(1.0), b: sc(1.0) }).unwrap();
        assert!(white.xyz.iter().zip(WHITE).all(|(&a, b)| near(a, b)), "{:?}", white.xyz);
        assert!(near(white.gray, 1.0) && white.cmyk.iter().all(|&v| near(v, 0.0)));
        let black = Apocrypha::from_color(&Color::BLACK).unwrap();
        assert_eq!(black.cmyk, [Scaled(0), Scaled(0), Scaled(0), Scaled::ONE]);
        assert!(black.srgb.iter().all(|&v| near(v, 0.0)));
        // 原色は XYZ を通って戻る。
        let red = Apocrypha::from_color(&Color::Xyz { x: sc(0.4360747), y: sc(0.2225045), z: sc(0.0139322) }).unwrap();
        assert!(near(red.srgb[0], 1.0) && near(red.srgb[1], 0.0) && near(red.srgb[2], 0.0), "{:?}", red.srgb);
        // Lab の白は D50 の白。
        let lab = Apocrypha::from_color(&Color::Lab { l: sc(100.0), a: sc(0.0), b: sc(0.0) }).unwrap();
        assert!(lab.srgb.iter().all(|&v| near(v, 1.0)), "{:?}", lab.srgb);
    }

    /// CMYK で指定した色の `cmyk` は指定の値のまま（K だけの黒とリッチブラックを分ける）。
    #[test]
    fn cmyk_kept_as_given() {
        let rich = Color::Cmyk { c: sc(0.6), m: sc(0.4), y: sc(0.4), k: Scaled::ONE };
        let a = Apocrypha::from_color(&rich).unwrap();
        assert_eq!(a.cmyk, [sc(0.6), sc(0.4), sc(0.4), Scaled::ONE]);
        let k_only = Apocrypha::from_color(&Color::Cmyk { c: sc(0.0), m: sc(0.0), y: sc(0.0), k: Scaled::ONE });
        assert_eq!(k_only.unwrap().cmyk, [Scaled(0), Scaled(0), Scaled(0), Scaled::ONE]);
    }

    /// 特色の濃さ 0 は白、1 は代わりの色。
    #[test]
    fn spot_tint() {
        let red = Box::new(Color::Cmyk { c: sc(0.0), m: Scaled::ONE, y: Scaled::ONE, k: sc(0.0) });
        let spot = |t| Apocrypha::from_color(&Color::Spot { name: "赤".into(), tint: sc(t), fallback: red.clone() });
        let none = spot(0.0).unwrap();
        assert!(none.srgb.iter().all(|&v| near(v, 1.0)) && none.cmyk.iter().all(|&v| near(v, 0.0)));
        let full = spot(1.0).unwrap();
        assert_eq!(full.cmyk, Apocrypha::from_color(&red).unwrap().cmyk);
    }

    /// 独自の色空間：言い換えの関数があれば言い換えた色、なければ代わりの色、どちらもなければ黒にして知らせる。
    #[test]
    fn custom_colors() {
        let custom = |fallback: Option<Color>| Color::Custom {
            space: "x-hsv".into(),
            components: vec![sc(0.0), Scaled::ONE, Scaled::ONE],
            fallback: fallback.map(Box::new),
        };
        let red = Color::Srgb { r: Scaled::ONE, g: sc(0.0), b: sc(0.0) };
        let hsv: &CustomColors = &|space, c| {
            (space == "x-hsv" && c[0] == Scaled(0)).then(|| Color::Srgb { r: Scaled::ONE, g: sc(0.0), b: sc(0.0) })
        };
        let mut p = Palette::default();
        let a = p.id(&custom(None), Some(hsv));
        let b = p.id(&custom(Some(red.clone())), None);
        let c = p.id(&custom(None), None);
        assert_eq!(p.id(&custom(None), Some(hsv)), a);
        let (entries, unresolved) = p.finish();
        let red_a = Apocrypha::from_color(&red).unwrap();
        assert_eq!(entries[a.0 as usize].apocrypha, red_a);
        assert_eq!(entries[a.0 as usize].canon, custom(None));
        assert_eq!(entries[b.0 as usize].apocrypha, red_a);
        // `c` は `a` と同じ正典なので同じ番号（言い換えの関数は、最初に使ったときのもの）。
        assert_eq!(c, a);
        assert!(unresolved.is_empty());
        let mut q = Palette::default();
        q.id(&custom(None), None);
        assert_eq!(q.finish().1, ["x-hsv"]);
        // 入れ子の `Custom`：内側も言い換えの関数で直す。どこでも直せなければ、たどった空間をすべて知らせる。
        let nested =
            Color::Custom { space: "x-outer".into(), components: vec![], fallback: Some(Box::new(custom(None))) };
        let mut r = Palette::default();
        let id = r.id(&nested, Some(hsv));
        let (entries, unresolved) = r.finish();
        assert_eq!(entries[id.0 as usize].apocrypha, red_a);
        assert!(unresolved.is_empty());
        let mut t = Palette::default();
        t.id(&nested, None);
        assert_eq!(t.finish().1, ["x-hsv", "x-outer"]);
    }
}
