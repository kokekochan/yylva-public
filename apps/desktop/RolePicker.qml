import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "ThemeTokens.js" as Tokens
import "ModelNames.js" as Names

ColumnLayout {
  id: root
  required property string label
  required property var options
  required property var selected
  property bool multiple: false
  property var theme: Tokens.yylvaGreen
  readonly property bool popupOpen: menu.visible
  readonly property var picks: selected.filter(Boolean).map(key =>
    options.find(option => option.value === key)
      || { value: key, label: key, route: "Unavailable", display: key + " · Unavailable" })
  readonly property var selectable: multiple
    ? picks.filter(pick => !options.some(o => o.value === pick.value)).concat(options) : options
  signal picked(var values)
  onVisibleChanged: if (!visible && menu.visible) menu.close()
  spacing: Tokens.space.xs
  Layout.fillWidth: true
  Layout.minimumWidth: 0

  TerminalText {
    text: root.label
    theme: root.theme
    small: true
    muted: true
  }
  TerminalButton {
    id: picker
    objectName: "rolePicker"
    Layout.fillWidth: true
    Layout.minimumWidth: 0
    Layout.preferredWidth: 0
    implicitHeight: Math.max(root.theme.density.normal.control, chosen.implicitHeight + 8)
    theme: root.theme
    selected: menu.visible
    Accessible.name: root.label + ", " + text
    text: root.picks.length ? root.picks.map(o => o.display || o.label).join(", ") : "Choose model"
    tooltipText: root.picks.map(o => o.value).join("\n")
    onClicked: menu.open()
    contentItem: RowLayout {
      spacing: Tokens.space.sm
      Column {
        id: chosen
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        Repeater {
          model: root.picks.length ? root.picks : [{ label: "Choose model", route: "" }]
          delegate: ModelRoute {
            required property var modelData
            width: chosen.width
            label: modelData.label
            route: modelData.route || ""
            theme: root.theme
          }
        }
      }
      TerminalText { text: "v"; theme: root.theme; muted: true; small: true }
    }
  }

  Popup {
    id: menu
    parent: picker
    width: picker.width
    height: Math.min((picker.Window.height || 480) - 24, 360, Math.max(148, rows.contentHeight + 96))
    y: picker.height + 4
    margins: 8
    padding: Tokens.space.sm
    focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    background: Rectangle { color: root.theme.background; border.color: root.theme.accent }
    onOpened: {
      search.clear()
      rows.currentIndex = Math.max(0, rows.model.findIndex(o => root.selected.includes(o.value)))
      rows.positionViewAtIndex(rows.currentIndex, ListView.Contain)
      search.forceActiveFocus()
    }
    onClosed: picker.forceActiveFocus()

    contentItem: ColumnLayout {
      spacing: Tokens.space.xs
      TerminalField {
        id: search
        objectName: "roleModelSearch"
        Layout.fillWidth: true
        theme: root.theme
        placeholderText: "Find a model, provider or region"
        onTextChanged: rows.currentIndex = 0
        Keys.onDownPressed: rows.incrementCurrentIndex()
        Keys.onUpPressed: rows.decrementCurrentIndex()
        Keys.onSpacePressed: event => {
          if (text) event.accepted = false
          else rows.activate()
        }
        onAccepted: rows.activate()
      }
      ListView {
        id: rows
        objectName: "roleModelList"
        Layout.fillWidth: true
        Layout.fillHeight: true
        clip: true
        model: root.selectable.filter(o => Names.matches(o, search.text))
        ScrollBar.vertical: ScrollBar {}
        Accessible.name: root.label + " models"
        function activate() {
          const value = model[currentIndex]?.value
          if (!value) return
          if (!root.multiple) {
            root.picked([value])
            menu.close()
          } else {
            const picked = root.selected.filter(v => v !== value)
            if (!root.selected.includes(value)) picked.push(value)
            root.picked(picked)
            search.forceActiveFocus()
          }
        }
        Keys.onReturnPressed: activate()
        Keys.onEnterPressed: activate()
        Keys.onSpacePressed: activate()
        TerminalText {
          visible: !rows.count
          anchors.centerIn: parent
          theme: root.theme
          muted: true
          text: "No models found"
        }
        delegate: TerminalButton {
          id: choice
          required property int index
          required property var modelData
          readonly property bool chosen: root.selected.includes(modelData.value)
          width: rows.width
          implicitHeight: caption.implicitHeight + 8
          flat: true
          compact: true
          theme: root.theme
          selected: rows.currentIndex === index
          Accessible.checked: chosen
          text: modelData.display || modelData.label
          tooltipText: modelData.value
          onClicked: {
            rows.currentIndex = index
            rows.activate()
          }
          contentItem: RowLayout {
            spacing: Tokens.space.sm
            TerminalText {
              theme: root.theme
              text: root.multiple ? (choice.chosen ? "[x]" : "[ ]") : (choice.chosen ? "*" : " ")
              color: choice.chosen ? theme.accent : theme.muted
              small: true
            }
            ModelRoute {
              id: caption
              Layout.fillWidth: true
              Layout.minimumWidth: 0
              label: choice.modelData.label
              route: choice.modelData.route || ""
              current: choice.chosen
              theme: root.theme
            }
          }
        }
      }
      TerminalText {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        theme: root.theme
        text: rows.model[rows.currentIndex]?.value || ""
        wrapMode: Text.WrapAnywhere
        maximumLineCount: 2
        muted: true
        small: true
      }
    }
  }
}
