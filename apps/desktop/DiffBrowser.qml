import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "ThemeTokens.js" as Tokens

// Used for both live Git snapshots and immutable review artifacts. No writes
// here. Keep the selected path distinct from the row under the keyboard cursor.
Item {
  id: root
  required property string scope
  property var theme: Tokens.yylvaGreen
  property color accent: theme.accent
  property bool shortcutsEnabled: true
  property var diffFiles: []
  property string selectedPath: ""
  property string filterText: ""
  property bool treeVisible: true
  property bool fileCollapsed: false
  property var collapsedFolders: Object.create(null)
  property var filteredCollapse: Object.create(null)
  readonly property var treeRows: filteredTreeRows()
  readonly property string summary: {
    var added = 0, deleted = 0
    for (var file of diffFiles) {
      added += Number(file.additions) || 0
      deleted += Number(file.deletions) || 0
    }
    return diffFiles.length + (diffFiles.length === 1 ? " file" : " files")
      + "  +" + added + " −" + deleted
  }
  readonly property var selectedFile: activeFile()
  readonly property int selectedLine: fileCollapsed ? 0 : rows.selectedLine
  readonly property bool validSelection: !!selectedFile
      && !/[\x00-\x1f\x7f-\x9f\u2028-\u202e\u2066-\u2069\ufffd]/.test(selectedPath)
  readonly property bool hasHunks: !!selectedFile?.rows?.some(row => row.kind === "hunk")
  readonly property var actions: [search, tree, fold, prevFile, nextFile, prevHunk, nextHunk]

  function activeFile() {
    if (!selectedPath) return null
    for (var row of treeRows)
      if (!row.isFolder && row.key === selectedPath) return row.file
    return null
  }

  function filteredTreeRows() {
    var q = filterText.trim().toLowerCase()
    var collapsed = q ? filteredCollapse : collapsedFolders
    // Keep siblings together even when the daemon reports renames last.
    var files = diffFiles.filter(f => !q || f.path.toLowerCase().indexOf(q) >= 0)
    files.sort((a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0)
    var seen = Object.create(null)
    var result = []
    for (var f of files) {
      var parts = f.path.split("/")
      var prefix = ""
      var hidden = false
      for (var d = 0; d < parts.length - 1; d++) {
        prefix = prefix ? prefix + "/" + parts[d] : parts[d]
        if (!seen[prefix]) {
          seen[prefix] = true
          result.push({ isFolder: true, key: prefix, label: parts[d],
                        depth: d, collapsed: !!collapsed[prefix] })
        }
        if (collapsed[prefix]) { hidden = true; break }
      }
      if (!hidden)
        result.push({ isFolder: false, key: f.path, label: parts[parts.length - 1],
                      depth: parts.length - 1, file: f })
    }
    return result
  }

  function toggleFolder(key) {
    var filtered = filterText.trim() !== ""
    var next = Object.assign(Object.create(null), filtered ? filteredCollapse : collapsedFolders)
    next[key] = !next[key]
    if (filtered) filteredCollapse = next
    else collapsedFolders = next
    focusPath(key, true)
  }

  function fileIcon(path) {
    var ext = path.split(".").pop().toLowerCase()
    if (["ts", "tsx", "mts", "cts"].includes(ext)) return "TS"
    if (["yml", "yaml"].includes(ext)) return "YML"
    if (["png", "jpg", "svg", "webp"].includes(ext)) return "IMG"
    if (["rs", "js", "qml", "css", "md", "sh"].includes(ext)) return ext.toUpperCase()
    return ""
  }

  function focusPath(path, folder) {
    var idx = treeRows.findIndex(r => r.key === path && r.isFolder === folder)
    if (idx < 0) return
    files.currentIndex = idx
    if (treeVisible) files.positionViewAtIndex(idx, ListView.Contain)
  }

  function choose(index) {
    var row = treeRows[index]
    if (!row) return
    if (row.isFolder) {
      toggleFolder(row.key)
    } else {
      selectedPath = row.key
      fileCollapsed = false
      focusPath(selectedPath, false)
    }
  }

  function moveFile(step) {
    var i = treeRows.findIndex(r => !r.isFolder && r.key === selectedPath)
    if (i === -1 && step < 0) i = 0
    for (var count = 0; count < treeRows.length; count++) {
      i = (i + step + treeRows.length) % treeRows.length
      if (treeRows[i].isFolder) continue
      choose(i)
      break
    }
  }

  function focusFirst() {
    if (selectedFile && !fileCollapsed) rows.forceActiveFocus(Qt.ShortcutFocusReason)
    else if (treeVisible) filter.forceActiveFocus(Qt.ShortcutFocusReason)
    else toggle.forceActiveFocus(Qt.ShortcutFocusReason)
  }

  onFilterTextChanged: filteredCollapse = Object.create(null)
  onSelectedPathChanged: focusPath(selectedPath, false)
  onTreeVisibleChanged: if (treeVisible) focusPath(selectedPath, false)

  component Command: ViewAction {
    listen: root.shortcutsEnabled && root.enabled && root.visible
  }
  Command {
    id: search
    objectName: root.scope + ".filter"
    shortcut: "Ctrl+F"
    text: "Filter files"
    onTriggered: {
      root.treeVisible = true
      filter.forceActiveFocus(Qt.ShortcutFocusReason)
      filter.selectAll()
    }
  }
  Command {
    id: tree
    objectName: root.scope + ".files"
    shortcut: "Alt+T"
    text: root.treeVisible ? "Hide file tree" : "Show file tree"
    onTriggered: root.treeVisible = !root.treeVisible
  }
  Command {
    id: fold
    objectName: root.scope + ".fold"
    shortcut: "Alt+Z"
    text: root.fileCollapsed ? "Expand diff" : "Fold diff"
    enabled: !!root.selectedFile
    onTriggered: root.fileCollapsed = !root.fileCollapsed
  }
  Command {
    id: prevFile
    objectName: root.scope + ".previous"
    shortcut: "Alt+Up"
    text: "Previous file"
    enabled: root.treeRows.some(r => !r.isFolder)
    onTriggered: root.moveFile(-1)
  }
  Command {
    id: nextFile
    objectName: root.scope + ".next"
    shortcut: "Alt+Down"
    text: "Next file"
    enabled: prevFile.enabled
    onTriggered: root.moveFile(1)
  }
  Command {
    id: prevHunk
    objectName: root.scope + ".previousHunk"
    shortcut: "Alt+Left"
    text: "Previous hunk"
    enabled: root.hasHunks && !root.fileCollapsed
    onTriggered: rows.goHunk(-1)
  }
  Command {
    id: nextHunk
    objectName: root.scope + ".nextHunk"
    shortcut: "Alt+Right"
    text: "Next hunk"
    enabled: prevHunk.enabled
    onTriggered: rows.goHunk(1)
  }

  component LabelText: Text {
    textFormat: Text.PlainText
    color: root.theme.foreground
    font.family: root.theme.fontFamily
    font.pixelSize: root.theme.type.label
  }
  component Tool: PatchButton {
    theme: root.theme
    accent: root.accent
    flat: true
    Accessible.name: command.text
  }

  SplitView {
    id: split
    anchors.fill: parent
    orientation: width < 560 ? Qt.Vertical : Qt.Horizontal
    handle: Rectangle {
      implicitWidth: 5
      implicitHeight: 5
      color: SplitHandle.hovered || SplitHandle.pressed ? root.accent : root.theme.background
    }

    Rectangle {
      id: preview
      SplitView.fillWidth: true
      SplitView.fillHeight: true
      SplitView.minimumWidth: Math.min(split.width, 240)
      SplitView.minimumHeight: Math.min(split.height / 2, 100)
      clip: true
      color: root.theme.background
      border.color: root.theme.border
      ColumnLayout {
        anchors.fill: parent
        anchors.margins: 1
        spacing: 0

        Rectangle {
          Layout.fillWidth: true
          implicitHeight: 36
          color: root.theme.surface
          RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 8
            anchors.rightMargin: 4
            spacing: 4
            LabelText {
              visible: !!text && preview.width >= 360
              text: root.selectedFile ? root.fileIcon(root.selectedPath) : ""
              color: root.accent
              font.bold: true
            }
            LabelText {
              objectName: "diffPath"
              Layout.fillWidth: true
              text: !root.selectedFile ? "No file selected"
                : (root.selectedFile.old_path ? root.selectedFile.old_path + " → " : "") + root.selectedPath
              elide: Text.ElideMiddle
              font.bold: true
              ToolTip.visible: pathHover.hovered && truncated
              ToolTip.text: "<pre>" + rows.escapeHtml(text) + "</pre>"
              HoverHandler { id: pathHover }
            }
            LabelText {
              visible: !!root.selectedFile && preview.width >= 312
              text: root.selectedFile?.is_binary ? "Binary"
                : "+" + (root.selectedFile?.additions || 0) + " −" + (root.selectedFile?.deletions || 0)
              color: root.accent
            }
            Tool { visible: root.hasHunks && preview.width > 608; command: prevHunk; text: "‹" }
            Tool { visible: root.hasHunks && preview.width > 608; command: nextHunk; text: "›" }
            Tool {
              objectName: "foldDiff"
              command: fold
              text: root.fileCollapsed ? "Open" : "Fold"
            }
            Tool {
              id: toggle
              objectName: "toggleTree"
              command: tree
              text: "Files"
              selected: root.treeVisible
            }
          }
        }

        NumberedDiff {
          id: rows
          objectName: "diffRows"
          Layout.fillWidth: true
          Layout.fillHeight: true
          visible: !root.fileCollapsed
          file: root.selectedFile
          theme: root.theme
          accent: root.accent
        }
        LabelText {
          visible: root.fileCollapsed
          Layout.fillWidth: true
          Layout.fillHeight: true
          text: "Diff folded    Alt+Z to expand"
          verticalAlignment: Text.AlignVCenter
          horizontalAlignment: Text.AlignHCenter
          color: root.theme.muted
        }
      }
    }

    Rectangle {
      objectName: "changedFiles"
      visible: root.treeVisible
      SplitView.preferredWidth: root.width * 0.31
      SplitView.minimumWidth: Math.min(196, split.width)
      SplitView.preferredHeight: split.height * 0.37
      SplitView.minimumHeight: Math.min(split.height / 2, 116)
      clip: true
      color: root.theme.surface
      border.color: root.theme.border

      ColumnLayout {
        anchors.fill: parent
        anchors.margins: 1
        spacing: 4

        TerminalField {
          id: filter
          objectName: "fileFilter"
          Layout.fillWidth: true
          Layout.margins: 4
          theme: root.theme
          accent: root.accent
          compact: true
          placeholderText: "Filter files    Ctrl+F"
          text: root.filterText
          onTextEdited: root.filterText = text
          onAccepted: {
            root.choose(root.treeRows.findIndex(r => !r.isFolder))
            if (root.selectedFile) rows.forceActiveFocus(Qt.ShortcutFocusReason)
          }
          Keys.onDownPressed: files.forceActiveFocus(Qt.TabFocusReason)
        }
        LabelText {
          Layout.fillWidth: true
          Layout.leftMargin: 8
          text: "Changed files  " + root.diffFiles.length
          color: root.theme.muted
          font.bold: true
        }

        ListView {
          id: files
          objectName: "fileRows"
          Layout.fillWidth: true
          Layout.fillHeight: true
          clip: true
          activeFocusOnTab: true
          boundsBehavior: Flickable.StopAtBounds
          model: root.treeRows
          Accessible.role: Accessible.Tree
          Accessible.name: "Changed files"
          ScrollBar.vertical: ScrollBar {}
          Keys.onReturnPressed: root.choose(currentIndex)
          Keys.onEnterPressed: root.choose(currentIndex)
          Keys.onSpacePressed: root.choose(currentIndex)
          Keys.onRightPressed: {
            var row = root.treeRows[currentIndex]
            if (row?.collapsed) root.toggleFolder(row.key)
            else if (row && !row.isFolder) { root.choose(currentIndex); root.focusFirst() }
          }
          Keys.onLeftPressed: {
            var row = root.treeRows[currentIndex]
            if (!row) return
            if (row.isFolder && !row.collapsed) root.toggleFolder(row.key)
            else if (row.key.lastIndexOf("/") > 0)
              root.focusPath(row.key.slice(0, row.key.lastIndexOf("/")), true)
          }

          LabelText {
            anchors.centerIn: parent
            visible: !files.count
            text: root.filterText ? "No matches" : "No files"
            color: root.theme.muted
          }
          delegate: Rectangle {
            id: entry
            required property int index
            required property var modelData
            readonly property bool chosen: !modelData.isFolder && modelData.key === root.selectedPath
            readonly property string language: !modelData.isFolder && files.width >= 280
              ? root.fileIcon(modelData.key) : ""
            readonly property string status: modelData.isFolder ? "" : (modelData.file.status || "M").charAt(0)
            width: files.width
            height: 26
            color: chosen ? root.theme.selection : hover.hovered ? root.theme.hover : "transparent"
            border.width: files.activeFocus && ListView.isCurrentItem ? 1 : 0
            border.color: root.accent
            Accessible.role: Accessible.TreeItem
            Accessible.name: modelData.key + (modelData.isFolder
              ? (modelData.collapsed ? " collapsed" : " expanded") : " " + status + " " + totals.text)
            Accessible.selected: chosen
            Accessible.onPressAction: root.choose(index)
            HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
            TapHandler {
              onTapped: {
                files.forceActiveFocus(Qt.MouseFocusReason)
                root.choose(entry.index)
              }
            }
            RowLayout {
              anchors.fill: parent
              anchors.leftMargin: 8 + Math.min(files.width * 0.24, entry.modelData.depth * 14)
              anchors.rightMargin: 12
              spacing: 6
              LabelText {
                text: entry.modelData.isFolder ? (entry.modelData.collapsed ? "▸" : "▾")
                  : (entry.language || entry.status)
                color: entry.modelData.isFolder ? root.theme.muted : root.accent
              }
              LabelText {
                Layout.fillWidth: true
                text: entry.modelData.label
                elide: Text.ElideMiddle
                color: entry.chosen ? root.accent : root.theme.foreground
              }
              LabelText {
                id: totals
                text: entry.modelData.isFolder ? "" : entry.modelData.file.is_binary ? "Binary"
                  : "+" + entry.modelData.file.additions + " −" + entry.modelData.file.deletions
                color: entry.chosen ? root.accent : root.theme.muted
              }
              LabelText {
                visible: !!entry.language
                text: entry.status
                color: root.accent
              }
            }
          }
        }
      }
    }
  }
}
