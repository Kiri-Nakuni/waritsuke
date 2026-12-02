# waritsuke-qt

Waritsuke の Qt の層（cxx-qt 0.10、Qt 6）。

- `TypesetView`（QML、`import Waritsuke`）：テスト用の記法の原稿（`file`）を組版スレッドで組み、`page` 番目の
  ページを項目の幅に合わせて描く。`focusBlock` はプレビューの方式で貪欲法にする段落。
- `cpp/paint.h`：`waritsuke::register_font` と `waritsuke::paint_glyphs`。QPainter で描くので、Widgets からも使える。

## ビルド

Qt 6 の開発用パッケージと、`lld`（または `mold`）が要る。cxx-qt のビルドスクリプトは、システムの `ld` が GNU ld
（bfd）なら `lld`・`gold`・`mold` の順に代わりを探すが、`gold` ではリンクに失敗する（初期化関数が見つからない）。

```bash
sudo apt install qt6-base-dev qt6-declarative-dev lld
QMAKE=/usr/bin/qmake6 cargo run -p waritsuke-qt --example preview -- tests/fixtures/sample-tate.tex
```

## 既知の制約

- フォントの集合（`.ttc`）の 2 番目以降のフォントは、`QRawFont` がバイト列から読めないので描けない。
- 字形を一つずつ描いている（同じフォント・大きさの並びをまとめていない）。
