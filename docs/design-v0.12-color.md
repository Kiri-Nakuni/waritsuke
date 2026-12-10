# v0.12.0 の設計：色

v0.12.0 に入れる色の型と、その流れを決める。組版で色の扱いを定めた規格・慣行は見当たらない（TeX は出力の
ドライバーに任せ、CSS は画面の色だけを扱う）ので、ここで決めることの多くは、この文書の判断になる。

## 1. 目的と方針

- 使う側が指定した色（**正典**）を、意味を落とさずに表示の層まで運ぶ。特色・ICC の色・独自の色空間を含む。
- 同時に、どの表示の層でも読める決まった形（**外典**）を、コアが正典から作って添える。
- 手を抜く表示の層（SVG のプレビュー、Qt の画面）は外典だけを読めば描ける。手を抜かない表示の層（PDF の出力）は
  正典を読んで、特色や ICC の色をそのまま書き出せる。
- 表示の層が正典を読むのは任意で、知らない正典に出会っても外典に落ちればよい。入力の方言を出力が知らないと
  描けない状態（TeX の `\special` と xcolor のドライバーの書き分け）を作らない。
- 知識を三つに分ける。入力の側は独自の色空間の色を、コアの知っている正典の色に言い換える（§6）。コアは決まった
  規則で外典を作る（§5）。出力の側は、外典で済ませるか、正典から自分の色の管理（印刷機のプロファイルなど）で
  装置の色を作るかを選ぶ。どれも、ほかの二つの知識を要らない。
- コアは色の管理（プロファイルによる変換）をしない。

## 2. 数の形

色の成分・不透明度は [`Scaled`]（16.16 の固定小数点、`i32`）で持つ。

- 浮動小数点にしないのは、文書の `Eq`・`Hash`（キャッシュの鍵、差分）を保つため。
- 色の数は文書の中で少なく、`Layout` の色の表に一度だけ置くので、一つの色が大きくても困らない。精度を取る
  （`u16` にしない）。XYZ の 1 を超える値や、広い色域の負の値も持てる。
- 範囲は空間ごとに決める（下の表）。範囲の外の値は、外典を作るときに範囲に切る（正典はそのまま運ぶ）。

## 3. 正典：`Color`（文書の側）

```rust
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
    /// ICC プロファイルの色。`profile` は表示の層がプロファイルを引く鍵（`Object::key` と同じ考え方）。
    /// コアはプロファイルを読まないので、外典は `fallback` から作る。
    Icc { profile: String, components: Vec<Scaled>, fallback: Box<Color> },
    /// 特色（PDF の Separation）。`tint` は網の濃さ（0〜1）。外典は、白と `fallback` を `tint` で混ぜて作る。
    /// 名前 `All` は全版に出す色（トンボなど）。
    Spot { name: String, tint: Scaled, fallback: Box<Color> },
    /// 独自の色空間。言い換えの関数（§6）が正典の色に直してから外典を作る。直せなければ `fallback` から作り、
    /// `fallback` もなければ作れない。
    Custom { space: String, components: Vec<Scaled>, fallback: Option<Box<Color>> },
}
```

- `Icc` と `Spot` は代わりの色（`fallback`）を必ず持つ。PDF の ICCBased・Separation が代替の色空間を求めるのと
  同じで、色の管理をしない表示の層でも描けるようにする。
- `Color::BLACK`（`Gray(0)`）を定数に持つ。

## 4. 塗りと線：書式に付ける

```rust
/// 塗り・線の色と不透明度（0〜1。既定は 1）。
pub struct Fill { pub color: Color, pub alpha: Scaled }
/// 字の輪郭などの線。
pub struct Stroke { pub color: Color, pub alpha: Scaled, pub width: Length }
```

- `InlineStyle` に `fill: Option<Fill>`（字の色）と `stroke: Option<Stroke>`（字の輪郭）を足す。`None` は
  既定（不透明の黒の塗り、線なし）。外側の要素の書式を受け継ぐ規則は、ほかの書式と同じ。
- 字に付く飾り（傍線・打ち消し線・波線、続けたダッシュの間の罫、圏点、ルビ）は、その字の `fill` で描く
  （CSS の `currentColor` と同じ）。別の色にしたい飾りは、後の版で飾りごとに書式を足す。
