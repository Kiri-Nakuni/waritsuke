// C++ の QML のアプリから使う例：自分の QML（quick.qml）から `import Waritsuke` の TypesetView を使う。
#include <QtGui/QGuiApplication>
#include <QtQml/QQmlApplicationEngine>
#include <QtQml/QQmlContext>

int main(int argc, char* argv[])
{
    QGuiApplication app(argc, argv);
    QQmlApplicationEngine engine;
    engine.rootContext()->setContextProperty(
        QStringLiteral("sourceFile"), argc > 1 ? QString::fromLocal8Bit(argv[1]) : QString());
    engine.load(QUrl(QStringLiteral("qrc:/quick.qml")));
    if (engine.rootObjects().isEmpty()) {
        return 1;
    }
    return app.exec();
}
