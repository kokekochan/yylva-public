import QtQuick

// Workspace, agent and skill selectors and repository commands.
QtObject {
  id: logic
  required property var root

  function updateCatalogsLoaded() {
    root.catalogsLoaded = root.agentsLoaded && root.commandsLoaded && root.skillsLoaded
  }

  function refreshCatalogs() {
    var serial = root.serviceGeneration
    root.api.fetchAgents(root.workspaceDirectory, function(ok, agents) {
      if (serial !== root.serviceGeneration) return
      if (ok) {
        root.agentList = agents
        root.agentsLoaded = true
      }
      logic.updateCatalogsLoaded()
    })
    root.api.fetchCommands(root.workspaceDirectory, function(ok, commands) {
      if (serial !== root.serviceGeneration) return
      if (ok) {
        root.openCodeCommands = commands
        root.commandsLoaded = true
      }
      logic.updateCatalogsLoaded()
    })
    root.api.fetchSkills(root.workspaceDirectory, function(ok, skills) {
      if (serial !== root.serviceGeneration) return
      if (ok) {
        root.skillList = skills
        root.skillsLoaded = true
      }
      logic.updateCatalogsLoaded()
    })
  }

  function ensureSession(callback) {
    const problem = root.modelsController.routeProblem(!root.sessionId)
    if (problem || root.modelsController.chatOnly) {
      callback(false, problem || "Commands and skills need a managed provider. Start a new chat to choose one.")
      return
    }
    if (root.sessionId !== "") {
      callback(true, "")
      return
    }
    if (root.busy) {
      callback(false, "Wait for the current chat to open.")
      return
    }
    const key = root.currentModelKey
    var spec = {
      model: root.currentModelRef(),
      location: root.workspaceDirectory
    }
    if (root.currentAgent !== "") spec.agent = root.currentAgent
    var serial = ++root.requestSerial
    root.api.createSession(spec, function(ok, id, error) {
      if (serial !== root.requestSerial) return
      if (ok && id !== "") {
        if (root.sessionId || root.workspaceDirectory !== spec.location || key !== root.currentModelKey
            || root.currentAgent !== (spec.agent || "") || root.modelsController.routeProblem(true)) {
          callback(false, "The chat destination changed. Check your selection and retry.")
          return
        }
        root.sessionId = id
        root.preferences.rememberSession(id)
        root.sessions.rememberSessionOwner(id)
        root.sessionModels[id] = key
        root.saveState()
      }
      callback(ok, error)
    })
  }

  function setAgent(agentId) {
    var value = String(agentId || "").trim()
    if (value === "") {
      root.errorText = "Usage: /agent <id>"
      return
    }
    if (root.modelsController.chatOnly && (root.sessionId || value !== "plan")) {
      root.errorText = "Chat-only connections use Plan. Choose a managed provider to switch agents."
      return
    }
    if (root.sessionId === "") {
      root.errorText = root.scope.selectAgent(value)
      if (root.errorText !== "") return
    }
    root.statusText = "Agent: " + value
    if (root.sessionId !== "" && root.serviceReady)
      root.api.switchAgent(root.sessionId, value, function(ok, error) {
        if (!ok) root.errorText = error
      })
  }

  function runOpenCodeCommand(name, args) {
    var commandName = String(name || "").trim()
    if (commandName === "") return
    logic.ensureSession(function(ok, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      root.statusText = "Running /" + commandName + "…"
      root.api.runSessionCommand(root.sessionId, commandName, args || "", function(sent, commandError) {
        if (!sent) {
          root.errorText = commandError
          return
        }
        root.busy = true
        root.notifyOnFinish = true
        root.activity.pollTimer.start()
      })
    })
  }

  function activateSkill(skillId) {
    var id = String(skillId || "").trim()
    if (id === "") return
    logic.ensureSession(function(ok, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      root.api.activateSkill(root.sessionId, id, function(activated, skillError) {
        if (!activated) {
          root.errorText = skillError
          return
        }
        root.busy = true
        root.notifyOnFinish = true
        root.activity.pollTimer.start()
      })
    })
  }

  function setPreset(name) {
    var value = String(name || "system").toLowerCase()
    if (["system", "code", "diagnose", "research"].indexOf(value) < 0) {
      root.errorText = "Unknown preset: " + value
      return
    }
    root.currentPreset = value
    root.saveState()
    root.catalogsLoaded = false
    logic.refreshCatalogs()
    root.statusText = "Preset: " + value + " · " + root.workspaceDirectory
  }

  function setWorkspace(path) {
    var value = root.paths.workspace(path)

    root.workspaceDirectory = value
    root.errorText = ""
    root.saveState()
    root.catalogsLoaded = false
    logic.refreshCatalogs()
    root.statusText = "Workspace: " + value
  }

  // ---------------------------------------------------------------- github
  // Presentation glue only: the daemon runs gh/git; this panel shows results.

  function loadGithubRepos(announce) {
    if (!root.client.hasCapability("github")) {
      if (announce) root.errorText = "GitHub needs the gh CLI on this machine (gh auth login)"
      return
    }
    root.client.githubRepos(200, function(ok, status, data, error) {
      if (!ok) {
        if (announce) root.errorText = "GitHub: " + (error || status)
        return
      }
      root.githubRepos = data && data.repos instanceof Array ? data.repos : []
      if (announce) root.statusText = root.githubRepos.length + " GitHub repos · palette: \"repo\""
    })
  }

  function openGithubRepo(name) {
    var repo = String(name || "").trim()
      .replace(/^https?:\/\/github\.com\//, "").replace(/\.git$/, "").replace(/\/$/, "")
    if (repo === "") {
      logic.loadGithubRepos(true)
      return
    }
    root.statusText = "Cloning " + repo + "…"
    root.client.githubClone(repo, function(ok, status, data, error) {
      if (!ok || !data || !data.path) {
        root.errorText = "GitHub: " + (error || status)
        return
      }
      logic.setWorkspace(data.path)
      logic.setPreset("code")
      root.statusText = repo + " · " + data.path
    })
  }

  function publishGithub(message, draft) {
    var text = String(message || "").trim()
    root.statusText = "Publishing " + root.workspaceDirectory + "…"
    root.client.githubPublish({
      workspace: root.workspaceDirectory,
      message: text,
      draft: !!draft,
      open_pr: true
    }, function(ok, status, data, error) {
      if (!ok || !data) {
        root.errorText = "Publish: " + (error || status)
        return
      }
      root.statusText = data.branch + (data.pr_url ? " · " + data.pr_url : " pushed")
      root.notify("Published " + data.branch + (data.pr_url ? " → " + data.pr_url : ""))
      if (data.pr_url) Qt.openUrlExternally(data.pr_url)
    })
  }
}
