import QtQuick
import QtQuick.Controls
import "ThemeTokens.js" as Tokens

// The daemon owns line numbers and syntax spans. Render only visible rows.
// A mode change, pure rename or historic review may have only a raw patch.
ListView {
  id: diff
  required property var file
  property var theme: Tokens.yylvaGreen
  property color accent: theme.accent
  readonly property bool numbered: !!file?.rows?.length
  readonly property int selectedLine: {
    var row = file?.rows?.[currentIndex]
    return row?.new_line || row?.old_line || 0
  }
  readonly property int numberWidth: {
    var max = 9999
    for (var row of file?.rows || []) max = Math.max(max, row.old_line || 0, row.new_line || 0)
    return Math.ceil(metrics.advanceWidth(String(max)))
  }

  function escapeHtml(s) {
    return String(s || "").replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
  }

  function syntaxColor(kind) {
    if (kind === "keyword") return accent
    if (kind === "comment") return theme.muted
    if (kind === "string" || kind === "type" || kind === "constructor") return Qt.tint(theme.foreground, Qt.alpha(accent, 0.48))
    if (["number", "boolean", "constant", "function", "property", "attribute"].indexOf(kind) !== -1)
      return Qt.tint(theme.foreground, Qt.alpha(accent, 0.78))
    return theme.foreground
  }

  function formatRowHtml(row) {
    var text = row.text || ""
    var spans = row.spans || []
    if (!spans.length) return escapeHtml(text)
    // Rust span offsets count Unicode scalar values. JS slices use UTF-16.
    var offsets = []
    for (var pos = 0; pos < text.length; pos++) {
      offsets.push(pos)
      if (text.codePointAt(pos) > 0xffff) pos++
    }
    offsets.push(text.length)
    var out = ""
    var cursor = 0
    for (var sp of spans) {
      if (!sp || !Number.isInteger(sp.start) || !Number.isInteger(sp.end)
          || sp.start < 0 || sp.end >= offsets.length || sp.end <= sp.start) continue
      var s = offsets[sp.start]
      var e = offsets[sp.end]
      if (s < cursor) continue
      out += escapeHtml(text.slice(cursor, s))
      out += "<span style='color:" + syntaxColor(sp.kind) + "'>" + escapeHtml(text.slice(s, e)) + "</span>"
      cursor = e
    }
    return out + escapeHtml(text.slice(cursor))
  }

  function goHunk(step) {
    if (!numbered) return
    var i = currentIndex < 0 && step < 0 ? count : currentIndex
    for (var n = 0; n < count; n++) {
      i = (i + step + count) % count
      if (file.rows[i].kind !== "hunk") continue
      currentIndex = i
      positionViewAtIndex(i, ListView.Beginning)
      forceActiveFocus(Qt.ShortcutFocusReason)
      return
    }
  }

  function moveAcross(delta) {
    contentX = Math.max(0, Math.min(contentWidth - width, contentX + delta))
  }

  Accessible.role: Accessible.List
  Accessible.name: "Diff for " + (file?.path || "no file")
  clip: true
  activeFocusOnTab: true
  boundsBehavior: Flickable.StopAtBounds
  flickableDirection: Flickable.AutoFlickIfNeeded
  model: !file ? [] : numbered ? file.rows
    : file.is_binary ? ["Binary file differs"] : (file.patch || "No text hunks").split("\n")
  currentIndex: -1
  onModelChanged: {
    currentIndex = -1
    contentX = 0
    positionViewAtBeginning()
  }
  Keys.onLeftPressed: moveAcross(-64)
  Keys.onRightPressed: moveAcross(64)
  onActiveFocusChanged: if (activeFocus && currentIndex < 0 && count > 0) currentIndex = 0

  FontMetrics {
    id: metrics
    font.family: diff.theme.fontFamily
    font.pixelSize: diff.theme.type.label
  }
  Binding on contentWidth {
    delayed: true
    value: Math.max(diff.width, diff.contentItem.childrenRect.width)
  }
  ScrollBar.vertical: ScrollBar {}
  ScrollBar.horizontal: ScrollBar {}

  delegate: Rectangle {
    id: line
    required property var modelData
    required property int index
    readonly property string kind: diff.numbered ? modelData.kind : "meta"
    readonly property string body: diff.numbered ? modelData.text : String(modelData)
    readonly property string marker: kind === "addition" ? "+" : kind === "deletion" ? "−" : " "
    readonly property int gutterWidth: diff.numbered ? gutter.implicitWidth : 0
    width: Math.max(diff.width, gutterWidth + source.implicitWidth + 24)
    height: 22
    color: kind === "addition" ? diff.theme.selection
         : kind === "deletion" ? diff.theme.panel
         : kind === "hunk" ? diff.theme.hover : diff.theme.background
    Accessible.role: Accessible.ListItem
    Accessible.name: diff.numbered
      ? [kind, modelData.old_line || "", modelData.new_line || "", body].join(" ")
      : body
    Accessible.selected: ListView.isCurrentItem
    TapHandler {
      onTapped: {
        diff.currentIndex = line.index
        diff.forceActiveFocus(Qt.MouseFocusReason)
      }
    }

    Text {
      id: source
      objectName: "sourceText"
      x: line.gutterWidth + 8
      anchors.verticalCenter: parent.verticalCenter
      textFormat: diff.numbered && line.modelData.spans?.length ? Text.RichText : Text.PlainText
      text: textFormat === Text.RichText
        ? "<pre style='margin:0'>" + diff.formatRowHtml(line.modelData) + "</pre>" : line.body
      color: line.kind === "hunk" ? diff.accent : diff.theme.foreground
      font: metrics.font
    }
    // Compensate for horizontal scrolling so old/new numbers remain readable.
    Rectangle {
      objectName: "lineNumbers"
      x: diff.contentX
      width: line.gutterWidth
      height: line.height
      visible: diff.numbered
      color: line.color
      Row {
        id: gutter
        anchors.verticalCenter: parent.verticalCenter
        spacing: 8
        leftPadding: 8
        Text {
          visible: diff.file?.status !== "A"
          width: diff.numberWidth
          horizontalAlignment: Text.AlignRight
          text: line.modelData?.old_line ?? ""
          color: line.kind === "deletion" ? diff.theme.foreground : diff.theme.muted
          font: metrics.font
        }
        Text {
          visible: diff.file?.status !== "D"
          width: diff.numberWidth
          horizontalAlignment: Text.AlignRight
          text: line.modelData?.new_line ?? ""
          color: line.kind === "addition" ? diff.accent : diff.theme.muted
          font: metrics.font
        }
        Text {
          text: line.marker
          color: line.kind === "deletion" ? diff.theme.foreground : diff.accent
          font: metrics.font
        }
      }
    }
    Rectangle {
      visible: line.ListView.isCurrentItem
      x: diff.contentX
      width: diff.width
      height: line.height
      color: "transparent"
      border.color: diff.activeFocus ? diff.accent : diff.theme.border
    }
  }
}
