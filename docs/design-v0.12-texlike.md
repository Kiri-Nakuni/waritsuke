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
  - `stroke=色`、`strokewidth=0.03em`、`strokeopacity=…`：字の輪郭の線（既定の太さは下）。
- 略記 `\textcolor{色}{中身}`（xcolor から）。
- 色の書き方は xcolor にならう。
  - 名前：CSS の名前付きの色（148 個、`red`・`rebeccapurple` など）を持ち、sRGB として読む。
  - 色空間を指定した値：`\textcolor[rgb]{1,0,0}{…}`、`[RGB]{255,0,0}`、`[HTML]{FF0000}`、`[cmyk]{0,1,1,0}`、
    `[gray]{0.5}`、`[Lab]{50,20,-10}`、`[XYZ]{0.96,1,0.82}`。`\textstyle` では `color="rgb:1,0,0"` のように書く。
  - 混ぜる式：`red!30`（白と混ぜる）、`red!30!blue`。外典の sRGB で混ぜた色を正典にする。
  - 特色・ICC・独自の色空間は記法から書かない（API だけ）。必要になったら足す。
- 名前の付いた色の定義：フロントマターの `color = 名前 値`（`face` と同じく繰り返して足す。xcolor の
  `\definecolor` に当たる）。
- 輪郭の線の太さ `strokewidth` の既定は 0.03em（contour パッケージの `\contourlength` の既定の値）。
  コアの線は輪郭の両側に半分ずつ引くので、字の外側に出るのは 0.015em になる。
- 今の `tests/parse.rs` には `\textstyle{color=red}` を誤りとする試験があるので、入れるときに直す。

## 入れないもの

- 構造の節（special）は設計が決まってから別に書く。
- 独自の色空間の言い換えの関数は API だけにする（記法から関数は渡せない）。
