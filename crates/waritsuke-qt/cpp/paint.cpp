#include "waritsuke-qt/cpp/paint.h"
#include "waritsuke-qt/src/paint.cxx.h"

#include <QtCore/QHash>
#include <QtCore/QString>
#include <QtGui/QClipboard>
#include <QtGui/QGlyphRun>
#include <QtGui/QGuiApplication>
#include <QtGui/QFont>
#include <QtGui/QImage>
#include <QtCore/QtMath>
#include <algorithm>
#include <cmath>
#include <QtGui/QPen>
#include <QtGui/QPainterPath>
#include <QtGui/QRawFont>
#include <QtSvg/QSvgRenderer>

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
    for (const PaintRun& r : runs) {
        const QColor fill = QColor::fromRgba(r.fill);
        painter->setPen(fill);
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
            // 時計回りに 90° 回した座標系では、ページの (x, y) は (y, -x) になる。伸縮した座標系では倍率で割る。
            QPointF p = r.rotated ? QPointF(g.y, -g.x) : QPointF(g.x, g.y);
            positions.append(QPointF(p.x() / r.x_scale, p.y() / r.y_scale));
        }
        QGlyphRun run;
        run.setRawFont(raw);
        run.setGlyphIndexes(ids);
        run.setPositions(positions);
        const bool transformed = r.rotated || r.x_scale != 1.0 || r.y_scale != 1.0;
        if (transformed) {
            painter->save();
            if (r.rotated) {
                painter->rotate(90);
            }
            painter->scale(r.x_scale, r.y_scale);
        }
        // 大きい字（装置の上で 48px を超える）は、Qt が字形のキャッシュを使わずに描く経路で字が消えることがある
        // （300dpi の画像の大きい見出しなど）。字の輪郭をパスにして塗る。
        const QTransform& t = painter->deviceTransform();
        const double device = r.size * qSqrt(qAbs(t.determinant()));
        if (device > 48.0) {
            painter->save();
            painter->setRenderHint(QPainter::Antialiasing);
            for (qsizetype k = 0; k < ids.size(); ++k) {
                painter->fillPath(raw.pathForGlyph(ids[k]).translated(positions[k]), fill);
            }
            painter->restore();
        } else {
            painter->drawGlyphRun(QPointF(0, 0), run);
        }
        // 字の輪郭の線（太さは伸縮する前の座標系の px）。
        if (r.stroke_width > 0.0) {
            painter->save();
            painter->setRenderHint(QPainter::Antialiasing);
            const double grow = std::max(std::abs(r.x_scale), std::abs(r.y_scale));
            painter->setPen(QPen(QColor::fromRgba(r.stroke), r.stroke_width / (grow > 0.0 ? grow : 1.0)));
            painter->setBrush(Qt::NoBrush);
            for (qsizetype k = 0; k < ids.size(); ++k) {
                painter->drawPath(raw.pathForGlyph(ids[k]).translated(positions[k]));
            }
            painter->restore();
        }
        if (transformed) {
            painter->restore();
        }
    }
}

void paint_paper(QPainter* painter, double x, double y, double width, double height, std::uint32_t color)
{
    // 白い紙に、地の色（不透明度つき）を重ねる。
    painter->fillRect(QRectF(x, y, width, height), Qt::white);
    painter->fillRect(QRectF(x, y, width, height), QColor::fromRgba(static_cast<QRgb>(color)));
}

void paint_rules(QPainter* painter, rust::Slice<const double> rects)
{
    for (std::size_t i = 0; i + 4 < rects.size(); i += 5) {
        const QColor color = QColor::fromRgba(static_cast<QRgb>(rects[i + 4]));
        painter->fillRect(QRectF(rects[i], rects[i + 1], rects[i + 2], rects[i + 3]), color);
    }
}

