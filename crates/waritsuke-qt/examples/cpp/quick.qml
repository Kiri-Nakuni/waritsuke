import QtQuick
import Waritsuke

Window {
    width: 600
    height: 850
    visible: true
    title: "Waritsuke（QML）"
    color: "#808080"

    TypesetView {
        id: view
        anchors.fill: parent
        anchors.margins: 20
        anchors.bottomMargin: 30
        scaleMode: "page"
        file: sourceFile
        focus: true
        Keys.onLeftPressed: if (view.page + 1 < view.pageCount) view.page += 1
        Keys.onRightPressed: if (view.page > 0) view.page -= 1
    }

    Text {
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        text: (view.pageCount > 0 ? (view.page + 1) + " / " + view.pageCount : "") + "  " + view.status
        color: "white"
    }
}
