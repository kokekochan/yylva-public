import QtQuick
import Quickshell
import Quickshell.Io
import "plugins/yylva" as Product

Item {
    id: stage
    width: 1280
    height: 800
    readonly property var app: host.item
    property var panel
    readonly property var sizes: [
        { tag: "wide", width: 1280 }, { tag: "narrow", width: 420 }
    ]

    // Fail closed if the import path accidentally points to an installed shell.
    FileView { id: fileProbe; printErrors: false }
    Process { id: processProbe }
    Loader {
        id: host
        active: Quickshell.testHost === true && fileProbe.inMemory === true && processProbe.inMemory === true
        sourceComponent: Product.App {
            width: stage.width
            height: stage.height
        }
    }

    function start(test) {
        test.verify(host.active, "The offline host must resolve before loading the desktop")
        test.compare(host.status, Loader.Ready, "The standalone application must load")
        const loader = test.findChild(app, "panelLoader")
        if (loader) test.compare(loader.status, Loader.Ready, "The desktop controller must load")
        panel = loader ? loader.item : test.findChild(app, "yylva")
        test.verify(!!panel, "No desktop controller loaded")
        test.tryVerify(() => !!panel.panelContent && panel.panelContent.width > 0)
        test.compare(panel.panelContent.parent, panel.contentHost)
        test.compare(panel.standaloneMode, true)
        test.compare(panel.serviceReady, false)
    }

    function capture(test, name) {
        if (!/^[a-z0-9-]+$/.test(name)) test.fail("Invalid capture name")
        test.verify(test.waitForPolish(app.Window.window), "Layout still changing for " + name)
        app.Window.window.update()
        test.verify(test.waitForRendering(app), "No rendered frame for " + name)
        const shot = test.grabImage(app)
        test.compare(shot.width, app.width)
        test.compare(shot.height, app.height)
        shot.save(name + ".png")
        return shot
    }
}
