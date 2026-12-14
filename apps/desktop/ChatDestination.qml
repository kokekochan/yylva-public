import QtQuick
import QtQuick.Layouts
import "ChatProfile.js" as Profile

ColumnLayout {
  id: form
  required property var appRoot
  readonly property var theme: appRoot.tokens
  readonly property var saved: appRoot.chatSetup.profile
  readonly property bool local: appRoot.currentDeviceId === "local"
  readonly property string service: local && appRoot.client.ready && appRoot.modelsLoaded
    ? (appRoot.client.capabilities?.backend || "") : ""
  readonly property var options: {
    if (service !== "opencode" && service !== "native") return []
    const choices = appRoot.modelsController.choices || appRoot.orchestratorModelChoices
    return choices.filter(row => row?.value && row.value.indexOf("/") > 0
      && !row.value.toLowerCase().startsWith("yylva-chat-"))
  }
  property string kind: "managed"
  property string managedKey: ""
  readonly property bool managed: kind === "managed"
  readonly property var selected: options.find(row => row.value === managedKey)
  readonly property string model: managed ? managedKey.slice(managedKey.indexOf("/") + 1) : modelField.text
  readonly property string provider: managed && selected ? managedKey.split("/")[0] : ""
  readonly property bool same: !!saved && saved.kind === kind && saved.model === model
    && (managed ? saved.service_id === service && saved.provider_id === provider
                : saved.base_url === base.text.replace(/\/$/, ""))
  readonly property bool keepKey: same && !!saved?.has_key
  readonly property bool loopback: /^https?:\/\/(?:127\.0\.0\.1|\[::1\])(?::\d+)?(?:\/|$)/i.test(base.text)
  readonly property bool addressable: (loopback || /^https:\/\/[^/]/i.test(base.text))
    && !/[\\@%?#\s]/.test(base.text)
  readonly property bool canPreview: !!model && (managed ? !!selected : addressable)
  readonly property bool ready: canPreview && (managed || keepKey || loopback || !!key.text)
  readonly property var keyEditor: managed ? null : key
  readonly property var selection: {
    if (managed) return {kind, service_id: service, provider_id: provider, model}
    const data = {kind, base_url: base.text, model}
    // Avoid reusing a replacement profile if a different local window cleared
    // and recreated this route after the editor loaded.
    if (same) data.provider_id = saved.provider_id
    return data
  }
  readonly property string identity: JSON.stringify(selection)
  readonly property string address: managed ? service + " · " + managedKey : base.text + " · " + model

  function load() {
    key.text = ""
    kind = saved?.kind || (options.length ? "managed" : "openai-compatible")
    base.text = saved?.base_url || ""
    modelField.text = saved && !managed ? saved.model : ""
    managedKey = saved?.kind === "managed" && service === saved.service_id
      ? saved.provider_id + "/" + saved.model : !saved ? appRoot.currentModelKey : ""
  }

  function chooseGateway(value) {
    if (kind === value) return
    kind = value
    const original = saved?.kind === value
    base.text = original ? saved.base_url : ""
    modelField.text = original ? saved.model : ""
  }

  onIdentityChanged: if (key) key.text = ""
  onServiceChanged: managedKey = saved?.kind === "managed" && service === saved.service_id
    ? saved.provider_id + "/" + saved.model : ""
  spacing: 8

  component Line: TerminalText {
    Layout.fillWidth: true
    Layout.minimumWidth: 0
    theme: form.theme
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    muted: true
    small: true
  }
  component Field: TerminalField {
    Layout.fillWidth: true
    Layout.minimumWidth: 0
    theme: form.theme
  }
  TerminalText {
    text: "Connection"
    theme: form.theme
    font.bold: true
    color: form.theme.accent
  }
  RowLayout {
    spacing: 4
    TerminalButton {
      objectName: "useManaged"
      text: "Managed"
      selected: form.managed
      theme: form.theme
      onClicked: form.kind = "managed"
    }
    TerminalButton {
      objectName: "useGateway"
      text: "Gateway or API key"
      selected: !form.managed
      theme: form.theme
      onClicked: if (form.managed) form.chooseGateway(
        form.saved && form.saved.kind !== "managed" ? form.saved.kind : "openai-compatible")
    }
  }
  Line {
    visible: form.managed
    text: !form.local ? "Switch to This device before choosing a managed provider."
      : !form.options.length ? "No local models available. Connect a managed service or choose a gateway."
      : "Use the current " + form.service + " connection. No extra key is needed."
  }
  RolePicker {
    objectName: "setupModelPicker"
    visible: form.managed && form.options.length > 0
    label: "Provider and model"
    theme: form.theme
    options: form.options
    selected: [form.managedKey]
    onPicked: values => form.managedKey = values[0]
  }
  Line {
    visible: form.managed && !!text
    text: form.selected ? form.service + " · " + form.managedKey :
      form.saved?.kind === "managed" ? "Saved selection unavailable on this device." : ""
  }
  Flow {
    id: gatewayTypes
    visible: !form.managed
    Layout.fillWidth: true
    Layout.minimumWidth: 0
    spacing: 4
    Repeater {
      model: Profile.gateways
      delegate: TerminalButton {
        required property var modelData
        objectName: "kind-" + modelData.id
        theme: form.theme
        text: modelData.name
        compact: true
        horizontalPadding: gatewayTypes.width < 410 ? 5 : 8
        selected: modelData.id === form.kind
        onClicked: form.chooseGateway(modelData.id)
      }
    }
  }
  Line {
    visible: !form.managed
    text: form.kind === "anthropic"
      ? "Anthropic Messages API. Yylva adds /messages."
      : "OpenAI-compatible Chat Completions only.\nYylva adds /chat/completions."
  }
  Line { visible: !form.managed; text: "API base URL" }
  Field {
    id: base
    objectName: "setupBase"
    visible: !form.managed
    Accessible.name: "API base URL"
    placeholderText: "https://provider.example/v1"
    inputMethodHints: Qt.ImhUrlCharactersOnly | Qt.ImhNoPredictiveText
  }
  Line {
    visible: !form.managed
    readonly property bool invalid: !!base.text && !form.addressable
    color: invalid ? form.theme.danger : form.theme.muted
    text: invalid ? "Use HTTPS or HTTP on 127.0.0.1 or [::1]. Remove parameters and credentials."
      : "Use HTTPS or HTTP on 127.0.0.1 or [::1]. The base often ends in /v1."
  }
  Line { visible: !form.managed; text: "Model ID" }
  Field {
    id: modelField
    objectName: "setupModel"
    visible: !form.managed
    Accessible.name: "Model ID"
    placeholderText: "Exact ID from your provider"
  }
  Line { visible: !form.managed; text: "API key" }
  Field {
    id: key
    objectName: "setupKey"
    visible: !form.managed
    Accessible.name: "API key"
    echoMode: TextInput.Password
    passwordMaskDelay: 0
    inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhHiddenText
    placeholderText: form.keepKey ? "Leave blank to keep the saved key"
      : form.loopback ? "Optional on numeric loopback" : "Enter a key for this connection"
  }
  Line {
    visible: !form.managed
    text: "Use an existing service. Yylva stores the key in a private local file. External agents may keep messages and use their own tools."
  }
}
