import QtQuick
import "ThemeTokens.js" as ThemeTokens
import QtQuick.Controls
import QtQuick.Layouts
import "Commands.js" as Commands

// The visible command and its shortcut share the same action.
Item {
  id: root

  property var panelRoot: null
  property string mode: "all"
  property string query: ""
  property var items: []
  property int selectedIndex: 0
  property color accent: ThemeTokens.yylvaGreen.accent
  readonly property var theme: panelRoot?.tokens || ThemeTokens.yylvaGreen
  property color foreground: theme.foreground
  readonly property bool narrow: width < 550
  readonly property var current: items[selectedIndex] || null
  property var argumentFor: null
  property string argumentContext: ""
  readonly property bool secret: ["device.add","remote-harness.config"].includes(argumentFor?.id)
  readonly property string context: JSON.stringify([
    panelRoot?.currentDeviceId, panelRoot?.workspaceDirectory, panelRoot?.sessionId,
    panelRoot?.client?.connectionGeneration
  ])
  function resetArguments() {
    argument.clear()
    argumentFor = null
    argumentContext = ""
  }
  function backToSearch() {
    resetArguments()
    search.forceActiveFocus()
  }
  function runWithArgument() {
    if (!argumentFor || !argument.text.trim()) return
    if (argumentContext !== context) {
      backToSearch()
      refresh()
      return
    }
    const selected = Object.assign({}, argumentFor, { args: argument.text.trim() })
    resetArguments()
    runItem(selected)
  }

  signal runItem(var item)
  signal closed()

  Connections {
    target: root.panelRoot?.modelsController || null
    function onChoicesChanged() {
      if (root.visible && (root.mode === "models" || root.mode === "all")) root.refresh()
    }
  }

  function refresh() {
    if (!root.panelRoot) {
      root.items = []
      return
    }
    root.items = Commands.search(root.panelRoot, root.query, root.mode)
    if (root.mode === "all" && root.panelRoot.panelContent?.exclusiveActions) {
      root.items = root.items.filter(item => item.category === "Current view")
    }
    if (root.selectedIndex >= root.items.length) root.selectedIndex = Math.max(0, root.items.length - 1)
  }

  function open(nextMode, initialQuery) {
    resetArguments()
    root.mode = nextMode || "all"
    root.query = initialQuery || ""
    search.text = root.query
    root.selectedIndex = 0
    root.refresh()
    search.forceActiveFocus()
  }

  function move(delta) {
    if (root.items.length === 0) return
    root.selectedIndex = Math.max(0, Math.min(root.items.length - 1, root.selectedIndex + delta))
    list.positionViewAtIndex(root.selectedIndex, ListView.Contain)
  }

  function activate() {
    if (debounce.running) {
      debounce.stop()
      root.refresh()
    }
    if (root.selectedIndex < 0 || root.selectedIndex >= root.items.length) return
    const selected = root.current
    // Pickers and run setup already own their forms. Other commands with
    // parameters need a second field so Enter never sends a blank argument.
    if (selected.kind === "command" && selected.hint && selected.id !== "models.pick"
        && !selected.id.startsWith("orchestrator.")) {
      argumentContext = context
      argumentFor = selected
      argument.forceActiveFocus()
      return
    }
    root.runItem(selected)
  }

  onVisibleChanged: {
    if (visible) {
      search.forceActiveFocus()
      root.refresh()
    } else {
      debounce.stop()
      resetArguments()
    }
  }

  Timer {
    id: debounce
    interval: 90
    onTriggered: root.refresh()
  }

  Rectangle {
    anchors.fill: parent
    color: root.theme.background
    border.color: root.accent
    MouseArea { anchors.fill: parent }
  }

  ColumnLayout {
    anchors.fill: parent
    anchors.margins: ThemeTokens.space.md
    spacing: ThemeTokens.space.sm

    ColumnLayout {
      visible: !!root.argumentFor
      Layout.fillWidth: true
      Layout.fillHeight: true
      spacing: ThemeTokens.space.md
      TerminalText {
        Layout.fillWidth: true
        theme: root.theme
        color: root.accent
        font.bold: true
        text: root.argumentFor?.title || ""
        wrapMode: Text.Wrap
      }
      TerminalField {
        id: argument
        objectName: "commandArgument"
        Layout.fillWidth: true
        theme: root.theme
        placeholderText: root.argumentFor?.hint || ""
        echoMode: root.secret ? TextInput.Password : TextInput.Normal
        selectByMouse: !root.secret
        onAccepted: root.runWithArgument()
      }
      RowLayout {
        Layout.fillWidth: true
        TerminalButton {
          text: "Back  Esc"
          theme: root.theme
          onClicked: root.backToSearch()
        }
        Item { Layout.fillWidth: true }
        TerminalButton {
          enabled: !!argument.text.trim() && root.argumentContext === root.context
          theme: root.theme
          primary: true
          text: "Run  Enter"
          onClicked: root.runWithArgument()
        }
      }
      Item { Layout.fillHeight: true }
      Shortcut {
        sequence: "Esc"
        enabled: root.visible && !!root.argumentFor
        onActivated: root.backToSearch()
      }
    }

    TerminalField {
      id: search
      visible: !root.argumentFor
      objectName: "commandSearch"
      theme: root.theme
      accent: root.accent
      Layout.fillWidth: true
      placeholderText: root.mode === "models" ? "Find a model, provider or region"
        : root.mode === "chats" ? "Find a chat…"
        : root.mode === "history" ? "Search prompt history…"
        : root.mode === "files" ? "Find a file…"
        : root.mode === "agents" ? "Find an agent…"
        : root.mode === "skills" ? "Find a skill…"
        : root.mode === "devices" ? "Choose a device…"
        : root.narrow ? "Find a command or >id" : "Find a command, model, chat or >command.id"
      onTextChanged: {
        root.query = text
        root.selectedIndex = 0
        debounce.restart()
      }
      Keys.onUpPressed: function(event) { root.move(-1); event.accepted = true }
      Keys.onDownPressed: function(event) { root.move(1); event.accepted = true }
      Keys.onReturnPressed: function(event) { root.activate(); event.accepted = true }
      Keys.onEnterPressed: function(event) { root.activate(); event.accepted = true }
      Keys.onEscapePressed: function(event) { root.closed(); event.accepted = true }
    }

    ListView {
      id: list
      visible: !root.argumentFor
      Layout.fillWidth: true
      Layout.fillHeight: true
      clip: true
      spacing: 1
      model: root.items
      currentIndex: root.selectedIndex
      boundsBehavior: Flickable.StopAtBounds
      Accessible.name: "Command results"
      ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

      delegate: Rectangle {
        id: row
        required property var modelData
        required property int index
        readonly property bool modelOption: modelData.kind === "model"
        readonly property bool selected: root.selectedIndex === index
        width: list.width
        height: modelOption ? Math.max(36, caption.implicitHeight + 8) : 36
        color: selected ? root.theme.selection : mouse.containsMouse ? root.theme.hover : "transparent"
        Accessible.role: Accessible.ListItem
        Accessible.name: [modelData.title, modelData.route, modelData.shortcut].filter(Boolean).join(" ")
        Accessible.description: modelOption ? modelData.value : ""
        Accessible.selected: selected
        Accessible.onPressAction: choose()
        function choose() { root.selectedIndex = index; root.activate() }

        Rectangle {
          height: parent.height
          width: 2
          color: root.accent
          visible: row.selected
        }
        RowLayout {
          anchors.fill: parent
          anchors.leftMargin: 12
          anchors.rightMargin: 12
          spacing: 12
          Rectangle {
            visible: !!row.modelData.swatchColor
            Layout.preferredWidth: 12
            Layout.preferredHeight: 12
            color: row.modelData.swatchColor || root.accent
          }
          ProviderImage {
            accent: root.theme.accent
            visible: !!row.modelData.iconSource
            Layout.preferredWidth: 16
            Layout.preferredHeight: 16
            source: row.modelData.iconSource || ""
          }
          ModelRoute {
            id: caption
            visible: row.modelOption
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            label: row.modelData.title
            route: row.modelData.route || ""
            theme: root.theme
            accent: root.accent
            current: row.selected
          }
          TerminalText {
            visible: !row.modelOption
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            theme: root.theme
            text: row.modelData.title
            color: row.selected ? root.accent : root.foreground
          }
          TerminalText {
            visible: !row.modelOption && !root.narrow
            theme: root.theme
            muted: true
            small: true
            Layout.maximumWidth: 164
            text: row.modelData.category || ""
          }
          TerminalText {
            visible: !!text
            theme: root.theme
            muted: true
            small: true
            Layout.maximumWidth: 144
            text: row.modelData.shortcut || ""
          }
        }
        MouseArea {
          id: mouse
          anchors.fill: parent
          hoverEnabled: true
          onClicked: row.choose()
        }
      }
      TerminalText {
        anchors.centerIn: parent
        visible: root.items.length === 0
        text: root.query.startsWith(">") && (root.mode === "all" || root.mode === "commands")
          ? "Enter the exact command ID" : "No matches"
        theme: root.theme
        muted: true
      }
    }
    RowLayout {
      visible: !root.argumentFor
      Layout.fillWidth: true
      TerminalText {
        Layout.fillWidth: true
        text: root.current?.hint || root.current?.subtitle || root.current?.id || ""
        elide: root.current?.kind === "model" ? Text.ElideMiddle : Text.ElideRight
        theme: root.theme
        small: true
        muted: true
      }
      TerminalText {
        text: root.narrow ? "Esc  Close" : "↑↓  Select    Enter  Open    Esc  Close"
        theme: root.theme
        small: true
        color: root.accent
      }
    }
  }
}
