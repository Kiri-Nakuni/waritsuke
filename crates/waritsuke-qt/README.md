# waritsuke-qt

Waritsuke の Qt の層（cxx-qt 0.10、Qt 6）。

- `TypesetView`（QML、`import Waritsuke`）：テスト用の記法の原稿（`file`）を組版スレッドで組み、`page` 番目の
  ページを項目の幅に合わせて描く。`focusBlock` はプレビューの方式で貪欲法にする段落。
- `cpp/paint.h`：`waritsuke::register_font` と `waritsuke::paint_glyphs`。QPainter で描くので、Widgets からも使える。

## ビルド

Qt 6 の開発用パッケージ、QML の実行時のモジュール（Debian・Ubuntu では `qml6-module-*` に分かれている）と、`lld`（または `mold`）が要る。cxx-qt のビルドスクリプトは、システムの `ld` が GNU ld
（bfd）なら `lld`・`gold`・`mold` の順に代わりを探すが、`gold` ではリンクに失敗する（初期化関数が見つからない）。

```bash
sudo apt install qt6-base-dev qt6-declarative-dev lld \
  qml6-module-qtquick qml6-module-qtquick-window qml6-module-qtqml-workerscript
QMAKE=/usr/bin/qmake6 cargo run -p waritsuke-qt --example preview -- tests/fixtures/sample-tate.tex
```

## 確認用

```bash
QT_QPA_PLATFORM=offscreen QMAKE=/usr/bin/qmake6 cargo run -p waritsuke-qt --example snapshot -- tests/fixtures/sample-tate.tex out
```

QML のプレビューと同じ描画関数（`paint_runs`）で、各ページを PNG に描く。

## 設計の前提

- フォントの切り替えは稀（文書ごとに数種類）とする。字形は、同じフォント・大きさ・向きの並びごとに一つの
  `QGlyphRun` で描き、回転した並びは並びごとに一度だけ座標系を回す。`QRawFont` は（フォント、大きさ）の組ごとに
  キャッシュする。
- フォントの集合（`.ttc`）は、描画の側で単体のフォントに組み直してから `QRawFont` に渡す（`sfnt.rs`）。
