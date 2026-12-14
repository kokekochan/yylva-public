import QtQuick

Item {
    id: frame
    property var borderSpec
    property var owner
    property var bar
    property var anchorItem
    property var focusTarget
    property bool open
    property bool yielding
    property real padding: 16
    property real contentWidth
    property real contentHeight
    property Component content
    property Item loadedContent
    readonly property real loadedContentHeight: loadedContent ? loadedContent.implicitHeight : 0
    function fittedContentWidth(n) { return n }
    function fittedContentHeight(n) { return n }
    function ensureContent() {
        if (!loadedContent) loadedContent = content.createObject(frame)
    }
    onOpenChanged: if (open) ensureContent()
}
