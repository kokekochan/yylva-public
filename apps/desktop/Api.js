// Each panel owns a binding. Changing device (even A -> B -> A) or daemon
// invalidates callbacks from the old binding before they can dispatch more work.
var yylvaClient = null
var currentDeviceId = "local"
var generation = 0

function setClient(client) {
  if (client !== yylvaClient) generation++
  yylvaClient = client
}

function setDevice(id) {
  var next = String(id || "local")
  if (next !== currentDeviceId) generation++
  currentDeviceId = next
}

function invalidateRequests() { generation++ }

function errorMessage(data, status) {
  if (data) {
    if (typeof data.message === "string") return data.message
    if (typeof data.error === "string") return data.error
    if (data.error && typeof data.error.message === "string") return data.error.message
  }
  return status > 0 ? "HTTP " + status : "Request failed"
}

function dispatch(invoke, done) {
  var client = yylvaClient
  var binding = generation
  if (!client || !client.ready) {
    done(false, null, (client && client.lastError) || "yylva daemon unavailable")
    return
  }
  invoke(client, currentDeviceId, function(ok, status, response, error) {
    if (binding !== generation || !client.ready) return
    var value = response && response.data !== undefined ? response.data : response
    if (!ok || value === false || (response && (response.ok === false || response.error))
        || (value && value.ok === false)) {
      done(false, null, error || errorMessage(response, ok ? 0 : status))
      return
    }
    done(true, value, "", status)
  })
}

function listResult(done) {
  return function(ok, value, error) {
    if (ok && Array.isArray(value)) done(true, value, "")
    else done(false, [], error || "Expected a list from the daemon")
  }
}

function objectResult(done) {
  return function(ok, value, error) {
    if (ok && value && typeof value === "object" && !Array.isArray(value)) done(true, value, "")
    else done(false, null, error || "Expected an object from the daemon")
  }
}

// Successful bodyless mutations can return a 204 or a JSON null. Permission
// and interrupt operations must instead have an explicit acknowledgement.
function mutationResult(done, requireAck) {
  return function(ok, value, error) {
    if (ok && requireAck && value !== true && !(value && value.ok === true && !value.error)) {
      done(false, "Operation was not confirmed")
      return
    }
    done(ok, error)
  }
}

function operation(spec, done) {
  dispatch(function(client, device, receive) {
    client.openCodeOperation(device, spec, receive)
  }, done)
}

function validSessionId(id) {
  // Avoid URL dot-segment normalization and path separators in export names.
  return typeof id === "string" && id !== "." && id !== ".." && /^[A-Za-z0-9_.~-]{1,256}$/.test(id)
}

function sessionAction(id, action, payload, done) {
  if (!validSessionId(id)) {
    done(false, null, "Select a session")
    return
  }
  dispatch(function(client, device, receive) {
    payload.deviceId = device
    client.sessionAction(id, action, payload, receive)
  }, done)
}

function createSession(spec, done) {
  dispatch(function(client, device, receive) {
    client.createSession(Object.assign({}, spec, {deviceId: device}), receive)
  }, function(ok, id, error) {
    if (ok && validSessionId(id)) done(true, id, "")
    else done(false, "", error || "Missing session ID")
  })
}

function sendPrompt(id, text, files, done) {
  if (!validSessionId(id)) {
    done(false, "Select a session")
    return
  }
  dispatch(function(client, device, receive) {
    client.continueSession(id, text, files, device, receive)
  }, mutationResult(done))
}

function fetchSession(id, done) {
  sessionAction(id, "get", {}, objectResult(done))
}

function fetchMessages(id, done) {
  fetchDeviceMessages(currentDeviceId, id, done)
}

// The OpenCode adapter keeps its original parts object. Native backends
// have normalized text outside parts, which may be an empty object or
// a provider response. Never treat that opaque response as a transcript.
function transcriptRow(message) {
  var parts = message.parts
  if (parts && (parts.type === "user" || parts.type === "assistant")) return parts
  if (message.role === "user")
    return {id: message.id, type: "user", text: message.text || "",
      files: Array.isArray(parts?.files) ? parts.files : []}
  if (message.role === "assistant")
    return {id: message.id, type: "assistant", content: [{type: "text", text: message.text || ""}]}
  return message
}

function fetchDeviceMessages(owner, id, done) {
  if (!owner || !validSessionId(id)) {
    done(false, null, "Select a session and device")
    return
  }
  dispatch(function(client, device, receive) {
    client.messages(id, 200, "desc", owner, receive)
  }, function(ok, response, error) {
    if (!ok || !response || !Array.isArray(response.messages)) {
      done(false, null, error || "Invalid message list")
      return
    }
    var raw = response.messages.map(transcriptRow)
    done(true, {data: raw.reverse(), cursor: response.cursor || null}, "")
  })
}

