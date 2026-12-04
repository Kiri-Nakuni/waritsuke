#include "waritsuke-qt/cpp/editor.h"

#include <QtCore/QDir>
#include <QtCore/QFile>
#include <QtCore/QFileInfo>
#include <QtCore/QStringConverter>
#include <QtCore/QTextStream>
#include <QtCore/QTimer>
#include <QtGui/QAction>
#include <QtGui/QClipboard>
#include <QtGui/QCloseEvent>
#include <QtGui/QFontDatabase>
#include <QtGui/QKeySequence>
#include <QtWidgets/QApplication>
#include <QtWidgets/QComboBox>
#include <QtWidgets/QDoubleSpinBox>
#include <QtWidgets/QFileDialog>
#include <QtWidgets/QLabel>
#include <QtWidgets/QMainWindow>
#include <QtWidgets/QMessageBox>
#include <QtWidgets/QPlainTextEdit>
#include <QtWidgets/QScrollArea>
#include <QtWidgets/QSplitter>
#include <QtWidgets/QStatusBar>
#include <QtWidgets/QToolBar>

#include "waritsuke-qt/cpp/widget.h"

namespace waritsuke {

namespace {

// 新しい原稿のひな形。フォントのパスは環境に合わせて書き換える。
const char* const TEMPLATE = R"(---
direction = tate
fontsize = 13Q
chars = 20
lines = 10
baselineskip = 22H
paper = 105mm x 148mm
head = 18mm
gutter = 15mm
jafont = /usr/local/texlive/2026/texmf-dist/fonts/opentype/public/haranoaji/HaranoAjiMincho-Regular.otf
font = /usr/local/texlive/2026/texmf-dist/fonts/opentype/public/tex-gyre/texgyretermes-regular.otf
---
ここに本文を書く。\ruby{割注}{わり/ちゅう}や\tatechuyoko{12}も使える。
)";

// 画像に描くときの解像度（dpi）。
constexpr double IMAGE_DPI = 300.0;

// 原稿の `line` 行目（0 始まり）が、本文の何番目の段落か。空行・フロントマターなら -1。
// 段落は空行で区切る（テスト用の記法と同じ）。
int paragraph_at(const QString& text, int line)
{
    const QStringList lines = text.split(QLatin1Char('\n'));
    int k = 0;
    // フロントマター（先頭の `---` から次の `---` まで）を飛ばす。
    if (!lines.isEmpty() && lines[0].trimmed() == QLatin1String("---")) {
        k = 1;
        while (k < lines.size() && lines[k].trimmed() != QLatin1String("---")) {
            ++k;
        }
        ++k;
    }
    if (line < k) {
        return -1;
    }
    int index = -1;
    bool inside = false;
    for (int i = k; i <= line && i < lines.size(); ++i) {
        if (lines[i].trimmed().isEmpty()) {
            inside = false;
        } else if (!inside) {
            ++index;
            inside = true;
        }
    }
    return inside ? index : -1;
}

class EditorWindow : public QMainWindow {
public:
    explicit EditorWindow(const QString& path)
    {
        m_document = new TypesetDocument();
        m_document->setParent(this);
        m_edit = new QPlainTextEdit;
        m_edit->setLineWrapMode(QPlainTextEdit::WidgetWidth);
        m_view = new TypesetWidget(m_document);
        auto* scroll = new QScrollArea;
        scroll->setWidget(m_view);
        scroll->setWidgetResizable(true);
        scroll->setAlignment(Qt::AlignCenter);
        scroll->setBackgroundRole(QPalette::Dark);
        auto* split = new QSplitter;
        split->addWidget(m_edit);
        split->addWidget(scroll);
        split->setStretchFactor(0, 1);
        split->setStretchFactor(1, 1);
        setCentralWidget(split);

        auto* bar = addToolBar(QStringLiteral("ファイル"));
        bar->addAction(QStringLiteral("開く"), QKeySequence::Open, this, [this] { open(); });
        bar->addAction(QStringLiteral("保存"), QKeySequence::Save, this, [this] { save(false); });
        bar->addAction(QStringLiteral("名前を付けて保存"), QKeySequence::SaveAs, this, [this] { save(true); });
        bar->addSeparator();
        // 縦組の本は右から左へ進むので、「次」を左に置く。
        bar->addAction(QStringLiteral("◀ 次"), QKeySequence(Qt::CTRL | Qt::Key_PageDown), this,
                       [this] { m_view->setPage(m_view->page() + 1); updateStatus(); });
        bar->addAction(QStringLiteral("前 ▶"), QKeySequence(Qt::CTRL | Qt::Key_PageUp), this,
                       [this] { m_view->setPage(m_view->page() - 1); updateStatus(); });
        bar->addSeparator();
        auto* mode = new QComboBox;
        mode->addItem(QStringLiteral("幅に合わせる"), QStringLiteral("width"));
        mode->addItem(QStringLiteral("ページ全体"), QStringLiteral("page"));
        mode->addItem(QStringLiteral("倍率を指定"), QStringLiteral("fixed"));
        bar->addWidget(mode);
        auto* zoom = new QDoubleSpinBox;
        zoom->setRange(25, 800);
        zoom->setSingleStep(25);
        zoom->setSuffix(QStringLiteral(" %"));
        zoom->setValue(150);
        zoom->setEnabled(false);
        bar->addWidget(zoom);
        // 倍率の 100 % は 1 pt = 1 px。
        QObject::connect(mode, &QComboBox::currentIndexChanged, this, [this, mode, zoom](int) {
            const QString m = mode->currentData().toString();
            zoom->setEnabled(m == QLatin1String("fixed"));
            m_view->setZoom(zoom->value() / 100.0);
            m_view->setScaleMode(m);
        });
        QObject::connect(zoom, &QDoubleSpinBox::valueChanged, this, [this](double v) { m_view->setZoom(v / 100.0); });
        bar->addSeparator();
        // ページの領域（公開情報）の枠と名前。`\overlay` の `anchor`・`left` などに書く名前と位置を確かめる。
        auto* regions = bar->addAction(QStringLiteral("領域"), QKeySequence(Qt::CTRL | Qt::Key_R), this,
                                       [this](bool on) { m_view->setShowRegions(on); });
        regions->setCheckable(true);
        bar->addSeparator();
        bar->addAction(QStringLiteral("画像をコピー"), QKeySequence(Qt::CTRL | Qt::SHIFT | Qt::Key_C), this,
                       [this] { copyImage(); });
        bar->addAction(QStringLiteral("画像に書き出す"), QKeySequence(Qt::CTRL | Qt::Key_E), this,
                       [this] { exportImage(); });

        m_pageLabel = new QLabel;
        statusBar()->addPermanentWidget(m_pageLabel);
        m_message = new QLabel;
        m_message->setTextInteractionFlags(Qt::TextSelectableByMouse);
        statusBar()->addWidget(m_message, 1);

        QObject::connect(m_edit, &QPlainTextEdit::textChanged, this, [this] {
            m_document->setText(m_edit->toPlainText());
            setWindowModified(true);
        });
        QObject::connect(m_edit, &QPlainTextEdit::cursorPositionChanged, this, [this] {
            const int line = m_edit->textCursor().blockNumber();
            const int block = paragraph_at(m_edit->toPlainText(), line);
            if (block != m_document->getFocusBlock()) {
                m_document->setFocusBlock(block);
            }
        });
        QObject::connect(m_document, &TypesetDocument::statusChanged, this, [this] { updateStatus(); });
        QObject::connect(m_document, &TypesetDocument::layoutChanged, this, [this] { updateStatus(); });

        resize(1400, 900);
        split->setSizes({ 700, 700 });
        if (path.isEmpty()) {
            setPath(QString());
            m_document->setBaseDir(QDir::currentPath());
            m_edit->setPlainText(QString::fromUtf8(TEMPLATE));
        } else {
            load(path);
        }
        setWindowModified(false);
    }

