import QtQuick
import Waritsuke

Window {
    id: window
    width: 600
    height: 850
    visible: true
    title: "Waritsuke プレビュー"
    color: "#808080"

    // ページの全体を窓に収める（scaleMode: "width" は幅に合わせる、"fixed" は zoom px / pt）。
    TypesetView {
        id: view
        anchors.fill: parent
        anchors.margins: 20
        anchors.bottomMargin: 30
        scaleMode: "page"
        file: Qt.application.arguments.length > 1 ? Qt.application.arguments[1] : ""
    }

    Text {
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        text: (view.pageCount > 0 ? (view.page + 1) + " / " + view.pageCount : "") + "  " + view.status
        color: "white"
    }

    Item {
        focus: true
        Keys.onLeftPressed: if (view.page + 1 < view.pageCount) view.page += 1
        Keys.onRightPressed: if (view.page > 0) view.page -= 1
    }
}