function listSessions(limit, done) {
  dispatch(function(client, device, receive) {
    client.listSessions(limit, device, receive)
  }, function(ok, response, error) {
    if (!ok || !response || !Array.isArray(response.sessions)) {
      done(false, null, error || "Invalid session list")
      return
    }
    var sessions = response.sessions.map(function(session) {
      return {
        id: session.id,
        title: session.title,
        location: {directory: session.workspace || ""},
        agent: session.agent || "",
        model: session.model || "",
        parentID: session.parent_id || "",
        status: session.status || "idle",
        time: {created: session.created_at || 0, updated: session.updated_at || 0}
      }
    })
    done(true, {data: sessions, cursor: response.cursor || null}, "")
  })
}

function catalog(kind, directory, done) {
  dispatch(function(client, device, receive) {
    client.catalog(kind, directory, device, receive)
  }, listResult(done))
}

function fetchModels(done) { catalog("models", "", done) }
function fetchProviders(done) { catalog("providers", "", done) }
function fetchAgents(directory, done) { catalog("agents", directory, done) }
function fetchCommands(directory, done) { catalog("commands", directory, done) }
function fetchSkills(directory, done) { catalog("skills", directory, done) }

function fetchServerInfo(done) {
  dispatch(function(client, device, receive) {
    client.serverInfo(device, receive)
  }, objectResult(done))
}

function switchModel(id, model, done) {
  sessionAction(id, "model", {model: model}, mutationResult(done))
}

function switchAgent(id, agent, done) {
  sessionAction(id, "agent", {agent: agent}, mutationResult(done))
}

function activateSkill(id, skillId, done) {
  sessionAction(id, "skill", {id: skillId}, mutationResult(done))
}

function runSessionCommand(id, name, text, done) {
  sessionAction(id, "command", {name: name, text: text || ""}, mutationResult(done))
}

function renameSession(id, title, done) {
  sessionAction(id, "rename", {title: title}, mutationResult(done))
}

function archiveSession(id, archived, done) {
  sessionAction(id, "archive", {archived: archived}, mutationResult(done))
}

function deleteSession(id, done) {
  sessionAction(id, "delete", {}, mutationResult(done))
}

function forkSession(id, done) {
  sessionAction(id, "fork", {}, function(ok, result, error) {
    if (ok && result && validSessionId(result.id)) done(true, result.id, "")
    else done(false, "", error || "Missing forked session ID")
  })
}

function compactSession(id, done) {
  sessionAction(id, "compact", {}, mutationResult(done))
}

function interruptSession(id, done) {
  sessionAction(id, "interrupt", {}, mutationResult(done, true))
}

function fetchPermissions(id, done) {
  sessionAction(id, "permissions.get", {}, listResult(done))
}

function replyPermission(id, permissionId, decision, done) {
  if (!permissionId || (decision !== "once" && decision !== "reject")) {
    done(false, "Select a pending permission and allow once or deny")
    return
  }
  sessionAction(id, "permissions.reply", {permissionId: permissionId, decision: decision},
                mutationResult(done, true))
}

function fetchForms(id, done) {
  sessionAction(id, "forms.get", {}, listResult(done))
}

function replyForm(id, formId, answer, done) {
  sessionAction(id, "form.reply", {formId: formId, answer: answer}, mutationResult(done))
}

function cancelForm(id, formId, message, done) {
  sessionAction(id, "form.cancel", {formId: formId, message: message || ""}, mutationResult(done))
}

function fetchContextUsage(id, done) {
  sessionAction(id, "context.usage", {}, objectResult(done))
}

function exportSession(id, done) {
  sessionAction(id, "export", {}, objectResult(done))
}

function importSession(payload, done) {
  operation({kind: "session.import", info: payload.info, messages: payload.messages}, objectResult(done))
}

function fetchSessionStats(done) {
  operation({kind: "session.stats"}, objectResult(done))
}

function fetchSessionDiff(id, done) {
  sessionAction(id, "diff", {}, listResult(done))
}

function stageRevert(id, messageID, done) {
  sessionAction(id, "revert.stage", {messageID: messageID}, mutationResult(done))
}

function commitRevert(id, done) {
  sessionAction(id, "revert.commit", {}, mutationResult(done))
}

function clearRevert(id, done) {
  sessionAction(id, "revert.clear", {}, mutationResult(done))
}

function findFiles(directory, query, limit, done) {
  operation({kind: "files.find", directory: directory, query: query || "", limit: limit || 50},
            listResult(done))
}