    // 確認用：ウィンドウを `path` に、今のページの画像（書き出しと同じもの）を `path` の名前に `-page` を足した
    // ファイルに保存する。
    void saveSnapshot(const QString& path)
    {
        grab().save(path);
        const QFileInfo info(path);
        pageImage().save(info.absolutePath() + QLatin1Char('/') + info.completeBaseName() + QStringLiteral("-page.")
                         + info.suffix());
    }

protected:
    void closeEvent(QCloseEvent* event) override
    {
        if (confirmDiscard()) {
            event->accept();
        } else {
            event->ignore();
        }
    }

private:
    void setPath(const QString& path)
    {
        m_path = path;
        const QString name = path.isEmpty() ? QStringLiteral("無題") : QFileInfo(path).fileName();
        setWindowTitle(name + QStringLiteral("[*] — Waritsuke"));
        // 原稿の中のフォントのパスは、原稿のフォルダからの相対で読む。
        m_document->setBaseDir(path.isEmpty() ? QDir::currentPath() : QFileInfo(path).absolutePath());
    }

    void load(const QString& path)
    {
        QFile file(path);
        if (!file.open(QIODevice::ReadOnly | QIODevice::Text)) {
            QMessageBox::warning(this, QStringLiteral("開けない"), path + QStringLiteral("：") + file.errorString());
            return;
        }
        setPath(path);
        m_edit->setPlainText(QString::fromUtf8(file.readAll()));
        setWindowModified(false);
    }

