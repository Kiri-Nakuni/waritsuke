#include "waritsuke-qt/cpp/paint.h"
#include "waritsuke-qt/src/paint.cxx.h"

#include <QtCore/QHash>
#include <QtGui/QGlyphRun>
#include <QtGui/QRawFont>

namespace waritsuke {

namespace {
// フォントの識別子 → QRawFont。FontData のバイト列から作る派生物（取得元は Rust の側）。
QHash<std::uint64_t, QRawFont>& fonts()
{
    static QHash<std::uint64_t, QRawFont> map;
    return map;
}
}

void register_font(std::uint64_t key, rust::Slice<const std::uint8_t> data)
{
    if (fonts().contains(key)) {
        return;
    }
    QByteArray bytes(reinterpret_cast<const char*>(data.data()), static_cast<qsizetype>(data.size()));
    fonts().insert(key, QRawFont(bytes, 12.0));
}

void paint_glyphs(QPainter* painter, rust::Slice<const PaintGlyph> glyphs)
{
    painter->setPen(Qt::black);
    for (const PaintGlyph& g : glyphs) {
        auto it = fonts().find(g.font);
        if (it == fonts().end()) {
            continue;
        }
        QRawFont raw = *it;
        raw.setPixelSize(g.size);
        QGlyphRun run;
        run.setRawFont(raw);
        run.setGlyphIndexes({ g.id });
        run.setPositions({ QPointF(0, 0) });
        painter->save();
        painter->translate(g.x, g.y);
        if (g.rotated) {
            painter->rotate(90);
        }
        painter->drawGlyphRun(QPointF(0, 0), run);
        painter->restore();
    }
}

} // namespace waritsuke
