import QtQuick
import qs.Commons
import qs.Commons as Commons

// Keep action positions stable on hover. The line can wrap on small panels.
Flow {
  id: controls
  required property var section
  readonly property var panel: section.panel
  readonly property var actions: panel.actions
  readonly property var stateModel: section.localState
  readonly property bool isDefault: actions.starred(section.provider, section.account)
  spacing: Style.space(4)

  component ActionButton: AgentButton {
    panel: controls.panel
    subject: controls.section.providerIndex
    compact: true
  }

  ActionButton {
    visible: !controls.section.makesOpen && controls.actions.removable(controls.section.provider)
    kind: "providerRemove"
    text: controls.section.local && controls.section.local.host ? "Unlink" : "Del"
  }

  ActionButton {
    visible: controls.actions.defaultIdFor(controls.section.provider) !== ""
    enabled: !controls.isDefault
    kind: "providerStar"
    text: controls.isDefault ? "* Default" : "Set default"
    description: controls.isDefault ? Commons.I18n.t("agents.isDefault")
      : "Set default to " + controls.actions.lineName(controls.section.provider)
  }

  ActionButton {
    visible: controls.section.updating || controls.section.localActions.indexOf("update") >= 0
    kind: "localUpdate"
    enabled: !controls.section.updating
    text: controls.section.updating ? "Updating" : "Update"
    description: controls.section.updating ? Commons.I18n.t("localModels.updating")
      : controls.panel.models.updateTip(controls.stateModel)
  }

  ActionButton {
    id: share
    visible: controls.section.localActions.indexOf("share") >= 0
    kind: "localShare"
    readonly property bool shared: !!controls.stateModel && controls.stateModel.shared === true
    readonly property var service: controls.panel.models.localModelsService
    readonly property int users: shared && service ? (service.shareClients[controls.stateModel.recipe] || 0) : 0
    text: shared ? "Unshare" : "Share"
    description: users > 0 ? Commons.I18n.tn("localModels.networkSharedUsers", users).arg(Commons.I18n.formatNumber(users))
      : shared ? Commons.I18n.t("localModels.networkStopSharing") : Commons.I18n.t("localModels.networkShare")
    leftPadding: Style.space(22)
    TailscaleIcon {
      anchors.left: parent.left
      anchors.leftMargin: Style.space(6)
      anchors.verticalCenter: parent.verticalCenter
      iconSize: Style.space(12)
      color: share.shared || share.hot ? controls.panel.accent : controls.panel.dim
    }
  }

  ActionButton {
    visible: controls.section.localActions.indexOf("toggle") >= 0
    kind: "localToggle"
    readonly property bool running: !!controls.stateModel && ["active", "activating"].indexOf(controls.stateModel.unit) >= 0
    text: running ? "Stop" : "Start"
    enabled: !controls.panel.models.localStartBlocked(controls.stateModel)
    primary: !running
  }

  ActionButton {
    visible: controls.actions.launches(controls.section.provider) && !controls.section.makesOpen
    kind: "makeToggle"
    text: "Make"
  }

  Repeater {
    model: controls.section.makesOpen ? controls.actions.starterPrompts : []
    ActionButton {
      required property var modelData
      kind: "make:" + modelData.kind
      text: modelData.label
    }
  }

  ActionButton {
    visible: !!controls.actions.desktopFor(controls.section.provider)
    kind: "providerDesktop"
    text: "App"
  }

  ActionButton {
    visible: controls.actions.launches(controls.section.provider)
    kind: "providerLaunch"
    text: "Run"
    primary: true
  }
}
