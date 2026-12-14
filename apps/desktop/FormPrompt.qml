import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "ThemeTokens.js" as Tokens

// Unified action surface for V2 forms (question tool) and permission requests.
Rectangle {
  id: root

  property var panelRoot: null
  property var form: null
  property var permission: null
  property bool open: false
  property var answers: ({})
  property var customText: ({})
  property string errorMessage: ""
  readonly property var theme: panelRoot ? panelRoot.tokens : Tokens.yylvaGreen

  property color foreground: theme.foreground
  property color accent: theme.accent
  property color urgent: theme.danger
  property string fontFamily: panelRoot ? panelRoot.fontFamily : theme.fontFamily

  signal closed()

  visible: open
  color: "transparent"
  focus: open

  onFormChanged: initialize()
  onPermissionChanged: root.errorMessage = ""
  onVisibleChanged: if (visible) forceActiveFocus()

  Keys.onEscapePressed: root.cancel()
  Keys.onReturnPressed: function(event) {
    if (root.form) {
      if (!root.panelRoot || !root.panelRoot.formBusy) root.submit()
    } else if (!root.panelRoot || !root.panelRoot.formBusy) {
      root.submitPermission()
    }
    event.accepted = true
  }

  function initialize() {
    var values = {}
    var custom = {}
    var fields = root.form && root.form.fields ? root.form.fields : []
    for (var i = 0; i < fields.length; i++) {
      var field = fields[i]
      if (field.type === "external") continue
      if (field.default !== undefined) values[field.key] = field.default
      else if (field.type === "multiselect") values[field.key] = []
      else if (field.type === "boolean") values[field.key] = undefined
      else values[field.key] = ""
      if ((field.type === "string" || field.type === "multiselect") && field.custom === true) custom[field.key] = ""
    }
    for (var m = 0; m < fields.length; m++) {
      var multi = fields[m]
      if (multi.type !== "multiselect" || multi.custom !== true) continue
      var selected = values[multi.key]
      if (!(selected instanceof Array)) continue
      var options = multi.options instanceof Array ? multi.options : []
      for (var s = 0; s < selected.length; s++) {
        var found = false
        for (var o = 0; o < options.length; o++) if (options[o].value === selected[s]) found = true
        if (!found) {
          custom[multi.key] = String(selected[s])
          break
        }
      }
    }
    root.answers = values
    root.customText = custom
    root.errorMessage = ""
  }

  function showError(text) {
    root.errorMessage = String(text || "")
  }

  function fieldVisible(field) {
    if (!field || field.hidden === true) return false
    if (!(field.when instanceof Array) || field.when.length === 0) return true
    for (var i = 0; i < field.when.length; i++) {
      var condition = field.when[i]
      var actual = root.answers[condition.key]
      var expected = condition.value
      var equal = String(actual) === String(expected)
      if (condition.op === "eq" && !equal) return false
      if (condition.op === "neq" && equal) return false
    }
    return true
  }

  function hasAnswer(field) {
    var value = root.answers[field.key]
    if (field.type === "multiselect") return value instanceof Array && value.length > 0
    if (field.type === "boolean") return value === true || value === false
    return value !== undefined && value !== null && String(value) !== ""
  }

  function setAnswer(key, value) {
    var next = {}
    for (var name in root.answers) next[name] = root.answers[name]
    next[key] = value
    root.answers = next
  }

  function toggleMulti(key, value) {
    var current = root.answers[key]
    var list = current instanceof Array ? current.slice() : []
    var index = list.indexOf(value)
    if (index >= 0) list.splice(index, 1)
    else list.push(value)
    setAnswer(key, list)
  }

  function setCustomMulti(key, field, text) {
    var custom = {}
    for (var name in root.customText) custom[name] = root.customText[name]
    custom[key] = text
    root.customText = custom

    var options = field.options instanceof Array ? field.options : []
    var current = root.answers[key]
    var selected = []
    if (current instanceof Array) {
      for (var i = 0; i < current.length; i++) {
        for (var j = 0; j < options.length; j++) {
          if (current[i] === options[j].value && selected.indexOf(current[i]) < 0) selected.push(current[i])
        }
      }
    }
    if (text !== "") selected.push(text)
    setAnswer(key, selected)
  }

  function submit() {
    if (!root.panelRoot || !root.form) return
    root.panelRoot.submitFormAnswer(root.form, root.answers)
  }

  function submitPermission() {
    if (root.panelRoot) root.panelRoot.replyPermission("once")
  }

  function openExternal(url) {
    var value = String(url || "")
    if (/^(https?:\/\/|mailto:)/i.test(value)) Qt.openUrlExternally(value)
    else root.errorMessage = "Blocked unsupported link"
  }

  function cancel() {
    if (!root.panelRoot) return
    if (root.form) root.panelRoot.cancelForm(root.form)
    else if (root.permission) root.panelRoot.replyPermission("reject")
  }

  Rectangle {
    anchors.fill: parent
    color: root.theme.scrim
    opacity: root.open ? 1 : 0
    Behavior on opacity { NumberAnimation { duration: Tokens.motion.transition } }
    MouseArea { anchors.fill: parent }
  }

  Rectangle {
    id: card
    anchors.centerIn: parent
    width: Math.min(parent.width - 24, 620)
    height: Math.min(parent.height - 24, 580)
    color: root.theme.surface
    border.color: root.accent
    clip: true

    ColumnLayout {
      anchors.fill: parent
      anchors.margins: Tokens.space.lg
      spacing: Tokens.space.md

      RowLayout {
        Layout.fillWidth: true
        spacing: 8

        Text {
          textFormat: Text.PlainText
          text: root.form ? "QUESTION" : "PERMISSION"
          color: root.theme.muted
          font.family: root.fontFamily
          font.pixelSize: 14
          font.weight: Font.Medium
        }

        Item { Layout.fillWidth: true }

        Text {
          textFormat: Text.PlainText
          visible: !!root.form && root.panelRoot && root.panelRoot.pendingForms.length > 1
          text: root.panelRoot ? "1 / " + root.panelRoot.pendingForms.length : ""
          color: root.theme.muted
          font.family: root.fontFamily
          font.pixelSize: 13
        }
      }

      Text {
        textFormat: Text.PlainText
        Layout.fillWidth: true
        text: root.form ? (root.form.title || "Question") : "Permission required"
        color: root.theme.foreground
        font.family: root.fontFamily
        font.pixelSize: 18
        font.weight: Font.Medium
        wrapMode: Text.Wrap
      }

      Text {
        textFormat: Text.PlainText
        Layout.fillWidth: true
        text: root.form
          ? (root.form.description || root.form.subtitle || "Choose an answer below.")
          : "Review the requested action and choose how to continue."
        color: root.theme.muted
        font.family: root.fontFamily
        font.pixelSize: 15
        lineHeight: 1.4
        wrapMode: Text.Wrap
      }

      ScrollView {
        Layout.fillWidth: true
        Layout.fillHeight: true
        clip: true

        ColumnLayout {
          id: fieldsColumn
          width: parent.width
          spacing: 18

          ColumnLayout {
            Layout.fillWidth: true
            visible: !root.form && !!root.permission
            spacing: 12

            Rectangle {
              Layout.fillWidth: true
              implicitHeight: actionText.implicitHeight + 24
              color: root.theme.panel
              border.color: root.theme.border
              border.width: 1

              Text {
                textFormat: Text.PlainText
                id: actionText
                anchors.fill: parent
                anchors.margins: 12
                text: root.permission
                  ? (root.permission.action || "") + " " + (root.permission.resources || []).join(", ")
                  : ""
                color: root.theme.foreground
                font.family: root.fontFamily
                font.pixelSize: 14
                wrapMode: Text.WrapAnywhere
              }
            }

            Text {
              textFormat: Text.PlainText
              Layout.fillWidth: true
              visible: !!root.permission && !!root.permission.message
              text: root.permission && root.permission.message ? root.permission.message : ""
              color: root.theme.muted
              font.family: root.fontFamily
              font.pixelSize: 14
              lineHeight: 1.35
              wrapMode: Text.Wrap
            }
          }

          Repeater {
            model: root.form && root.form.fields ? root.form.fields : []

            delegate: ColumnLayout {
              id: fieldDelegate
              required property var modelData
              readonly property var field: modelData

              Layout.fillWidth: true
              visible: root.fieldVisible(field)
              spacing: 8

              Text {
                textFormat: Text.PlainText
                Layout.fillWidth: true
                text: (field.title || field.key) + (field.required === true ? " *" : "")
                color: root.theme.foreground
                font.family: root.fontFamily
                font.pixelSize: 15
                font.weight: Font.Medium
                wrapMode: Text.Wrap
              }

              Text {
                textFormat: Text.PlainText
                Layout.fillWidth: true
                visible: !!field.description
                text: field.description || ""
                color: root.theme.muted
                font.family: root.fontFamily
                font.pixelSize: 14
                lineHeight: 1.35
                wrapMode: Text.Wrap
              }

              Flow {
                Layout.fillWidth: true
                visible: (field.type === "string" && field.options instanceof Array) || field.type === "multiselect"
                spacing: 8

                Repeater {
                  model: field.options || []

                  delegate: TerminalButton {
                    theme: root.theme
                    text: modelData.label
                    selected: field.type === "multiselect"
                      ? (root.answers[field.key] instanceof Array && root.answers[field.key].indexOf(modelData.value) >= 0)
                      : root.answers[field.key] === modelData.value

                    onClicked: field.type === "multiselect"
                      ? root.toggleMulti(field.key, modelData.value)
                      : root.setAnswer(field.key, modelData.value)
                  }
                }
              }

              Flow {
                visible: field.type === "boolean"
                spacing: 8

                TerminalButton {
                  theme: root.theme
                  text: "Yes"
                  selected: root.answers[field.key] === true

                  onClicked: root.setAnswer(field.key, true)
                }

                TerminalButton {
                  theme: root.theme
                  text: "No"
                  selected: root.answers[field.key] === false

                  onClicked: root.setAnswer(field.key, false)
                }
              }

              TextField {
                id: fieldInput
                Accessible.name: field.title || field.key
                Layout.fillWidth: true
                Layout.preferredHeight: 44
                visible: (field.type === "string" && (!(field.options instanceof Array) || field.custom === true))
                  || field.type === "number" || field.type === "integer"
                  || (field.type === "multiselect" && field.custom === true)
                placeholderText: field.placeholder || (field.type === "number" || field.type === "integer" ? "Number" : "Type an answer")
                placeholderTextColor: root.theme.muted
                color: root.theme.foreground
                font.family: root.fontFamily
                font.pixelSize: 14
                leftPadding: 14
                rightPadding: 14
                background: Rectangle {
                  color: root.theme.panel
                  border.color: fieldInput.activeFocus ? root.theme.accent : root.theme.border
                  border.width: 1
                }
                text: {
                  if (field.type === "multiselect") return root.customText[field.key] || ""
                  var value = root.answers[field.key]
                  return value === undefined || value === null ? "" : String(value)
                }
                onTextEdited: {
                  if (field.type === "number") {
                    var number = Number(text)
                    root.setAnswer(field.key, text === "" ? "" : (isFinite(number) ? number : text))
                  } else if (field.type === "integer") {
                    var integer = Number(text)
                    root.setAnswer(field.key, text === "" ? "" : (isFinite(integer) ? integer : text))
                  } else if (field.type === "multiselect") {
                    root.setCustomMulti(field.key, field, text)
                  } else {
                    root.setAnswer(field.key, text)
                  }
                }
              }

              TerminalButton {
                visible: field.type === "external"
                theme: root.theme
                text: "Open link"
                onClicked: root.openExternal(field.url)
              }
            }
          }
        }
      }

      Text {
        textFormat: Text.PlainText
        Layout.fillWidth: true
        visible: root.errorMessage !== ""
        text: root.errorMessage
        color: root.theme.danger
        font.family: root.fontFamily
        font.pixelSize: 14
        wrapMode: Text.Wrap
      }

      RowLayout {
        Layout.fillWidth: true
        spacing: 8

        TerminalButton {
          theme: root.theme
          danger: !root.form
          text: root.form ? "Cancel" : "Deny"
          onClicked: root.cancel()
        }

        Item { Layout.fillWidth: true }

        TerminalButton {
          theme: root.theme
          primary: true
          text: root.form ? "Submit" : "Allow once"
          enabled: !root.panelRoot || !root.panelRoot.formBusy
          onClicked: root.form ? root.submit() : root.submitPermission()
        }
      }
    }
  }
}
