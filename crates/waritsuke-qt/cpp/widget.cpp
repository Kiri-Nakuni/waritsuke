#include "waritsuke-qt/cpp/widget.h"

#include <QtGui/QPainter>

namespace waritsuke {

TypesetWidget::TypesetWidget(TypesetDocument* document, QWidget* parent)
    : QWidget(parent)
    , m_document(document)
{
    QObject::connect(m_document, &TypesetDocument::layoutChanged, this, [this] {
        if (m_page >= m_document->getPageCount()) {
            m_page = qMax(0, m_document->getPageCount() - 1);
        }
        relayout();
    });
}

void TypesetWidget::setPage(int page)
{
    m_page = qBound(0, page, qMax(0, m_document->getPageCount() - 1));
    relayout();
}

void TypesetWidget::setScaleMode(const QString& mode)
{
    m_mode = mode;
    relayout();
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
    m_document->paintPage(&painter, m_page, width(), height(), m_mode, m_zoom);
}

} // namespace waritsuke
