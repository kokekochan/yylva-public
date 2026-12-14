pragma Singleton
import QtQuick

QtObject {
    readonly property var applications: ({ values: [] })
    function byId(id) { return null }
}
