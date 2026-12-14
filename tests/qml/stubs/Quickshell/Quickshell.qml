pragma Singleton
import QtQuick
QtObject {
  function env(key) { return key === "YYLVA_NO_AUTOSTART" ? "1" : "" }
  function execDetached(command) { throw new Error("No service control in client tests") }
}
