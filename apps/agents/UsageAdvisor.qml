import QtQuick
import Quickshell.Io
import "UsageAdvice.js" as Advice

// An explicit local analysis is separate from collecting provider usage.
// The CLI owns every rule, including how to interpret incomplete evidence.
Item {
  id: root
  required property var panel
  visible: false
  property bool expanded: false
  property var active: null
  readonly property bool busy: active !== null
  property var report: null
  property string problem: ""
  property string checkedAt: ""
  readonly property bool canCompare: expanded && !!report && panel.embedded && !!panel.contentHost
    && report.recommendations.some(function(row) { return row.kind === "model_fit" })

  readonly property bool canDraft: expanded && !!report && panel.allowAdviceDraft
    && panel.embedded && !!panel.contentHost && report.recommendations.length > 0

  function draft() {
    if (!canDraft) return
    // Include only the bounded, already visible report. The host opens an
    // editable local draft. It never submits a question on its own.
    const lines = [
      "Help me choose where to spend model capacity. Start by asking about missing priorities, risks and quality requirements.",
      "Which checks could I handle locally or try on a lighter model? Which need deeper reasoning? Propose a small comparison with a way to verify quality.",
      "Use only the observations below. Distinguish requested models from confirmed usage. Do not invent prices, run commands or change settings.",
      "", report.summary
    ]
    for (const row of report.recommendations) lines.push("• " + row.evidence + " " + row.action)
    lines.push(report.limitations.join(" "))
    panel.draftAdviceRequested(lines.join("\n"))
  }

  function hide() {
    expanded = false
    dispose()
    report = null
    problem = ""
    checkedAt = ""
  }

  function analyze() {
    if (busy || !panel.presented || panel.accounts.addStage !== "") return
    expanded = true
    problem = ""
    report = null
    checkedAt = ""
    active = factory.createObject(root, {
      command: [panel.executable, "usage", "advise", "--json"]
    })
    if (!active) {
      problem = "Could not start " + panel.executable + ". Check the installation and retry."
      return
    }
    watchdog.restart()
    active.running = true
  }

  function dispose() {
    var job = active
    if (!job) return
    active = null
    watchdog.stop()
    job.running = false
    job.destroy()
  }

  // Exit and stream completion can arrive in either order. Ignore a late
  // result from a closed report, even when another check has already begun.
  function complete(job) {
    if (job !== active || job.code === null) return
    if (job.code !== 0) {
      problem = "Could not read local usage. Run " + panel.executable + " status and retry."
    } else {
      if (!job.received) return
      report = job.parsed
      if (report) checkedAt = Qt.formatTime(new Date(), "hh:mm")
      else problem = "Unexpected usage report. Check that the CLI and desktop versions match, then retry."
    }
    dispose()
  }

  Timer {
    id: watchdog
    objectName: "usageAdviceTimeout"
    interval: 12000
    onTriggered: {
      if (!root.busy) return
      root.problem = "Local analysis timed out. Run " + root.panel.executable + " status and retry."
      root.dispose()
    }
  }

  Component {
    id: factory
    Process {
      id: job
      property var code: null
      property bool received: false
      property var parsed: null
      stdout: StdioCollector {
        waitForEnd: true
        onStreamFinished: {
          if (job !== root.active) return
          job.parsed = Advice.parse(text)
          job.received = true
          root.complete(job)
        }
      }
      stderr: StdioCollector { waitForEnd: true }
      onExited: function(exitCode) {
        job.code = exitCode
        root.complete(job)
      }
    }
  }

  Component.onDestruction: if (active) active.running = false
}
