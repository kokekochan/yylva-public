import QtQuick
import "RunRows.js" as Rows

QtObject {
  id: root
  required property var client
  required property bool active
  property bool runsOnly: false
  property string filter: ""
  property string project: ""
  property string selectedKey: ""
  property var snapshot: null
  property var items: []
  property int generation: 0
  property bool loading: false
  property bool writing: false
  property string error: ""
  property double clock: Date.now()
  readonly property bool connected: active && !!client && client.ready
  readonly property var allRows: Rows.sections(snapshot, items, runsOnly) || []
  readonly property var rows: Rows.filter(allRows, filter, project)
  readonly property int index: rows.findIndex(row => row.key === selectedKey)
  readonly property var current: index >= 0 ? rows[index] : null
  readonly property int count: items.filter(i => i.status === "open").length
  readonly property var projects: {
    const paths = []
    if (snapshot) for (const r of snapshot.active.concat(snapshot.completed))
      if (r.workspace && paths.indexOf(r.workspace) === -1) paths.push(r.workspace)
    return paths
  }
  readonly property var groups: {
    const sizes = {}
    for (const row of rows) sizes[row.group] = (sizes[row.group] || 0) + 1
    return sizes
  }

  function select(index) {
    selectedKey = index >= 0 && index < rows.length ? rows[index].key : ""
  }

  function focusRun(id) {
    select(rows.findIndex(row => row.id === id))
  }

  function firstMatch() {
    if (index < 0 && rows.length) select(0)
  }

  function reset() {
    ++generation
    loading = false
    writing = false
    error = ""
    snapshot = null
    items = []
    if (connected) refresh()
  }

  function refresh() {
    if (!connected || loading || writing) return
    const request = ++generation
    loading = true
    let snapshotData = null, inboxData = null, failed = false
    function accept(key, ok, data, message) {
      if (request !== root.generation || failed) return
      if (key === "snapshot") snapshotData = data
      else inboxData = data?.items
      if (ok && data && (key === "snapshot" || Array.isArray(inboxData))) {
        if (snapshotData === null || inboxData === null) return
        const rows = Rows.sections(snapshotData, inboxData, false)
        if (rows) {
          const firstLoad = !root.snapshot
          if (JSON.stringify(root.snapshot) !== JSON.stringify(snapshotData)) root.snapshot = snapshotData
          if (JSON.stringify(root.items) !== JSON.stringify(inboxData)) root.items = inboxData
          root.error = ""
          root.clock = Date.now()
          root.loading = false
          if (firstLoad) root.firstMatch()
          return
        }
      }
      failed = true
      root.loading = false
      root.error = message || "Incomplete Inbox. Refresh to try again."
    }
    client.managerList((ok, status, data, err) => accept("snapshot", ok, data, err))
    client.listAttention(false, (ok, status, data, err) => accept("items", ok, data, err))
  }

  function mark(expected, action) {
    if (!connected || !current?.item || current.item.id !== expected || writing || error
        || ["ack", "snooze", "resolve"].indexOf(action) < 0) return
    const request = ++generation
    loading = false
    writing = true
    client.attentionAction(expected, action, {}, (ok, status, data, message) => {
      if (request !== root.generation) return
      root.writing = false
      if (!ok || !data?.ok || data.item?.id !== expected) {
        root.error = message || "Could not update the Inbox item. Refresh first."
        return
      }
      root.selectedKey = ""
      root.refresh()
    })
  }

  property bool complete: false
  Component.onCompleted: {
    complete = true
    if (connected) refresh()
  }
  onConnectedChanged: if (complete) reset()
  onRunsOnlyChanged: if (complete) Qt.callLater(firstMatch)
  onFilterChanged: if (complete) Qt.callLater(firstMatch)
  onProjectChanged: if (complete) Qt.callLater(firstMatch)
  readonly property Connections clientSignals: Connections {
    target: root.client
    ignoreUnknownSignals: true
    function onConnectionGenerationChanged() { root.reset() }
  }
  readonly property Timer update: Timer {
    running: root.connected
    interval: 6000
    repeat: true
    onTriggered: root.refresh()
  }
}
