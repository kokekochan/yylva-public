import QtQuick
import qs.Commons
import qs.Commons as Commons

Column {
  id: setup
  required property var panel
  readonly property var accounts: panel.accounts
  readonly property bool inputFocused: paste.activeFocus || account.activeFocus
  readonly property bool running: accounts.addStage === "running"
  readonly property bool signingIn: running && accounts.addPhase === "signin"
  spacing: Style.space(12)

  component Copy: Text {
    width: parent.width
    textFormat: Text.PlainText
    color: setup.panel.dim
    font.family: setup.panel.fontFamily
    font.pixelSize: Style.font.bodySmall
    wrapMode: Text.Wrap
  }

  Copy {
    visible: setup.accounts.addStage === "name"
    text: Commons.I18n.t("agents.nameAccount")
  }

  AgentField {
    id: account
    objectName: "newAgentAccount"
    visible: setup.accounts.addStage === "name"
    width: parent.width
    panel: setup.panel
    Accessible.name: Commons.I18n.t("agents.nameAccount")
    placeholderText: Commons.I18n.t("agents.placeholderWork")
    onVisibleChanged: {
      clear()
      if (visible) forceActiveFocus()
    }
    Component.onCompleted: if (visible) forceActiveFocus()
    onSubmitted: function(value) { setup.accounts.startAdd(value) }
    onCanceled: setup.accounts.cancelAdd()
  }

  Copy {
    visible: setup.running && (setup.accounts.addPhase === ""
      || (setup.signingIn && setup.accounts.addPrivate && !setup.accounts.addCheckingCode))
    text: setup.accounts.addStatus
  }

  ModelProgress {
    width: parent.width
    visible: setup.running && setup.accounts.addPhase === "get"
    panel: setup.panel
    meter: ({
      title: setup.panel.format.cliInstallTitle(setup.accounts.addInstallStage),
      value: setup.accounts.addFetched ? 1 : setup.accounts.addInstallFill,
      rate: setup.accounts.addFetched ? "" : setup.panel.format.downloadRate(setup.accounts.addRateBytes)
    })
  }

  Copy {
    visible: setup.signingIn
    text: setup.accounts.addKeyEntry
      ? (setup.accounts.addNeedsPaste ? Commons.I18n.t("agents.enterApiKey") : Commons.I18n.t("agents.checkingKey"))
      : (setup.accounts.addCheckingCode ? Commons.I18n.t("agents.checkingCode") : Commons.I18n.t("agents.loginBrowser"))
    color: setup.panel.foreground
    font.bold: true
  }

  Copy {
    visible: setup.signingIn && setup.accounts.addCode !== ""
    text: Commons.I18n.t("agents.confirmCode")
  }

  Copy {
    visible: setup.signingIn && text !== ""
    text: setup.accounts.addCode
    color: setup.panel.accent
    font.bold: true
    font.pixelSize: Style.font.heading
  }

  Copy {
    visible: paste.visible
    text: setup.accounts.addPasteHint || Commons.I18n.t("agents.pasteCode")
  }

  AgentField {
    id: paste
    objectName: "agentCode"
    visible: setup.signingIn && setup.accounts.addNeedsPaste
    width: parent.width
    panel: setup.panel
    placeholderText: setup.accounts.addKeyEntry ? Commons.I18n.t("agents.placeholderApiKey") : Commons.I18n.t("agents.placeholderCode")
    echoMode: TextInput.Password
    Accessible.name: placeholderText
    inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhHiddenText
    function updateFocus() {
      setup.panel.pasteFieldItem = visible ? paste : null
      if (visible) forceActiveFocus()
      else clear()
    }
    Component.onCompleted: updateFocus()
    onVisibleChanged: updateFocus()
    Component.onDestruction: if (setup.panel && setup.panel.pasteFieldItem === paste) setup.panel.pasteFieldItem = null
    onSubmitted: function(value) {
      clear()
      setup.accounts.submitPaste(value)
    }
    onCanceled: setup.accounts.cancelAdd()
  }

  AgentButton {
    visible: setup.signingIn && setup.accounts.pasteLinkShown
    panel: setup.panel
    kind: "pasteCode"
    text: Commons.I18n.t("agents.pasteCodeLink")
  }
  AgentButton {
    visible: setup.signingIn && setup.accounts.addUrl !== "" && !setup.accounts.addCheckingCode
    panel: setup.panel
    kind: "reopenSignIn"
    text: Commons.I18n.t("agents.reopenSignIn")
  }

  Copy {
    visible: setup.accounts.addStage === "error"
    color: setup.panel.urgent
    text: setup.accounts.addResult
  }
}
