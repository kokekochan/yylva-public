import QtQuick
import QtQuick.Layouts
import qs.Commons
import qs.Commons as Commons

// Account setup is loaded only while visible. Its process lives in
// AccountAccess so handing off to the browser doesn't lose login progress.
Column {
  id: page
  required property var panel
  readonly property var accounts: panel.accounts
  readonly property var models: panel.models
  readonly property bool inputFocused: setup.inputFocused
  spacing: Style.space(16)
  objectName: "agentAccountPicker"

  component Heading: Text {
    width: parent.width
    textFormat: Text.PlainText
    color: page.panel.dim
    font.family: page.panel.fontFamily
    font.pixelSize: Style.font.bodySmall
    elide: Text.ElideRight
  }

  component Choice: AgentButton {
    id: choice
    required property var entry
    panel: page.panel
    kind: "choice"
    subject: entry.providerId
    text: entry.providerName
    enabled: page.accounts.canChoose(entry)
    leftPadding: Style.space(36)
    alignment: Text.AlignLeft
    implicitHeight: Style.space(36)

    ProviderMark {
      panel: page.panel
      provider: choice.entry
      anchors.left: parent.left
      anchors.leftMargin: Style.space(8)
      anchors.verticalCenter: parent.verticalCenter
      size: Style.space(20)
    }
  }

  Column {
    visible: page.panel.picking
    width: parent.width
    spacing: Style.space(16)

    Repeater {
      model: page.panel.picking ? [
        { group: "subscription", label: Commons.I18n.t("agents.blockSubscriptions") },
        { group: "provider", label: Commons.I18n.t("agents.blockProviders") }
      ].filter(function(b) { return page.accounts.addGroup(b.group).length > 0 }) : []

      Column {
        id: block
        required property var modelData
        width: parent.width
        spacing: Style.space(8)

        Heading { text: block.modelData.label }
        Grid {
          id: grid
          width: parent.width
          columns: page.accounts.addColumns
          spacing: Style.space(4)
          Repeater {
            model: page.accounts.addGroup(block.modelData.group)
            Choice {
              required property var modelData
              entry: modelData
              width: Math.max(0, (grid.width - grid.spacing * (grid.columns - 1)) / grid.columns)
            }
          }
        }
      }
    }

    Heading {
      visible: Object.keys(page.accounts.addChecks).length === 0
      text: page.accounts.probing ? "Checking available sign-ins…"
        : page.panel.blankSlate ? "Account checks unavailable." : "Account checks unavailable. Press R to retry."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
    }

    Column {
      visible: page.models.networkOfferCount > 0
      width: parent.width
      spacing: Style.space(8)
      Heading { text: Commons.I18n.t("agents.blockNetworkModel") }
      Repeater {
        model: page.models.ownModelOffers.slice(0, page.models.networkOfferCount)
        delegate: offerRow
      }
    }

    Column {
      visible: page.models.ownModelOffers.length > page.models.networkOfferCount
      width: parent.width
      spacing: Style.space(8)
      Heading { text: Commons.I18n.t("agents.blockOwnModel") }
      Repeater {
        model: page.models.ownModelOffers.slice(page.models.networkOfferCount)
        delegate: offerRow
      }
    }

    Component {
      id: offerRow
      AgentButton {
        id: offer
        required property var modelData
        required property int index
        readonly property var shortfall: modelData.shortfall || null
        readonly property bool recommended: page.models.offerRecommended(modelData, page.models.localModelOfferCount)
        readonly property var pairing: modelData.pair && modelData.target === page.models.pairingLocal ? page.models.pairingStatus : null
        readonly property var progress: modelData.pair ? null : page.models.offerMeter(modelData)
        panel: page.panel
        kind: "ownModel"
        subject: index + (modelData.host !== "" ? 0 : page.models.networkOfferCount)
        width: parent.width
        enabled: !shortfall
        verticalPadding: Style.space(8)
        text: modelData.name
        Accessible.description: facts.text

        contentItem: RowLayout {
          spacing: Style.space(12)

          ProviderMark {
            panel: page.panel
            provider: ({ providerId: String(offer.modelData.vendor || "local") })
            opacity: offer.shortfall ? 0.6 : 1
          }

          ColumnLayout {
            Layout.fillWidth: true
            spacing: Style.space(4)
            RowLayout {
              Layout.fillWidth: true
              Text {
                Layout.fillWidth: true
                text: offer.text
                textFormat: Text.PlainText
                color: offer.shortfall ? page.panel.dim : offer.hot ? page.panel.accent : page.panel.foreground
                font.family: page.panel.fontFamily
                font.pixelSize: Style.font.body
                font.bold: true
                elide: Text.ElideRight
              }
              Text {
                visible: offer.recommended
                text: Commons.I18n.t("localModels.recommended")
                textFormat: Text.PlainText
                color: page.panel.accent
                font.family: page.panel.fontFamily
                font.pixelSize: Style.font.caption
              }
            }
            Text {
              id: facts
              Layout.fillWidth: true
              visible: !(offer.progress && offer.progress.downloading)
              text: offer.pairing ? offer.pairing.text
                : offer.shortfall ? page.models.memoryShortText(offer.shortfall)
                : offer.modelData.link ? Commons.I18n.t("localModels.linkSetUp")
                : [offer.modelData.host, page.models.ownModelFacts(offer.modelData.facts)].filter(function(s) { return s !== "" }).join(" · ")
              textFormat: Text.PlainText
              color: offer.shortfall || (offer.pairing && offer.pairing.failed) ? page.panel.urgent : page.panel.dim
              font.family: page.panel.fontFamily
              font.pixelSize: Style.font.caption
              wrapMode: Text.Wrap
            }
            ModelProgress {
              Layout.fillWidth: true
              panel: page.panel
              visible: !!meter
              meter: offer.progress
            }
          }
        }
      }
    }
  }

  Column {
    visible: page.accounts.addStage === "more"
    width: parent.width
    spacing: Style.space(4)
    Heading {
      text: page.accounts.addMore === "moreSubscriptions" ? Commons.I18n.t("agents.blockSubscriptions") : Commons.I18n.t("agents.blockProviders")
    }
    Repeater {
      model: page.accounts.addStage === "more" ? page.accounts.moreChoices : []
      Choice {
        required property var modelData
        entry: modelData
        width: parent.width
      }
    }
  }

  AccountSetup {
    id: setup
    panel: page.panel
    visible: page.accounts.setupShown
    width: parent.width
  }
}
