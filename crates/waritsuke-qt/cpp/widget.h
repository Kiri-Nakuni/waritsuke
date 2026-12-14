// Widgets の項目：TypesetDocument の組版の結果の一ページを描く。
#pragma once

#include <QtCore/QString>
#include <QtGui/QImage>
#include <QtWidgets/QWidget>

#include "waritsuke-qt/src/document.cxxqt.h"

namespace waritsuke {

// `document` の `page` 番目のページを描く。本文の字はマウスで選べ、Ctrl+C（コピー）でクリップボードに入れる
// （Ctrl+A でページの全体を選ぶ）。倍率は `scaleMode`：
//   "width"（幅に合わせる。高さはページの縦横比から決まる）、"page"（ページの全体を収める）、
//   "fixed"（`zoom` px / pt。最小の大きさをページの大きさにするので、QScrollArea に入れて使う）。
// 文書は所有しない（文書のほうが長く生きること）。
class TypesetWidget : public QWidget {
public:
    explicit TypesetWidget(TypesetDocument* document, QWidget* parent = nullptr);

    int page() const { return m_page; }
    void setPage(int page);
    QString scaleMode() const { return m_mode; }
    void setScaleMode(const QString& mode);
    double zoom() const { return m_zoom; }
    void setZoom(double zoom);
    // ページの領域（公開情報：紙・版面・段・ノンブル）の枠と名前を重ねて描くか。
    bool showRegions() const { return m_regions; }
    void setShowRegions(bool show);

    QSize sizeHint() const override;

    // 選んだ字の文字列（選んでいなければ空）。
    QString selectedText() const;
    // 選んだ字の文字列をクリップボードに入れる。
    void copySelection() const;
    // ページの本文の字をすべて選ぶ。
    void selectAll();
    void clearSelection();

protected:
    void paintEvent(QPaintEvent* event) override;
    void resizeEvent(QResizeEvent* event) override;
    void mousePressEvent(QMouseEvent* event) override;
    void mouseMoveEvent(QMouseEvent* event) override;
    void keyPressEvent(QKeyEvent* event) override;

private:
    // 倍率や組版の結果が変わったら、最小の大きさを決め直して描き直す。
    void relayout();

    TypesetDocument* m_document;
    int m_page = 0;
    QString m_mode = QStringLiteral("width");
    double m_zoom = 1.0;
    bool m_regions = false;
    // 選択：押したときの字と、今の字（ページの中の本文の字の番号）。-1 は選んでいない。
    QPointF m_pressPosition;
    int m_anchor = -1;
    int m_from = -1;
    int m_to = -1;
};

// `document` の `page` 番目のページを、倍率 `zoom`（px / pt。pt は TeX の pt で、72.27 dpi のとき 1）の画像に描く（白地）。ページがなければ
// 空の画像。画像の解像度（dots per meter）は倍率に合わせる。
QImage renderPage(const TypesetDocument& document, int page, double zoom);

} // namespace waritsuke