- 不透明度は色の属性ではなく、塗り・線の属性にする（PDF の ExtGState と同じ）。正典が特色でも XYZ でも、
  同じ不透明度を掛けられる。

## 5. 外典：`Apocrypha`

```rust
/// 正典から作った、決まった形の色。四つの形をすべて埋める。
#[non_exhaustive]
pub struct Apocrypha {
    pub gray: Scaled,
    pub srgb: [Scaled; 3],
    pub cmyk: [Scaled; 4],
    /// XYZ（D50）。範囲で切らない（広い色域を残す）。
    pub xyz: [Scaled; 3],
}
```

- 手を抜く表示の層は、自分の扱える形を一つだけ読む（画面は `srgb`、印刷は `cmyk`、色の計算は `xyz`）。
  形ごとに選ばせず全部を埋めるのは、外典を作るコアが出力先を知らなくて済むようにするため。
- 外典はコアだけが作る（`non_exhaustive` で外からは作れない）。作り方は差し替えられない決まった規則で、
  `Apocrypha::from_color(&Color) -> Option<Apocrypha>` で公開する（`Custom` には `None`）。
- 正典の空間の形は、正典の値をそのまま使う（CMYK で指定した色の `cmyk` は指定した値。XYZ を経由させると、
  リッチブラックと K だけの黒の違いが消えるため）。ほかの形を、下の近似で埋める。
- 印刷機に合わせた装置の色が要る出力は、外典を使わず、正典か外典の `xyz` から自分で作る。
- 決まった規則の変換（色の管理はしない近似）：
  - sRGB と XYZ（D50）：sRGB のガンマを外し、Bradford で D50 に移した行列で変換する（Lindbloom の値）。
  - Lab と XYZ：CIE の式（白は D50、Xn = 0.96422、Yn = 1、Zn = 0.82521）。
  - CMYK と sRGB：`r = (1 − c)(1 − k)` などの素朴な式。sRGB → CMYK は `k = 1 − max(r, g, b)` で、灰色成分を
    すべて K にする。
  - 灰色：sRGB の三つを同じ値にし、sRGB から作るときは輝度（XYZ の Y を sRGB のガンマに戻したもの）。

## 6. 独自の色空間の言い換え

```rust
impl Engine {
    /// 独自の色空間の色（`Color::Custom` の `space` と `components`）を、正典の色に言い換える関数を決める。
    pub fn set_custom_colors(&mut self, f: impl Fn(&str, &[Scaled]) -> Option<Color> + Send + Sync + 'static);
}
```

- 代わりの色（`fallback`）は入れ子でもたどる（`Icc`・`Spot`・`Custom` の中の `Custom` も）。`Box` の木なので
  必ず終わる。どの深さの `Custom` も、まず言い換えの関数で直し、直せなければその代わりの色から作る。言い換えた
  色が `Custom` なら使わない（言い換えが終わらなくなるため）。外側で作れたなら、途中で直せなかった空間は知らせ
  ない。作れなければ、たどった空間をすべて知らせる。
- 使う側が差し替えられるのは、この言い換えだけ。関数は出力先を知らない（入力の方言の知識だけで書ける）。
- 外典は、言い換えた正典の色から §5 の規則で作る。関数がない・`None` を返した・`Custom` を返したときは
  `fallback` から作り、それもなければ診断（`Message::ColorUnresolved { space }`）を返して黒にする。
- 関数を替えても段落は組み直さない（色は行の切れ目を変えない）。表示リストを作るときに呼ぶ。
- 色の表の正典（`ColorEntry::canon`）は、言い換える前の指定のまま（`Custom`）にする。独自の空間を知る出力は、
  それを読める。

## 7. 表示リスト：色の表

```rust
pub struct Layout {
    // 既存のフィールドに加えて
    /// 色の表。表示リストの `Paint::color` はこの番号。文書の中で最初に使った順に並べる。
    pub colors: Vec<ColorEntry>,
}
pub struct ColorEntry { pub canon: Color, pub apocrypha: Apocrypha }
pub struct ColorId(pub u32);
/// 表示リストの塗り・線。
pub struct Paint { pub color: ColorId, pub alpha: Scaled }
```

