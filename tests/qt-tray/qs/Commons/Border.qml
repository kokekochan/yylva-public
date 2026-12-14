pragma Singleton
import QtQuick
QtObject {
    function flat(color, width) {
        return { color: color, widths: { top: width, right: width, bottom: width, left: width },
                 gradient: { colors: [], angle: 0, enabled: false } }
    }
}
