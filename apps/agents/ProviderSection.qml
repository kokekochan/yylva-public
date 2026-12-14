import QtQuick
import QtQuick.Layouts
import qs.Commons
import qs.Commons as Commons
import qs.Ui as Ui
import "ReorderModel.js" as Reorder

// One visible account or local model. Its row remains a single unit while
// dragging, including its limit windows and any active transfer meter.
Column {
  id: providerLine
  required property var panel
  required property var provider
  required property int providerIndex
  readonly property var navigation: panel.nav
  readonly property bool wide: width >= Style.space(840) && !makesOpen
  objectName: "agentProvider." + providerIndex
  // An account's line: its account, renamed in place by clicking its name.
  readonly property var account: provider ? (provider.account || null) : null
  // A local model's line: where it runs and what it is, and, on this
  // machine, how it is now and what it's doing.
  readonly property var local: provider ? (provider.localModel || null) : null
  readonly property var localState: local ? providerLine.panel.models.localModelState(local) : null
  readonly property var localActions: providerLine.panel.models.localLineActions(provider)
  // Stopped, it steps back, so the one running stands out.
  readonly property bool resting: !!localState && ["active", "activating", "installing"].indexOf(localState.unit) < 0
  // An update has one bar of its own from the press to the end, through
  // the reload of a model that ran, and never runs back. The press counts
  // until the engine says it's updating, which takes a moment; one that
  // never does (the command failed) lets the bar go after 20 seconds.
  property bool updateAsked: false
  readonly property bool updating: !!localState && ["installing", "removing"].indexOf(localState.unit) < 0 && (localState.updating === true || updateAsked)
  property double updateStartedMs: 0
  property real updateFill: 0
  readonly property real updateTarget: updating ? providerLine.panel.format.updateProgress(localState, updateStartedMs, providerLine.panel.nowMs) : 0
  onUpdateTargetChanged: updateFill = Math.max(updateFill, updateTarget)
  function askUpdate() {
    updateAsked = true
    askTimer.restart()
  }
  Timer {
    id: askTimer
    interval: 20000
    onTriggered: providerLine.updateAsked = false
  }
  onLocalStateChanged: if (updateAsked && !!localState && localState.updating === true) {
    updateAsked = false
    askTimer.stop()
  }
  onUpdatingChanged: if (updating) {
    updateStartedMs = Date.now()
    updateFill = 0
  }
  Component.onCompleted: if (updating) updateStartedMs = Date.now()
  readonly property var localMeter: {
    if (!updating) return providerLine.panel.format.localMeter(localState, false)
    var progress = localState.update_progress
    return { title: Commons.I18n.t("localModels.updating"), value: updateFill,
             rate: progress && progress.phase === "downloading" ? providerLine.panel.format.downloadRate(Number(progress.rate_bytes_s) || 0) : "" }
  }
  property bool editingName: false
  property string renamedTo: ""
  readonly property string accountLabel: renamedTo !== "" ? renamedTo : account ? String(account.label || account.id || "") : ""
  readonly property string accountName: provider ? String((provider.account && provider.account.email) || provider.accountName || "") : ""
  onAccountChanged: renamedTo = ""
  Component.onDestruction: if (editingName && providerLine.panel) providerLine.panel.renaming = false
  onEditingNameChanged: providerLine.panel.renaming = editingName

  function startRename() {
    if (!account || editingName) return
    providerLine.panel.focusKeys()
    editingName = true
    nameField.text = accountLabel
    nameField.forceActiveFocus()
    nameField.selectAll()
  }

  function finishRename(save) {
    if (!editingName) return
    var value = nameField.text.trim()
    editingName = false
    if (nameField.activeFocus) providerLine.panel.focusKeys()
    if (save && value !== "" && value !== accountLabel) {
      renamedTo = value
      providerLine.panel.actions.renameAccount(provider, account, value)
    }
  }
  readonly property var windows: providerLine.panel.format.displayWindows(provider)
  readonly property bool planOnly: !local && !windows.length && !provider?.balance && !provider?.spend
    && !provider?.usageStatusText && !provider?.resetCredits && !provider?.limitsStale
  spacing: Style.space(8)
  readonly property bool dragged: providerLine.navigation.dragIndex === providerIndex
  // The pointer or the keyboard, whichever moved last, is on this agent.
  readonly property bool engaged: providerLine.navigation.pointerActive ? sectionHover.hovered : providerLine.navigation.providerIndexOfKey() === providerIndex
  readonly property bool makesOpen: providerLine.panel.actions.makesOpenIndex === providerIndex
  onEngagedChanged: {
    if (!engaged && makesOpen) providerLine.panel.actions.makesOpenIndex = -1
    // Once the change settles: moving the cursor while keyTarget is being
    // worked out is a binding loop, which can leave Delete with no line.
    if (engaged) Qt.callLater(providerLine.navigation.pointerOnLine, providerIndex)
  }
  HoverHandler { id: sectionHover }
  z: dragged ? 2 : 0
  opacity: dragged ? 0.9 : 1
  transform: Translate {
    y: Reorder.rowShift(providerLine.providerIndex, providerLine.navigation.dragIndex, providerLine.navigation.dragTarget,
                        providerLine.navigation.dragOffset, providerLine.navigation.rowPitches[providerLine.navigation.dragIndex] || 0)
    Behavior on y {
      enabled: providerLine.navigation.dragIndex >= 0 && !providerLine.dragged
      NumberAnimation {
        duration: Style.duration(150)
        easing.type: Easing.OutCubic
      }
    }
  }


  Rectangle {
    width: parent.width
    height: 1
    color: providerLine.engaged || providerLine.dragged ? providerLine.panel.accent : providerLine.panel.track
  }

  Item {
    id: header
    width: parent.width
    implicitHeight: providerLine.wide
      ? Math.max(identity.implicitHeight, buttons.implicitHeight)
      : identity.implicitHeight + (buttons.implicitHeight > 0 ? buttons.implicitHeight + Style.space(8) : 0)

    RowLayout {
      id: identity
      anchors.left: parent.left
      anchors.right: providerLine.wide ? buttons.left : parent.right
      anchors.rightMargin: providerLine.wide ? Style.space(12) : 0
      spacing: Style.space(8)
      height: providerLine.wide ? parent.height : implicitHeight

      Rectangle {
        id: handle
        objectName: "agentHandle." + providerLine.providerIndex
        readonly property bool picked: providerLine.navigation.dragProviderId !== ""
          ? providerLine.navigation.dragTarget === providerLine.providerIndex
          : providerLine.navigation.hasKey("provider", providerLine.providerIndex)
        onPickedChanged: if (picked && providerLine.navigation.dragProviderId === "") providerLine.navigation.revealItem(handle)
        Layout.preferredWidth: Style.space(28)
        Layout.preferredHeight: Style.space(28)
        color: picked ? providerLine.panel.selection : "transparent"
        border.color: picked ? providerLine.panel.accent : "transparent"
        Accessible.role: Accessible.Grip
        Accessible.name: "Reorder " + providerLine.panel.actions.lineName(providerLine.provider)
        Accessible.description: "Ctrl+Up or Ctrl+Down"
        Accessible.focused: picked

        ProviderMark {
          anchors.centerIn: parent
          provider: providerLine.provider
          panel: providerLine.panel
          opacity: providerLine.resting ? 0.6 : 1
        }

        MouseArea {
          anchors.fill: parent
          hoverEnabled: true
          preventStealing: true
          cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
          onPressed: function(mouse) {
            providerLine.navigation.beginProviderDrag(providerLine.providerIndex, mapToItem(providerLine.panel.column, mouse.x, mouse.y).y)
          }
          onPositionChanged: function(mouse) {
            if (pressed) providerLine.navigation.dragProviderOver(mapToItem(providerLine.panel.column, mouse.x, mouse.y).y)
          }
          onReleased: providerLine.navigation.dropProvider()
          onCanceled: providerLine.navigation.settleProviderDrag(true)
        }
      }

      Text {
        Layout.maximumWidth: identity.width * 0.45
        textFormat: Text.PlainText
        text: providerLine.provider ? providerLine.provider.providerName : ""
        elide: Text.ElideRight
        color: providerLine.resting ? providerLine.panel.dim : providerLine.panel.foreground
        font.family: providerLine.panel.fontFamily
        font.pixelSize: Style.font.body
        font.bold: true
        HoverHandler { id: nameHover }
        Ui.PanelToolTip {
          visible: nameHover.hovered && providerLine.accountName !== ""
          text: providerLine.accountName
        }
      }

      AgentButton {
        visible: !!providerLine.account && !providerLine.editingName
        Layout.maximumWidth: Math.max(0, identity.width * 0.38)
        panel: providerLine.panel
        compact: true
        kind: "rename"
        subject: providerLine.providerIndex
        text: providerLine.accountLabel
        primary: !!providerLine.account && providerLine.account.active === true
        description: "Rename " + (providerLine.accountName || providerLine.accountLabel)
      }

      AgentField {
        id: nameField
        objectName: "agentRename." + providerLine.providerIndex
        visible: providerLine.editingName
        Layout.fillWidth: true
        Layout.minimumWidth: Style.space(64)
        panel: providerLine.panel
        Accessible.name: "Account name"
        onSubmitted: providerLine.finishRename(true)
        onCanceled: providerLine.finishRename(false)
        onActiveFocusChanged: if (!activeFocus) providerLine.finishRename(false)
      }

      Text {
        visible: !providerLine.editingName
        Layout.fillWidth: true
        text: [providerLine.provider?.reportLabel, providerLine.panel.format.planLabel(providerLine.provider),
               providerLine.planOnly ? "No limits reported" : ""].filter(Boolean).join(" · ")
        textFormat: Text.PlainText
        color: providerLine.panel.dim
        font.family: providerLine.panel.fontFamily
        font.pixelSize: Style.font.caption
        elide: Text.ElideRight
      }
    }

    ProviderActions {
      id: buttons
      objectName: "agentActions." + providerLine.providerIndex
      section: providerLine
      anchors.right: parent.right
      width: providerLine.wide ? undefined : parent.width
      y: providerLine.wide ? (parent.height - height) / 2 : identity.height + Style.space(8)
    }
  }

  component Detail: Text {
    width: parent.width
    visible: text !== ""
    color: providerLine.panel.dim
    textFormat: Text.PlainText
    font.family: providerLine.panel.fontFamily
    font.pixelSize: Style.font.caption
    wrapMode: Text.Wrap
  }

  Detail {
    text: providerLine.local && !(providerLine.localMeter && providerLine.localMeter.downloading)
      ? [providerLine.local.host, providerLine.panel.models.ownModelFacts(providerLine.local)].filter(function(s) { return s !== "" }).join(" · ")
      : ""
  }

  ModelProgress {
    panel: providerLine.panel
    width: parent.width
    visible: !!meter && !meter.logs
    meter: providerLine.localMeter
  }

  AgentButton {
    width: Math.min(implicitWidth, parent.width)
    panel: providerLine.panel
    visible: !!providerLine.localMeter && !!providerLine.localMeter.logs
    kind: "localLogs"
    subject: providerLine.providerIndex
    text: visible ? providerLine.localMeter.title + "  [Logs]" : ""
  }

  Detail {
    text: providerLine.localState && providerLine.localState.shared && providerLine.panel.models.localModelsService
      ? String(providerLine.panel.models.localModelsService.localModel.share_error || "") : ""
    color: providerLine.panel.urgent
  }

  AgentButton {
    panel: providerLine.panel
    visible: providerLine.panel.accounts.needsSignIn(providerLine.provider)
    kind: "providerSignin"
    subject: providerLine.providerIndex
    text: Commons.I18n.t("agents.signInRequired")
    primary: true
  }

  Detail {
    text: providerLine.panel.format.usageNote(providerLine.provider)
    color: providerLine.panel.urgent
  }

  Detail {
    objectName: "agentReportAge." + providerLine.providerIndex
    text: {
      if (!providerLine.provider?.limitsStale) return ""
      var age = providerLine.panel.nowMs - providerLine.provider.limitsFetchedAt
      return providerLine.provider.limitsFetchedAt > 0 && age > 60000
        ? "Saved report · " + providerLine.panel.format.formatDuration(age) + " ago"
        : "Saved report · refresh for current limits"
    }
  }

  Grid {
    id: allowances
    width: parent.width
    visible: providerLine.windows.length > 0
    columns: Math.max(1, Math.min(3, Math.floor((width + spacing) / (Style.space(272) + spacing))))
    spacing: Style.space(10)
    Repeater {
      model: providerLine.windows
      UsageLimit {
        required property int index
        required property var modelData
        objectName: "usageLimit." + providerLine.providerIndex + "." + index
        panel: providerLine.panel
        window: modelData
        width: Math.max(0, (allowances.width - allowances.spacing * (allowances.columns - 1)) / allowances.columns)
        stale: !!providerLine.provider?.limitsStale
      }
    }
  }

  Detail {
    text: providerLine.panel.format.resetCreditsText(providerLine.provider ? providerLine.provider.resetCredits : null)
  }

  UsageBilling {
    objectName: "agentBalance." + providerLine.providerIndex
    width: parent.width
    panel: providerLine.panel
    provider: providerLine.provider
    showBalance: true
  }

  UsageBilling {
    objectName: "agentSpend." + providerLine.providerIndex
    width: parent.width
    panel: providerLine.panel
    provider: providerLine.provider
    showBalance: false
  }
}
