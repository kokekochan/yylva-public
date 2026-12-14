import QtQuick

// Present cached reports as soon as possible. Let the daemon own collection,
// retries and stale markers. Errors from a provider can contain private text,
// so only expose fixed, actionable messages here.
QtObject {
  id: refresh
  required property var client
  required property bool available
  property bool busy: false
  property int generation: 0
  property bool haveCache: false
  property string problem: ""
  signal received(var records)

  onAvailableChanged: {
    ++generation
    busy = false
    haveCache = false
    problem = ""
  }

  function current(ticket) {
    return available && busy && generation === ticket
  }

  function request() {
    if (!available || busy) return
    var ticket = ++generation
    busy = true
    problem = ""
    if (!haveCache) {
      client.get("/v1/usage/legacy", function(ok, status, data) {
        if (!refresh.current(ticket) || !ok || !Array.isArray(data?.records) || !data.records.length) return
        refresh.haveCache = true
        refresh.received(data.records)
      })
    }
    client.refreshUsage(null, function(ok, status, result) {
      if (!refresh.current(ticket)) return
      var partial = Array.isArray(result?.errors) && result.errors.length > 0
      refresh.client.get("/v1/usage/legacy", function(readOk, readStatus, data) {
        if (!refresh.current(ticket)) return
        var valid = readOk && Array.isArray(data?.records)
        if (!ok || !valid) refresh.problem = "Usage refresh failed."
        else if (partial) refresh.problem = "Some usage sources did not refresh."
        // Keep a saved report on a partial failure, even if the second
        // read is empty. A successful empty collection clears it.
        if (valid && (data.records.length || (ok && !partial))) {
          refresh.haveCache = true
          refresh.received(data.records)
        }
        refresh.busy = false
      })
    })
  }
}