function fetchIntegrations(directory, done) {
  operation({kind: "integrations.list", directory: directory}, listResult(done))
}

function fetchCredentials(done) {
  operation({kind: "credentials.list"}, listResult(done))
}

function deleteCredential(credentialId, done) {
  operation({kind: "credentials.delete", credentialId: credentialId}, mutationResult(done))
}

function activateCredential(credentialId, done) {
  operation({kind: "credentials.activate", credentialId: credentialId}, mutationResult(done))
}

function fetchMcp(directory, done) {
  operation({kind: "mcp.list", directory: directory}, listResult(done))
}

function mcpConnect(name, directory, done) {
  operation({kind: "mcp.connect", name: name, directory: directory}, mutationResult(done))
}

function mcpDisconnect(name, directory, done) {
  operation({kind: "mcp.disconnect", name: name, directory: directory}, mutationResult(done))
}

function addMcp(name, command, directory, done) {
  operation({kind: "mcp.add", name: name, command: command, directory: directory}, mutationResult(done))
}

function removeMcp(name, directory, done) {
  operation({kind: "mcp.remove", name: name, directory: directory}, mutationResult(done))
}

function fetchPlugins(directory, done) {
  operation({kind: "plugins.list", directory: directory}, listResult(done))
}

function updatePlugins(targets, directory, done) {
  operation({kind: "plugins.update", targets: targets, directory: directory}, mutationResult(done))
}

function fetchConfig(directory, done) {
  operation({kind: "config.sources", directory: directory}, listResult(done))
}

function reloadLocation(done) {
  operation({kind: "location.reload"}, mutationResult(done))
}

function fetchLocation(directory, done) {
  operation({kind: "location.get", directory: directory}, objectResult(done))
}

function fetchWorktrees(projectID, done) {
  operation({kind: "worktrees.list", projectID: projectID}, listResult(done))
}

function createWorktree(projectID, name, done) {
  var spec = {kind: "worktrees.create", projectID: projectID}
  if (name) spec.name = name
  operation(spec, objectResult(done))
}

function deleteWorktree(projectID, directory, done) {
  operation({kind: "worktrees.delete", projectID: projectID, directory: directory}, mutationResult(done))
}

function refreshWorktrees(projectID, done) {
  operation({kind: "worktrees.refresh", projectID: projectID}, mutationResult(done))
}

function fetchVcs(directory, done) {
  operation({kind: "vcs.info", directory: directory}, objectResult(done))
}

function fetchVcsStatus(directory, done) {
  operation({kind: "vcs.status", directory: directory}, listResult(done))
}

function runShell(directory, command, done) {
  operation({kind: "shell.start", directory: directory, command: command}, objectResult(done))
}

function fetchShell(directory, shellId, done) {
  operation({kind: "shell.get", directory: directory, shellId: shellId}, objectResult(done))
}

function fetchShellOutput(directory, shellId, cursor, done) {
  operation({kind: "shell.output", directory: directory, shellId: shellId, cursor: Number(cursor || 0)},
            objectResult(done))
}

function killShell(directory, shellId, done) {
  operation({kind: "shell.kill", directory: directory, shellId: shellId}, mutationResult(done))
}

// Pairing is a single write to the daemon's secret store. A new endpoint
// always requires a fresh credential. No pairing input belongs in preferences.
function pairDevice(id, name, kind, url, credential, done) {
  if (!id || !url || !credential || (kind !== "opencode" && kind !== "remote-harness")) {
    done(false, "Supply a device, URL and fresh credential")
    return
  }
  var body = {id: id, name: name || id, kind: kind, url: url}
  if (kind === "opencode") body.password = credential
  else body.token = credential
  dispatch(function(client, device, receive) {
    client.post("/v1/devices", body, receive)
  }, mutationResult(done))
}

function syncPreferences(value, updatedAt, done) {
  var binding = generation
  dispatch(function(client, device, receive) {
    function write(retry) {
      client.getState(function(ok, status, current, error) {
        if (binding !== generation) return
        if (!ok || !current) {
          receive(false, status, null, error)
          return
        }
        var state = current.state || {}
        if (state.preferences && state.preferences.updatedAt > updatedAt) {
          receive(true, status, current, "")
          return
        }
        state.preferences = {value: value, updatedAt: updatedAt}
        client.putState(current.revision, state, null, function(saved, code, data, message) {
          if (binding !== generation) return
          if (!saved && code === 409 && retry) write(false)
          else receive(saved, code, data, message)
        })
      })
    }
    write(true)
  }, function() { if (done) done() })
}
