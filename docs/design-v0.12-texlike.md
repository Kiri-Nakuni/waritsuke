# v0.12.0 で texlike に足す記法（メモ）

v0.12.0 でコアに入ったが、テスト用の記法（texlike）からまだ書けないものの一覧と、記法の案。決めたら
`docs/texlike.md` の表に移し、このメモは消す。

## 1. インラインの外部オブジェクトの深さ（`InlineObject::descent`）

- `\object[descent=0.3zw]{パス}`。長さの書き方は `length` と同じ。
- 書けば、箱の後ろの端を基準線からこの長さだけ後ろに置く（数式の深さ）。
- `wrap=around` とは一緒に書けない（コアが使わないので、診断を返す）。

## 2. 外部オブジェクトの種類（`Object::media`）

- `\object[media=svg]{パス}`・`\blockobject[media=…]{パス}`。値は自由な文字列で、コアは使わない。
- 省けば今までどおり `None`（表示の層が鍵から決める）。

## 3. 任意の改行位置に箱を置く（`DiscPart::Object`）

- `\disc` の三つの引数の中に、文字列と `\object[…]{パス}` を並べて書けるようにする。
  例：`a\disc{\object[length=1zw]{plus.svg}}{\object[length=1zw]{plus.svg}}{\object[length=1zw]{plus.svg}}b`
  （改行したところで演算子を繰り返す数式）。
- 引数の中に書けるのは文字列と `\object` だけ。空白は今までどおり書けない。
- `\object` の `wrap=around` は `expand` と同じに扱う（コアと同じ）。

## 4. 字の色（`InlineStyle::fill`・`stroke`）

- `\textstyle` のキーを足す。
  - `color=色`：字の塗り（傍線・打ち消し線・波線も同じ色で引く）。
  - `opacity=0.5`：塗りの不透明度（既定 1）。
  - `stroke=色`、`strokewidth=0.05zw`、`strokeopacity=…`：字の輪郭の線。`strokewidth` の既定は案として 0.05zw。
- 略記 `\textcolor{色}{中身}`（xcolor から）。
- 色の書き方（値にコンマや空白を含めるときは `"…"` で囲む）。
  - `gray 0.5`、`rgb 1 0 0`、`#ff0000`、`cmyk 0 1 1 0`、`lab 50 20 -10`、`xyz 0.96 1 0.82`
  - `spot "DIC 156" 0.8 fallback="cmyk 0 0.6 1 0"`（`fallback` は必須）
  - `icc 鍵 0.1 0.2 0.3 fallback="…"`（`fallback` は必須）
  - それ以外の名前は独自の色空間：`x-hsv 0 1 1 fallback="…"`。texlike からは言い換えの関数
    （`Engine::set_custom_colors`）を決められないので、`fallback` を書かなければ診断の後に黒になる。
- 名前の付いた色：フロントマターの `color = 名前 値` で定義し（`face` と同じく繰り返して足す）、`color=名前` で
  使う。既定の名前を持つか（`black`・`red` など）は未定。
- 今の `tests/parse.rs` には `\textstyle{color=red}` を誤りとする試験があるので、入れるときに直す。

## 5. 決めること

- 色の書き方（上の綴りでよいか、xcolor の `rgb:` 形式などに寄せるか）。
- 既定の色の名前を持つか。持つなら、どの一覧か。
- `strokewidth` の既定値。

## 入れないもの

- 構造の節（special）は設計が決まってから別に書く。
- 独自の色空間の言い換えの関数は API だけにする（記法から関数は渡せない）。
