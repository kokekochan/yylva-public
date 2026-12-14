import QtQuick
import qs.Commons
import qs.Commons as Commons

Item {
  id: root
  required property var panel
  visible: false
  readonly property var usage: panel.usage

  // The coding models that run on hardware you own: this machine's, which
  // their lines start, stop, share, update and remove, and those a paired
  // machine runs. The local models service follows omarchy-models and runs
  // the setups started from the add screen.
  readonly property var localModelsService: panel.bar && panel.bar.shell && panel.bar.shell.firstPartyServiceFor
    ? panel.bar.shell.firstPartyServiceFor("omarchy.local-models") : null
  readonly property var localModels: localModelsService && localModelsService.localModel ? localModelsService.localModel.models || {} : {}

  // A line for each coding model set up on this machine, in whatever state,
  // and for each one a paired machine that's online is running. Its target
  // is what opens it: the recipe, or host/recipe for a paired machine's. The
  // lines carry only what names a model, so the status omarchy-models
  // rewrites twice a second while one downloads or loads doesn't rebuild
  // them: a line reads its model's state through localModelState.
  readonly property string localModelLinesKey: JSON.stringify(buildLocalModelLines(localModels,
    localModelsService ? localModelsService.setupRows() : [],
    localModelsService ? localModelsService.networkModels || {} : {},
    localModelsService ? localModelsService.localRecipes || [] : []))
  readonly property var localModelLines: JSON.parse(localModelLinesKey)

  function buildLocalModelLines(models, setups, network, list) {
    var recipes = {}
    for (var r = 0; r < list.length; r++) recipes[list[r].id] = list[r]
    var out = []
    var add = function(model, host) {
      var target = host ? host + "/" + model.recipe : model.recipe
      var recipe = host ? {} : (recipes[model.recipe] || {})
      out.push({
        providerId: "local",
        providerName: model.name || model.recipe,
        lineId: "local/" + target,
        iconId: model.vendor || "local",
        localModel: {
          target: target,
          host: host || "",
          decode_tok_s: model.decode_tok_s != null ? model.decode_tok_s : recipe.decode_tok_s,
          context: model.ctx != null ? model.ctx : recipe.context,
          memory_gib: recipe.memory_gib,
          ram_gib: recipe.ram_gib,
          best: recipe.best === true
        }
      })
    }
    for (var id in models)
      if (models[id].kind === "text") add(models[id], "")
    // A setup started from here, before status.json lists it.
    for (var s = 0; s < setups.length; s++)
      if (!models[setups[s].recipe] && setups[s].kind === "text") add(setups[s], "")
    for (var nid in network) {
      var shared = network[nid]
      if (shared.kind === "text" && shared.unit === "active" && shared.paired === true && String(shared.offline || "") === "") add(shared, shared.host)
    }
    return out
  }

  // A line's model on this machine as it is now: as status.json has it, or,
  // before that lists it, the setup starting, waiting its turn, or failed.
  // Null for a paired machine's, which has a line only while it runs.
  function localModelState(local) {
    if (!local || local.host !== "" || !localModelsService) return null
    return localModels[local.target] || localModelsService.setupRows().find(function(row) { return row.recipe === local.target }) || null
  }

  function localRunning(local) {
    if (!local) return false
    if (local.host !== "") return true
    var model = localModelState(local)
    return !!model && model.unit === "active" && model.sub_state === "running"
  }

  // What the network and local blocks of the add screen offer: each coding
  // model without a line, a paired machine's first, then one shared on the
  // tailnet by a machine not paired yet, which choosing pairs with. This
  // machine's are those set up here and every recipe that fits and isn't,
  // recommended first, then another DGX Spark cabled to this one. Those
  // being set up or paired with, and the one being started from here, stay,
  // showing how that goes.
  readonly property var ownModelOffers: {
    var offers = []
    var lines = localModelLines.filter(function(line) {
      return !usage.localModelAdded(line) || line.localModel.target === settingUpLocal || localSettingUp(localModelState(line.localModel))
    })
    var offerLine = function(targetList, line) {
      var model = localModelState(line.localModel)
      if (model && model.unit === "removing") return
      targetList.push({ target: line.localModel.target, name: line.providerName, vendor: line.iconId,
                        host: line.localModel.host, facts: line.localModel,
                        best: line.localModel.host === "" && line.localModel.best === true,
                        shortfall: memoryShort(line.localModel.target, line.localModel.ram_gib != null ? line.localModel.ram_gib : line.localModel.memory_gib, model) })
    }
    lines.filter(function(line) { return line.localModel.host !== "" }).forEach(function(line) { offerLine(offers, line) })
    var network = localModelsService ? localModelsService.networkModels || {} : {}
    for (var nid in network) {
      var shared = network[nid]
      if (shared.paired === true || String(shared.offline || "") !== "" || shared.kind !== "text" || shared.unit !== "active") continue
      offers.push({ target: nid, name: shared.name || shared.recipe, vendor: shared.vendor || "local", host: shared.host,
                    facts: { decode_tok_s: shared.decode_tok_s, context: shared.ctx }, pair: shared })
    }
    var localOffers = []
    lines.filter(function(line) { return line.localModel.host === "" }).forEach(function(line) { offerLine(localOffers, line) })
    var recipes = (localModelsService ? localModelsService.localRecipes || [] : []).filter(function(recipe) {
      return recipe.kind === "text" && recipe.available === true
        && !localModelLines.some(function(line) { return line.localModel.target === String(recipe.id) })
    })
    for (var r = 0; r < recipes.length; r++)
      localOffers.push({ target: String(recipes[r].id), name: recipes[r].name || String(recipes[r].id), vendor: recipes[r].vendor || "local",
                         host: "", facts: recipes[r], recipe: recipes[r], best: recipes[r].best === true,
                         shortfall: memoryShort(String(recipes[r].id), recipes[r].ram_gib != null ? recipes[r].ram_gib : recipes[r].memory_gib, null) })
    offers = offers.concat(sortLocalOffers(localOffers))
    var link = localModelsService && localModelsService.localModel ? localModelsService.localModel.link : null
    if (link && link.state === "available")
      offers.push({ target: "", name: link.host ? Commons.I18n.t("localModels.linkOffer").arg(link.host) : Commons.I18n.t("localModels.linkOfferUnnamed"),
                    vendor: "nvidia", host: "", facts: {}, link: link })
    return offers
  }

  function sortLocalOffers(offers) {
    return offers.slice().sort(function(a, b) { return (b.best ? 1 : 0) - (a.best ? 1 : 0) })
  }

  // A model on this machine that the memory free now can't start: one set up
  // that the engine judged too big, or a recipe needing more than is free,
  // which isn't set up then, as it couldn't run. What it needs and what's
  // free, either -1 where unknown; null when it fits, or when it's already
  // being set up or started from here.
  function memoryShort(target, needsGib, model) {
    if (target === settingUpLocal || localSettingUp(model)) return null
    var free = localModelsService ? localModelsService.memoryFreeGib : -1
    var needs = needsGib != null ? Number(needsGib) : -1
    var stopped = !!model && (model.unit === "inactive" || model.unit === "failed")
    if (stopped ? model.fits !== false : (!!model || needs < 0 || free < 0 || needs <= free)) return null
    return { needs: needs, free: free }
  }

  function memoryShortText(shortfall) {
    if (shortfall.needs < 0 || shortfall.free < 0 || shortfall.needs <= shortfall.free) return Commons.I18n.t("localModels.notEnoughMemory")
    return Commons.I18n.t("agents.memoryShort").arg(Commons.I18n.formatNumber(shortfall.needs, 0))
      .arg(Commons.I18n.formatNumber(shortfall.free, shortfall.free < 10 ? 1 : 0))
  }

  // The network block's share of the offers, which come first.
  readonly property int networkOfferCount: ownModelOffers.filter(function(offer) { return offer.host !== "" }).length
  // Local models offered for this machine, excluding a cabled-Spark link offer.
  readonly property int localModelOfferCount: ownModelOffers.filter(function(offer) { return offer.host === "" && !offer.link }).length

  function offerRecommended(offer, localCount) {
    return !!offer && offer.host === "" && !offer.link && offer.best === true && localCount > 1
  }

  // A model removed from this machine is no longer added, so set up again
  // it's offered on the add screen first. One still being set up, handing off
  // to the background unit, or downloading isn't installed yet either, and stays.
  function findRemovedLocalModels(added, models, setups, recipes, settingUp, handingOff) {
    var pending = handingOff || []
    return (added || []).filter(function(target) {
      return target.indexOf("/") < 0
        && target !== settingUp
        && pending.indexOf(target) < 0
        && !(models && models[target])
        && !(setups || []).some(function(row) { return row.recipe === target })
        && (recipes || []).some(function(recipe) { return String(recipe.id) === target && recipe.installed === false })
    })
  }

  readonly property var removedLocalModels: {
    if (!localModelsService) return []
    return findRemovedLocalModels(usage.addedLocalModels, localModels, localModelsService.setupRows(),
      localModelsService.localRecipes || [], settingUpLocal, localModelsService.handingOff || [])
  }
  onRemovedLocalModelsChanged: if (removedLocalModels.length > 0) Qt.callLater(function() {
    var dropped = removedLocalModels
    if (dropped.length > 0) usage.removeLocalModels(dropped)
  })

  // A model set up or started from the add screen keeps its row there,
  // showing how that goes, until it runs. Then it becomes the default if
  // nothing else was finished first, and the add screen steps back to the
  // panel, where it has its line.
  property string settingUpLocal: ""
  readonly property var localSetup: settingUpLocal === "" ? null : localModelState({ target: settingUpLocal, host: "" })

  // A tailnet model being paired with keeps its row too, its metadata line
  // saying how the pairing goes; once paired, it has its line in the panel and
  // becomes the default if nothing else was finished first.
  property string pairingLocal: ""
  onLocalModelLinesChanged: {
    if (pairingLocal === "" || !localModelLines.some(function(line) { return line.localModel.target === pairingLocal })) return
    if (usage.defaultAgent === "") panel.actions.selectLocalDefault(pairingLocal)
    pairingLocal = ""
    if (settingUpLocal === "" && panel.accounts.addStage === "pick") panel.accounts.cancelAdd()
  }

  // How the pairing is going: under way, or why it failed.
  readonly property var pairingStatus: {
    if (pairingLocal === "" || !localModelsService) return null
    var host = pairingLocal.split("/")[0]
    if (localModelsService.pairingId === pairingLocal)
      return { text: Commons.I18n.t("localModels.networkPairing").arg(host), failed: false }
    var failure = localModelsService.pairFailures[pairingLocal]
    if (failure)
      return { text: failure.message || Commons.I18n.t("localModels.networkPairFailed").arg(host), failed: true }
    return null
  }

  function localSettingUp(model) {
    return !!model && (model.panelSetup === true || model.unit === "installing")
  }

  // An offer's setup, or its start from here, as its row shows it.
  function offerMeter(offer) {
    if (!offer || offer.host !== "" || offer.target === "") return null
    var model = localModelState(offer)
    var starting = offer.target === settingUpLocal
    return starting || localSettingUp(model) ? panel.format.localMeter(model, starting) : null
  }
  onLocalSetupChanged: {
    if (!localSetup || localSetup.unit !== "active" || localSetup.sub_state !== "running") return
    var target = settingUpLocal
    Qt.callLater(function() {
      if (settingUpLocal !== target) return
      settingUpLocal = ""
      if (usage.defaultAgent === "") panel.actions.selectLocalDefault(target)
      if (pairingLocal === "" && panel.accounts.addStage === "pick") panel.accounts.cancelAdd()
    })
  }

  // A line's meters move by the second, so the clock ticks while one shows.
  readonly property bool localBusy: settingUpLocal !== "" || localModelLines.some(function(line) {
    var model = localModelState(line.localModel)
    return !!model && (["installing", "activating", "deactivating", "removing"].indexOf(model.unit) >= 0 || model.updating === true)
  })

  // What a model on this machine offers on its line. One the catalog has
  // moved on from offers its update, running or stopped, but not while it
  // loads, stops or is updated already. Sharing shows only while it runs:
  // where Tailscale can serve it, or where it's shared already, so it can
  // always be stopped. A stopped model stays shared and is served again when
  // it starts.
  function localActions(model, canShare) {
    if (!model || model.unit === "removing" || model.unit === "installing") return []
    var actions = []
    if (model.update && model.updating !== true && ["active", "inactive", "failed"].indexOf(model.unit) >= 0) actions.push("update")
    if (model.unit === "active" && (canShare || model.shared === true)) actions.push("share")
    if (model.unit !== "deactivating") actions.push("toggle")
    return actions
  }

  readonly property var localActionKinds: ({ update: "localUpdate", share: "localShare", toggle: "localToggle" })

  // A line's own buttons, in the order they show: none but on a model on
  // this machine.
  function localLineActions(line) {
    if (!line || !line.localModel) return []
    return localActions(localModelState(line.localModel), !!localModelsService && localModelsService.canShare)
  }

  // A failure with logs to read, which the line links to.
  function localLogsShown(line) {
    var meter = line && line.localModel ? panel.format.localMeter(localModelState(line.localModel), false) : null
    return !!meter && meter.logs === true
  }

  function localStartBlocked(model) {
    return !!model && model.unit !== "active" && model.unit !== "activating" && model.fits === false
  }

  // Starting, stopping, sharing and updating run in the background, and the
  // line follows what omarchy-models writes. The panel has no terminal: a
  // start that fails records its reason, which the line shows.
  function runLocalAction(local, action) {
    var model = localModelState(local)
    if (!model || localActions(model, !!localModelsService && localModelsService.canShare).indexOf(action) < 0) return
    if (action === "toggle") {
      var running = model.unit === "active" || model.unit === "activating"
      // Greyed out means not startable by any route: click, Return or Enter.
      if (!running && localStartBlocked(model)) return
      Util.execArgv(["omarchy-models", running ? "stop" : "start", model.recipe])
    } else if (action === "share") {
      Util.execArgv(["omarchy-models", "share", model.recipe].concat(model.shared ? ["--off"] : []))
    } else if (action === "update") {
      // Its bar starts at the press, before the engine has said a word, and
      // runs until the model is updated.
      for (var i = 0; panel.providerSections && i < panel.providerSections.count; i++) {
        var section = panel.providerSections.itemAt(i)
        if (section && section.local && section.local.target === local.target) {
          if (section.updating) return
          section.askUpdate()
          break
        }
      }
      Util.execArgv(["omarchy-models", "update", "--detach", model.recipe])
    }
  }

  // What pressing update means: how much it downloads, once the engine has
  // sized it, and that the model restarts.
  function updateTip(model) {
    var bytes = Number(model && model.update && model.update.download_bytes) || 0
    if (bytes >= 1e8) return Commons.I18n.t("localModels.updateDownloadGb").arg(Commons.I18n.formatNumber(bytes / 1e9, 1))
    if (bytes > 0) return Commons.I18n.t("localModels.updateDownloadMb").arg(Commons.I18n.formatNumber(Math.max(1, Math.round(bytes / 1e6)), 0))
    return Commons.I18n.t("localModels.update")
  }

  // The logs of a model that failed. A setup that failed before its
  // download began has only what it printed, so the terminal shows that and
  // closes as failed. The engine forgets a model's failure once its logs
  // have printed it, keeping their status for the terminal's last line.
  function showLocalLogs(model) {
    var recipe = Util.shellQuote(String(model.recipe))
    var command = model.panelSetup ? "printf %s " + Util.shellQuote(String(model.output)) + "; false"
      : "omarchy-models logs " + recipe + "; logs=$?; omarchy-models dismiss " + recipe + " >/dev/null 2>&1; (exit $logs)"
    Util.execArgv(["omarchy-launch-floating-terminal-with-presentation", command])
    panel.dismiss()
  }

  function ownModelFacts(recipe) {
    var facts = []
    if (recipe.memory_gib != null) facts.push(Commons.I18n.t("localModels.memoryFact").arg(Commons.I18n.formatNumber(recipe.memory_gib, 0)))
    if (recipe.decode_tok_s != null) facts.push(Commons.I18n.t("localModels.speedFact").arg(Commons.I18n.formatNumber(Math.round(recipe.decode_tok_s), 0)))
    if (recipe.context != null) facts.push(Commons.I18n.t("localModels.contextFact").arg(Commons.I18n.formatNumber(Math.round(Number(recipe.context) / 1024), 0)))
    return facts.join(" · ")
  }

  // The local model the default opens: the pinned one, else the one started
  // last.
  readonly property string localDefaultTarget: {
    var local = localModelsService && localModelsService.localModel ? localModelsService.localModel : {}
    var pin = usage.localPin
    if (pin !== "" && (pin.indexOf("/") >= 0 || localModels[pin])) return pin
    return String(local.last || "")
  }

  // Choosing a model adds it. One already running steps straight back to the
  // panel, where it has its line; one set up here and stopped starts, and one
  // not set up is set up, its row following that until it runs. A cabled Spark
  // is set up in a terminal, which asks for the other machine's password once.
  function chooseOwnModel(index) {
    var offer = ownModelOffers[index]
    // One the memory free can't start is neither started nor set up.
    if (!offer || offer.shortfall) return
    if (offer.link) {
      panel.dismiss()
      Util.execArgv(["omarchy-launch-floating-terminal-with-presentation", "omarchy-models link setup"])
      return
    }
    // A tailnet model not paired yet is paired with in the background, its
    // row saying how that goes; once paired, it has its line in the panel.
    if (offer.pair) {
      if (localModelsService.pairingId !== "") return
      usage.addLocalModel(offer.target)
      pairingLocal = offer.target
      localModelsService.pair(offer.pair)
      return
    }
    // A setup or start underway from here goes on; one that failed, or
    // whose password prompt was dismissed, is tried again. One downloading
    // from a terminal is added and followed.
    var meter = offerMeter(offer)
    if (meter && !meter.failed && usage.addedLocalModels.indexOf(offer.target) >= 0) return
    var local = { target: offer.target, host: offer.host }
    var model = localModelState(local)
    usage.addLocalModel(offer.target)
    if (localRunning(local)) {
      // Ready now, so it's the first one finished when nothing else is.
      if (usage.defaultAgent === "") panel.actions.selectLocalDefault(offer.target)
      if (settingUpLocal === "" && pairingLocal === "") {
        if (panel.accounts.addStage === "pick") panel.accounts.cancelAdd()
        else panel.focusKeys()
      }
      return
    }
    settingUpLocal = offer.target
    if (!model || model.panelSetup || (model.unit === "installing" && (model.install || {}).phase === "failed")) {
      var recipe = offer.recipe || (localModelsService.localRecipes || []).find(function(r) { return String(r.id) === offer.target })
      if (recipe) localModelsService.setUp(recipe)
    } else if ((model.unit === "inactive" || model.unit === "failed") && !localStartBlocked(model)) {
      Util.execArgv(["omarchy-models", "start", model.recipe])
    }
  }
}
