import QtQuick

// Pending session questions, form validation feedback and permission decisions.
QtObject {
  id: logic
  required property var root

  function reviewPermissions() {
    logic.surfaceActions()
    logic.syncPendingActions()
    logic.refreshPermission()
    root.statusText = "Review pending permissions"
  }

  function actionSessionId(item) {
    if (!item) return ""
    if (typeof item.sessionID === "string" && item.sessionID !== "") return item.sessionID
    if (typeof item.sessionId === "string" && item.sessionId !== "") return item.sessionId
    return root.sessionId
  }

  function syncPendingActions() {
    var permission = root.pendingPermissions.length > 0 ? root.pendingPermissions[0] : null
    root.pendingPermission = permission
    if (permission) {
      root.activityText = "Permission: " + (permission.action || "") + " " + (permission.resources || []).join(", ") + " — /allow or /deny"
    } else if (root.pendingForms.length > 0) {
      root.activityText = "Question: " + (root.pendingForms[0].title || "Response needed") + " — answer in the panel"
    } else if (root.activityText.indexOf("Permission:") === 0 || root.activityText.indexOf("Question:") === 0) {
      root.activityText = ""
    }
  }

  function surfaceActions() {
    if (!root.opened) root.open()
    if (root.managerView !== "chat") root.showChat()
    root.paletteOpen = false
    root.changelogOpen = false
  }

  function addPendingForm(form) {
    if (!form || typeof form.id !== "string") return
    var sid = logic.actionSessionId(form)
    if (sid === "" || (sid !== "global" && sid !== root.sessionId && !root.runSessions[sid])) return
    var list = root.pendingForms.slice()
    var found = false
    for (var i = 0; i < list.length; i++) {
      if (list[i].id !== form.id) continue
      list[i] = form
      found = true
      break
    }
    if (!found) list.push(form)
    root.pendingForms = list
    logic.syncPendingActions()
    logic.surfaceActions()
    root.notify("Question: " + (form.title || "Response needed"))
  }

  function removePendingForm(id) {
    var list = []
    for (var i = 0; i < root.pendingForms.length; i++)
      if (root.pendingForms[i].id !== id) list.push(root.pendingForms[i])
    root.pendingForms = list
    logic.syncPendingActions()
  }

  function setPendingFormsForSession(sessionId, forms) {
    var others = []
    for (var i = 0; i < root.pendingForms.length; i++)
      if (logic.actionSessionId(root.pendingForms[i]) !== sessionId) others.push(root.pendingForms[i])
    root.pendingForms = others.concat(forms)
    logic.syncPendingActions()
  }

  function refreshForms() {
    var sessionId = root.sessionId
    if (sessionId === "" || !root.serviceReady) return
    var serial = root.requestSerial
    root.api.fetchForms(sessionId, function(ok, list) {
      if (serial !== root.requestSerial || sessionId !== root.sessionId) return
      if (ok) logic.setPendingFormsForSession(sessionId, list)
    })
  }

  function addPendingPermission(request) {
    if (!request || typeof request.id !== "string") return
    var sid = logic.actionSessionId(request)
    if (sid === "" || (sid !== root.sessionId && !root.runSessions[sid])) return
    var list = root.pendingPermissions.slice()
    var found = false
    for (var i = 0; i < list.length; i++) {
      if (list[i].id !== request.id || logic.actionSessionId(list[i]) !== sid) continue
      list[i] = request
      found = true
      break
    }
    if (!found) list.push(request)
    root.pendingPermissions = list
    logic.syncPendingActions()
    logic.surfaceActions()
    root.notify("Permission: " + (request.action || "approval needed"))
  }

  function removePendingPermission(id, sessionId) {
    var list = []
    for (var i = 0; i < root.pendingPermissions.length; i++)
      if (root.pendingPermissions[i].id !== id || logic.actionSessionId(root.pendingPermissions[i]) !== sessionId)
        list.push(root.pendingPermissions[i])
    root.pendingPermissions = list
    logic.syncPendingActions()
  }

  function setPendingPermissionsForSession(sessionId, requests) {
    var others = []
    for (var i = 0; i < root.pendingPermissions.length; i++)
      if (logic.actionSessionId(root.pendingPermissions[i]) !== sessionId) others.push(root.pendingPermissions[i])
    var selected = []
    for (var j = 0; j < requests.length; j++) {
      var item = requests[j]
      if (!item || !item.id || (item.sessionID || item.sessionId || sessionId) !== sessionId) continue
      selected.push(Object.assign({}, item, {sessionID: sessionId}))
    }
    root.pendingPermissions = others.concat(selected)
    logic.syncPendingActions()
  }

  function refreshPermission() {
    var sessionId = root.sessionId
    if (sessionId === "") return
    var serial = root.requestSerial
    root.api.fetchPermissions(sessionId, function(ok, list) {
      if (serial !== root.requestSerial || sessionId !== root.sessionId) return
      if (ok) logic.setPendingPermissionsForSession(sessionId, list)
    })
  }

  function replyPermission(decision) {
    if (!root.pendingPermission || root.formBusy) return
    var request = root.pendingPermission
    var sessionId = logic.actionSessionId(request)
    if (sessionId === "") return
    var device = root.currentDeviceId
    root.formBusy = true
    root.api.replyPermission(sessionId, request.id, decision, function(ok, error) {
      root.formBusy = false
      if (device !== root.currentDeviceId) return
      if (!ok) {
        root.errorText = error
        return
      }
      logic.removePendingPermission(request.id, sessionId)
      root.statusText = decision === "reject" ? "Permission denied" : "Allowed once"
    })
  }

  function formFieldVisible(field, answers) {
    if (!field) return false
    if (!(field.when instanceof Array) || field.when.length === 0) return field.hidden !== true
    for (var i = 0; i < field.when.length; i++) {
      var condition = field.when[i]
      var actual = answers[condition.key]
      var equal = String(actual) === String(condition.value)
      if (condition.op === "eq" && !equal) return false
      if (condition.op === "neq" && equal) return false
    }
    return field.hidden !== true
  }

  function validateFormAnswer(form, answers) {
    var fields = form && form.fields instanceof Array ? form.fields : []
    var answer = {}
    for (var i = 0; i < fields.length; i++) {
      var field = fields[i]
      if (!field || field.type === "external") continue
      var visible = logic.formFieldVisible(field, answers)
      var value = answers[field.key]
      if (!visible) {
        if (field.hidden === true && value !== undefined) answer[field.key] = value
        continue
      }
      var empty = value === undefined || value === "" || (value instanceof Array && value.length === 0)
      if (empty) {
        if (field.required === true) {
          return {
            ok: false,
            error: (field.title || field.key) + ": " + (field.type === "multiselect" ? "select at least one option" : "answer required")
          }
        }
        continue
      }
      if (field.type === "string") {
        if (typeof value !== "string") return { ok: false, error: (field.title || field.key) + ": expected text" }
        if (typeof field.minLength === "number" && value.length < field.minLength)
          return { ok: false, error: (field.title || field.key) + ": must be at least " + field.minLength + " characters" }
        if (typeof field.maxLength === "number" && value.length > field.maxLength)
          return { ok: false, error: (field.title || field.key) + ": must be at most " + field.maxLength + " characters" }
        if (typeof field.pattern === "string") {
          try {
            if (!(new RegExp(field.pattern).test(value)))
              return { ok: false, error: (field.title || field.key) + ": must match " + field.pattern }
          } catch (e) {
            return { ok: false, error: (field.title || field.key) + ": invalid pattern" }
          }
        }
        if (field.format === "email" && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(value))
          return { ok: false, error: (field.title || field.key) + ": expected an email address" }
        if (field.format === "uri" && !/^[a-z][a-z0-9+.-]*:\S+$/i.test(value))
          return { ok: false, error: (field.title || field.key) + ": expected a URL" }
        if (field.format === "date") {
          var parsedDate = new Date(value + "T00:00:00.000Z")
          if (!/^\d{4}-\d{2}-\d{2}$/.test(value) || isNaN(parsedDate.getTime()) || parsedDate.toISOString().substring(0, 10) !== value)
            return { ok: false, error: (field.title || field.key) + ": expected a date (YYYY-MM-DD)" }
        }
        if (field.format === "date-time") {
          var parsedDateTime = new Date(value)
          if (isNaN(parsedDateTime.getTime()))
            return { ok: false, error: (field.title || field.key) + ": expected a date and time" }
        }
        if (field.options instanceof Array && field.custom !== true) {
          var found = false
          for (var o = 0; o < field.options.length; o++)
            if (field.options[o].value === value) found = true
          if (!found) return { ok: false, error: (field.title || field.key) + ": select an available option" }
        }
      } else if (field.type === "number" || field.type === "integer") {
        if (typeof value !== "number" || !isFinite(value))
          return { ok: false, error: (field.title || field.key) + ": expected a number" }
        if (field.type === "integer" && Math.floor(value) !== value)
          return { ok: false, error: (field.title || field.key) + ": expected an integer" }
        if (typeof field.minimum === "number" && value < field.minimum)
          return { ok: false, error: (field.title || field.key) + ": must be at least " + field.minimum }
        if (typeof field.maximum === "number" && value > field.maximum)
          return { ok: false, error: (field.title || field.key) + ": must be at most " + field.maximum }
      } else if (field.type === "boolean") {
        if (typeof value !== "boolean") return { ok: false, error: (field.title || field.key) + ": expected yes or no" }
      } else if (field.type === "multiselect") {
        if (!(value instanceof Array)) return { ok: false, error: (field.title || field.key) + ": expected selections" }
        if (typeof field.minItems === "number" && value.length < field.minItems)
          return { ok: false, error: (field.title || field.key) + ": select at least " + field.minItems }
        if (typeof field.maxItems === "number" && value.length > field.maxItems)
          return { ok: false, error: (field.title || field.key) + ": select at most " + field.maxItems }
        if (field.options instanceof Array && field.custom !== true) {
          for (var v = 0; v < value.length; v++) {
            var allowed = false
            for (var oi = 0; oi < field.options.length; oi++)
              if (field.options[oi].value === value[v]) allowed = true
            if (!allowed) return { ok: false, error: (field.title || field.key) + ": select only available options" }
          }
        }
      }
      answer[field.key] = value
    }
    return { ok: true, answer: answer }
  }

  function formErrorMessage(text) {
    if (root.panelContent && root.panelContent.actionPrompt)
      root.panelContent.actionPrompt.showError(text)
  }

  function submitFormAnswer(form, answers) {
    if (!form || root.formBusy) return
    var checked = logic.validateFormAnswer(form, answers)
    if (!checked.ok) {
      logic.formErrorMessage(checked.error)
      return
    }
    var sessionId = logic.actionSessionId(form)
    if (sessionId === "") return
    root.formBusy = true
    logic.formErrorMessage("")
    root.api.replyForm(sessionId, form.id, checked.answer, function(ok, error) {
      root.formBusy = false
      if (!ok) {
        logic.formErrorMessage(error || "Could not submit answer")
        return
      }
      logic.removePendingForm(form.id)
      root.statusText = "Answer sent"
    })
  }

  function cancelForm(form, message) {
    if (!form || root.formBusy) return
    var sessionId = logic.actionSessionId(form)
    if (sessionId === "") return
    root.formBusy = true
    root.api.cancelForm(sessionId, form.id, message || "Cancelled", function(ok, error) {
      root.formBusy = false
      if (!ok) {
        logic.formErrorMessage(error || "Could not cancel form")
        return
      }
      logic.removePendingForm(form.id)
      root.statusText = "Question cancelled"
    })
  }
}