void paint_waves(QPainter* painter, rust::Slice<const double> lines)
{
    painter->save();
    for (std::size_t i = 0; i + 2 < lines.size();) {
        const QColor color = QColor::fromRgba(static_cast<QRgb>(lines[i]));
        const double width = lines[i + 1];
        const auto n = static_cast<std::size_t>(lines[i + 2]);
        i += 3;
        if (i + 2 * n > lines.size()) {
            break;
        }
        QPainterPath path;
        for (std::size_t k = 0; k < n; ++k) {
            const QPointF p(lines[i + 2 * k], lines[i + 2 * k + 1]);
            if (k == 0) {
                path.moveTo(p);
            } else {
                path.lineTo(p);
            }
        }
        i += 2 * n;
        painter->setPen(QPen(color, width, Qt::SolidLine, Qt::FlatCap, Qt::RoundJoin));
        painter->setBrush(Qt::NoBrush);
        painter->drawPath(path);
    }
    painter->restore();
}

void paint_selection(QPainter* painter, rust::Slice<const double> rects)
{
    const QColor color(0x33, 0x88, 0xff, 0x50);
    for (std::size_t i = 0; i + 3 < rects.size(); i += 4) {
        painter->fillRect(QRectF(rects[i], rects[i + 1], rects[i + 2], rects[i + 3]), color);
    }
}

void paint_objects(QPainter* painter, rust::Slice<const PaintObject> objects, bool frames)
{
    // パス → 読み込んだ画像（読めなければ空の画像）。
    static QHash<QString, QImage> images;
    painter->save();
    for (const auto& o : objects) {
        const QRectF rect(o.x, o.y, o.width, o.height);
        const QString path = QString::fromUtf8(o.path.data(), static_cast<qsizetype>(o.path.size()));
        auto it = images.find(path);
        if (it == images.end()) {
            it = images.insert(path, QImage(path));
        }
        if (!it->isNull()) {
            painter->save();
            if (o.clip_width >= 0) {
                painter->setClipRect(QRectF(o.clip_x, o.clip_y, o.clip_width, o.clip_height), Qt::IntersectClip);
            }
            QSizeF size = it->size();
            size.scale(rect.size(), Qt::KeepAspectRatio);
            QRectF target(QPointF(), size);
            target.moveCenter(rect.center());
            painter->drawImage(target, *it);
            painter->restore();
        }
        if (!frames) {
            continue;
        }
        painter->setPen(QPen(QColor(0x80, 0x80, 0x80), 0, Qt::DashLine));
        painter->setBrush(Qt::NoBrush);
        painter->drawRect(rect);
    }
    painter->restore();
}

void paint_svgs(QPainter* painter, rust::Slice<const PaintSvg> svgs)
{
    for (const auto& s : svgs) {
        QSvgRenderer renderer(QByteArray(s.svg.data(), static_cast<qsizetype>(s.svg.size())));
        if (!renderer.isValid()) {
            continue;
        }
        renderer.setAspectRatioMode(Qt::IgnoreAspectRatio);
        renderer.render(painter, QRectF(s.x, s.y, s.width, s.height));
    }
}

void paint_regions(QPainter* painter, rust::Slice<const PaintRegion> regions)
{
    static const QColor colors[] = {QColor(0x88, 0x88, 0x88), QColor(0xdd, 0x33, 0x33), QColor(0x33, 0x66, 0xcc),
                                    QColor(0x33, 0x99, 0x33), QColor(0xcc, 0x66, 0xcc)};
    painter->save();
    QFont font = painter->font();
    font.setPixelSize(10);
    painter->setFont(font);
    std::size_t k = 0;
    for (const auto& r : regions) {
        const QColor color = colors[k % 5];
        painter->setPen(QPen(color, 1));
        painter->setBrush(Qt::NoBrush);
        painter->drawRect(QRectF(r.x, r.y, r.width, r.height));
        // 名前は枠の左上の内側。同じ位置の領域（版面と段）が重ならないよう、一つおきに一行ずらす。
        const QString label = QString::fromUtf8(r.label.data(), static_cast<qsizetype>(r.label.size()));
        painter->drawText(QPointF(r.x + 2, r.y + 11 + 12 * (k % 2)), label);
        ++k;
    }
    painter->restore();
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
