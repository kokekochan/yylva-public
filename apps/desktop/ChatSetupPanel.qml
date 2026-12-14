import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Rectangle {
  id: dialog
  required property var appRoot
  readonly property var setup: appRoot.chatSetup
  readonly property var theme: appRoot.tokens
  readonly property bool compact: width < 800
  readonly property string project: directory.text.replace(/\/+$/, "")
  readonly property string scope: JSON.stringify([destination.identity, project])
  readonly property bool previous: destination.same && !!setup.profile?.digest && project === setup.profile.project
  readonly property bool keep: previous && !revoked && !setup.preview
  readonly property bool editable: setup.loaded && !setup.busy && !confirm
  property bool confirm: false
  property bool revoked: false
  property bool initialized: false

  color: theme.background
  Accessible.name: "Chat setup"
  Accessible.role: Accessible.Dialog
  focus: true
  Keys.onEscapePressed: {
    if (confirm) confirm = false
    else if (!setup.writing) setup.hide()
  }

  component Line: TerminalText {
    Layout.fillWidth: true
    Layout.minimumWidth: 0
    theme: dialog.theme
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    muted: true
    small: true
  }

  function load() {
    initialized = false
    confirm = false
    destination.load()
    directory.text = setup.profile?.project ||
      (appRoot.currentDeviceId === "local" && !appRoot.scope.atHome ? appRoot.workspaceDirectory : "")
    approve.checked = false
    revoked = false
    initialized = true
    scroll.contentItem.contentY = 0
    dialog.forceActiveFocus()
  }

  function save() {
    if (!editable || !destination.ready) return
    const input = Object.assign({}, destination.selection)
    const source = keep ? setup.profile : approve.checked && setup.preview ? setup.preview : null
    if (source) {
      input.project = source.project
      input.digest = source.digest
    }
    setup.start("save", input, destination.keyEditor)
  }

  function preview() {
    if (!editable || !destination.canPreview || !project) return
    approve.checked = false
    setup.start("preview", Object.assign({}, destination.selection, {project}))
  }

  onScopeChanged: if (initialized) {
    setup.invalidate()
    approve.checked = false
    revoked = true
  }
  Connections {
    target: dialog.setup
    function onClearEditor() {
      if (destination.keyEditor) destination.keyEditor.text = ""
    }
    function onProfileReady() { dialog.load() }
    function onPreviewChanged() {
      approve.checked = false
      if (dialog.setup.preview) {
        dialog.revoked = true
        Qt.callLater(function() {
          if (dialog.visible && dialog.setup.preview) instructions.forceActiveFocus()
        })
      }
    }
  }
  Component.onCompleted: {
    dialog.forceActiveFocus()
    if (setup.loaded && !setup.busy) load()
  }

  // Scroll a keyboard-selected field into view on a short or narrow popup.
  Connections {
    target: dialog.Window.window
    function onActiveFocusItemChanged() {
      const field = dialog.Window.window?.activeFocusItem
      if (!field || !dialog.visible) return
      let parent = field
      while (parent && parent !== form) parent = parent.parent
      if (!parent) return
      Qt.callLater(function() {
        if (!field || !field.activeFocus || !scroll) return
        const rect = field.mapToItem(form, 0, 0, field.width, field.height)
        const flick = scroll.contentItem
        const bottom = Math.min(rect.height, scroll.height) + rect.y + 8
        if (rect.y < flick.contentY) flick.contentY = Math.max(0, rect.y - 8)
        else if (bottom > flick.contentY + scroll.height)
          flick.contentY = Math.min(flick.contentHeight - scroll.height, bottom - scroll.height)
      })
    }
  }

  ColumnLayout {
    anchors.horizontalCenter: parent.horizontalCenter
    anchors.top: parent.top
    anchors.bottom: parent.bottom
    anchors.margins: dialog.compact ? 12 : 20
    width: Math.min(1040, parent.width - (dialog.compact ? 24 : 40))
    spacing: dialog.compact ? 8 : 12
    RowLayout {
      Layout.fillWidth: true
      TerminalText {
        Layout.fillWidth: true
        theme: dialog.theme
        font.pixelSize: dialog.theme.type.title
        font.bold: true
        text: "Chat setup"
      }
      TerminalButton {
        objectName: "closeSetup"
        theme: dialog.theme
        text: "Close  Esc"
        flat: true
        enabled: !dialog.setup.writing
        onClicked: dialog.setup.hide()
      }
    }
    Line {
      text: destination.local ? "Choose a default for new local chats. Existing conversations keep their destination."
        : "These settings apply locally. Switch to This device to use them."
    }
    Rectangle { Layout.fillWidth: true; color: dialog.theme.border; implicitHeight: 1 }
    ScrollView {
      id: scroll
      objectName: "setupScroll"
      Layout.fillWidth: true
      Layout.fillHeight: true
      Layout.minimumHeight: 0
      clip: true
      contentWidth: availableWidth
      contentHeight: form.implicitHeight
      ScrollBar.vertical: ScrollBar {
        objectName: "setupScrollBar"
        policy: ScrollBar.AlwaysOn
        visible: scroll.contentHeight > scroll.availableHeight
        padding: 0
        width: 6
        x: scroll.width - width
        height: scroll.availableHeight
        contentItem: Rectangle {
          implicitWidth: 4
          implicitHeight: 32
          color: dialog.theme.accent
          opacity: parent.active ? 1 : 0.45
        }
      }
      GridLayout {
        id: form
        visible: dialog.setup.loaded
        enabled: dialog.editable
        width: scroll.availableWidth - 10
        columns: dialog.compact ? 1 : 2
        columnSpacing: 32
        rowSpacing: 20

        ChatDestination {
          id: destination
          objectName: "chatDestination"
          appRoot: dialog.appRoot
          Layout.fillWidth: true
          Layout.preferredWidth: 1
          Layout.minimumWidth: 0
          Layout.alignment: Qt.AlignTop
        }
        ColumnLayout {
          Layout.fillWidth: true
          Layout.minimumWidth: 0
          Layout.preferredWidth: 1
          Layout.alignment: Qt.AlignTop
          spacing: 8

          TerminalText {
            theme: dialog.theme
            font.bold: true
            color: dialog.theme.accent
            text: "Project instructions  ·  optional"
          }
          Line {
            text: "Preview the local AGENTS.md before sharing it. Check for private details first."
          }
          Line { text: "Local project directory" }
          TerminalField {
            id: directory
            objectName: "setupProject"
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            theme: dialog.theme
            Accessible.name: "Local project directory"
            placeholderText: "Absolute project path"
          }
          RowLayout {
            TerminalButton {
              objectName: "previewInstructions"
              text: "Preview AGENTS.md"
              theme: dialog.theme
              enabled: !!dialog.project && destination.canPreview
              onClicked: dialog.preview()
            }
            TerminalButton {
              objectName: "revokeInstructions"
              visible: dialog.keep
              text: "Revoke"
              tooltipText: "Stop sharing on save"
              theme: dialog.theme
              onClicked: dialog.revoked = true
            }
          }
          Line {
            visible: !dialog.setup.preview
            text: dialog.keep ? "Approved for this project and connection. Save to apply changes."
              : dialog.setup.profile?.digest ? "Saving without approval stops sharing the previous instructions."
              : !destination.canPreview ? "Choose a connection and model to enable preview."
              : "Only this file in this exact directory is eligible."
          }
          Line {
            visible: !!dialog.setup.preview
            text: dialog.setup.preview ? "Share with " + destination.address : ""
            color: dialog.theme.foreground
          }
          ScrollView {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.preferredHeight: Math.min(240, Math.max(112, dialog.height * 0.26))
            visible: !!dialog.setup.preview
            clip: true
            TextArea {
              id: instructions
              objectName: "instructionText"
              Accessible.name: "AGENTS.md preview"
              readOnly: true
              activeFocusOnTab: true
              textFormat: TextEdit.PlainText
              text: dialog.setup.preview?.text || ""
              wrapMode: TextEdit.Wrap
              font.family: dialog.theme.fontFamily
              font.pixelSize: dialog.theme.type.label
              padding: 10
              color: dialog.theme.foreground
              selectionColor: dialog.theme.accent
              selectedTextColor: dialog.theme.onAccent
              background: Rectangle {
                color: dialog.theme.surface
                border.color: instructions.activeFocus ? dialog.theme.accent : dialog.theme.border
              }
            }
          }
          CheckBox {
            id: approve
            objectName: "approveInstructions"
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            enabled: !!dialog.setup.preview
            visible: !!dialog.setup.preview
            text: "Share this AGENTS.md with this connection"
            Accessible.name: text
            indicator: Rectangle {
              x: 2
              y: (parent.height - height) / 2
              width: 16
              height: 16
              color: dialog.theme.background
              border.color: approve.activeFocus || approve.checked ? dialog.theme.accent : dialog.theme.muted
              border.width: approve.activeFocus ? 2 : 1
              Rectangle {
                anchors.fill: parent
                anchors.margins: 4
                color: dialog.theme.accent
                visible: approve.checked
              }
            }
            contentItem: TerminalText {
              theme: dialog.theme
              leftPadding: 20
              text: approve.text
              small: true
              wrapMode: Text.Wrap
              elide: Text.ElideNone
            }
          }
          Line {
            visible: !!dialog.setup.preview || dialog.keep
            text: destination.managed
              ? "Sent on the first turn in this project. The service may keep the instructions in chat history."
              : "The gateway may keep the instructions and messages it receives."
          }
        }
      }
    }

    Rectangle { Layout.fillWidth: true; color: dialog.theme.border; implicitHeight: 1 }
    Line {
      objectName: "setupNotice"
      text: dialog.setup.busy ? (dialog.setup.writing ? "Saving local settings…" : "Reading local settings…")
        : dialog.setup.error || dialog.setup.notice || (dialog.confirm
          ? "Forget this connection, its saved key and project approval? Previously sent data stays with the provider."
          : !dialog.setup.loaded ? "" : dialog.setup.profile && !destination.same
            ? "Saving replaces the previous connection and its key." : "Use /setup to return here.")
      color: dialog.setup.error ? dialog.theme.danger : dialog.setup.notice ? dialog.theme.accent : dialog.theme.muted
      visible: !!text
    }
    RowLayout {
      Layout.fillWidth: true
      spacing: 8
      TerminalButton {
        objectName: "forgetSetup"
        theme: dialog.theme
        text: dialog.confirm ? "Cancel" : "Forget"
        visible: dialog.setup.loaded && !!dialog.setup.profile
        enabled: !dialog.setup.busy
        onClicked: {
          dialog.setup.error = ""
          dialog.setup.notice = ""
          dialog.confirm = !dialog.confirm
        }
      }
      Item { Layout.fillWidth: true }
      TerminalButton {
        objectName: "reloadSetup"
        theme: dialog.theme
        text: "Reload"
        visible: !dialog.confirm && !dialog.setup.busy && !!dialog.setup.error
        onClicked: dialog.setup.reload()
      }
      TerminalButton {
        objectName: "saveSetup"
        visible: dialog.setup.loaded
        theme: dialog.theme
        primary: true
        text: dialog.confirm ? "Forget connection" : "Save"
        enabled: !dialog.setup.busy && (dialog.confirm || destination.ready)
        onClicked: {
          if (dialog.confirm) {
            dialog.confirm = false
            dialog.setup.start("clear")
          } else dialog.save()
        }
      }
    }
  }
}
