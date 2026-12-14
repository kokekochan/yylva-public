import QtQuick
import QtTest
import "Api.js" as Api
import "shared" as Shared
import "agents/shared" as Embedded
import "../yylva.agents/shared" as Standalone

TestCase {
  id: suite
  name: "ClientWire"
  property var calls
  property string lastLine
  readonly property var daemonClient: client
  property int disconnects
  property string shellResult
  property string shellError

  ShellMonitor {
    id: shell
    api: Api
    device: "lab"
    generation: client.connectionGeneration
    onOutputReady: function(command, output) { suite.shellResult = command + "|" + output }
    onStopped: suite.shellResult = "stopped"
    onFailed: function(message) { suite.shellError = message }
  }

  DeviceEventStream {
    id: events
    client: suite.daemonClient
    device: "lab"
    generation: client.connectionGeneration
    onEventLine: function(line) { suite.lastLine = line }
    onStreamEnded: suite.disconnects++
  }

  Shared.YylvaClient {
    id: client

    // Keep the real payload builders and discovery logic, intercept only I/O.
    function request(method, path, body, done) {
      suite.calls.push({method: method, path: path, body: body, receive: done})
    }
  }

  Component { id: embeddedClient; Embedded.YylvaClient {} }
  Component { id: standaloneClient; Standalone.YylvaClient {} }

  function test_stagedAgentsClients() {
    for (let source of [embeddedClient, standaloneClient]) {
      let item = createTemporaryObject(source, suite)
      verify(item !== null)
      compare(item.supportedProtocol, client.supportedProtocol)
      compare(item.runtimePath, client.runtimePath)
      verify(!item.ready)
      compare(item.token, "")
    }
  }

  function discover(version, token, port) {
    client.runtimeFile.content = JSON.stringify({protocol: version, token: token, port: port})
    client.reload()
  }

  function init() {
    events.close()
    shell.detach()
    shell.device = "lab"
    shellResult = ""
    shellError = ""
    events.device = "lab"
    lastLine = ""
    disconnects = 0
    calls = []
    discover(10, "a".repeat(64), 10001)
    verify(client.ready)
    compare(client.protocol, 10)
    calls = []
    Api.setClient(client)
    Api.setDevice("lab")
  }

  function test_protocolAndRotation() {
    var before = client.connectionGeneration
    discover(10, "b".repeat(64), 10001)
    verify(client.connectionGeneration > before)
    compare(client.token, "b".repeat(64))
    compare(calls[0].path, "/v1/system/capabilities")
    client.capabilities = {features: ["runs"]}
    discover(9, "a".repeat(64), 10001)
    verify(!client.ready)
    compare(client.protocol, 0)
    compare(client.token, "")
    compare(client.baseUrl, "")
    verify(!client.hasCapability("runs"))
    verify(client.lastError.indexOf("protocol 10") >= 0)
    compare(client.eventStreamUrl(["session.idle"], "local"), "")
    compare(client.eventCurlConfig(), "")
    compare(calls.length, 1)
  }

  function test_fallbackDiscoveryPath() {
    // The test Quickshell deliberately omits all runtime directory variables.
    verify(client.runtimePath.startsWith("/"))
    verify(client.runtimePath.endsWith("/yylva/run/daemon.json"))
    verify(client.runtimePath.indexOf("file:") === -1)
  }

  function test_malformedRuntime() {
    discover(10, "b".repeat(64) + "\n", 10001)
    verify(!client.ready)
    discover(10, "c".repeat(64), 10001.25)
    verify(!client.ready)
    discover(10, "d".repeat(64), 65536)
    verify(!client.ready)
    compare(calls.length, 0)
  }

  function test_sessionActions() {
    var permission = {deviceId: "dev-2", permissionId: "permission-1", decision: "once"}
    client.sessionAction("ses_a", "permissions.reply", permission)
    client.sessionAction("ses_a", "permissions.reply", permission)
    compare(calls.length, 2)
    compare(calls[0].method, "POST")
    compare(calls[0].path, "/v1/sessions/ses_a/action/permissions.reply")
    compare(calls[0].body.deviceId, "dev-2")
    compare(calls[0].body.permissionId, "permission-1")
    verify(calls[0].body.requestId !== "permission-1")
    verify(calls[0].body.requestId !== calls[1].body.requestId)
    verify(permission.requestId === undefined)
  }

  function test_operationEnvelope() {
    var op = {kind: "shell.start", directory: "/project A", command: "true"}
    client.openCodeOperation("lab", op)
    compare(calls.length, 1)
    compare(calls[0].method, "POST")
    compare(calls[0].path, "/v1/opencode/operations")
    compare(calls[0].body.deviceId, "lab")
    compare(calls[0].body.operation, op)
    verify(calls[0].body.requestId.length > 0)
    compare(Object.keys(calls[0].body).sort(), ["deviceId", "operation", "requestId"])
  }

  function test_writeIds_data() {
    function row(path, send, field, method) {
      return {tag: (method || "POST") + " " + path, send: send, field: field || "request_id"}
    }
    var review = "/v1/reviews/r/"
    var rows = [
      row("/v1/manager/run/steer", key => client.recordRunNote("run", "note", 4, key)),
      row("/v1/github/clone", key => client.githubClone(key ? {repo: "a/b", request_id: key} : "a/b")),
      row("/v1/github/publish", key => client.githubPublish({workspace: "/a", draft: true, request_id: key})),
      row("/v1/sessions", key => client.createSession({location: "/a", request_id: key})),
      row("/v1/sessions/s/continue", key => client.continueSession("s", "hello", [], "lab", null, key)),
      row("/v1/sessions/s/action/permissions.reply", key => client.sessionAction("s", "permissions.reply", {
        deviceId: "lab", permissionId: "permission-a", decision: "once", requestId: key
      }), "requestId"),
      row("/v1/opencode/operations", key => client.openCodeOperation("lab", {kind: "location.reload"}, null, key), "requestId"),
      row("/v1/runs/run/reviews", key => client.createReview("run", null, key)),
      row(review + "comments", key => client.addReviewComment("r", "a.txt", 1, "note", null, key)),
      row(review + "comments/c/fix", key => client.requestReviewFix("r", "c", null, key)),
      row(review + "status", key => client.setReviewStatus("r", "approved", null, key)),
      row(review + "apply", key => client.applyReview("r", "hash", key)),
      row(review + "undo", key => client.undoReview("r", key)),
      row(review + "decline", key => client.declineReview("r", key)),
      row("/v1/automation", key => client.automation(key, "test", {arg: 1}))
    ]
    function git(call, path, method) {
      rows.push(row("/v1/git/" + path,
                    key => client[call]({workspace: "/a", request_id: key}), "request_id", method))
    }
    git("gitStage", "stage")
    git("gitUnstage", "unstage")
    git("gitCommit", "commit")
    git("gitSwitch", "switch")
    git("gitPull", "pull")
    git("gitPush", "push")
    git("gitWorktreeAdd", "worktrees")
    git("gitWorktreeRemove", "worktrees", "DELETE")
    git("gitPrCreate", "pr")
    git("gitPrEdit", "pr", "PATCH")
    return rows
  }

  function test_writeIds(row) {
    row.send()
    row.send()
    compare(calls.length, 2)
    var key = calls[0].body[row.field]
    verify(typeof key === "string" && key.length > 0 && key !== "permission-a")
    verify(calls[1].body[row.field] !== key)
    row.send(key)
    compare(calls.length, 3)
    for (var call of calls) compare(call.method + " " + call.path, row.tag)
    compare(calls[2].body, calls[0].body)
  }

  function test_githubPayloads() {
    client.githubClone({repo: "org/p", root: "/repos", request_id: "clone-1"})
    compare(calls[0].body, {repo: "org/p", root: "/repos", request_id: "clone-1"})
    var spec = {workspace: "/repos/p", message: "commit", open_pr: true, draft: true}
    client.githubPublish(spec)
    client.githubPublish(spec)
    verify(!spec.request_id)
    verify(calls[1].body.request_id !== calls[2].body.request_id)
    compare(calls[1].body, Object.assign({}, spec, {request_id: calls[1].body.request_id}))
  }

  function test_eventsBoundToDevice() {
    compare(client.eventStreamUrl(["session.idle", "form.created"], "lab"),
            "http://127.0.0.1:10001/v1/events?device=lab&types=session.idle&types=form.created")
    compare(client.eventStreamUrl(["session.idle"], "lab&types=all"),
            "http://127.0.0.1:10001/v1/events?device=lab%26types%3Dall&types=session.idle")
    compare(client.eventStreamUrl([], "lab"), "")
    compare(client.eventStreamUrl(["session.idle"], ""), "")
    client.runtimeFile.loadFailed()
    verify(!client.ready)
    compare(client.eventCurlConfig(), "")
  }

  function test_eventOwnership() {
    verify(events.open())
    var first = events.active
    verify(first.running)
    compare(first.command[1], "-q")
    verify(first.command.indexOf("--noproxy") >= 0)
    verify(first.command[first.command.length - 1].indexOf("/v1/events?device=lab&types=") > 0)
    verify(first.command.join(" ").indexOf(client.token) < 0)
    first.started()
    compare(first.written, client.eventCurlConfig())
    verify(!first.stdinEnabled)
    first.stdout.read("active")
    compare(lastLine, "active")

    events.device = "other"
    verify(!first.running)
    compare(events.active, null)
    verify(events.open())
    var second = events.active
    verify(second.command[second.command.length - 1].indexOf("/v1/events?device=other&types=") > 0)
    first.stdout.read("stale")
    first.exited(0)
    compare(disconnects, 0)
    compare(lastLine, "active")
    verify(second.running)
    second.stdout.read("next")
    compare(lastLine, "next")
    second.exited(1)
    compare(disconnects, 1)
    compare(events.active, null)
  }

  function test_eventRotationBeforeStart() {
    verify(events.open())
    var first = events.active
    discover(10, "c".repeat(64), 10002)
    compare(events.active, null)
    first.started()
    compare(first.written, "")
    first.stdout.read("ignored")
    compare(lastLine, "")
    client.runtimeFile.loadFailed()
    verify(!events.open())
  }

  function test_shellBindingAndCursor() {
    shell.start("/original", "example")
    calls[0].receive(true, 200, {data: {id: "sh"}}, "")
    verify(shell.timer.running)
    shell.poll()
    shell.poll()
    compare(calls.length, 2)
    compare(calls[1].body.operation, {kind: "shell.get", directory: "/original", shellId: "sh"})
    calls[1].receive(true, 200, {data: {status: "done"}}, "")
    compare(calls[2].body.operation.cursor, 0)
    calls[2].receive(true, 200, {data: {output: "a".repeat(65536), cursor: 65536}}, "")
    compare(shellResult, "")
    shell.poll()
    calls[3].receive(true, 200, {data: {status: "done"}}, "")
    compare(calls[4].body.operation.cursor, 65536)
    compare(calls[4].body.operation.directory, "/original")
    calls[4].receive(true, 200, {data: {output: "tail", cursor: 65540}}, "")
    compare(shellResult, "example|" + "a".repeat(65536) + "tail")
    verify(!shell.timer.running)
    compare(shell.active, null)
  }

  function test_lateShellOutput() {
    shell.start("/a", "first")
    calls[0].receive(true, 200, {data: {id: "same"}}, "")
    shell.poll()
    calls[1].receive(true, 200, {data: {status: "done"}}, "")
    shell.device = "other"
    verify(!shell.timer.running)
    Api.setDevice("other")
    shell.stop()
    compare(calls.length, 3)
    shell.start("/b", "second")
    compare(calls[3].body.deviceId, "other")
    calls[3].receive(true, 200, {data: {id: "same"}}, "")
    calls[2].receive(true, 200, {data: {output: "late", cursor: 4}}, "")
    compare(shellResult, "")
    compare(shell.active.command, "second")
    shell.stop()
    shell.stop()
    compare(calls.length, 5)
    compare(calls[4].body.deviceId, "other")
    compare(calls[4].body.operation, {kind: "shell.kill", shellId: "same", directory: "/b"})
    calls[4].receive(false, 503, null, "Unavailable")
    compare(shellError, "Unavailable")
    compare(shellResult, "")
    verify(shell.timer.running)
  }

  function test_stopDuringStart() {
    shell.start("/a", "run")
    shell.stop()
    compare(calls.length, 1)
    calls[0].receive(true, 200, {data: {id: "new"}}, "")
    compare(calls.length, 2)
    compare(calls[1].body.operation.kind, "shell.kill")
    calls[1].receive(true, 204, null, "")
    compare(shellResult, "stopped")
    compare(shell.active, null)
    verify(!shell.timer.running)
  }

  function test_detachOnDaemonRestart() {
    shell.start("/a", "first")
    shell.stop()
    discover(10, "b".repeat(64), 10001)
    compare(shell.active, null)
    compare(calls.length, 2)
    calls[0].receive(true, 200, {data: {id: "late"}}, "")
    compare(calls.length, 2)
    verify(!shell.timer.running)
    compare(shellResult, "")
  }

  function test_boundedShellOutput() {
    shell.start("/a", "long")
    calls[0].receive(true, 200, {data: {id: "sh"}}, "")
    for (var i = 1; i <= 5; i++) {
      shell.poll()
      calls[2 * i - 1].receive(true, 200, {data: {id: "sh", status: "running"}}, "")
      calls[2 * i].receive(true, 200, {data: {output: String(i).repeat(65536), cursor: i * 65536}}, "")
    }
    compare(shell.active.output.length, shell.displayLimit)
    verify(shell.active.clipped)
    shell.poll()
    calls[11].receive(true, 200, {data: {id: "sh", status: "done"}}, "")
    calls[12].receive(true, 200, {data: {output: "", cursor: 5 * 65536}}, "")
    verify(shellResult.indexOf("[earlier output omitted]\n2") >= 0)
    verify(shellResult.endsWith("5"))
  }

  function test_mismatchedShellIsNotDisplayed() {
    shell.start("/a", "one")
    calls[0].receive(true, 200, {data: {id: "sh"}}, "")
    shell.poll()
    calls[1].receive(true, 200, {data: {id: "other", status: "done"}}, "")
    compare(calls.length, 2)
    compare(shellResult, "")
    verify(!!shellError)
    compare(shell.active, null)
    verify(!shell.timer.running)
  }

  function test_operation_data() {
    var d = "/project & work"
    function row(invoke, args, expected) {
      return {tag: expected.kind, invoke: invoke, args: args, expected: expected}
    }
    return [
      row(Api.findFiles, [d, "a & b", 50], {kind: "files.find", directory: d, query: "a & b", limit: 50}),
      row(Api.importSession, [{info: {id: "s"}, messages: [], extra: true}],
          {kind: "session.import", info: {id: "s"}, messages: []}),
      row(Api.fetchSessionStats, [], {kind: "session.stats"}),
      row(Api.fetchIntegrations, [d], {kind: "integrations.list", directory: d}),
      row(Api.fetchCredentials, [], {kind: "credentials.list"}),
      row(Api.deleteCredential, ["c"], {kind: "credentials.delete", credentialId: "c"}),
      row(Api.activateCredential, ["c"], {kind: "credentials.activate", credentialId: "c"}),
      row(Api.fetchMcp, [d], {kind: "mcp.list", directory: d}),
      row(Api.mcpConnect, ["n", d], {kind: "mcp.connect", name: "n", directory: d}),
      row(Api.mcpDisconnect, ["n", d], {kind: "mcp.disconnect", name: "n", directory: d}),
      row(Api.addMcp, ["n", ["cmd", "arg"], d], {kind: "mcp.add", name: "n", directory: d, command: ["cmd", "arg"]}),
      row(Api.removeMcp, ["n", d], {kind: "mcp.remove", name: "n", directory: d}),
      row(Api.fetchPlugins, [d], {kind: "plugins.list", directory: d}),
      row(Api.updatePlugins, [["p"], d], {kind: "plugins.update", directory: d, targets: ["p"]}),
      row(Api.fetchConfig, [d], {kind: "config.sources", directory: d}),
      row(Api.fetchLocation, [d], {kind: "location.get", directory: d}),
      row(Api.reloadLocation, [], {kind: "location.reload"}),
      row(Api.fetchWorktrees, ["p"], {kind: "worktrees.list", projectID: "p"}),
      row(Api.createWorktree, ["p", "n"], {kind: "worktrees.create", projectID: "p", name: "n"}),
      row(Api.deleteWorktree, ["p", d], {kind: "worktrees.delete", projectID: "p", directory: d}),
      row(Api.refreshWorktrees, ["p"], {kind: "worktrees.refresh", projectID: "p"}),
      row(Api.fetchVcs, [d], {kind: "vcs.info", directory: d}),
      row(Api.fetchVcsStatus, [d], {kind: "vcs.status", directory: d}),
      row(Api.runShell, [d, "true"], {kind: "shell.start", directory: d, command: "true"}),
      row(Api.fetchShell, [d, "sh"], {kind: "shell.get", directory: d, shellId: "sh"}),
      row(Api.fetchShellOutput, [d, "sh", 88], {kind: "shell.output", directory: d, shellId: "sh", cursor: 88}),
      row(Api.killShell, [d, "sh"], {kind: "shell.kill", directory: d, shellId: "sh"})
    ]
  }

  function test_operation(row) {
    row.invoke.apply(null, row.args.concat([function() {}]))
    compare(calls.length, 1)
    compare(calls[0].method, "POST")
    compare(calls[0].path, "/v1/opencode/operations")
    compare(calls[0].body.deviceId, "lab")
    compare(calls[0].body.operation, row.expected)
    verify(!!calls[0].body.requestId)
  }

  function test_session_data() {
    var model = {providerID: "test", id: "m", variant: "fast"}
    function row(action, invoke, args, expected) {
      return {tag: action, invoke: invoke, args: args || [], expected: expected || {}}
    }
    return [
      row("get", Api.fetchSession),
      row("model", Api.switchModel, [model], {model: model}),
      row("agent", Api.switchAgent, ["read"], {agent: "read"}),
      row("skill", Api.activateSkill, ["skill_a"], {id: "skill_a"}),
      row("command", Api.runSessionCommand, ["test", "args"], {name: "test", text: "args"}),
      row("archive", Api.archiveSession, [false], {archived: false}),
      row("rename", Api.renameSession, ["Title"], {title: "Title"}),
      row("delete", Api.deleteSession),
      row("fork", Api.forkSession),
      row("compact", Api.compactSession),
      row("interrupt", Api.interruptSession),
      row("forms.get", Api.fetchForms),
      row("form.reply", Api.replyForm, ["f", {num: 2}], {formId: "f", answer: {num: 2}}),
      row("form.cancel", Api.cancelForm, ["f", "Stop."], {formId: "f", message: "Stop."}),
      row("permissions.get", Api.fetchPermissions),
      row("permissions.reply", Api.replyPermission, ["p", "reject"], {permissionId: "p", decision: "reject"}),
      row("context.usage", Api.fetchContextUsage),
      row("export", Api.exportSession),
      row("diff", Api.fetchSessionDiff),
      row("revert.stage", Api.stageRevert, ["message"], {messageID: "message"}),
      row("revert.commit", Api.commitRevert),
      row("revert.clear", Api.clearRevert)
    ]
  }

  function test_session(row) {
    row.invoke.apply(null, ["ses_test"].concat(row.args, [function() {}]))
    compare(calls.length, 1)
    compare(calls[0].method, "POST")
    compare(calls[0].path, "/v1/sessions/ses_test/action/" + row.tag)
    var key = calls[0].body.requestId
    verify(!!key)
    compare(calls[0].body, Object.assign({deviceId: "lab", requestId: key}, row.expected))
  }

  function test_managerRoutes() {
    client.managerList()
    client.recordRunNote("project/run", "keep current colors", 4, "run.note.1")
    compare(calls[0].path, "/v1/manager")
    compare(calls[1].path, "/v1/manager/project%2Frun/steer")
    compare(calls[1].body.expected_generation, 4)
    compare(calls[1].body.request_id, "run.note.1")
    compare(calls[1].body.message, "keep current colors")
  }

  function test_coreRoutes() {
    Api.createSession({location: "/project A", title: "Test", deviceId: "local"}, function() {})
    Api.sendPrompt("s", "hello", [], function() {})
    Api.fetchMessages("s", function() {})
    Api.listSessions(12, function() {})
    Api.fetchServerInfo(function() {})
    Api.fetchAgents("/a & b", function() {})
    Api.fetchDeviceMessages("other", "remote", function() {})
    Api.fetchMessages("current", function() {})
    compare(calls.length, 8)
    compare(calls[0].path, "/v1/sessions")
    compare(calls[0].body.device_id, "lab")
    compare(calls[0].body.workspace, "/project A")
    compare(calls[1].path, "/v1/sessions/s/continue")
    compare(calls[1].body.device_id, "lab")
    compare(calls[1].body.text, "hello")
    verify(calls[1].body.request_id !== calls[0].body.request_id)
    compare(calls[2].path, "/v1/sessions/s/messages?limit=200&order=desc&device=lab")
    compare(calls[3].path, "/v1/sessions?limit=12&device=lab")
    compare(calls[4].path, "/v1/info?device=lab")
    compare(calls[5].path, "/v1/catalog/agents?directory=%2Fa%20%26%20b&device=lab")
    compare(calls[6].path, "/v1/sessions/remote/messages?limit=200&order=desc&device=other")
    compare(calls[7].path, "/v1/sessions/current/messages?limit=200&order=desc&device=lab")
  }
}
