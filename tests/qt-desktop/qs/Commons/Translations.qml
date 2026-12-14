import QtQuick
import "English.js" as English

QtObject {
    property url directory
    function t(key) { return English.strings[key] || key }
}