- `GlyphRun` に `fill: Option<Paint>` と `stroke: Option<(Paint, Sp)>`（線の太さ）を足す。
- `DisplayItem::Rule(Rect)` を `DisplayItem::Rule(RuleItem { rect, fill: Option<Paint> })` にする（互換を壊す）。
- `Wave` に `stroke: Option<Paint>` を足す。
- `None` は既定（不透明の黒）。色を使わない文書は、これまでと同じ表示リストになる（色の表は空）。
- 色の表が変われば、`LayoutDiff::colors_changed` を立てる。表示の層はそのとき全ページを描き直す（番号の指す
  色が変わるため）。
- 表示リストの構造体（`Layout`・`Page`・`GlyphRun`・`PositionedGlyph`・`PlacedObject`・`Wave`・`RuleItem`・
  `Paint`・`ColorEntry`）と書式の構造体（`InlineStyle`・`ParagraphStyle`）を `#[non_exhaustive]` にする。後の版で
  色・属性を足しても互換を壊さない。表示リストは読むだけのものなので、外から作れなくても困らない。

## 8. 表示の層

- SVG：外典の `srgb` を `fill`・`stroke` に、不透明度を `fill-opacity`・`stroke-opacity` に書く。
- Qt：外典の `srgb` から `QColor`（アルファ付き）を作る。C++ の描画関数に、矩形・字の並びごとの色を渡す。
- PDF（v0.14.0）：正典を読み、`Spot` は Separation、`Icc` は ICCBased、`Lab` は Lab、`Cmyk` は DeviceCMYK で
  書き出す。読めない正典（`Custom`）は外典の `cmyk` か `srgb` にする。

## 9. dvipdfmx との比較（参考）

- dvipdfmx は色を `color push`・`color pop` のスタックで指定し、ページごとにスタックを持つ。改ページ・浮動体・
  脚注で push と pop が別のページに分かれると、色が漏れる・戻らない問題が起きやすい。ここでは色を表示リストの
  要素ごとに付けるので、この問題は起きない。
- 使える色のモデルと書式はドライバーが決めるので、xcolor がドライバーごとに書き分ける（入力と出力の結合）。
  正典と外典に分けるのは、これを避けるため。
- 線と塗りの色を分けて持つ点（PDF の `RG`・`rg`）は取り入れる（§4 の `Stroke`）。

## 9.5 背景のベタ塗り

- `InlineStyle::background: Option<Fill>`。行の中の範囲（字の送りの全体）を、行の和文の字の大きさの枠で塗る。
  続く要素が同じ塗りなら一つの矩形にまとめ、`DisplayItem::Rule` として字より前（下）に置く。
- 込み入った背景（網・枠・角丸など）は持たない。重ねて描くもの（アンダーレイ）や表示の層に任せる。

## 10. 範囲外（後の版）

- 背景の網・枠など、ベタ塗りより込み入ったもの（重ねて描くもの・表示の層に任せる）。
- 飾りごとの色（ルビ・圏点・傍線を字と別の色にする）。
- オーバープリント・ノックアウト（v0.14.0 の PDF で決める）。
- グラデーション・パターン。
- テスト用の記法での色の指定（取り込みの後に足す）。

## 11. 試験

1. 既定の変換：sRGB の白・黒・原色と XYZ（D50）の往復、Lab の白、CMYK の黒、`Spot` の濃さ 0 が白。
   フォントの要らない単体の試験。
2. `Custom` に `fallback` がなく、言い換えの関数もなければ、診断を返して黒にする。
3. 言い換えの関数を決めると、`Custom` の外典が言い換えた色から作られ、正典は `Custom` のまま残る。段落の中間表現のキャッシュは組み直さない。
4. CMYK で指定した色の外典の `cmyk` は、指定した値のまま（K だけの黒が K だけで残る）。
5. 字の色・輪郭：`InlineStyle::fill`・`stroke` が `GlyphRun` の `fill`・`stroke` になり、同じ色は色の表に一つ。
   傍線と続けたダッシュの罫が字の塗りの色になる。
6. 色を使わない文書は、色の表が空で、表示リストがこれまでと同じ（見本の SVG が一致する）。
7. 色の表が変わると `LayoutDiff::colors_changed` が立つ。
