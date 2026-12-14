import QtQuick
import QtTest
import "../../apps/desktop/Commands.js" as Commands
import "../../apps/desktop/Slash.js" as Slash

TestCase {
  name: "Slash"
  function test_registration() {
    let ids = Commands.all({quotesEnabled:true}).map(function(item) { return item.id })
    for (let name in Slash.aliases)
      verify(ids.indexOf(Slash.aliases[name]) >= 0, "missing command for /" + name)
    compare(Slash.aliases["paste-image"], "clipboard.image")
    compare(Slash.aliases["replay"], "chats.replay")
  }

  function test_optInAndContextCommands() {
    const ids = flag => Commands.all({tilingEnabled:flag,quotesEnabled:flag}).map(command => command.id)
    for (const id of ["terminal.tile","terminal.new","mao.ask"]) {
      verify(ids(false).indexOf(id) === -1)
      verify(ids(true).indexOf(id) !== -1)
    }
    let count = 0
    const action = { enabled:true, objectName:"test", text:"Test", shortcut:"F5", trigger:() => ++count }
    let root = {panelContent:{contextActions:[action]}}
    const item = Commands.search(root, "manager.test", "commands")[0]
    compare(item.title, "Test")
    compare(item.shortcut, "F5")
    item.run(root)
    compare(count, 1)
    root.panelContent.contextActions = []
    item.run(root)
    compare(count, 1)
  }

  function test_launch() {
    let count = 0
    let panel = {openYylvaTerminal: function() { ++count }}
    let launch = Commands.all(panel).filter(function(item) { return item.id === Slash.aliases.terminal })
    compare(launch.length, 1)
    launch[0].run(panel)
    compare(count, 1)
  }
}
