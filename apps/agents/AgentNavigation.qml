import QtQuick
import qs.Commons
import "ReorderModel.js" as Reorder
import "AgentCommands.js" as Commands

Item {
  id: root
  required property var panel
  visible: false
  readonly property var providers: panel.providers
  readonly property var usage: panel.usage

  property bool cursorActive: false

  // Keys, buttons and the command palette share these targets. Navigation
  // follows the same row breaks as the account and local model pickers.
  readonly property var keyRows: {
    var rows = []
    var toolbar = []
    if (panel.accounts.addStage === "") {
      toolbar.push({ kind: "chat", index: 0 }, { kind: "terminal", index: 0 }, { kind: "refresh", index: 0 })
      toolbar.push({ kind: "advice", index: 0 })
      if (panel.instructionsShown) toolbar.push({ kind: "instructions", index: 0 })
    }
    if (panel.addButtonShown) toolbar.push({ kind: "add", index: 0 })
    toolbar.push({ kind: "commands", index: 0 })
    rows.push(toolbar)
    if (panel.advisor.expanded && panel.accounts.addStage === "") {
      var report = [{ kind: "adviceRefresh", index: 0 }]
      if (panel.advisor.canCompare) report.push({ kind: "adviceCompare", index: 0 })
      if (panel.advisor.canDraft) report.push({ kind: "adviceDraft", index: 0 })
      rows.push(report)
    }
    if (panel.picking) {
      var blocks = [panel.accounts.addGroup("subscription"), panel.accounts.addGroup("provider")]
      // A block wraps at addColumns, and so do its rows.
      for (var b = 0; b < blocks.length; b++)
        for (var c = 0; c < blocks[b].length; c += panel.accounts.addColumns)
          rows.push(blocks[b].slice(c, c + panel.accounts.addColumns).map(function(choice) { return { kind: "choice", index: choice.providerId } }))
      for (var o = 0; o < panel.models.ownModelOffers.length; o++) rows.push([{ kind: "ownModel", index: o }])
    } else if (panel.accounts.addStage === "more") {
      var more = panel.accounts.moreChoices
      for (var r = 0; r < more.length; r++) rows.push([{ kind: "choice", index: more[r].providerId }])
    } else if (panel.accounts.addStage === "running") {
      if (panel.accounts.pasteLinkShown) rows.push([{ kind: "pasteCode", index: 0 }])
      if (panel.accounts.addUrl !== "" && !panel.accounts.addCheckingCode) rows.push([{ kind: "reopenSignIn", index: 0 }])
    } else if (panel.accounts.addStage === "") {
      for (var p = 0; p < providers.length; p++) {
        // Every line is a stop, so Ctrl+Up/Down can move it: its terminal
        // button when it has a harness of its own, else its mark. A removable
        // line offers its delete button first (when makes aren't open), one
        // that doesn't hold the star offers it, and a lapsed sign-in follows.
        var line = []
        if (providers[p].account) line.push({ kind: "rename", index: p })
        if (panel.actions.removable(providers[p]) && panel.actions.makesOpenIndex !== p)
          line.push({ kind: "providerRemove", index: p })
        if (panel.actions.defaultIdFor(providers[p]) !== "" && !panel.actions.starred(providers[p], providers[p].account || null))
          line.push({ kind: "providerStar", index: p })
        var stop = lineStop(p)
        var actions = panel.models.localLineActions(providers[p])
        for (var a = 0; a < actions.length; a++)
          if (panel.models.localActionKinds[actions[a]] !== stop) line.push({ kind: panel.models.localActionKinds[actions[a]], index: p })
        if (panel.actions.makesOpenIndex === p)
          for (var m = 0; m < panel.actions.starterPrompts.length; m++) line.push({ kind: "make:" + panel.actions.starterPrompts[m].kind, index: p })
        else if (panel.actions.launches(providers[p]))
          line.push({ kind: "makeToggle", index: p })
        if (panel.actions.desktopFor(providers[p])) line.push({ kind: "providerDesktop", index: p })
        line.push({ kind: stop, index: p })
        rows.push(line)
        if (panel.accounts.needsSignIn(providers[p])) rows.push([{ kind: "providerSignin", index: p }])
        if (panel.models.localLogsShown(providers[p])) rows.push([{ kind: "localLogs", index: p }])
      }
      if (panel.actions.starterShown) {
        for (var j = 0; j < panel.actions.starterPrompts.length; j += panel.actions.starterColumns) {
          var tiles = []
          for (var k = j; k < Math.min(j + panel.actions.starterColumns, panel.actions.starterPrompts.length); k++) tiles.push({ kind: "starter", index: k })
          rows.push(tiles)
        }
      }
    }
    return rows
  }
  property int keyRow: 0
  property int keyColumn: 0
  // What the keys act on: the cursor, shown or, while the mouse leads,
  // following it unseen, so Enter and Delete still work on what it's over.
  readonly property var keyTarget: {
    if (!(cursorActive || pointerActive) || keyRow < 0 || keyRow >= keyRows.length) return null
    var row = keyRows[keyRow]
    return row[Math.min(keyColumn, row.length - 1)]
  }

  function hasKey(kind, index) {
    return cursorActive && !!keyTarget && keyTarget.kind === kind && keyTarget.index === (index || 0)
  }

  function pointAt(kind, index) {
    for (var r = 0; r < keyRows.length; r++) {
      for (var c = 0; c < keyRows[r].length; c++) {
        if (keyRows[r][c].kind === kind && keyRows[r][c].index === (index || 0)) {
          keyRow = r
          keyColumn = c
          cursorActive = true
          return
        }
      }
    }
  }

  // A line's last stop, where Up and Down land: its terminal button, or for
  // a local model that isn't running yet, its play button, else its mark.
  function lineStop(p) {
    if (panel.actions.launches(providers[p])) return "providerLaunch"
    return panel.models.localLineActions(providers[p]).indexOf("toggle") >= 0 ? "localToggle" : "provider"
  }

  // The first arrow only shows where the cursor is, as in the other panels.
  function moveKey(dx, dy) {
    pointerActive = false
    if (keyRows.length === 0) return
    if (!cursorActive) {
      keyRow = panel.clamp(keyRow, 0, keyRows.length - 1)
      keyColumn = panel.clamp(keyColumn, 0, keyRows[keyRow].length - 1)
      cursorActive = true
      return
    }
    if (dy !== 0) {
      keyRow = panel.clamp(keyRow + dy, 0, keyRows.length - 1)
      // Arriving on an agent or account lands on its terminal button, so
      // Down then Enter starts the next one; a line without one lands on its
      // rightmost stop.
      var row = keyRows[keyRow]
      var last = row[row.length - 1].kind
      if (row[0].kind === "adviceRefresh" && last === "adviceDraft") {
        keyColumn = Math.min(keyColumn, row.length - 2)
        return
      }
      keyColumn = ["providerLaunch", "localToggle", "provider"].indexOf(last) >= 0 ? row.length - 1 : Math.min(keyColumn, row.length - 1)
    } else if (dx !== 0) {
      // A row can go while the cursor is on it, like the starters when the
      // last agent stops.
      keyRow = panel.clamp(keyRow, 0, keyRows.length - 1)
      keyColumn = panel.clamp(Math.min(keyColumn, keyRows[keyRow].length - 1) + dx, 0, keyRows[keyRow].length - 1)
    }
  }

  // The agent the cursor is in, by its position on the page.
  function providerIndexOfKey() {
    return lineOf(keyTarget)
  }

  // The agent a cursor stop belongs to, or -1.
  function lineOf(target) {
    if (!target) return -1
    if (["provider", "rename", "providerSignin", "providerLaunch", "providerStar", "providerRemove", "makeToggle", "providerDesktop",
         "localUpdate", "localShare", "localToggle", "localLogs"].indexOf(target.kind) >= 0 || target.kind.indexOf("make:") === 0) return target.index
    return -1
  }

  // Ctrl+Up/Down carries the agent the cursor is in up or down the page, and
  // the cursor along with it.
  function reorderProvider(dy) {
    if (dragIndex >= 0) return
    var from = providerIndexOfKey()
    if (from < 0) return
    var to = panel.clamp(from + dy, 0, providers.length - 1)
    if (to === from) return
    usage.moveProvider(usage.lineId(providers[from]), to)
    Qt.callLater(function() { pointAtProvider(to) })
  }

  // Keep the layout fixed until the lifted section settles.
  property var dragProviders: null
  property string dragProviderId: ""
  property int dragIndex: -1
  property int dragTarget: -1
  property real dragOffset: 0
  property real dragPressY: 0
  property var rowPitches: []
  property bool settling: false

  function beginProviderDrag(index, y) {
    if (dragIndex >= 0 || !panel.providerSections || !providers[index]) return
    var pitches = []
    for (var i = 0; i < panel.providerSections.count; i++) {
      var section = panel.providerSections.itemAt(i)
      if (!section) return
      pitches.push(section.height + panel.column.spacing)
    }
    rowPitches = pitches
    // Keep the same model object so grabbing does not rebuild the delegates.
    dragProviders = providers
    dragProviderId = usage.lineId(providers[index])
    dragPressY = y
    dragOffset = 0
    dragTarget = index
    dragIndex = index
  }

  function dragProviderOver(y) {
    if (dragIndex < 0 || settling) return
    dragOffset = y - dragPressY
    dragTarget = Reorder.dragTargetFor(dragIndex, dragOffset, rowPitches[dragIndex],
                                      dragTarget, providers.length, rowPitches)
  }

  function resetProviderDrag() {
    dropAnimation.stop()
    dragIndex = -1
    dragTarget = -1
    dragProviderId = ""
    dragOffset = 0
    settling = false
    dragProviders = null
  }

  function finishProviderDrag() {
    var id = dragProviderId
    var to = dragTarget
    var moved = dragIndex >= 0 && to !== dragIndex
    // Disable slot motion before replacing the model: it already matches the preview.
    dragIndex = -1
    if (moved) usage.moveProvider(id, to)
    resetProviderDrag()
    if (moved) Qt.callLater(function() { pointAtProvider(to) })
  }

  function settleProviderDrag(cancel) {
    if (dragIndex < 0) return
    dropAnimation.stop()
    settling = true
    if (cancel) dragTarget = dragIndex
    var offset = Reorder.dropOffset(dragIndex, dragTarget, rowPitches[dragIndex], rowPitches)
    if (Style.duration(150) === 0) {
      dragOffset = offset
      finishProviderDrag()
    } else {
      dropAnimation.to = offset
      dropAnimation.restart()
    }
  }

  function dropProvider() {
    if (!settling) settleProviderDrag(false)
  }

  NumberAnimation {
    id: dropAnimation
    target: root
    property: "dragOffset"
    duration: Style.duration(150)
    easing.type: Easing.OutCubic
    onFinished: root.finishProviderDrag()
  }

  // Keeps whatever the cursor lands on inside the scrolled view.
  function revealItem(item) {
    if (!item || !panel.column || !panel.panelFlick || !panel.panelFlick.interactive) return
    var top = item.mapToItem(panel.column, 0, 0).y
    var margin = Style.space(12)
    if (top - margin < panel.panelFlick.contentY)
      panel.panelFlick.contentY = Math.max(0, top - margin)
    else if (top + item.height + margin > panel.panelFlick.contentY + panel.panelFlick.height)
      panel.panelFlick.contentY = Math.min(panel.panelFlick.contentHeight - panel.panelFlick.height, top + item.height + margin - panel.panelFlick.height)
  }

  function toggleAdvice() {
    if (panel.accounts.addStage !== "") return
    if (panel.advisor.expanded) panel.advisor.hide()
    else panel.advisor.analyze()
    pointerActive = false
    pointAt("advice")
    if (panel.panelFlick) panel.panelFlick.contentY = 0
    panel.focusKeys()
  }

  function activate(target) {
    if (panel.actions.deleteTarget !== null || panel.renaming || dragIndex >= 0) return
    if (!target || target.kind === "refresh") return panel.refreshNow()
    var i = lineOf(target)
    if (i >= 0 && !providers[i]) return
    if (target.kind === "commands") panel.panelContent.showCommands()
    else if (target.kind === "close") panel.advisor.expanded ? panel.dismiss() : back()
    else if (target.kind === "advice") toggleAdvice()
    else if (target.kind === "adviceRefresh" && panel.advisor.expanded) panel.advisor.analyze()
    else if (target.kind === "adviceCompare" && panel.advisor.canCompare && panel.accounts.addStage === "")
      panel.chooseModelRequested()
    else if (target.kind === "adviceDraft" && panel.accounts.addStage === "") panel.advisor.draft()
    else if (target.kind === "chat") panel.showChat()
    else if (target.kind === "terminal") panel.openYylvaTerminal()
    else if (target.kind === "openCode") panel.openOpenCode()
    else if (target.kind === "picker") panel.openAgentPicker()
    else if (target.kind === "moveUp" || target.kind === "moveDown") {
      pointAtProvider(target.index)
      reorderProvider(target.kind === "moveUp" ? -1 : 1)
    } else if (target.kind === "rename") {
      var section = panel.providerSections && panel.providerSections.itemAt(target.index)
      if (section && section.account) section.startRename()
    } else if (target.kind === "add") panel.accounts.addStage !== "" ? panel.accounts.cancelAdd() : panel.accounts.addAccount()
    else if (target.kind === "instructions") panel.editInstructions()
    else if (target.kind === "choice") panel.accounts.chooseAddProvider(target.index)
    else if (target.kind === "ownModel") panel.models.chooseOwnModel(target.index)
    else if (target.kind === "pasteCode") panel.accounts.openPasteField()
    else if (target.kind === "reopenSignIn") panel.accounts.reopenSignIn()
    else if (target.kind === "providerLaunch") panel.actions.runLine(providers[target.index])
    else if (target.kind === "providerStar") panel.actions.makeDefault(providers[target.index], providers[target.index].account || null)
    else if (target.kind === "providerRemove") panel.actions.requestDelete(target.index)
    else if (target.kind === "makeToggle") panel.actions.openMakes(target.index)
    else if (target.kind === "providerDesktop") panel.actions.launchDesktop(providers[target.index])
    else if (target.kind.indexOf("make:") === 0) panel.actions.runLine(providers[target.index], target.kind.slice(5))
    else if (target.kind === "starter") panel.actions.startPrompt(panel.actions.starterPrompts[target.index].kind)
    else if (target.kind === "providerSignin") panel.accounts.signInAgain(providers[target.index], providers[target.index].account || null)
    else if (target.kind === "localUpdate") panel.models.runLocalAction(providers[target.index].localModel, "update")
    else if (target.kind === "localShare") panel.models.runLocalAction(providers[target.index].localModel, "share")
    else if (target.kind === "localToggle") panel.models.runLocalAction(providers[target.index].localModel, "toggle")
    else if (target.kind === "localLogs") panel.models.showLocalLogs(panel.models.localModelState(providers[target.index].localModel))
  }

  function back() {
    if (dragIndex >= 0) settleProviderDrag(true)
    else if (panel.accounts.addStage !== "") panel.accounts.cancelAdd()
    else if (panel.advisor.expanded) toggleAdvice()
    else if (panel.actions.makesOpenIndex >= 0) {
      var index = panel.actions.makesOpenIndex
      panel.actions.makesOpenIndex = -1
      pointAtProvider(index)
    } else panel.dismiss()
  }

  function tab(direction) {
    if (!panel.contentHost && panel.switchPanel) return panel.switchPanel(direction)
    if (!keyRows.length) return
    pointerActive = false
    var row = panel.clamp(keyRow, 0, keyRows.length - 1)
    var column = keyColumn
    if (cursorActive) {
      column += direction
      if (column < 0 || column >= keyRows[row].length) {
        row = (row + direction + keyRows.length) % keyRows.length
        column = direction > 0 ? 0 : keyRows[row].length - 1
      }
    }
    keyRow = row
    keyColumn = panel.clamp(column, 0, keyRows[row].length - 1)
    cursorActive = true
  }

  function commands() {
    return Commands.available(panel, keyRows)
  }

  function handleKey(event) {
    var key = event.key
    var mods = event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier | Qt.MetaModifier)
    var i = providerIndexOfKey()
    if (mods === Qt.ControlModifier && key === Qt.Key_K || key === Qt.Key_F1) {
      panel.panelContent.showCommands()
    } else if (mods === Qt.ControlModifier && (key === Qt.Key_Up || key === Qt.Key_Down)) {
      reorderProvider(key === Qt.Key_Up ? -1 : 1)
    } else if (mods === Qt.AltModifier) {
      var item = Commands.accelerator(panel, keyRows, key, i)
      if (!item) return false
      if (!event.isAutoRepeat) activate(item)
    } else if ((key === Qt.Key_Tab || key === Qt.Key_Backtab) && (mods & ~Qt.ShiftModifier) === 0) {
      tab(mods & Qt.ShiftModifier || key === Qt.Key_Backtab ? -1 : 1)
    } else if ((mods & ~Qt.ShiftModifier) !== 0) {
      return false
    } else if (key === Qt.Key_Escape) {
      back()
    } else if ((key === Qt.Key_PageUp || key === Qt.Key_PageDown) && panel.panelFlick) {
      var list = panel.panelFlick
      var page = Math.max(1, list.height - Style.space(24))
      list.contentY = panel.clamp(list.contentY + (key === Qt.Key_PageUp ? -page : page),
                                  0, Math.max(0, list.contentHeight - list.height))
    } else if (key === Qt.Key_Up || key === Qt.Key_K) {
      moveKey(0, -1)
    } else if (key === Qt.Key_Down || key === Qt.Key_J) {
      moveKey(0, 1)
    } else if (key === Qt.Key_Left || key === Qt.Key_H) {
      moveKey(-1, 0)
    } else if (key === Qt.Key_Right || key === Qt.Key_L) {
      moveKey(1, 0)
    } else if (key === Qt.Key_Return || key === Qt.Key_Enter || key === Qt.Key_Space) {
      if (!event.isAutoRepeat) activate(keyTarget)
    } else if (key === Qt.Key_Delete || key === Qt.Key_X) {
      if (!event.isAutoRepeat) panel.actions.requestDelete(i)
    } else if (key === Qt.Key_F2 && i >= 0) {
      activate({ kind: "rename", index: i })
    } else if (key === Qt.Key_R && (panel.accounts.addStage === "" || panel.picking)) {
      if (!event.isAutoRepeat) panel.refreshNow()
    } else if (panel.indexShown && key >= Qt.Key_1 && key <= Qt.Key_9 && key - Qt.Key_1 < providers.length) {
      pointerActive = false
      pointAtProvider(key - Qt.Key_1)
    } else {
      return false
    }
    return true
  }

  // The cursor's place on a line: its terminal button, or its mark.
  function pointAtProvider(i) {
    pointAt(lineStop(i), i)
  }

  // Whichever moved last, the mouse or the keys, engages a line, never
  // both. Only the pointer really moving counts: the keys reflow the panel
  // under a parked one, which reads as hovering whatever lands beneath it.
  property bool pointerActive: false
  property point pointerSpot: Qt.point(-1, -1)
  function pointerMoved(spot) {
    if (spot.x === pointerSpot.x && spot.y === pointerSpot.y) return
    pointerSpot = spot
    if (pointerActive) return
    pointerActive = true
    cursorActive = false
  }

  // The keyboard's cursor follows the mouse unseen, so the next arrow
  // starts from there.
  function pointerOnLine(i) {
    if (!pointerActive) return
    var row = keyRows[keyRow]
    if (!row || lineOf(row[Math.min(keyColumn, row.length - 1)]) !== i) pointAtProvider(i)
    cursorActive = false
  }

  // A control under the mouse draws its own hover.
  function hoverAt(kind, index) {
    if (!pointerActive) return
    pointAt(kind, index)
    cursorActive = false
  }

  // Picking an agent to add starts on the first one, ready for Enter. The
  // rows follow the same stage change, so the cursor waits a tick for them.
  function resetKeys() {
    cursorActive = false
    pointerActive = false
    keyRow = 0
    keyColumn = 0
    Qt.callLater(function() {
      if (!panel.picking || !panel.presented || (panel.advisor.expanded && panel.accounts.addStage === "")) return
      var first = panel.accounts.addGroup("subscription")[0] || panel.accounts.addGroup("provider")[0]
      if (first) pointAt("choice", first.providerId)
    })
  }
}
