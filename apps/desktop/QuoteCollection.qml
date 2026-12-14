import QtQuick
import Quickshell
import Quickshell.Io

// Optional, explicitly configured quotation sources. Search locally before
// constructing a prompt, or show the daily quotation without a provider.
QtObject {
  id: source
  required property string curatedPath
  required property string bookPath
  required property var host

  readonly property FileView curatedFile: FileView {
    path: source.curatedPath
    watchChanges: path !== ""
    printErrors: false
    onLoaded: source.rebuild()
    onLoadFailed: source.rebuild()
    onFileChanged: reload()
  }

  readonly property FileView bookFile: FileView {
    path: source.bookPath
    watchChanges: path !== ""
    printErrors: false
    onLoaded: source.rebuild()
    onLoadFailed: source.rebuild()
    onFileChanged: reload()
  }

  property var entries: []
  readonly property var stopWords: ("the and for are but not you your our with this that have has had was were will would "
    + "can could should what when where which who how why its it's they them their there then than from into about "
    + "just like make made get got too very more most some any all one out off over under again also only own same "
    + "been being does did doing done because while until really want need know think").split(" ")

  function rebuild() {
    var list = []
    try {
      var curated = JSON.parse(curatedFile.text())
      for (var i = 0; i < curated.quotes.length; i++) {
        var q = curated.quotes[i]
        if (!q || !q.tr || !q.source || typeof q.tr.en !== "string") continue
        list.push({ id: q.id, chapter: "Daily quotations", text: q.tr.en, zh: q.zh,
                    source: q.source.en + " (" + q.source.year + ")" })
      }
    } catch (e) {}
    try {
      var book = JSON.parse(bookFile.text())
      for (var c = 0; c < book.chapters.length; c++) {
        var ch = book.chapters[c]
        for (var j = 0; j < ch.quotes.length; j++) {
          var bq = ch.quotes[j]
          if (!bq || typeof bq.text !== "string") continue
          list.push({ id: bq.id, chapter: ch.n + ". " + ch.title, text: bq.text, zh: "", source: bq.source })
        }
      }
    } catch (e2) {}
    source.entries = list
  }

  function words(text) {
    var out = []
    var raw = String(text || "").toLowerCase().match(/[a-z\u00c0-\u024f']{3,}/g) || []
    for (var i = 0; i < raw.length; i++) {
      var w = raw[i].replace(/'s$/, "").replace(/(ing|ed|es|s)$/, "")
      if (w.length >= 3 && source.stopWords.indexOf(raw[i]) < 0 && out.indexOf(w) < 0) out.push(w)
    }
    return out
  }

  function rank(problem, limit) {
    var wanted = words(problem)
    var scored = []
    for (var i = 0; i < source.entries.length; i++) {
      var q = source.entries[i]
      var body = words(q.text)
      var title = words(q.chapter)
      var score = 0
      for (var k = 0; k < wanted.length; k++) {
        if (body.indexOf(wanted[k]) >= 0) score += 1
        if (title.indexOf(wanted[k]) >= 0) score += 2
      }
      // short sayings read better as an answer than page-long passages
      if (q.text.length > 900) score -= 0.5
      scored.push({ q: q, score: score, at: i })
    }
    scored.sort(function(a, b) { return b.score - a.score || a.at - b.at })
    var picked = []
    for (var n = 0; n < scored.length && picked.length < limit; n++) picked.push(scored[n].q)
    // Nothing matched at all: give the model a spread across the book instead.
    if (scored.length > 0 && scored[0].score <= 0) {
      picked = []
      var stepBy = Math.max(1, Math.floor(source.entries.length / limit))
      for (var m = 0; m < source.entries.length && picked.length < limit; m += stepBy) picked.push(source.entries[m])
    }
    return picked
  }

  function daily() {
    var curated = source.entries.filter(function(q) { return /^q\d+$/.test(q.id) })
    if (curated.length === 0) return null
    var d = new Date()
    var day = Math.floor(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) / 86400000)
    return curated[((day * 2654435761) >>> 0) % curated.length]
  }

  function line(q) {
    return (q.zh ? q.zh + " " : "") + "\u201c" + q.text + "\u201d \u2014 " + (q.source || q.chapter)
  }

  function ask(problem) {
    if (source.entries.length === 0) rebuild()
    if (source.entries.length === 0) {
      host.statusText = "No quotations found. Check the configured JSON paths."
      return
    }
    var text = String(problem || "").trim()
    if (text === "") {
      var today = daily() || source.entries[0]
      host.statusText = "\u2605 " + line(today)
      return
    }
    var picks = rank(text, 25)
    if (!host.serviceReady) {
      // No model to ask: hand back the best match by words alone.
      host.statusText = "\u2605 " + line(picks[0]) + "  (copied)"
      Quickshell.execDetached(["wl-copy", "--", line(picks[0])])
      return
    }
    var lines = []
    for (var i = 0; i < picks.length; i++) {
      var q = picks[i]
      var t = q.text.length > 1200 ? q.text.substring(0, 1200) + " [\u2026]" : q.text
      lines.push("[" + q.id + "] (" + q.chapter + ")" + (q.zh ? " " + q.zh : "") + "\n" + t + "\n\u2014 " + q.source)
    }
    host.sendText("What would Mao do?\n\nProblem: " + text + "\n\n"
      + "Below are candidate quotations from Quotations from Chairman Mao Tse-tung (Foreign Languages Press, 1966; "
      + "transcribed by the Marxists Internet Archive) and your daily selection. Pick the ONE quotation that fits "
      + "this problem best. Quote it exactly as written below, word for word (you may shorten it with an ellipsis, "
      + "but never change or add words), then give its chapter and source. Then, in 3-5 sentences, say what this "
      + "advice would mean in practice for the problem. Do not invent quotations or attribute anything else to Mao. "
      + "Do not run tools.\n\n" + lines.join("\n\n"))
  }
}
