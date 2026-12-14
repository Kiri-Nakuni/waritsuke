#include "waritsuke-qt/cpp/widget.h"

#include <QtCore/QtMath>
#include <QtGui/QClipboard>
#include <QtGui/QGuiApplication>
#include <QtGui/QKeyEvent>
#include <QtGui/QMouseEvent>
#include <QtGui/QPainter>
#include <QtGui/QStyleHints>

namespace waritsuke {

TypesetWidget::TypesetWidget(TypesetDocument* document, QWidget* parent)
    : QWidget(parent)
    , m_document(document)
{
    setFocusPolicy(Qt::ClickFocus);
    setCursor(Qt::IBeamCursor);
    QObject::connect(m_document, &TypesetDocument::layoutChanged, this, [this] {
        // 組版の結果が変わると、字の番号は別の字を指す。
        clearSelection();
        if (m_page >= m_document->getPageCount()) {
            m_page = qMax(0, m_document->getPageCount() - 1);
        }
        relayout();
    });
}

void TypesetWidget::setPage(int page)
{
    const int next = qBound(0, page, qMax(0, m_document->getPageCount() - 1));
    if (next != m_page) {
        clearSelection();
    }
    m_page = next;
    relayout();
}

void TypesetWidget::setScaleMode(const QString& mode)
{
    m_mode = mode;
    relayout();
}

void TypesetWidget::setShowRegions(bool show)
{
    m_regions = show;
    update();
}

void TypesetWidget::setZoom(double zoom)
{
    m_zoom = zoom;
    relayout();
}

QSize TypesetWidget::sizeHint() const
{
    const double w = m_document->pageWidthPt(m_page);
    const double h = m_document->pageHeightPt(m_page);
    if (w <= 0 || h <= 0) {
        return QSize(400, 560);
    }
    return QSize(qRound(w * m_zoom), qRound(h * m_zoom));
}

void TypesetWidget::relayout()
{
    const double w = m_document->pageWidthPt(m_page);
    const double h = m_document->pageHeightPt(m_page);
    if (m_mode == QLatin1String("fixed") && w > 0) {
        setMinimumSize(qRound(w * m_zoom), qRound(h * m_zoom));
    } else if (m_mode == QLatin1String("width") && w > 0) {
        setMinimumSize(0, qRound(width() * h / w));
    } else {
        setMinimumSize(0, 0);
    }
    updateGeometry();
    update();
}

void TypesetWidget::resizeEvent(QResizeEvent* event)
{
    QWidget::resizeEvent(event);
    if (m_mode == QLatin1String("width")) {
        const double w = m_document->pageWidthPt(m_page);
        const double h = m_document->pageHeightPt(m_page);
        if (w > 0) {
            setMinimumHeight(qRound(width() * h / w));
        }
    }
}

void TypesetWidget::paintEvent(QPaintEvent*)
{
    QPainter painter(this);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.fillRect(rect(), QColor(0x80, 0x80, 0x80));
    m_document->paintPage(&painter, m_page, width(), height(), m_mode, m_zoom, m_regions);
    if (m_from >= 0) {
        m_document->paintSelection(&painter, m_page, width(), height(), m_mode, m_zoom, m_from, m_to);
    }
}

void TypesetWidget::mousePressEvent(QMouseEvent* event)
{
    if (event->button() != Qt::LeftButton) {
        QWidget::mousePressEvent(event);
        return;
    }
    m_pressPosition = event->position();
    m_anchor = m_document->glyphAt(m_page, event->position().x(), event->position().y(), width(), height(), m_mode,
                                   m_zoom);
    if (event->modifiers() & Qt::ShiftModifier && m_from >= 0) {
        // Shift を押しながらなら、前の選択の起点から伸ばす。
        m_anchor = m_from;
        mouseMoveEvent(event);
        return;
    }
    clearSelection();
}

void TypesetWidget::mouseMoveEvent(QMouseEvent* event)
{
    if (!(event->buttons() & Qt::LeftButton) || m_anchor < 0) {
        return;
    }
    const int at
        = m_document->glyphAt(m_page, event->position().x(), event->position().y(), width(), height(), m_mode, m_zoom);
    if (at < 0) {
        return;
    }
    // 式一つの中でもドラッグで選べるように、クリックとは移動距離で区別する。
    if (at == m_anchor && m_from < 0
        && (event->position() - m_pressPosition).manhattanLength() < QGuiApplication::styleHints()->startDragDistance()) {
        return;
    }
    m_from = m_anchor;
    m_to = at;
    update();
}

void TypesetWidget::keyPressEvent(QKeyEvent* event)
{
    if (event->matches(QKeySequence::Copy)) {
        copySelection();
    } else if (event->matches(QKeySequence::SelectAll)) {
        selectAll();
    } else {
        QWidget::keyPressEvent(event);
    }
}

QString TypesetWidget::selectedText() const
{
    return m_from < 0 ? QString() : m_document->selectedText(m_page, m_from, m_to);
}

void TypesetWidget::copySelection() const
{
    const QString text = selectedText();
    if (!text.isEmpty()) {
        QGuiApplication::clipboard()->setText(text);
    }
}

void TypesetWidget::selectAll()
{
    const int count = m_document->textGlyphCount(m_page);
    if (count > 0) {
        m_from = 0;
        m_to = count - 1;
        update();
    }
}

void TypesetWidget::clearSelection()
{
    if (m_from >= 0) {
        m_from = m_to = -1;
        update();
    }
}

QImage renderPage(const TypesetDocument& document, int page, double zoom)
{
    const double w = document.pageWidthPt(page);
    const double h = document.pageHeightPt(page);
    if (w <= 0 || h <= 0 || zoom <= 0) {
        return QImage();
    }
    QImage image(qCeil(w * zoom), qCeil(h * zoom), QImage::Format_RGB32);
    image.fill(Qt::white);
    // pt は TeX の pt（1/72.27 in）。dots per meter = zoom × 72.27 / 0.0254。
    const int dpm = qRound(zoom * 72.27 / 0.0254);
    image.setDotsPerMeterX(dpm);
    image.setDotsPerMeterY(dpm);
    QPainter painter(&image);
    painter.setRenderHint(QPainter::Antialiasing);
    document.paintPage(&painter, page, image.width(), image.height(), QStringLiteral("fixed"), zoom, false);
    return image;
}

} // namespace waritsuke
