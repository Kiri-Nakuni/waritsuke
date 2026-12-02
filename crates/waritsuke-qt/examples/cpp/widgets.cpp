// C++ の Widgets のアプリから使う例：TypesetDocument（組版）と waritsuke::TypesetWidget（描画）。
// 左右の矢印でページを送る（縦組の順に、左が次のページ）。
#include <QtGui/QShortcut>
#include <QtWidgets/QApplication>
#include <QtWidgets/QLabel>
#include <QtWidgets/QVBoxLayout>

#include <waritsuke-qt/cpp/widget.h>
#include <waritsuke-qt/src/document.cxxqt.h>

int main(int argc, char* argv[])
{
    QApplication app(argc, argv);

    TypesetDocument document;
    if (argc > 1) {
        document.setFile(QString::fromLocal8Bit(argv[1]));
    }

    QWidget window;
    window.setWindowTitle(QStringLiteral("Waritsuke（Widgets）"));
    auto* layout = new QVBoxLayout(&window);
    auto* view = new waritsuke::TypesetWidget(&document);
    view->setScaleMode(QStringLiteral("page"));
    auto* status = new QLabel;
    layout->addWidget(view, 1);
    layout->addWidget(status);

    auto updateStatus = [&] {
        const int count = document.getPageCount();
        status->setText(QStringLiteral("%1 / %2  %3")
                            .arg(count > 0 ? view->page() + 1 : 0)
                            .arg(count)
                            .arg(document.getStatus()));
    };
    QObject::connect(&document, &TypesetDocument::layoutChanged, &window, updateStatus);
    QObject::connect(&document, &TypesetDocument::statusChanged, &window, updateStatus);

    auto* next = new QShortcut(Qt::Key_Left, &window);
    QObject::connect(next, &QShortcut::activated, &window, [&] {
        view->setPage(view->page() + 1);
        updateStatus();
    });
    auto* prev = new QShortcut(Qt::Key_Right, &window);
    QObject::connect(prev, &QShortcut::activated, &window, [&] {
        view->setPage(view->page() - 1);
        updateStatus();
    });

    window.resize(600, 850);
    window.show();
    return app.exec();
}
