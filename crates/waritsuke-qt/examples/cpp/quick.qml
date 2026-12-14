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

        // 本文の字をドラッグで選び、Ctrl+C でコピーする（Ctrl+A でページの全体）。
        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.IBeamCursor
            property int anchorGlyph: -1
            property point pressPosition
            onPressed: (mouse) => {
                pressPosition = Qt.point(mouse.x, mouse.y)
                anchorGlyph = view.glyphAt(mouse.x, mouse.y)
                view.selectionStart = -1
                view.selectionEnd = -1
            }
            onPositionChanged: (mouse) => {
                const at = view.glyphAt(mouse.x, mouse.y)
                const distance = Math.abs(mouse.x - pressPosition.x) + Math.abs(mouse.y - pressPosition.y)
                if (anchorGlyph < 0 || at < 0 || (at === anchorGlyph && view.selectionStart < 0
                        && distance < Qt.styleHints.startDragDistance))
                    return
                view.selectionStart = anchorGlyph
                view.selectionEnd = at
            }
        }
        Shortcut {
            sequence: StandardKey.Copy
            onActivated: view.copySelection()
        }
        Shortcut {
            sequence: StandardKey.SelectAll
            onActivated: {
                view.selectionStart = 0
                view.selectionEnd = view.textGlyphCount() - 1
            }
        }
    }

    Text {
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        text: (view.pageCount > 0 ? (view.page + 1) + " / " + view.pageCount : "") + "  " + view.status
        color: "white"
    }
}
