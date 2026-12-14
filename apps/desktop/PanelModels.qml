import QtQuick
import Quickshell.Io
import "ModelNames.js" as ModelNames

// Model catalog, selection, variants and provider grouping.
QtObject {
  id: logic
  required property var root

  // The host stores a default per device. A missing exact key must never
  // fall through to a model on another provider or to the service default.
  readonly property var choices: ModelNames.choices(root.allModelRows)
  // This is private, key-free display data from the local CLI. It must not
  // be written to shared preferences or applied to a paired device.
  property var chatProfile: null
  readonly property var localProfile: root.currentDeviceId === "local" ? chatProfile : null
  readonly property bool wrongService: localProfile?.kind === "managed"
    && root.client?.capabilities?.backend !== localProfile.service_id
  property string defaultModelKey: localProfile
    ? logic.modelKey(localProfile.provider_id, localProfile.model) : ""
  property string missingKey: ""
  property string switchingKey: ""
  property int selectionSerial: 0
  property int catalogSerial: 0
  property bool automatic: true
  readonly property bool pendingProfile: root.currentDeviceId === "local" && automatic
    && root.chatSetup?.loaded === false
  readonly property bool chatOnly: root.sessionId.startsWith("ses-ychat-")
    || logic.isChatOnly(root.currentModelKey)
  readonly property bool unavailable: !!missingKey || !!switchingKey
    || (!root.sessionId && !!defaultModelKey && !root.currentModelKey)

  onDefaultModelKeyChanged: {
    if (automatic && !root.sessionId) logic.restoreDefault()
  }

  onWrongServiceChanged: {
    if (automatic && !root.sessionId && localProfile) logic.restoreDefault()
  }

  function applyChatProfile(profile, refresh) {
    chatProfile = profile || null
    if (!refresh || root.currentDeviceId !== "local") return
    // A settings change applies to new chats. A live session keeps its
    // provider, draft, requests and history, even after key rotation.
    if (!root.sessionId && !root.busy) {
      logic.clearCatalog()
      logic.restoreDefault()
    }
    root.connection.refreshSelectedService()
    root.refreshModels()
    root.refreshSessions()
  }

  readonly property Connections binding: Connections {
    target: logic.root
    function onSessionIdChanged() { logic.invalidateSelection() }
    function onCurrentDeviceIdChanged() { logic.clearCatalog() }
    function onServiceGenerationChanged() { logic.clearCatalog() }
  }

  function invalidateSelection() {
    logic.selectionSerial++
    logic.switchingKey = ""
  }

  function clearSelection() {
    logic.missingKey = ""
    root.currentModelKey = ""
    root.currentModel = null
  }

  function clearCatalog() {
    logic.invalidateSelection()
    logic.catalogSerial++
    logic.automatic = true
    logic.clearSelection()
    root.modelsLoaded = false
    root.rawModels = []
    root.providerNames = {}
    root.allModelRows = []
    root.modelRows = []
    root.orchestratorModelChoices = []
  }

  function restoreDefault() {
    if (root.sessionId) return false
    logic.invalidateSelection()
    var wanted = logic.defaultModelKey
    // The previous conversation can outlive a forgotten gateway. Clear
    // its label on a fresh chat and wait for an explicit new destination,
    // even if the previous catalog request arrives after Forget.
    if (!wanted && logic.isChatOnly(root.currentModelKey || logic.missingKey)) {
      logic.missingKey = root.currentModelKey || logic.missingKey
      root.currentModelKey = ""
      root.currentModel = null
      logic.automatic = true
      return false
    }
    // Clearing a preference cannot authorize moving an existing selection
    // to the first model on a different provider.
    if (!wanted && (root.currentModelKey || logic.missingKey)) return !!root.currentModel && !logic.missingKey
    var choice = logic.wrongService ? null : wanted ? logic.findModel(wanted) : logic.choices[0]
    logic.automatic = true
    logic.missingKey = choice ? "" : wanted
    root.currentModelKey = choice?.value || ""
    root.currentModel = choice || null
    return !!choice
  }

  function modelKey(providerID, modelID) {
    return String(providerID) + "/" + String(modelID)
  }

  function isChatOnly(provider) {
    return String(provider || "").trim().toLowerCase().startsWith("yylva-chat-")
  }

  // Keep the composer, workspace commands and detached prompts on the same
  // destination. An existing session does not depend on first-run setup.
  function routeProblem(fresh) {
    if (fresh && root.scope.blocked) return root.scope.blocked
    if (!root.serviceReady) return root.client.lastError || root.i18n.t("serviceMissing")
    if (fresh && logic.pendingProfile)
      return root.chatSetup.busy ? "Checking your saved chat connection…"
        : "Check your chat connection in /setup or choose a model."
    if (logic.unavailable || (fresh && logic.defaultModelKey && !root.currentModelKey))
      return logic.automatic && logic.wrongService
        ? "The saved service is unavailable. Use /setup or choose a model."
        : "Choose an available provider and model"
    if (fresh && logic.chatOnly && root.currentAgent && root.currentAgent !== "plan")
      return "Chat-only connections use Plan. Choose /agent plan or a managed provider."
    return ""
  }

  function shortName(modelID) {
    return ModelNames.labelFor(modelID, "")
  }

  function loadModels() {
    var data = null
    try {
      data = JSON.parse(logic.modelFile.text())
    } catch (e) {
      data = null
    }

    // Import existing OpenCode choices without writing back into
    // another application. An empty local value explicitly selects Default.
    root.modelVariants = Object.assign({}, data?.variant || {}, logic.savedEfforts())
    var entries = []
    var seen = {}

    function add(item) {
      if (!item || typeof item.providerID !== "string" || typeof item.modelID !== "string") return
      var key = logic.modelKey(item.providerID, item.modelID)
      if (seen[key]) return
      seen[key] = true
      entries.push({
        providerID: item.providerID,
        modelID: item.modelID,
        variant: typeof root.modelVariants[key] === "string" ? root.modelVariants[key] : ""
      })
    }

    var favorites = data && data.favorite instanceof Array ? data.favorite : []
    var recent = data && data.recent instanceof Array ? data.recent : []
    var ownFavorites = root.favoriteModels || []
    for (var i = 0; i < ownFavorites.length; i++) add(ownFavorites[i])
    for (var f = 0; f < favorites.length; f++) add(favorites[f])
    for (var j = 0; j < recent.length; j++) add(recent[j])
    root.recentModels = entries
    logic.buildModelRows()
  }

  function refreshModels() {
    var serial = ++logic.catalogSerial
    root.api.fetchProviders(function(ok, providers) {
      if (serial !== logic.catalogSerial) return
      if (ok) {
        var names = Object.create(null)
        for (var i = 0; i < providers.length; i++)
          if (providers[i] && providers[i].id) names[String(providers[i].id)] = String(providers[i].name || providers[i].id)
        root.providerNames = names
        logic.buildModelRows()
      }
    })
    root.api.fetchModels(function(ok, models) {
      if (serial !== logic.catalogSerial) return
      if (ok) {
        root.rawModels = models
        root.modelsLoaded = true
      }
      logic.buildModelRows()
      root.appearance.refreshIcons()
    })
  }

  function rawModelEfforts(providerID, modelID) {
    var key = logic.modelKey(providerID, modelID)
    for (var i = 0; i < root.rawModels.length; i++) {
      var model = root.rawModels[i]
      if (!model || model.providerID !== providerID || (model.id || model.modelID) !== modelID) continue
      var variant = typeof root.modelVariants[key] === "string" ? root.modelVariants[key] : ""
      return ModelNames.normalize(model, root.providerNames[providerID], variant).effortVariants || []
    }
    return []
  }

  function buildModelRows() {
    root.allModelRows = ModelNames.buildRows(root.rawModels, root.providerNames, root.recentModels,
                                            root.modelVariants, "", root.regionChoices)
    root.orchestratorModelChoices = root.currentDeviceId === "local"
      ? logic.choices.filter(row => !logic.isChatOnly(row.providerID)) : []
    logic.filterModels(root.searchQuery)
    var selected = logic.findModel(root.currentModelKey)
    if (selected) {
      // Preserve the effort reported by an active session across refreshes.
      var previous = root.currentModel
      root.currentModel = root.sessionId && previous?.value === selected.value
        ? Object.assign({}, selected, {variant: previous.variant || ""}) : selected
      logic.missingKey = ""
    } else if (root.currentModelKey) {
      if (root.modelsLoaded) logic.missingKey = root.currentModelKey
    } else if (!root.sessionId) {
      if (logic.defaultModelKey) logic.restoreDefault()
      else if (!logic.missingKey && logic.choices.length) {
        root.currentModel = logic.choices[0]
        root.currentModelKey = root.currentModel.value
        logic.missingKey = ""
      }
    }
  }

  function filterModels(query) {
    root.searchQuery = query || ""
    root.modelRows = ModelNames.visibleRows(root.allModelRows, root.searchQuery, root.collapsedProviders)
  }

  function toggleProviderCollapsed(providerID) {
    var key = String(providerID || "")
    if (key === "") return
    var next = {}
    var keys = Object.keys(root.collapsedProviders)
    for (var i = 0; i < keys.length; i++) next[keys[i]] = root.collapsedProviders[keys[i]]
    next[key] = !(root.collapsedProviders[key] === true)
    root.collapsedProviders = next
    logic.filterModels(root.searchQuery)
    root.saveState()
  }

  function setAllProvidersCollapsed(collapsed) {
    var next = {}
    if (collapsed) {
      for (var i = 0; i < root.allModelRows.length; i++) {
        var row = root.allModelRows[i]
        if (row.kind === "header" && row.collapsible === true) next[row.providerID] = true
      }
    }
    root.collapsedProviders = next
    logic.filterModels(root.searchQuery)
    root.saveState()
  }

  function allProvidersCollapsed() {
    var any = false
    for (var i = 0; i < root.allModelRows.length; i++) {
      var row = root.allModelRows[i]
      if (row.kind !== "header" || row.collapsible !== true) continue
      any = true
      if (root.collapsedProviders[row.providerID] !== true) return false
    }
    return any
  }

  function findModel(key) {
    return logic.choices.find(model => model.value === key) || null
  }

  function isModelSelected(row) {
    return !!row && row.kind === "model" && row.value === root.currentModelKey
  }

  function isFavorite(row) {
    if (!row || row.kind !== "model") return false
    for (var i = 0; i < root.favoriteModels.length; i++) {
      var favorite = root.favoriteModels[i]
      if (logic.modelKey(favorite.providerID, favorite.modelID) === row.value) return true
    }
    return false
  }

  function toggleFavorite(row) {
    if (!row || row.kind !== "model") return
    var key = row.value
    var list = root.favoriteModels.slice()
    var index = -1
    for (var i = 0; i < list.length; i++) {
      if (logic.modelKey(list[i].providerID, list[i].modelID) === key) {
        index = i
        break
      }
    }
    if (index >= 0) list.splice(index, 1)
    else list.push({ providerID: row.providerID, modelID: row.modelID })
    root.favoriteModels = list
    root.saveState()
    logic.loadModels()
  }

  function modelRef(model) {
    if (!model) return null
    var ref = { providerID: model.providerID, id: model.modelID }
    if (model.variant) ref.variant = model.variant
    return ref
  }

  function currentModelRef() {
    return logic.modelRef(root.currentModel)
  }

  function currentEffortLabel() {
    if (!root.currentModel || !root.currentModel.variant) return "Default"
    var id = String(root.currentModel.variant)
    var options = root.currentModel.effortVariants || []
    for (var i = 0; i < options.length; i++)
      if (options[i].id === id) return options[i].label
    return id
  }

  function savedEfforts() {
    try {
      var overrides = JSON.parse(logic.effortFile.text()).variant
      if (overrides && typeof overrides === "object" && !Array.isArray(overrides)) return overrides
    } catch (e) {}
    return {}
  }

  // A session switch is confirmed by the daemon. Keep the last confirmed
  // selection visible on failure and discard replies for a previous session.
  function applySelection(option, effortOnly) {
    if (!option || root.busy || logic.switchingKey) return false
    var session = root.sessionId
    if (session && (session.startsWith("ses-ychat-") || logic.isChatOnly(option.providerID))) {
      root.errorText = "Start a new chat to change connections. Your current chat stays here."
      return false
    }
    var serial = ++logic.selectionSerial
    var finish = function(ok, error) {
      if (session !== root.sessionId || serial !== logic.selectionSerial) return
      logic.invalidateSelection()
      root.statusText = ""
      if (!ok) {
        root.errorText = error || "Could not switch model"
        return
      }
      logic.automatic = false
      logic.missingKey = root.modelsLoaded && !logic.findModel(option.value) ? option.value : ""
      root.currentModelKey = option.value
      root.currentModel = option
      root.regionChoices[option.canonical] = option.value
      root.errorText = ""
      if (effortOnly) {
        var overrides = logic.savedEfforts()
        overrides[option.value] = option.variant
        root.modelVariants = Object.assign({}, root.modelVariants, overrides)
        logic.effortFile.setText(JSON.stringify({ variant: overrides }))
        logic.buildModelRows()
        root.statusText = option.display + " · " + logic.currentEffortLabel()
      } else {
        root.statusText = "Selected " + option.display
      }
      if (session) {
        root.sessionModels[session] = option.value
        if (!effortOnly && root.messageModel.count) root.appendInfo("Model", "Switched to " + option.display)
        root.saveState()
      }
    }
    if (session) {
      logic.switchingKey = option.value
      root.errorText = ""
      root.statusText = "Switching to " + option.display
      root.api.switchModel(session, logic.modelRef(option), finish)
    } else finish(true, "")
    return true
  }

  function selectEffort(effort) {
    if (!root.currentModel || !root.currentModelKey || logic.missingKey) return false
    var id = String(effort || "")
    var options = root.currentModel.effortVariants || []
    if (id && !options.some(option => option.id === id)) return false
    return logic.applySelection(Object.assign({}, root.currentModel, { variant: id }), true)
  }

  function selectModel(key) {
    // A one-model catalog can auto-highlight its only option before the
    // profile helper completes. Explicitly choosing it still confirms it.
    if (!key || (key === root.currentModelKey && (root.sessionId || !logic.pendingProfile))) return false
    return logic.applySelection(logic.findModel(key), false)
  }

  function cycleRegion(row) {
    if (!row?.variants || row.variants.length < 2) return
    var index = row.variants.findIndex(model => model.value === row.value)
    logic.selectModel(row.variants[(index + 1) % row.variants.length].value)
  }

  function cycleModel(delta) {
    var models = logic.choices
    if (!models.length) return
    var index = models.findIndex(model => model.value === root.currentModelKey)
    logic.selectModel(models[(index + delta + models.length) % models.length].value)
  }

  function selectModelByName(name) {
    var query = String(name || "").trim()
    if (logic.findModel(query)) return logic.selectModel(query)
    var matches = logic.choices.filter(model => ModelNames.matches(model, query))
    if (matches.length === 1 && !query.includes("/")) return logic.selectModel(matches[0].value)
    if (matches.length) {
      root.errorText = "Choose a provider and model"
      root.openPalette("models", query)
    } else root.errorText = "No model matching " + query
    return false
  }

  function syncSessionModel(model) {
    // Managed sessions may use the daemon's provider/model string form.
    // Only the first slash separates the provider from the exact model ID.
    if (typeof model === "string") {
      const slash = model.indexOf("/")
      if (slash <= 0) return
      model = { providerID: model.slice(0, slash), id: model.slice(slash + 1) }
    }
    var id = model?.id || model?.modelID
    if (!model?.providerID || typeof model.providerID !== "string" || typeof id !== "string" || !id
        || logic.switchingKey) return
    var key = logic.modelKey(model.providerID, id)
    var found = logic.findModel(key)
    var changed = root.currentModelKey !== key
    var selected = found || ModelNames.normalize(model, root.providerNames[model.providerID], "")
    logic.missingKey = !found && root.modelsLoaded ? key : ""
    logic.automatic = false
    root.currentModelKey = key
    root.currentModel = typeof model.variant === "string"
      ? Object.assign({}, selected, { variant: model.variant }) : selected
    if (changed && root.sessionId && root.messageModel.count > 0)
      root.appendInfo("Model", "Switched to " + selected.display)
    // A chat created by the CLI can use the model already shown here while
    // having no desktop cache entry. The session detail is authoritative.
    if (root.sessionId && root.sessionModels[root.sessionId] !== key) {
      root.sessionModels[root.sessionId] = key
      root.saveState()
    }
  }

  function models() {
    return JSON.stringify(logic.choices.map(row => ({
      value: row.value, label: row.display, current: row.value === root.currentModelKey
    })))
  }

  readonly property FileView modelFile: FileView {
    path: root.paths.stateHome + "/opencode/model.json"
    watchChanges: true
    printErrors: false
    onLoaded: logic.loadModels()
    onFileChanged: reload()
  }

  readonly property FileView effortFile: FileView {
    path: root.stateDir + "/model.json"
    atomicWrites: true
    watchChanges: true
    printErrors: false
    onLoaded: logic.loadModels()
    onFileChanged: reload()
  }
}
