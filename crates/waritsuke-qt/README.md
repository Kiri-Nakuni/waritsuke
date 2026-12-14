# waritsuke-qt

WaritsukeのQtのレイヤ（cxx-qt 0.10、Qt 6）。

- `TypesetView`（QML、`import Waritsuke`）：テスト用の記法の原稿を組版スレッドで組み、`page` 番目のページを描く。
  - 原稿：`text`（空でなければ。フォントのパスは `baseDir` から）か `file`。
  - `text` の変更は `debounceMs`（既定 300 ms）の間に次の変更がなければ組む（打鍵のたびには組まない）。
  - 倍率：`scaleMode` が `"width"`（項目の幅に合わせる）・`"page"`（ページの全体を収める）・`"fixed"`
    （`zoom` px / pt）。`contentWidth`・`contentHeight` はその倍率でのページの大きさで、`Flickable` に入れるときに使う。
  - `focusBlock` はプレビューの方式で貪欲法にする段落。
- `TypesetDocument`（表示を持たない QObject）と `cpp/widget.h` の `waritsuke::TypesetWidget`（Widgets の項目）：
  同じことを Widgets で行う。文書を一つ作り、項目に渡す。倍率は `setScaleMode`・`setZoom`。
- 文字の選択：`TypesetWidget` はドラッグで本文の字を選び、Ctrl+C でコピーする（Ctrl+A でページの全体）。
  `TypesetView` は `selectionStart`・`selectionEnd` と `glyphAt(x, y)`・`copySelection()` を使い、QML の側で
  MouseArea から選ぶ（`qml/main.qml`・`examples/cpp/quick.qml`）。コピーはルビ・圏点・行末のハイフンを除き、
  段落の区切りと強制改行を改行にする。行中の式は全体を一つとして選ぶ。コピーするのは `alt`、省いた場合は
  `mode=tex` なら入力した LaTeX、ほかは MathML。
- `cpp/widget.h` の `waritsuke::renderPage`：ページを倍率を決めて `QImage` に描く。
- `cpp/paint.h`：`waritsuke::register_font`・`paint_runs`・`paint_paper`。QPainter で描く関数。
- テスト用のエディタ（`examples/editor.rs`）：左に原稿、右にプレビュー。開く・保存・ページ送り・倍率の切り替え、今のページを
  300 dpi の画像でコピー（Ctrl+Shift+C）・PNG か JPEG に書き出す（Ctrl+E）。

## ビルド

Qt 6 の開発用パッケージ、QML の実行時のモジュール（Debian・Ubuntu では `qml6-module-*` に分かれている）と、`lld`（または `mold`）が要る。cxx-qt のビルドスクリプトは、システムの `ld` が GNU ld
（bfd）なら `lld`・`gold`・`mold` の順に代わりを探すが、`gold` ではリンクに失敗する（初期化関数が見つからない）。

```bash
sudo apt install qt6-base-dev qt6-declarative-dev qt6-svg-dev lld \
  qml6-module-qtquick qml6-module-qtquick-window qml6-module-qtqml-workerscript
QMAKE=/usr/bin/qmake6 cargo run -p waritsuke-qt --example preview -- tests/fixtures/sample-tate.tex
```

## C++（CMake）から使う

`CMakeLists.txt` が C++ の Qt 6 のアプリへの入口。Rust のクレートは、cxx-qt の CMake の補助（cxx-qt-cmake 0.10.0。
手元に `CxxQt` のパッケージがなければ、構成のときに GitHub から取ってくる）と Corrosion で cargo を呼んで、
静的ライブラリとしてビルドする。要るのは Qt 6、CMake 3.24 以上、Rust のツールチェーン（1.90 以上。コードブロックの
色分けの Tree-sitter が要る）、上の `lld`。同梱の文法の著作権の表示は NOTICE にある。

```cmake
find_package(Qt6 REQUIRED COMPONENTS Core Gui Qml Quick Widgets Svg)
add_subdirectory(<waritsuke>/crates/waritsuke-qt waritsuke)
target_link_libraries(app PRIVATE Waritsuke::Qt)
```

`Waritsuke::Qt` をリンクすると、次が使える。

- QML：`import Waritsuke` の `TypesetView`・`TypesetDocument`（QML のモジュールも一緒にリンクされる）。
- C++：
  - `#include <waritsuke-qt/src/document.cxxqt.h>`：`TypesetDocument`（`setFile`・`setText`・`setBaseDir`・
    `getPageCount`・`getStatus`、シグナル `layoutChanged` など。プロパティは QML と同じ）。
  - `#include <waritsuke-qt/cpp/widget.h>`：`waritsuke::TypesetWidget`。
  - `#include <waritsuke-qt/cpp/paint.h>`：描画関数。

例（`examples/cpp`）：Widgets のアプリの `widgets.cpp` と、自分の QML から `TypesetView`
を使う `quick.cpp`・`quick.qml`。リポジトリの根で：

```bash
cmake -S crates/waritsuke-qt/examples/cpp -B build/cpp -G Ninja
cmake --build build/cpp
build/cpp/waritsuke-widgets tests/fixtures/sample-tate.tex
build/cpp/waritsuke-quick tests/fixtures/sample-tate.tex
```

コアの Rust の型（`Document`・`Layout` など）を C++ から直接使う口はない。原稿は、テスト用の記法の文字列か
ファイルで渡す。

## テスト用のエディタ

```bash
QMAKE=/usr/bin/qmake6 cargo run -p waritsuke-qt --example editor -- tests/fixtures/sample-tate.tex
```

原稿の中のフォントのパスは、原稿のフォルダからの相対で読む（無題のときは今のフォルダから）。
`WARITSUKE_EDITOR_SNAPSHOT=<PNG のパス>` を付けると、3 秒後にウィンドウと今のページの画像（名前に `-page` を
足したファイル）を保存して閉じる（確認用）。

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
