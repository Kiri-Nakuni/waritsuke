#include "waritsuke-qt/cpp/paint.h"
#include "waritsuke-qt/src/paint.cxx.h"

#include <QtCore/QHash>
#include <QtCore/QString>
#include <QtGui/QClipboard>
#include <QtGui/QGlyphRun>
#include <QtGui/QGuiApplication>
#include <QtGui/QImage>
#include <QtGui/QRawFont>

namespace waritsuke {

namespace {
// フォントの識別子 → バイト列から作った QRawFont（取得元は Rust の側の FontData。これは派生物）。
QHash<std::uint64_t, QRawFont>& fonts()
{
    static QHash<std::uint64_t, QRawFont> map;
    return map;
}

// （フォント、大きさ）→ 大きさを設定した QRawFont。フォントの切り替えは稀なので、組の数は少ない。
QRawFont sized(std::uint64_t key, double size)
{
    static QHash<QPair<std::uint64_t, qint64>, QRawFont> cache;
    const auto k = qMakePair(key, qRound64(size * 64));
    auto it = cache.find(k);
    if (it != cache.end()) {
        return *it;
    }
    auto base = fonts().find(key);
    if (base == fonts().end()) {
        return QRawFont();
    }
    QRawFont raw = *base;
    raw.setPixelSize(size);
    cache.insert(k, raw);
    return raw;
}
}

void register_font(std::uint64_t key, rust::Slice<const std::uint8_t> data)
{
    if (fonts().contains(key)) {
        return;
    }
    QByteArray bytes(reinterpret_cast<const char*>(data.data()), static_cast<qsizetype>(data.size()));
    // ヒンティングはしない：字形の線を画素に寄せると、組んだ位置（と罫）からずれる。プレビューの字は組んだ位置に
    // 正しく置く（続けたダッシュの間の罫と、字の線がそろう）。
    fonts().insert(key, QRawFont(bytes, 12.0, QFont::PreferNoHinting));
}

void paint_runs(QPainter* painter, rust::Slice<const PaintRun> runs, rust::Slice<const PaintGlyph> glyphs)
{
    painter->setPen(Qt::black);
    for (const PaintRun& r : runs) {
        QRawFont raw = sized(r.font, r.size);
        if (!raw.isValid()) {
            continue;
        }
        QList<quint32> ids;
        QList<QPointF> positions;
        ids.reserve(static_cast<qsizetype>(r.len));
        positions.reserve(static_cast<qsizetype>(r.len));
        for (std::size_t k = r.start; k < r.start + r.len; ++k) {
            const PaintGlyph& g = glyphs[k];
            ids.append(g.id);
            // 時計回りに 90° 回した座標系では、ページの (x, y) は (y, -x) になる。横に縮めた座標系では x を倍率で割る。
            QPointF p = r.rotated ? QPointF(g.y, -g.x) : QPointF(g.x, g.y);
            positions.append(QPointF(p.x() / r.x_scale, p.y()));
        }
        QGlyphRun run;
        run.setRawFont(raw);
        run.setGlyphIndexes(ids);
        run.setPositions(positions);
        const bool transformed = r.rotated || r.x_scale != 1.0;
        if (transformed) {
            painter->save();
            if (r.rotated) {
                painter->rotate(90);
            }
            painter->scale(r.x_scale, 1.0);
        }
        painter->drawGlyphRun(QPointF(0, 0), run);
        if (transformed) {
            painter->restore();
        }
    }
}

void paint_paper(QPainter* painter, double x, double y, double width, double height)
{
    painter->fillRect(QRectF(x, y, width, height), Qt::white);
}

void paint_rules(QPainter* painter, rust::Slice<const double> rects)
{
    for (std::size_t i = 0; i + 3 < rects.size(); i += 4) {
        painter->fillRect(QRectF(rects[i], rects[i + 1], rects[i + 2], rects[i + 3]), Qt::black);
    }
}

void paint_selection(QPainter* painter, rust::Slice<const double> rects)
{
    const QColor color(0x33, 0x88, 0xff, 0x50);
    for (std::size_t i = 0; i + 3 < rects.size(); i += 4) {
        painter->fillRect(QRectF(rects[i], rects[i + 1], rects[i + 2], rects[i + 3]), color);
    }
}

void set_clipboard_text(rust::Str text)
{
    QGuiApplication::clipboard()->setText(QString::fromUtf8(text.data(), static_cast<qsizetype>(text.size())));
}

bool save_png(rust::Str path, std::int32_t width, std::int32_t height, rust::Slice<const PaintRun> runs,
              rust::Slice<const PaintGlyph> glyphs, rust::Slice<const double> rules)
{
    QImage image(width, height, QImage::Format_ARGB32);
    image.fill(Qt::white);
    {
        QPainter painter(&image);
        painter.setRenderHint(QPainter::Antialiasing);
        paint_runs(&painter, runs, glyphs);
        paint_rules(&painter, rules);
    }
    return image.save(QString::fromUtf8(path.data(), static_cast<qsizetype>(path.size())), "PNG");
}

} // namespace waritsuke
