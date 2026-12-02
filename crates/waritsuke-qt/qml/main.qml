import QtQuick
import QtQuick.Window
import Waritsuke

Window {
    id: window
    width: 600
    height: 850
    visible: true
    title: "Waritsuke プレビュー"
    color: "#808080"

    TypesetView {
        id: view
        anchors.centerIn: parent
        width: Math.min(parent.width - 40, (parent.height - 40) * 105 / 148)
        height: width * 148 / 105
        file: Qt.application.arguments.length > 1 ? Qt.application.arguments[1] : ""
        fillColor: "white"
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
