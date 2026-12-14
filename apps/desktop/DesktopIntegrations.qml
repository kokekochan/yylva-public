import QtQuick
import Quickshell

// All three paths come from the local process, never from synced preferences
// or a chat request. An absent path means no file access and no helper.
QtObject {
  id: integrations
  required property DesktopPaths paths
  required property var host
  readonly property string tiler: paths.configured("YYLVA_TERMINAL_TILER")
  readonly property string quotes: paths.configured("YYLVA_QUOTE_FILE")
  readonly property string book: paths.configured("YYLVA_QUOTE_BOOK")
  readonly property bool tilingEnabled: tiler !== ""
  readonly property bool quotesEnabled: quotes !== "" || book !== ""

  readonly property Loader collection: Loader {
    active: integrations.quotesEnabled
    sourceComponent: QuoteCollection {
      host: integrations.host
      curatedPath: integrations.quotes
      bookPath: integrations.book
    }
  }

  function newTiledTerminal(onlyTile) {
    if (!tilingEnabled) {
      host.statusText = "Set YYLVA_TERMINAL_TILER to an absolute executable path to enable tiling."
      return
    }
    Quickshell.execDetached(onlyTile ? [tiler, "--only"] : [tiler])
    host.statusText = onlyTile ? "Requested terminal tiling" : "Requested a new terminal"
  }

  function askMao(problem) {
    if (!quotesEnabled) {
      host.statusText = "Set YYLVA_QUOTE_FILE or YYLVA_QUOTE_BOOK to an absolute JSON path to enable quotations."
      return
    }
    if (collection.item) collection.item.ask(problem)
    else host.errorText = "Could not load the quote collection"
  }
}
