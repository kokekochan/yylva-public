import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls
import qs.Commons
import qs.Commons as Commons
import qs.Ui as Ui

Rectangle {
  id: body
  required property var panel
  readonly property alias panelFlick: list
  readonly property alias column: column
  readonly property alias providerSections: sections
  readonly property bool commandsOpen: commands.visible
  readonly property bool editing: panel.renaming || (!!addPage.item && addPage.item.inputFocused)
  readonly property bool blocked: editing || commandsOpen || confirmation.opened
  readonly property bool compact: width < Style.space(560)
  readonly property int inset: Style.space(compact ? 8 : 16)
  readonly property var accounts: panel.accounts
  readonly property var actions: panel.actions

  objectName: "agentsBody"
  color: panel.surface
  clip: true
  implicitHeight: header.height + column.implicitHeight + footer.height + inset * 4
  Accessible.name: "Agent usage"
  Accessible.role: Accessible.Pane

  function focusKeys() { forceActiveFocus() }
  onVisibleChanged: if (!visible && commandsOpen) commands.dismiss()
  function showCommands() {
    if (!blocked) commands.show()
  }

  Keys.onShortcutOverride: function(event) {
    if (!blocked && (event.key === Qt.Key_Escape || event.key === Qt.Key_F1
        || (event.modifiers === Qt.ControlModifier && event.key === Qt.Key_K)
        || (event.modifiers === Qt.AltModifier && event.key === Qt.Key_Y && accounts.addStage === "")))
      event.accepted = true
  }
  Keys.onPressed: function(event) {
    if (!blocked) event.accepted = panel.nav.handleKey(event)
  }

  HoverHandler {
    onPointChanged: if (hovered && !body.blocked) body.panel.nav.pointerMoved(point.scenePosition)
  }

  Column {
    id: header
    anchors.top: parent.top
    anchors.left: parent.left
    anchors.right: parent.right
    anchors.margins: body.inset
    spacing: Style.space(8)
    enabled: !body.commandsOpen && !confirmation.opened

    RowLayout {
      visible: !(body.panel.contentHost && body.panel.embedded && body.panel.indexShown)
      width: parent.width
      spacing: Style.space(12)

      ProviderMark {
        visible: body.accounts.setupShown
        panel: body.panel
        provider: body.accounts.addProviderEntry
      }

      Text {
        Layout.maximumWidth: header.width * 0.6
        textFormat: Text.PlainText
        text: body.accounts.setupShown ? body.accounts.addProviderEntry.providerName
          : body.panel.picking || body.accounts.addStage === "more" ? "Add an agent" : "Agents"
        color: body.panel.accent
        font.family: body.panel.fontFamily
        font.pixelSize: Style.font.subtitle
        font.bold: true
        elide: Text.ElideRight
      }

      Text {
        Layout.fillWidth: true
        text: body.panel.summary.heroPhrase
        textFormat: Text.PlainText
        color: body.panel.dim
        font.family: body.panel.fontFamily
        font.pixelSize: Style.font.bodySmall
        horizontalAlignment: Text.AlignRight
        elide: Text.ElideRight
      }
    }

    Flow {
      width: parent.width
      spacing: Style.space(4)

      component Command: AgentButton {
        panel: body.panel
        compact: body.compact
      }

      Command { visible: body.accounts.addStage === ""; kind: "chat"; text: "Chat" }
      Command { visible: body.accounts.addStage === ""; kind: "terminal"; text: "Terminal" }
      Command {
        visible: body.accounts.addStage === ""
        kind: "refresh"
        enabled: !body.panel.usage.refreshing
        text: body.panel.usage.refreshing ? "Refreshing…" : "Refresh"
      }
      Command {
        visible: body.accounts.addStage === ""
        kind: "advice"
        text: body.panel.advisor.expanded ? "Hide advice" : "Analyze usage"
        primary: body.panel.advisor.expanded
      }
      Command { visible: body.panel.instructionsShown; kind: "instructions"; text: body.compact ? "Rules" : "Instructions" }
      Command {
        visible: body.panel.addButtonShown
        kind: "add"
        text: body.accounts.addStage === "" ? "+ Add" : "Back"
        primary: true
      }
      Command { enabled: !body.editing; kind: "commands"; text: "Ctrl+K" }
    }
  }

  Flickable {
    id: list
    objectName: "agentsList"
    anchors.top: header.bottom
    anchors.bottom: footer.top
    anchors.left: parent.left
    anchors.right: parent.right
    anchors.margins: body.inset
    contentWidth: width
    contentHeight: column.implicitHeight
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    flickableDirection: Flickable.VerticalFlick
    interactive: contentHeight > height
    enabled: !body.commandsOpen && !confirmation.opened
    Controls.ScrollBar.vertical: Controls.ScrollBar {
      policy: list.interactive ? Controls.ScrollBar.AlwaysOn : Controls.ScrollBar.AlwaysOff
      width: Style.space(3)
      padding: 0
      background: Rectangle { color: body.panel.track; opacity: 0.4 }
      contentItem: Rectangle { color: body.panel.accent; opacity: parent.active ? 1 : 0.6 }
    }

    Column {
      id: column
      width: Math.max(0, list.width - (list.interactive ? Style.space(12) : 0))
      spacing: Style.space(12)

      UsageAdviceReport {
        panel: body.panel
        visible: body.panel.advisor.expanded && body.accounts.addStage === ""
        width: parent.width
      }

      Text {
        id: reportNotice
        objectName: "agentReportNotice"
        width: parent.width
        readonly property string problem: body.panel.usage.refreshProblem
        readonly property bool empty: body.panel.providers.length === 0
        visible: body.accounts.addStage === "" && text !== ""
        textFormat: Text.PlainText
        text: {
          var check = body.panel.executable + " usage sources"
          if (problem) return problem + (empty ? " Check " + check + "." : " Showing saved reports.") + " Press R to retry."
          if (!empty) return ""
          if (body.panel.usage.refreshing) return "Checking usage sources…"
          var next = !body.panel.picking ? "Add a provider or run "
            : Object.keys(body.accounts.addChecks).length ? "Choose a provider below or run " : "Run "
          return "No usage limits reported yet. " + next + check + " to check your setup. Press R to refresh."
        }
        wrapMode: Text.Wrap
        color: problem ? body.panel.urgent : body.panel.dim
        font.family: body.panel.fontFamily
        font.pixelSize: Style.font.bodySmall
        Accessible.role: problem ? Accessible.AlertMessage : Accessible.StaticText
        Accessible.name: text
      }

      Loader {
        id: addPage
        active: !body.panel.indexShown
        visible: active
        width: column.width
        sourceComponent: AccountPicker { panel: body.panel }
      }

      Repeater {
        id: sections
        model: body.panel.indexShown ? body.panel.providers : []
        ProviderSection {
          required property var modelData
          required property int index
          panel: body.panel
          width: column.width
          provider: modelData
          providerIndex: index
        }
      }

      Column {
        visible: body.actions.starterShown
        width: parent.width
        spacing: Style.space(8)

        Text {
          textFormat: Text.PlainText
          text: "Start with the default agent"
          color: body.panel.dim
          font.family: body.panel.fontFamily
          font.pixelSize: Style.font.bodySmall
        }

        Grid {
          id: prompts
          width: parent.width
          columns: body.actions.starterColumns
          spacing: Style.space(4)

          Repeater {
            model: body.actions.starterPrompts
            AgentButton {
              required property var modelData
              required property int index
              panel: body.panel
              width: (prompts.width - prompts.spacing * (prompts.columns - 1)) / prompts.columns
              kind: "starter"
              subject: index
              text: modelData.label
            }
          }
        }
      }
    }
  }

  Text {
    id: footer
    anchors.bottom: parent.bottom
    anchors.left: parent.left
    anchors.right: parent.right
    anchors.margins: body.inset
    textFormat: Text.PlainText
    color: body.panel.dim
    font.family: body.panel.fontFamily
    font.pixelSize: Style.font.caption
    elide: Text.ElideRight
    text: {
      if (body.editing) return "Enter  Confirm    Esc  Cancel"
      if (body.panel.advisor.expanded && body.accounts.addStage === "")
        return (list.interactive ? "PgUp/PgDn  Scroll    " : "") + "Esc  Hide advice"
      var status = body.panel.summary.footerText()
      if (status) return status
      if (body.panel.nav.providerIndexOfKey() >= 0)
        return "Ctrl+↑↓  Reorder    Del  Remove    Esc  Back"
      return "↑↓  Select    Enter  Open    Esc  Back"
    }
  }

  AgentPalette {
    id: commands
    panel: body.panel
    anchors.fill: parent
    z: 10
  }

  Ui.ConfirmDialog {
    id: confirmation
    readonly property var target: body.actions.deleteTarget
    readonly property bool unlinks: !!target && !!target.localModel && target.localModel.host !== ""
    objectName: "agentsConfirmation"
    anchors.fill: parent
    z: 20
    opened: target !== null
    Accessible.role: Accessible.AlertMessage
    Accessible.name: message
    onOpenedChanged: {
      if (opened) {
        selectedIndex = 1
        forceActiveFocus()
      } else body.focusKeys()
    }
    Keys.onPressed: function(event) {
      if (!event.isAutoRepeat) handleKey(event)
      event.accepted = true
    }
    confirmText: unlinks ? Commons.I18n.t("agents.unlink")
      : !!target && !!target.localModel ? Commons.I18n.t("common.delete")
      : Commons.I18n.t("common.confirm")
    message: !target ? ""
      : unlinks ? Commons.I18n.t("agents.unlinkModelConfirm").arg(target.providerName)
      : body.actions.opensByDefault(target) ? Commons.I18n.t("agents.removeDefaultLocalModelConfirm").arg(target.providerName)
      : target.localModel ? Commons.I18n.t("agents.removeLocalModelConfirm").arg(target.providerName)
      : body.actions.forgets(target) ? Commons.I18n.t("agents.forgetAccountConfirm").arg(body.actions.lineName(target))
      : Commons.I18n.t("agents.hideProviderConfirm").arg(target.providerName)
    foreground: body.panel.foreground
    background: body.panel.surface
    fontFamily: body.panel.fontFamily
    onCanceled: body.actions.deleteTarget = null
    onConfirmed: body.actions.confirmDelete()
  }
}
