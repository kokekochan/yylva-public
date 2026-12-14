# Offscreen desktop test

Run this from the checkout on Linux with Qt 6.8 and Qt Quick Test. The
runner also needs the QML modules for Qt Core, Qt Quick Controls, Layouts,
Dialogs and Shapes. Install the Qt SVG image format plugin to exercise
provider icons.

```sh
bash tests/e2e/qt-desktop.sh
bash tests/e2e/qt-desktop.sh --capture /tmp/yylva-shots
```

Set `QMLTESTRUNNER` to an absolute path or a command on PATH if needed.
The runner stages the same tracked files as the installer. Add newly
created QML sources to the Git index before testing. Like the installer,
the fixture links `qs/Commons` and `qs/Ui` under each plugin and puts the
desktop plugin on `QML2_IMPORT_PATH`. Keep the module names aligned with
[Omarchy Commons](https://github.com/basecamp/omarchy/blob/02e76235e87652723ee6de22df2f17e2787d2ae7/shell/Commons/qmldir)
and [Ui](https://github.com/basecamp/omarchy/blob/02e76235e87652723ee6de22df2f17e2787d2ae7/shell/Ui/qmldir).
In particular, `ShellIpc` belongs to `qs.Commons`. A mock exporting that
type from `qs.Ui` hid a load error in both Agents entry points.

`DesktopStage.qml` loads the real `App.qml` and waits for the standalone
panel content to move into the window. A software frame stands in for
Quickshell's floating window. The host stubs keep file changes, process
requests, daemon discovery and launch commands in memory. All dialogs,
shortcuts and content under test use Qt Quick. This checks rendering and
navigation in a private environment. It does not test a live compositor,
daemon, shell integration, clipboard or device.

To exercise the real Rust transport as well, run the following from the
checkout. This test connects the inbox, run and review screens to a
disposable daemon with a synthetic Codex app-server. It drives approval,
review, application and undo with keyboard events. It checks the resulting
working-tree diff via the matched Qt client and the clean checkout via Git.

```sh
cargo build --workspace --bins --locked
bash tests/e2e/qt-daemon.sh
```

A trusted local Qt test can run on its own with the same staged app. For example, save the following as `setup.qml` and
run `bash tests/e2e/qt-desktop.sh --fixture setup.qml --capture /tmp/yylva-shots`.
The capture directory receives the named PNGs only after all tests pass.

```qml
import QtQuick
import QtTest

DesktopStage {
    id: stage
    TestCase {
        name: "RunSetup"
        when: windowShown
        function initTestCase() { stage.start(this) }
        function test_setup() {
            stage.app.width = 420
            stage.panel.workspaceDirectory = "/fixture/project"
            stage.panel.openOrchestrator("team", "Verify the review shortcuts.")
            tryCompare(stage.panel, "orchestratorOpen", true)
            stage.capture(this, "run-setup")
        }
    }
}
```
