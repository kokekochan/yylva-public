import QtQuick
import qs.Commons
import qs.Ui

import "ThemeTokens.js" as Tokens
BarWidget {
  id: root
  moduleName: "yylva"

  readonly property bool opened: panelLoader.item
    ? (panelLoader.item.opened === true || panelLoader.item.agentsOpen === true)
    : false
  readonly property bool busy: panelLoader.item ? panelLoader.item.busy === true : false
  readonly property bool popoutSwitchClosing: panelLoader.item ? panelLoader.item.popoutSwitchClosing === true : false

  // `omarchy agent look plugin --set previewOpen=true` opens the panel in the
  // preview, where the bar itself is not clickable.
  property bool previewOpen: false
  onPreviewOpenChanged: if (previewOpen) root.open()

  function open() {
    if (panelLoader.item) panelLoader.item.open()
  }

  function close() {
    if (panelLoader.item) panelLoader.item.close()
  }

  function togglePanel() {
    if (panelLoader.item) panelLoader.item.toggle()
  }

  function closeForPopoutSwitch() {
    if (panelLoader.item) panelLoader.item.closeForPopoutSwitch()
  }

  function injectPanel() {
    var target = panelLoader.item
    if (!target) return
    if ("bar" in target) target.bar = root.bar
    if ("settings" in target) target.settings = root.settings
    if ("anchorItem" in target) target.anchorItem = button
    if ("hostWidget" in target) target.hostWidget = root
  }

  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  onBarChanged: injectPanel()
  onSettingsChanged: injectPanel()

  Translations { id: strings; directory: Qt.resolvedUrl("i18n") }

  Loader {
    id: panelLoader
    active: true
    source: Qt.resolvedUrl("Panel.qml")
    visible: false
    onLoaded: {
      root.injectPanel()
      Qt.callLater(root.injectPanel)
    }
  }

  YylvaBarButton {
    id: button
    markColor: panelLoader.item?.tokens?.accent || Tokens.yylvaGreen.accent
    anchors.fill: parent
    bar: root.bar
    tooltipText: strings.t("tooltip")
    onPressed: function(buttonCode) {
      if (buttonCode === Qt.RightButton) {
        if (panelLoader.item) panelLoader.item.openYylvaTerminal()
      } else if (buttonCode === Qt.MiddleButton) {
        if (panelLoader.item) panelLoader.item.resetChat()
      } else {
        root.togglePanel()
      }
    }
  }
}
