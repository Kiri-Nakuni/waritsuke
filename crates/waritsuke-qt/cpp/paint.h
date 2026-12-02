// Waritsuke の表示リストを QPainter で描く。QML の項目（TypesetView）と Widgets の両方から使う。
#pragma once

#include <cstdint>
#include <QtGui/QPainter>
#include "rust/cxx.h"

namespace waritsuke {

struct PaintGlyph;

// フォントのバイト列を登録する。`key` はフォントの識別子。同じ `key` の二度目の登録は何もしない。
// QRawFont はバイト列から作る（Qt のフォントの選択・フォールバックには頼らない）。
void register_font(std::uint64_t key, rust::Slice<const std::uint8_t> data);

// 字形の列を描く。座標と大きさは、呼び出し側が px に直してある。
void paint_glyphs(QPainter* painter, rust::Slice<const PaintGlyph> glyphs);

} // namespace waritsuke
