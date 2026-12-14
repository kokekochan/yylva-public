import QtQuick

FocusScope {
    property bool blocked
    property bool reorderable
    signal closeRequested()
    signal reorderRequested(int dy)
    signal moveRequested(int dx, int dy)
    signal deleteRequested()
    signal activateRequested()
    signal tabRequested(int direction)
    signal textKey(string key)
}