    void open()
    {
        if (!confirmDiscard()) {
            return;
        }
        const QString path = QFileDialog::getOpenFileName(this, QStringLiteral("原稿を開く"), QFileInfo(m_path).absolutePath(),
                                                          QStringLiteral("原稿 (*.tex *.txt);;すべて (*)"));
        if (!path.isEmpty()) {
            load(path);
        }
    }

    bool save(bool ask)
    {
        QString path = m_path;
        if (ask || path.isEmpty()) {
            path = QFileDialog::getSaveFileName(this, QStringLiteral("原稿を保存"), path, QStringLiteral("原稿 (*.tex)"));
            if (path.isEmpty()) {
                return false;
            }
        }
        QFile file(path);
        if (!file.open(QIODevice::WriteOnly | QIODevice::Truncate | QIODevice::Text)) {
            QMessageBox::warning(this, QStringLiteral("保存できない"), path + QStringLiteral("：") + file.errorString());
            return false;
        }
        file.write(m_edit->toPlainText().toUtf8());
        setPath(path);
        setWindowModified(false);
        return true;
    }

    // 今のページの画像（IMAGE_DPI）。ページがなければ知らせて空の画像。
    QImage pageImage()
    {
        const QImage image = renderPage(*m_document, m_view->page(), IMAGE_DPI / 72.27);
        if (image.isNull()) {
            statusBar()->showMessage(QStringLiteral("描くページがない"), 3000);
        }
        return image;
    }

    void copyImage()
    {
        const QImage image = pageImage();
        if (!image.isNull()) {
            QApplication::clipboard()->setImage(image);
            statusBar()->showMessage(QStringLiteral("%1 ページ目を画像でコピーした").arg(m_view->page() + 1), 3000);
        }
    }

    void exportImage()
    {
        const QImage image = pageImage();
        if (image.isNull()) {
            return;
        }
        const QFileInfo info(m_path);
        const QString base = m_path.isEmpty() ? QDir::current().filePath(QStringLiteral("無題"))
                                              : info.absolutePath() + QLatin1Char('/') + info.completeBaseName();
        const QString suggested = QStringLiteral("%1-%2.png").arg(base).arg(m_view->page() + 1);
        const QString path = QFileDialog::getSaveFileName(this, QStringLiteral("ページを画像に書き出す"), suggested,
                                                          QStringLiteral("PNG (*.png);;JPEG (*.jpg *.jpeg)"));
        if (path.isEmpty()) {
            return;
        }
        if (!image.save(path)) {
            QMessageBox::warning(this, QStringLiteral("書き出せない"), path);
            return;
        }
        statusBar()->showMessage(path + QStringLiteral(" に書き出した"), 3000);
    }

    // 保存していない変更を捨ててよいか。
    bool confirmDiscard()
    {
        if (!isWindowModified()) {
            return true;
        }
        const auto answer = QMessageBox::question(this, QStringLiteral("保存していない変更"),
                                                  QStringLiteral("変更を保存しますか。"),
                                                  QMessageBox::Save | QMessageBox::Discard | QMessageBox::Cancel);
        if (answer == QMessageBox::Save) {
            return save(false);
        }
        return answer == QMessageBox::Discard;
    }

    void updateStatus()
    {
        const int pages = m_document->getPageCount();
        m_pageLabel->setText(pages > 0 ? QStringLiteral("%1 / %2 ページ").arg(m_view->page() + 1).arg(pages) : QString());
        const QString status = m_document->getStatus();
        m_message->setText(status.isEmpty() ? QStringLiteral("組版済み") : status.section(QLatin1Char('\n'), 0, 0));
        m_message->setToolTip(status);
    }

    TypesetDocument* m_document;
    QPlainTextEdit* m_edit;
    TypesetWidget* m_view;
    QLabel* m_pageLabel;
    QLabel* m_message;
    QString m_path;
};

} // namespace

std::int32_t run_editor(rust::Str path)
{
    static int argc = 1;
    static char name[] = "waritsuke-editor";
    static char* argv[] = { name, nullptr };
    QApplication app(argc, argv);
    EditorWindow window(QString::fromUtf8(path.data(), static_cast<qsizetype>(path.size())));
    window.show();
    // 確認用：WARITSUKE_EDITOR_SNAPSHOT に PNG のパスがあれば、組版を待ってからウィンドウと今のページの画像を
    // 保存して閉じる。
    const QString snapshot = qEnvironmentVariable("WARITSUKE_EDITOR_SNAPSHOT");
    if (!snapshot.isEmpty()) {
        QTimer::singleShot(3000, &window, [&] {
            window.saveSnapshot(snapshot);
            app.quit();
        });
    }
    return app.exec();
}

} // namespace waritsuke
