import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import qs.Commons
import "Security.js" as Security

ColumnLayout {
  id: chat
  required property var appRoot
  property alias input: input
  property alias picker: modelPicker
  spacing: appRoot.tokens.space.sm

  component ChatButton: TerminalButton {
    theme: chat.appRoot.tokens
    accent: chat.appRoot.accentColor
  }

  ListView {
    id: tabStrip
    Layout.fillWidth: true
    Layout.preferredHeight: appRoot.openTabs.length > 0 ? 32 : 0
    visible: appRoot.openTabs.length > 0
    orientation: ListView.Horizontal
    model: appRoot.openTabs
    spacing: Style.space(4)
    clip: true
    boundsBehavior: Flickable.StopAtBounds

    delegate: Rectangle {
      required property string modelData
      width: appRoot.tabWidth(modelData)
      activeFocusOnTab: true
      Accessible.name: appRoot.tabTitle(modelData)
      Accessible.role: Accessible.PageTab
      Accessible.onPressAction: appRoot.openSession(modelData)
      Keys.onReturnPressed: appRoot.openSession(modelData)
      Keys.onDeletePressed: appRoot.closeTab(modelData)
      height: 30

      color: appRoot.sessionId === modelData
        ? appRoot.tokens.selection
        : appRoot.tokens.panel
      border.color: activeFocus || appRoot.sessionId === modelData ? appRoot.accentColor : "transparent"
      border.width: activeFocus ? 2 : 1

      Text {
        anchors.fill: parent
        anchors.leftMargin: Style.space(8)
        anchors.rightMargin: Style.space(30)
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        text: appRoot.tabTitle(modelData)
        elide: Text.ElideRight
        color: appRoot.sessionId === modelData ? appRoot.accentColor : appRoot.contentForeground
        font.family: appRoot.fontFamily
        font.pixelSize: Math.round(appRoot.tokens.type.body * 0.8)
      }

      MouseArea {
        anchors.fill: parent
        anchors.rightMargin: Style.space(28)
        cursorShape: Qt.PointingHandCursor
        onClicked: appRoot.openSession(modelData)
      }

      MouseArea {
        anchors.right: parent.right
        anchors.rightMargin: Style.space(7)
        anchors.verticalCenter: parent.verticalCenter
        width: 18
        height: 20
        z: 3
        cursorShape: Qt.PointingHandCursor
        onClicked: appRoot.closeTab(modelData)

        Text {
          anchors.centerIn: parent
          text: "×"
          color: appRoot.tokens.muted
          font.family: appRoot.fontFamily
          font.pixelSize: Math.round(appRoot.tokens.type.body * 0.85)
        }
      }

      MouseArea {
        anchors.right: parent.right
        width: 6
        height: parent.height
        z: 4
        cursorShape: Qt.SplitHCursor
        property real pressX: 0
        property int pressWidth: 150
        onPressed: function(mouse) {
          pressX = mouse.globalX
          pressWidth = appRoot.tabWidth(modelData)
        }
        onPositionChanged: function(mouse) {
          if (pressed) appRoot.setTabWidth(modelData, pressWidth + mouse.globalX - pressX)
        }
      }
    }
  }

  Rectangle {
    Layout.fillWidth: true
    Layout.fillHeight: true
    Layout.minimumHeight: Style.space(180)
    color: Qt.alpha(appRoot.tokens.surface, appRoot.panelOpacity)

    ListView {
      id: messageList
      Accessible.name: "Conversation"
      activeFocusOnTab: true
      anchors.fill: parent
      anchors.margins: Style.space(8)
      clip: true
      spacing: Style.space(10)
      model: appRoot.messageModel
      boundsBehavior: Flickable.StopAtBounds

      delegate: Item {
        id: messageDelegate
        required property string who
        required property string body
        required property string kind
        required property var images
        property var imageList: images || []
        property bool expanded: false

        width: messageList.width
        implicitHeight: contentColumn.implicitHeight
        height: implicitHeight
        clip: true

        Column {
          id: contentColumn
          width: parent.width
          spacing: Style.space(2)

          Text {
            textFormat: Text.PlainText
            text: kind === "error" ? "! " + appRoot.i18n.t("errorLabel") : who
            width: parent.width
            wrapMode: Text.Wrap
            color: kind === "user" ? appRoot.accentColor
              : kind === "error" ? appRoot.errorColor
              : kind === "tool" ? appRoot.tokens.muted
              : kind === "thinking" ? appRoot.tokens.muted
              : appRoot.contentForeground
            font.family: appRoot.fontFamily
            font.pixelSize: Math.round(appRoot.tokens.type.body * 0.85)
            font.bold: true
          }

          Text {
            visible: body !== ""
            textFormat: kind === "assistant" ? Text.MarkdownText : Text.PlainText
            text: kind === "assistant" ? Security.sanitizeMarkdown(body) : body
            width: parent.width
            wrapMode: Text.WrapAnywhere
            maximumLineCount: (kind === "tool" || kind === "thinking") && !messageDelegate.expanded ? 4 : -1
            elide: (kind === "tool" || kind === "thinking") && !messageDelegate.expanded ? Text.ElideRight : Text.ElideNone
            color: kind === "tool" || kind === "thinking" ? appRoot.tokens.muted : appRoot.contentForeground
            font.family: appRoot.fontFamily
            font.pixelSize: Math.round(appRoot.tokens.type.body * ((kind === "tool" || kind === "thinking") ? 0.82 : 1))
            onLinkActivated: function(link) { appRoot.openExternal(link) }

            TapHandler {
              enabled: kind === "tool" || kind === "thinking"
              onTapped: messageDelegate.expanded = !messageDelegate.expanded
            }
          }

          Flow {
            width: parent.width
            visible: pictures.count > 0
            spacing: Style.space(6)

            Repeater {
              id: pictures
              model: messageDelegate.imageList || []

              delegate: Rectangle {
                required property var modelData
                activeFocusOnTab: true
                Accessible.name: "Preview attachment"
                Accessible.role: Accessible.Button
                Accessible.onPressAction: appRoot.openImagePreview(modelData.uri)
                Keys.onReturnPressed: appRoot.openImagePreview(modelData.uri)
                border.color: activeFocus ? appRoot.accentColor : "transparent"
                width: Math.min(280, messageDelegate.width)
                height: Math.min(220, width * 0.72)

                color: appRoot.tokens.panel
                clip: true

                Image {
                  anchors.fill: parent
                  anchors.margins: 1
                  source: modelData.uri
                  fillMode: Image.PreserveAspectFit
                  asynchronous: true
                  smooth: true
                }

                MouseArea {
                  anchors.fill: parent
                  cursorShape: Qt.PointingHandCursor
                  onClicked: appRoot.openImagePreview(modelData.uri)
                }
              }
            }
          }
        }
      }

      onCountChanged: Qt.callLater(function() { messageList.positionViewAtEnd() })
    }

    ChatWelcome {
      objectName: "chatWelcome"
      anchors.centerIn: parent
      width: Math.min(540, Math.max(0, parent.width - Style.space(24)))
      panelRoot: appRoot
    }
  }

  Text {
    Layout.fillWidth: true
    visible: text !== ""
    textFormat: Text.PlainText
    text: appRoot.errorText !== "" ? "! " + appRoot.errorText
      : appRoot.activityText !== "" ? appRoot.activityText
      : appRoot.promptQueue.length > 0 ? appRoot.statusText + " · queued " + appRoot.promptQueue.length
      : appRoot.statusText || appRoot.newChatHint
    color: appRoot.errorText !== "" ? appRoot.errorColor : appRoot.tokens.muted
    wrapMode: Text.Wrap
    font.family: appRoot.fontFamily
    font.pixelSize: Math.round(appRoot.tokens.type.body * 0.9)
  }

  Flow {
    Layout.fillWidth: true
    visible: appRoot.imageAttachments.length > 0
    spacing: Style.space(6)

    Repeater {
      model: appRoot.imageAttachments

      delegate: Rectangle {
        required property var modelData
        required property int index
        width: 170
        height: 44

        color: appRoot.tokens.panel

        Image {
          id: thumb
          anchors.left: parent.left
          anchors.leftMargin: Style.space(4)
          anchors.verticalCenter: parent.verticalCenter
          width: 36
          height: 36
          source: modelData.dataUrl
          sourceSize.width: 72
          sourceSize.height: 72
          fillMode: Image.PreserveAspectCrop
          smooth: true
        }

        Text {
          anchors.left: thumb.right
          anchors.leftMargin: Style.space(6)
          anchors.right: removeImage.left
          anchors.rightMargin: Style.space(4)
          anchors.verticalCenter: parent.verticalCenter
          textFormat: Text.PlainText
          text: modelData.name
          color: appRoot.contentForeground
          font.family: appRoot.fontFamily
          font.pixelSize: Math.round(appRoot.tokens.type.body * 0.75)
          elide: Text.ElideMiddle
        }

        ChatButton {
          id: removeImage
          Accessible.name: "Remove " + modelData.name
          flat: true
          anchors.right: parent.right
          anchors.rightMargin: Style.space(2)
          anchors.verticalCenter: parent.verticalCenter
          text: "×"
          horizontalPadding: Style.space(5)
          verticalPadding: Style.space(1)
          onClicked: appRoot.removeImage(index)
        }
      }
    }
  }

  Item {
    Layout.fillWidth: true
    Layout.preferredHeight: inputRow.implicitHeight

    RowLayout {
      id: inputRow
      anchors.fill: parent
      spacing: Style.space(6)

      TerminalField {
        id: input
        objectName: "chatInput"
        theme: appRoot.tokens
        accent: appRoot.accentColor
        Layout.fillWidth: true
        placeholderText: appRoot.currentModel
          ? "Ask " + (appRoot.currentModel.display || appRoot.currentModel.label) + "…" : appRoot.i18n.t("placeholder")
        onAccepted: appRoot.sendFromInput()
        // Keep typing slash arguments in the composer. Tab explicitly hands
        // a partial command to the palette, just as it does for @mentions.
        Keys.onPressed: function(event) {
          if (event.matches(StandardKey.Paste) && !input.canPaste) {
            appRoot.readClipboardImage()
            event.accepted = true
          } else if (event.key === Qt.Key_Up) {
            appRoot.historyUp()
            event.accepted = true
          } else if (event.key === Qt.Key_Down) {
            appRoot.historyDown()
            event.accepted = true
          } else if (event.key === Qt.Key_Tab) {
            var before = input.text.substring(0, input.cursorPosition)
            if (before === input.text && /^\/[^\s]*$/.test(before)) {
              appRoot.paletteActions.completeSlash(before.slice(1))
              event.accepted = true
              return
            }
            var mention = /@([^\s@]*)$/.exec(before)
            if (mention) {
              appRoot.openFilePicker(mention[1])
              event.accepted = true
            }
          } else if (event.key === Qt.Key_Escape) {
            if (appRoot.busy) appRoot.stopCurrent()
            else appRoot.close()
            event.accepted = true
          }
        }
      }

      ChatButton {
        text: "Image"
        tooltipText: "Attach an image"
        onClicked: appRoot.attachmentDialog.open()
      }

      ChatButton {
        primary: true
        text: appRoot.i18n.t("send")
        enabled: input.text.trim().startsWith("/") ||
          (appRoot.serviceReady && !appRoot.busy && (input.text.trim() !== "" || appRoot.imageAttachments.length > 0))
        onClicked: appRoot.sendFromInput()
      }
    }

    DropArea {
      anchors.fill: parent
      keys: ["text/uri-list"]
      onDropped: function(drop) {
        if (!drop.hasUrls) return
        for (var i = 0; i < drop.urls.length; i++) appRoot.attachImage(drop.urls[i])
      }
    }
  }

  ModelEffortPicker {
    id: modelPicker
    Layout.fillWidth: true
    panelRoot: appRoot
  }
}
