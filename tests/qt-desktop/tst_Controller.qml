import QtQuick
import QtTest
import "plugins/yylva" as Product

DesktopStage {
    id: stage

    // Hold callbacks until commanded. This fixture never starts a real daemon.
    QtObject {
        id: fake
        property int starts: 0
        property int plans: 0
        property int cancels: 0
        property var created: null
        property var planned: null
        property var sent: null
        property var capabilities: ({})
        function createRun(spec, done) { ++starts; sent = spec; created = done }
        function startRunPlan(id, done) { ++plans; planned = done }
        function runAction(id, type, body, done) { if (type === "cancel") ++cancels }
        function validSessionId(name) { return !!name }
    }

    QtObject {
        id: host
        readonly property var client: fake
        readonly property var api: fake
        readonly property bool daemonRunsAvailable: true
        readonly property bool standaloneMode: true
        readonly property bool opened: true
        property bool orchestratorOpen: true
        property string managerView: "run"
        property string managerRunId: ""
        property string managerReviewId: ""
        property string orchestratorMode: "team"
        property string orchestratorGoal: "example"
        property int orchestratorConcurrency: 2
        property var orchestratorRoles: ({workers: []})
        property var orchestratorModelChoices: [{ value: "dev/model", display: "Model · dev" }]
        property string workspaceDirectory: "/project"
        property string currentDeviceId: "local"
        property string currentModelKey: "dev/model"
        property bool runPollBusy: false
        property int runPollSerial: 0
        property int runPollTicks: 0
        property string lastRunPoll: ""
        property var runSessions: ({})
        property var activeRun: null
        property string errorText: ""
        function showRun(id) { managerRunId = id; orchestratorOpen = false; managerView = "run" }
        function showInbox() { managerView = "inbox" }
        function findModel(key) { return false }
    }

    Product.PanelRuns {
        id: runLogic
        root: host
    }

    TestCase {
        name: "Controller"
        when: windowShown
        function initTestCase() { stage.start(this) }

        function init() {
            stage.panel.client.ready = false
            stage.panel.resetChat()
            stage.panel.notificationsEnabled = false
            stage.panel.currentDeviceId = "local"
            stage.panel.workspaceDirectory = "/fixture"
        }

        function cleanup() {
            stage.panel.client.ready = false
            stage.panel.busy = false
        }

        function snapshot(id, rev) {
            return {
                id: id, goal: "Goal", mode: "team", phase: "planning", status: "planning",
                revision: rev, generation: 2, tasks: [], sessions: []
            }
        }

        function test_runStartsOnlyOnce() {
            fake.starts = 0
            runLogic.startOrchestratedRun({goal: "try"})
            runLogic.startOrchestratedRun({goal: "try"})
            compare(fake.starts, 1)
            verify(runLogic.creating)
            fake.created(true, 200, snapshot("run-A", 1), "")
            compare(host.managerRunId, "run-A")
            compare(host.managerView, "run")
            compare(host.orchestratorOpen, false)
            compare(runLogic.creating, false)
            compare(fake.plans, 1)
            compare(host.activeRun.id, "run-A")
            verify(runLogic.syncDaemonRun(snapshot("run-A", 4)))
            fake.planned(true, 200, snapshot("run-A", 2), "")
            compare(host.activeRun.revision, 4)
            host.managerRunId = "run-B"
            runLogic.clearSelected()
            verify(!runLogic.syncDaemonRun(snapshot("run-A", 5)))
            compare(host.activeRun, null)
            verify(runLogic.syncDaemonRun(snapshot("run-B", 1)))
            verify(!runLogic.syncDaemonRun({id: "run-B", revision: 2, tasks: []}))
            runLogic.resetOrchestrator()
            compare(host.activeRun, null)
            compare(fake.cancels, 0)
            compare(host.managerView, "inbox")
        }

        function test_runPayloadHonorsProviderAndProfile() {
            const previous = host.orchestratorModelChoices
            const direct = "anthropic/claude"
            const us = "amazon-bedrock/us.anthropic.claude"
            const eu = "amazon-bedrock/eu.anthropic.claude"
            const roles = { orchestrator: direct, executor: us, verifier: eu, workers: [us, eu] }
            const spec = { goal: "Check routes", mode: "team", roles: roles }
            try {
                fake.starts = 0
                host.orchestratorModelChoices = [{ value: direct }, { value: us }]
                runLogic.startOrchestratedRun(spec)
                compare(fake.starts, 0)
                verify(host.errorText.includes("verifier"))
                host.orchestratorModelChoices = [{ value: direct }, { value: us }, { value: eu }]
                runLogic.startOrchestratedRun(spec)
                compare(fake.starts, 1)
                compare(fake.sent.roles, roles)
                fake.created(false, 503, null, "Fixture stopped")

                host.orchestratorModelChoices = []
                fake.capabilities = { backend: "codex" }
                runLogic.startOrchestratedRun(spec)
                compare(fake.starts, 2)
                compare(fake.sent.roles, { orchestrator: "", executor: "", verifier: "", workers: [] })
                fake.created(false, 503, null, "Fixture stopped")
            } finally {
                fake.capabilities = {}
                host.orchestratorModelChoices = previous
                host.errorText = ""
                runLogic.disconnected()
            }
        }

        function test_runCallbacksCannotRetargetSelection() {
            const panel = stage.panel
            panel.showRun("run-A")
            const run = snapshot("run-A", 3)
            run.sessions = [
                { session_id: "active", device_id: "local", generation: 2 },
                { session_id: "other", device_id: "other", generation: 2 },
                { session_id: "old", device_id: "local", generation: 1 }
            ]
            verify(panel.syncDaemonRun(run))
            compare(Object.keys(panel.runSessions), ["active"])
            const stale = panel.runs.responseFor("run-A", "pause")
            panel.showRun("run-B")
            verify(panel.syncDaemonRun(snapshot("run-B", 2)))
            stale(true, 200, snapshot("run-A", 4), "")
            compare(panel.activeRun.id, "run-B")
            panel.showRun("run-A")
            verify(panel.syncDaemonRun(snapshot("run-A", 3)))
            stale(true, 200, snapshot("run-A", 4), "")
            compare(panel.activeRun.revision, 3)
            panel.resetOrchestrator()
            compare(panel.activeRun, null)
        }

        function test_favoriteAndVariantRoundTrip() {
            const panel = stage.panel
            const catalog = panel.modelsController
            const previous = JSON.stringify({ variant: { "demo/test": "high" } })
            catalog.modelFile.setText(previous)
            panel.currentModelKey = ""
            panel.rawModels = [{providerID: "demo", id: "test", type: "chat", variants: [{id: "low"}, {id: "high"}]}]
            catalog.loadModels()
            compare(panel.currentModel.variant, "high")
            panel.selectEffort("low")
            compare(panel.currentModel.variant, "low")
            compare(catalog.modelFile.text(), previous)
            compare(catalog.effortFile.path, panel.stateDir + "/model.json")
            compare(JSON.parse(catalog.effortFile.text()).variant["demo/test"], "low")
            panel.selectEffort("")
            compare(panel.currentModel.variant, "")
            catalog.loadModels()
            compare(panel.currentModel.variant, "")
            compare(catalog.modelFile.text(), previous)
            const row = panel.currentModel
            panel.toggleFavorite(row)
            verify(panel.isFavorite(row))
            panel.sessionId = "session-a"
            panel.pinCurrentSession()
            panel.saveStateNow()
            panel.loadState()
            verify(panel.isFavorite(row))
            verify(panel.pinnedSessions.includes("session-a"))
            panel.toggleFavorite(row)
            panel.pinCurrentSession()
            panel.saveStateNow()
            panel.loadState()
            verify(!panel.isFavorite(row))
            verify(!panel.pinnedSessions.includes("session-a"))
        }

        // The helper is an in-memory Process. Simulate both signal
        // orderings and verify stdout from an invalidated job cannot leak forward.
        function png(name) {
            return {
                file: {
                    uri: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
                    name: name || "sample.png", source: { type: "inline" }
                },
                mime: "image/png", bytes: 68
            }
        }

        function sendOutput(job, result) {
            compare(job.inMemory, true)
            job.stdout.text = JSON.stringify(result)
            job.stdout.streamFinished()
        }

        function test_imageClipboardAndDisk() {
            const panel = stage.panel
            const reader = panel.media.images
            panel.readClipboardImage()
            const first = reader.active
            verify(first)
            compare(first.command, ["yylva", "tui", "--clipboard-image"])
            panel.setInputText("Describe")
            panel.sendFromInput()
            compare(panel.panelContent.input.text, "Describe")
            verify(panel.errorText.includes("finish loading"))
            panel.attachImage("file:///fixture/some%20name.png")
            compare(reader.pending.length, 1)
            first.exited(0)
            compare(panel.imageAttachments.length, 0)
            sendOutput(first, png())
            compare(panel.imageAttachments[0].name, "sample.png")
            compare(panel.imageAttachments[0].dataUrl, png().file.uri)
            tryVerify(() => !!reader.active)
            const second = reader.active
            compare(second.command, ["yylva", "tui", "--image-file", "/fixture/some name.png"])
            sendOutput(second, png("some name.png"))
            compare(panel.imageAttachments.length, 1)
            second.exited(0)
            compare(reader.busy, false)
            compare(reader.usedBytes(), 136)
            compare(panel.imageAttachments[1].path, "/fixture/some name.png")
            panel.removeImage(0)
            compare(panel.imageAttachments[0].name, "some name.png")
            panel.clearAttachments()
            compare(reader.usedBytes(), 0)
        }

        function test_discardRemovedImagesAndLateOutput() {
            const panel = stage.panel
            const reader = panel.media.images
            panel.readClipboardImage()
            const stale = reader.active
            panel.attachImage("/fixture/remove.png")
            panel.attachImage("/fixture/keep.png")
            panel.readClipboardImage()
            verify(panel.errorText.includes("three images"))
            compare(reader.pending.length, 2)
            panel.removeImage(1)
            compare(reader.pending.length, 1)
            panel.removeImage(0)
            compare(stale.running, false)
            const fresh = reader.active
            compare(fresh.request.path, "/fixture/keep.png")
            sendOutput(stale, png("old.png"))
            stale.exited(0)
            compare(reader.active, fresh)
            compare(panel.imageAttachments.length, 0)
            sendOutput(fresh, png("keep.png"))
            panel.resetChat()
            fresh.exited(0)
            compare(reader.busy, false)
            compare(panel.imageAttachments.length, 0)
            panel.readClipboardImage()
            const other = reader.active
            panel.openSession("session-b")
            sendOutput(other, png())
            other.exited(0)
            compare(reader.busy, false)
            compare(panel.imageAttachments.length, 0)
        }

        function test_imageLimitsAndErrors() {
            const panel = stage.panel
            const reader = panel.media.images
            const external = png()
            external.file.uri = "file:///fixture/path.png"
            const oversized = png()
            oversized.bytes = reader.maxBytes + 1
            const wrongMime = png()
            wrongMime.mime = "image/jpeg"
            for (const bad of [external, oversized, wrongMime, {}, null]) {
                panel.readClipboardImage()
                const job = reader.active
                sendOutput(job, bad)
                job.exited(0)
                compare(panel.imageAttachments.length, 0)
                verify(panel.errorText.includes("Paste"))
                compare(reader.busy, false)
            }
            panel.readClipboardImage()
            reader.active.exited(1)
            verify(panel.errorText.includes("Paste"))
            compare(reader.busy, false)
            panel.readClipboardImage()
            reader.watchdog.triggered()
            verify(panel.errorText.includes("timed out"))
            compare(reader.busy, false)
            panel.imageAttachments = [{name: "large.png", bytes: reader.maxBytes - 1, dataUrl: ""}]
            panel.readClipboardImage()
            const job = reader.active
            sendOutput(job, png())
            job.exited(0)
            verify(panel.errorText.includes("combined"))
            compare(panel.imageAttachments.length, 1)
        }

        function test_textAttachmentCallbacksAreScoped() {
            const panel = stage.panel
            const media = panel.media
            panel.readClipboard("attach")
            const previous = media.clipboardProcess
            compare(previous.inMemory, true)
            compare(previous.command, ["wl-paste", "--type", "text", "--no-newline"])
            panel.clearAttachments()
            panel.readClipboard("attach")
            const current = media.clipboardProcess
            verify(current !== previous)
            previous.stdout.text = "other draft"
            previous.stdout.streamFinished()
            previous.exited(1)
            compare(media.readingClipboard, true)
            compare(panel.attachments.length, 0)
            current.stdout.text = "new draft"
            current.stdout.streamFinished()
            compare(panel.attachments[0].text, "new draft")
            compare(media.readingClipboard, false)
            panel.readClipboard("quick")
            media.clipboardProcess.exited(1)
            compare(media.readingClipboard, false)
            panel.attachImage("file:///bad%xx.png")
            compare(media.images.busy, false)
            verify(panel.errorText.includes("local file"))
            const file = media.attachmentFactory.createObject(media, {range: {start: 2, end: 3}})
            compare(file.inMemory, true)
            file.path = "/fixture/test"
            file.setText("one\ntwo\nthree\nfour")
            media.attachmentFile = file
            file.loaded()
            compare(panel.attachments[1].text, "two\nthree")
            compare(media.readingAttachment, false)
            panel.clearAttachments()
            file.loaded()
            compare(panel.attachments.length, 0)
        }

        function test_pickerRespectsDeviceAndWorkspace() {
            const panel = stage.panel
            const media = panel.media
            const input = panel.panelContent.input
            const local = {path: "preview.png", type: "file"}
            const external = {path: "/other/project/external.png", type: "file"}
            panel.currentDeviceId = "paired"
            panel.fileResults = [local]
            panel.setInputText("@pre suffix")
            panel.fileMentionStart = 0
            panel.fileMentionQuery = "pre"
            media.insertFileMention(local.path, local.type)
            compare(input.text, "@preview.png suffix")
            compare(media.images.busy, false)
            panel.currentDeviceId = "local"
            compare(panel.fileResults.length, 0)
            media.insertFileMention(local.path, local.type)
            compare(media.images.busy, false)
            panel.fileResults = [external]
            media.insertFileMention(external.path, external.type)
            compare(media.images.busy, false)
            panel.fileResults = [local]
            panel.lastFileQuery = "pre"
            const previous = panel.fileSearchSerial
            panel.workspaceDirectory = "/fixture/next"
            verify(panel.fileSearchSerial > previous)
            compare(panel.lastFileQuery, "")
            compare(panel.fileResults.length, 0)
            panel.fileResults = [local]
            panel.setInputText("suffix")
            media.insertFileMention(local.path, local.type)
            compare(input.text, "@preview.png suffix")
            compare(media.images.active.request.path, "/fixture/next/preview.png")
            panel.clearAttachments()
        }

        function test_replacedRunSessionsDropStalePrompts() {
            const panel = stage.panel
            panel.showRun("run-A")
            const run = snapshot("run-A", 1)
            run.sessions = [{session_id: "worker", device_id: "local", generation: 2}]
            verify(panel.syncDaemonRun(run))
            panel.addPendingForm({id: "question", sessionID: "worker", title: "Input", fields: []})
            panel.addPendingPermission({id: "access", sessionID: "worker", action: "read"})
            compare(panel.pendingForms.length, 1)
            compare(panel.pendingPermission.id, "access")
            run.revision++
            run.generation++
            verify(panel.syncDaemonRun(run))
            compare(panel.pendingForms.length, 0)
            compare(panel.pendingPermissions.length, 0)
            compare(panel.pendingPermission, null)
            panel.resetOrchestrator()
        }
    }
}
