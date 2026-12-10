// Waritsuke の表示リストを QPainter で描く。QML の項目（TypesetView）と Widgets の両方から使う。
#pragma once

#include <cstdint>
#include <QtGui/QPainter>
#include "rust/cxx.h"

namespace waritsuke {

struct PaintRun;
struct PaintGlyph;

// フォントのバイト列（単体のフォント）を登録する。`key` はフォントの識別子。二度目の登録は何もしない。
void register_font(std::uint64_t key, rust::Slice<const std::uint8_t> data);

// 字形の並びを描く。座標と大きさは px。回転した並びは、並びごとに一度だけ座標系を回して描く。
void paint_runs(QPainter* painter, rust::Slice<const PaintRun> runs, rust::Slice<const PaintGlyph> glyphs);

// ページの地（白い矩形）を描く。
void paint_paper(QPainter* painter, double x, double y, double width, double height, std::uint32_t color);

// 罫（塗りつぶした矩形）を描く。`rects` は px の x, y, 幅, 高さ, 色（0xAARRGGBB）を続けた列。
void paint_rules(QPainter* painter, rust::Slice<const double> rects);
// 波線を描く。`lines` は線ごとに、色（0xAARRGGBB）、太さ、点の数 n、px の点 x, y を n 個、を続けた列。
void paint_waves(QPainter* painter, rust::Slice<const double> lines);

// 選んだ字形を示す色の矩形を描く。`rects` は px の x, y, 幅, 高さ を続けた列。
void paint_selection(QPainter* painter, rust::Slice<const double> rects);

struct PaintObject;
struct PaintRegion;
struct PaintSvg;

// 外部オブジェクトを描く：画像（パスごとにキャッシュする）を縦横比を保って矩形に収める。`frames` なら枠を
// 破線で描く（確認用）。
void paint_objects(QPainter* painter, rust::Slice<const PaintObject> objects, bool frames);

// ページの領域の枠と名前を描く（確認用）。
// 構造の節の中身の SVG を、それぞれの矩形に伸ばして描く（読めない SVG は飛ばす）。
void paint_svgs(QPainter* painter, rust::Slice<const PaintSvg> svgs);
void paint_regions(QPainter* painter, rust::Slice<const PaintRegion> regions);

// クリップボードに文字列を入れる。
void set_clipboard_text(rust::Str text);

// 確認用：白地の画像に描いて PNG に保存する。
bool save_png(rust::Str path, std::int32_t width, std::int32_t height, rust::Slice<const PaintRun> runs,
              rust::Slice<const PaintGlyph> glyphs, rust::Slice<const double> rules);

} // namespace waritsuke
