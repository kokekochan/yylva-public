import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "ThemeTokens.js" as Tokens
import "ModelNames.js" as Names

RowLayout {
  id: root
  required property var panelRoot
  readonly property var theme: panelRoot.tokens
  readonly property color accent: panelRoot.accentColor
  readonly property var catalog: panelRoot.modelsController
  readonly property var current: panelRoot.currentModel
  readonly property var efforts: current?.effortVariants || []
  readonly property bool popupOpen: models.opened || effort.opened
  readonly property string provider: Names.routeFor(current, panelRoot.providerNames)
  readonly property string route: catalog.missingKey ? [provider, "Unavailable"].filter(Boolean).join(" · ") : provider
  spacing: Tokens.space.sm

  function pickEffort() { if (effortButton.visible && effortButton.enabled) effort.open() }
  function pickModel() {
    catalog.filterModels("")
    models.height = Math.min(440, Math.max(148, root.mapToItem(null, 0, 0).y - 12))
    models.open()
  }

  TerminalButton {
    id: modelButton
    objectName: "modelPicker"
    Layout.fillWidth: true
    Layout.minimumWidth: 0
    Layout.preferredWidth: 0
    implicitHeight: Math.max(root.theme.density.normal.control, caption.implicitHeight + 8)
    theme: root.theme
    accent: root.accent
    text: [caption.label, root.route].filter(Boolean).join(" · ")
    tooltipText: [root.catalog.missingKey || root.current?.value, "Choose model  Ctrl+K"].filter(Boolean).join("\n")
    selected: models.opened
    onClicked: models.opened ? models.close() : root.pickModel()
    contentItem: RowLayout {
      spacing: Tokens.space.sm
      ProviderImage {
        accent: root.theme.accent
        visible: !!source.toString()
        source: root.current ? root.panelRoot.providerIcon(root.current.providerID) : ""
        Layout.preferredWidth: 16
        Layout.preferredHeight: 16
      }
      ModelRoute {
        id: caption
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        theme: root.theme
        accent: root.accent
        small: true
        label: root.current?.label || root.catalog.missingKey || "Choose a model"
        route: root.route
      }
      TerminalText { text: "v"; theme: root.theme; muted: true; small: true }
    }
  }

  TerminalButton {
    id: effortButton
    objectName: "effortPicker"
    Layout.preferredWidth: Math.min(196, Math.max(100, root.width * 0.30))
    Layout.preferredHeight: modelButton.implicitHeight
    visible: root.efforts.length > 0 && !root.catalog.missingKey
    enabled: !root.catalog.switchingKey
    compact: root.width < 520
    theme: root.theme
    accent: root.accent
    text: (root.width < 520 ? "" : "Effort  ") + root.panelRoot.currentEffortLabel() + " v"
    Accessible.name: "Effort " + root.panelRoot.currentEffortLabel() + ", " + modelButton.text
    tooltipText: "Choose effort  Ctrl+E"
    selected: effort.opened
    onClicked: effort.opened ? effort.close() : root.pickEffort()
  }

  component MenuPanel: Popup {
    y: -height - Tokens.space.sm
    margins: 8
    padding: Tokens.space.sm
    focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    background: Rectangle {
      color: root.theme.background
      border.color: root.accent
    }
    onClosed: root.panelRoot.focusComposer()
  }

  MenuPanel {
    id: models
    width: Math.min(540, root.width)
    function selectKey(key) {
      const index = list.model.findIndex(m => m.kind === "model" && m.value === key)
      list.currentIndex = index >= 0 ? index : Math.max(0, list.model.findIndex(m => m.kind === "model"))
      list.positionViewAtIndex(list.currentIndex, ListView.Contain)
    }
    function choose(row) {
      if (!row) return
      if (row.kind === "model") {
        root.panelRoot.selectModel(row.value)
        close()
      } else if (row.collapsible) {
        root.panelRoot.toggleProviderCollapsed(row.providerID)
        list.currentIndex = list.model.findIndex(m => m.kind === "header" && m.providerID === row.providerID)
        search.forceActiveFocus()
      }
    }
    function toggleFavorite(row) {
      if (row?.kind !== "model") return
      root.panelRoot.toggleFavorite(row)
      selectKey(row.value)
      search.forceActiveFocus()
    }
    function move(delta) {
      for (let i = list.currentIndex + delta; i >= 0 && i < list.count; i += delta) {
        const row = list.model[i]
        if (row.kind === "model" || (!search.text && row.collapsible)) {
          list.currentIndex = i
          list.positionViewAtIndex(i, ListView.Contain)
          break
        }
      }
    }
    onOpened: {
      search.clear()
      search.forceActiveFocus()
      selectKey(root.panelRoot.currentModelKey)
    }
    onAboutToHide: root.catalog.filterModels("")

    contentItem: ColumnLayout {
      spacing: Tokens.space.sm
      TerminalField {
        id: search
        objectName: "modelSearch"
        Layout.fillWidth: true
        theme: root.theme
        placeholderText: "Find a model, provider or region"
        onTextChanged: {
          root.catalog.filterModels(text)
          models.selectKey("")
        }
        Keys.onDownPressed: models.move(1)
        Keys.onUpPressed: models.move(-1)
        Keys.onPressed: event => {
          if (event.key === Qt.Key_D && event.modifiers === Qt.ControlModifier) {
            models.toggleFavorite(list.model[list.currentIndex])
            event.accepted = true
          }
        }
        onAccepted: models.choose(list.model[list.currentIndex])
      }

      ListView {
        id: list
        objectName: "modelOptions"
        Layout.fillWidth: true
        Layout.fillHeight: true
        clip: true
        model: root.panelRoot.modelRows
        ScrollBar.vertical: ScrollBar {}
        TerminalText {
          visible: !list.count
          anchors.centerIn: parent
          theme: root.theme
          text: "No models found"
          muted: true
        }
        delegate: TerminalButton {
          id: option
          required property var modelData
          required property int index
          readonly property bool header: modelData.kind === "header"
          readonly property bool current: !header && root.panelRoot.isModelSelected(modelData)
          width: list.width
          implicitHeight: header ? 28 : rowCaption.implicitHeight + 8
          theme: root.theme
          accent: root.accent
          flat: true
          selected: list.currentIndex === index
          Accessible.checked: current
          compact: true
          enabled: !header || (!search.text && modelData.collapsible === true)
          text: header ? modelData.label : modelData.display
          tooltipText: header ? "" : modelData.value
          onClicked: models.choose(modelData)
          contentItem: RowLayout {
            spacing: Tokens.space.sm
            TerminalText {
              visible: option.header
              Layout.fillWidth: true
              theme: root.theme
              small: true
              font.bold: true
              text: (option.header && option.enabled ? (option.modelData.collapsed ? "+ " : "- ") : "") + option.text
              color: root.theme.muted
            }
            TerminalText {
              visible: option.header
              theme: root.theme
              muted: true
              small: true
              text: String(option.modelData.count || "")
            }
            ProviderImage {
              accent: root.theme.accent
              visible: !option.header && !!source.toString()
              Layout.preferredWidth: 16
              Layout.preferredHeight: 16
              source: option.header ? "" : root.panelRoot.providerIcon(option.modelData.providerID)
            }
            ModelRoute {
              id: rowCaption
              visible: !option.header
              Layout.fillWidth: true
              Layout.minimumWidth: 0
              label: option.modelData.label
              route: option.modelData.route || ""
              current: option.current
              accent: root.accent
              theme: root.theme
              small: true
            }
            TerminalButton {
              visible: !option.header
              readonly property bool pinned: root.panelRoot.isFavorite(option.modelData)
              text: pinned ? "★" : "☆"
              font.pixelSize: 16
              Accessible.name: (pinned ? "Unfavorite " : "Favorite ") + option.text
              tooltipText: (pinned ? "Remove favorite" : "Add favorite") + "  Ctrl+D"
              compact: true
              flat: true
              theme: root.theme
              accent: root.accent
              onClicked: models.toggleFavorite(option.modelData)
            }
          }
        }
      }
      TerminalText {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        theme: root.theme
        wrapMode: Text.WrapAnywhere
        maximumLineCount: 2
        muted: true
        small: true
        text: list.model[list.currentIndex]?.value || "Ctrl+D  Favorite"
      }
    }
  }

  MenuPanel {
    id: effort
    x: root.width - width
    width: Math.min(336, root.width)
    height: Math.min(340, (root.efforts.length + 1) * 32 + 68)
    onOpened: {
      variants.currentIndex = Math.max(0, variants.model.findIndex(e => e.id === (root.current?.variant || "")))
      variants.forceActiveFocus()
    }
    function choose(row) {
      if (!row) return
      root.panelRoot.selectEffort(row.id)
      close()
    }
    contentItem: ColumnLayout {
      spacing: Tokens.space.xs
      ModelRoute {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        label: root.current?.label || ""
        route: root.route
        theme: root.theme
        accent: root.accent
        small: true
      }
      ListView {
        id: variants
        Layout.fillWidth: true
        Layout.fillHeight: true
        clip: true
        model: [{id:"", label:"Default"}].concat(root.efforts)
        Keys.onReturnPressed: effort.choose(model[currentIndex])
        Keys.onEnterPressed: effort.choose(model[currentIndex])
        ScrollBar.vertical: ScrollBar {}
        delegate: TerminalButton {
          required property int index
          required property var modelData
          width: variants.width
          theme: root.theme
          flat: true
          text: ((root.current?.variant || "") === modelData.id ? "[x] " : "[ ] ") + modelData.label
          selected: variants.currentIndex === index
          onClicked: effort.choose(modelData)
        }
      }
    }
  }
}
