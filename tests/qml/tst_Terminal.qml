import QtQuick
import QtTest
import "../../apps/desktop" as Product
import "../../apps/desktop/ThemeTokens.js" as Tokens

Item {
  width: 420
  height: 520
  Product.TerminalButton {
    id: button
    text: "Send"
    primary: true
  }
  Product.TerminalField {
    id: field
    y: 44
    placeholderText: "Find a run"
  }
  Product.FormPrompt {
    anchors.fill: parent
    id: question
  }

  TestCase {
    name: "Terminal"
    when: windowShown
    SignalSpy { id: presses; target: button; signalName: "clicked" }

    function test_defaultStyleAndFocus() {
      compare(button.accent.toString(), "#5eea8c")
      compare(button.background.radius, 0)
      compare(button.contentItem.textFormat, Text.PlainText)
      compare(button.font.family, "monospace")
      compare(button.Accessible.name, "Send")
      compare(field.Accessible.name, "Find a run")
      compare(field.background.radius, 0)
      field.forceActiveFocus()
      compare(field.background.border.color, button.accent)
      button.forceActiveFocus(Qt.TabFocusReason)
      compare(button.background.border.width, 2)
      keyClick(Qt.Key_Space)
      compare(presses.count, 1)
    }
    function test_systemPalette() {
      let system = Tokens.tokens("system", {foreground:"#1a1b1b", background:"#fafafa", accent:"#003153"})
      compare(system.accent, "#003153")
      compare(system.onAccent, "#ffffff")
      compare(system.foreground, "#1a1b1b")
      compare(Tokens.yylvaGreen.accent, "#5eea8c")
      compare(Tokens.density.normal.control % 4, 0)
      compare(Tokens.yylvaGreen.radius.popup, 0)
    }
    function test_formOptions() {
      question.form = {title: "Select one", fields:[{key:"answer", title:"Proceed?", type:"boolean"}]}
      question.open = true
      tryCompare(question, "visible", true)
      compare(question.theme.name, "Yylva Green")
      question.setAnswer("answer", true)
      compare(question.answers.answer, true)
      question.open = false
      question.form = null
    }
  }
}
