import QtQuick
import QtTest
import "../../apps/desktop/Api.js" as Api
import "../../apps/desktop/Security.js" as Security

TestCase {
  name: "OpenCode"
  property var calls
  property var result
  property var response
  property bool success
  property int code
  property var receive
  property var preferences
  property bool conflict

  QtObject {
    id: client
    property bool ready: true
    function sessionAction(session, action, payload, callback) {
      calls.push({session: session, action: action, payload: payload})
      callback(success, success ? code : 502, response, success ? "" : "Upstream failed")
    }
    function openCodeOperation(device, operation, callback) {
      calls.push({device: device, operation: operation})
      receive = callback
    }
    function post(path, body, callback) {
      calls.push({path: path, body: body})
      callback(true, 204, null, "")
    }
    function getState(callback) {
      calls.push("get")
      callback(true, 200, {revision: calls.length, state: {preferences: preferences, other: 1}}, "")
    }
    function putState(revision, state, requestId, callback) {
      calls.push({revision: revision, state: state})
      if (conflict) {
        conflict = false
        callback(false, 409, null, "Conflict")
      } else {
        preferences = state.preferences
        callback(true, 200, {state: state}, "")
      }
    }
  }

  function init() {
    Api.setClient(client)
    Api.setDevice("selected")
    client.ready = true
    calls = []
    result = null
    response = {data: true}
    success = true
    code = 200
    receive = null
    preferences = null
    conflict = false
  }

  function save(ok, value) { result = {ok: ok, value: value} }

  function test_nativeTranscriptDoesNotDisappearBehindProviderParts() {
    var user = Api.transcriptRow({id:"a", role:"user", text:"Which repo?", parts:{}})
    compare(user.type, "user")
    compare(user.id, "a")
    compare(user.text, "Which repo?")
    var answer = Api.transcriptRow({id:"b", role:"assistant", text:"Local", parts:{choices:[], usage:{}}})
    compare(answer.content, [{type:"text", text:"Local"}])
    verify(answer.choices === undefined)
    var original = {type:"assistant", id:"c", content:[{type:"tool", name:"read"}]}
    compare(Api.transcriptRow({role:"assistant", parts:original}), original)
  }

  function test_scope() {
    Api.replyPermission("session-a", "permission-1", "once", save)
    verify(result.ok)
    compare(calls.length, 1)
    compare(calls[0].session, "session-a")
    compare(calls[0].action, "permissions.reply")
    compare(calls[0].payload.deviceId, "selected")
    compare(calls[0].payload.permissionId, "permission-1")
    compare(calls[0].payload.decision, "once")
    Api.replyPermission("session-b", "permission-1", "reject", save)
    verify(result.ok)
    compare(calls.length, 2)
    compare(calls[1].session, "session-b")
    compare(calls[1].payload.decision, "reject")
  }

  function test_rejectsUnscopedGrants() {
    Api.replyPermission("s", "p", "always", save)
    verify(!result.ok)
    Api.replyPermission("s", "", "once", save)
    verify(!result.ok)
    Api.replyPermission("", "p", "once", save)
    verify(!result.ok)
    client.ready = false
    Api.replyPermission("s", "p", "once", save)
    verify(!result.ok)
    compare(calls.length, 0)
  }

  function test_noFalseSuccess() {
    response = {data: false}
    Api.interruptSession("s", save)
    verify(!result.ok)
    compare(calls[0].action, "interrupt")
    response = {data: true}
    success = false
    Api.replyPermission("s", "p", "once", save)
    verify(!result.ok)
    compare(result.value, "Upstream failed")
  }

  function test_sessionReads() {
    response = {data: [{id: "pending"}]}
    Api.fetchPermissions("s", save)
    verify(result.ok)
    compare(result.value[0].id, "pending")
    compare(calls[0].action, "permissions.get")
    response = [{file: "src/lib.rs"}]
    Api.fetchSessionDiff("s", save)
    verify(result.ok)
    compare(result.value[0].file, "src/lib.rs")
    compare(calls[1].action, "diff")
    response = {data: {ok: true}}
    Api.fetchSessionDiff("s", save)
    verify(!result.ok)
  }

  function test_bodylessSuccessAndStrictPermissions() {
    code = 204
    response = null
    Api.renameSession("s", "New title", save)
    verify(result.ok)
    Api.interruptSession("s", save)
    verify(!result.ok)
    Api.replyPermission("s", "p", "once", save)
    verify(!result.ok)
    Api.fetchForms("s", save)
    verify(!result.ok)
    Api.killShell("/a", "child", save)
    receive(true, 204, null, "")
    verify(result.ok)
    Api.deleteCredential("c", save)
    receive(true, 200, {ok: false}, "")
    verify(!result.ok)
    Api.fetchShell("/a", "child", save)
    receive(true, 200, null, "")
    verify(!result.ok)
  }

  function test_disconnected() {
    client.ready = false
    Api.fetchLocation("/a", save)
    verify(!result.ok)
    Api.createSession({location: "/b"}, save)
    verify(!result.ok)
    Api.sendPrompt("s", "hello", [], save)
    verify(!result.ok)
    Api.fetchModels(save)
    verify(!result.ok)
    Api.killShell("/a", "child", save)
    verify(!result.ok)
    compare(calls.length, 0)
  }

  function test_lateRepliesDoNotCrossDevices() {
    Api.runShell("/a", "true", function(ok, value) {
      if (ok) Api.fetchShell("/a", value.id, save)
    })
    compare(calls[0].device, "selected")
    Api.setDevice("other")
    Api.setDevice("selected")
    receive(true, 200, {data: {id: "late"}}, "")
    compare(calls.length, 1)
    compare(result, null)
    Api.fetchShellOutput("/a", "child", 0, save)
    Api.setClient(null)
    Api.setClient(client)
    receive(true, 200, {data: {output: "late"}}, "")
    compare(result, null)
    Api.setDevice("other")
    Api.fetchShell("/b", "current", save)
    receive(true, 200, {data: {id: "current"}}, "")
    compare(calls[2].device, "other")
    verify(result.ok)
    compare(result.value.id, "current")
  }

  function test_devicePairing() {
    Api.pairDevice("lab", "Lab", "remote-harness", "https://example.invalid", "", save)
    verify(!result.ok)
    compare(calls.length, 0)
    Api.pairDevice("lab", "Lab", "remote-harness", "https://example.invalid", "synthetic", save)
    verify(result.ok)
    compare(calls[0].path, "/v1/devices")
    compare(Object.keys(calls[0].body).sort(), ["id", "kind", "name", "token", "url"])
    Api.pairDevice("pc", "PC", "opencode", "https://example.invalid", "synthetic", save)
    verify(result.ok)
    compare(calls[1].path, "/v1/devices")
    compare(Object.keys(calls[1].body).sort(), ["id", "kind", "name", "password", "url"])
    for (var command of ["/server", "/device-add", "/device.add", "/remote-harness",
                         "/remote-harness.config", "/mcp add", "/sh", "/auth"]) {
      verify(Security.sensitiveCommand(" " + command + " synthetic"), command)
    }
    verify(!Security.sensitiveCommand("/device office"))
  }

  function test_rejectsUnsafeSessionComponents() {
    for (var id of ["", ".", "..", "%2e", "../x", "/x", "s?device=other", "x #"]) {
      Api.sendPrompt(id, "hello", [], save)
      verify(!result.ok)
      Api.fetchMessages(id, save)
      verify(!result.ok)
      Api.exportSession(id, save)
      verify(!result.ok)
    }
    compare(calls.length, 0)
  }

  function test_preferencesMergeAndRetry() {
    conflict = true
    Api.syncPreferences({theme: "green"}, 123, function() { result = "synced" })
    compare(result, "synced")
    compare(calls.length, 4)
    compare(calls[3].revision, 3)
    compare(calls[3].state.other, 1)
    compare(preferences, {value: {theme: "green"}, updatedAt: 123})
    Api.syncPreferences({theme: "stale"}, 100, function() { result = "skipped" })
    compare(result, "skipped")
    compare(preferences.value.theme, "green")
    compare(calls.length, 5)
  }
}
