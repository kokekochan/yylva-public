use super::*;
use yylva_core::{ModelRef, PermissionDecision as Decision};

impl Chat {
    pub fn key(&mut self, key: KeyEvent) -> Next {
        match self.handle(key) {
            Ok(next) => next,
            Err(error) => {
                self.notice = safe_error(&error);
                Next::Stay
            }
        }
    }

    pub fn paste(&mut self, text: String) {
        if let Some(pending) = &mut self.pending {
            if !pending.type_ahead(&text) {
                self.notice = "Wait for the pending request before pasting.".into();
            }
        } else if let Some(menu) = self.menu.as_mut() {
            menu.insert(&text);
        } else if self.info.is_none() {
            self.notice = self
                .editor
                .paste(Paste::Text(text))
                .unwrap_or_else(|error| error);
        }
    }

    fn handle(&mut self, key: KeyEvent) -> Result<Next, String> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if key.code == KeyCode::Esc || ctrl && key.code == KeyCode::Char('u') {
            self.delete = None;
        }
        if ctrl && key.code == KeyCode::Char('c') {
            if self.editor.empty() || self.pending.is_some() {
                return Ok(Next::Quit);
            }
            self.clear_input();
            return Ok(Next::Stay);
        }
        if let Some(menu) = self.menu.as_mut() {
            if key.code == KeyCode::Esc {
                self.menu = None;
                self.notice.clear();
            } else if let Some(selection) = menu.key(key) {
                self.menu = None;
                self.pick(selection)?;
            }
            return Ok(Next::Stay);
        }
        match key.code {
            KeyCode::PageUp if self.info.is_some() => self.scroll = self.scroll.saturating_sub(8),
            KeyCode::PageDown if self.info.is_some() => self.scroll = self.scroll.saturating_add(8),
            KeyCode::PageUp => self.scroll = self.scroll.saturating_add(8),
            KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(8),
            KeyCode::Esc if self.info.is_some() => {
                self.info = None;
                self.scroll = 0;
            }
            KeyCode::Char(c)
                if self.pending.is_some()
                    && !ctrl
                    && !key.modifiers.contains(KeyModifiers::ALT)
                    && !c.is_control() =>
            {
                if let Some(pending) = &mut self.pending {
                    pending.type_ahead(c.encode_utf8(&mut [0; 4]));
                }
            }
            _ if self.pending.is_some() => return Ok(Next::Stay),
            KeyCode::Backspace
                if key.modifiers.contains(KeyModifiers::ALT) && !self.editor.images.is_empty() =>
            {
                self.editor.images.pop();
                self.notice.clear();
            }
            _ if ctrl => match key.code {
                KeyCode::Char('v') => self.start(Work::Clipboard(false))?,
                KeyCode::Char('k') => self.start(Work::Choices(Catalog::Models, String::new()))?,
                KeyCode::Char('p') => self.menu = Some(Menu::commands("")),
                KeyCode::Char('o') => self.start(Work::Sessions(String::new()))?,
                KeyCode::Char('n') => self.new_local(self.target.workspace.clone())?,
                KeyCode::Char('u') => self.clear_input(),
                KeyCode::Char('r') if self.failed.is_some() => self.retry()?,
                KeyCode::Char('r') => self.menu = Some(Menu::history(&self.history)),
                KeyCode::Char('l') => self.clear_view(),
                KeyCode::Char('j') | KeyCode::Enter => {
                    self.editor.input(KeyEvent::from(KeyCode::Enter))?
                }
                _ => self.editor.input(key)?,
            },
            KeyCode::F(1) => self.menu = Some(Menu::commands("")),
            KeyCode::F(n @ 2..=7) => return Ok(Next::Dashboard(usize::from(n) - 2)),
            KeyCode::Esc => {
                self.notice.clear();
                self.scroll = 0;
                if self.editor.text().starts_with('/') {
                    self.editor.replace("");
                }
            }
            KeyCode::Tab if self.editor.text().starts_with('/') => {
                let text = self.editor.text();
                let query = &text[1..];
                let names = commands::completions(query);
                if names.len() == 1 {
                    self.editor.replace(&format!("/{} ", names[0]));
                } else {
                    self.menu = Some(Menu::commands(query));
                }
            }
            KeyCode::Enter if key.modifiers.is_empty() => return self.submit(),
            _ => {
                self.info = None;
                self.notice.clear();
                self.editor.input(key)?;
            }
        }
        Ok(Next::Stay)
    }

    fn clear_input(&mut self) {
        self.editor = Editor::default();
        self.notice.clear();
        self.menu = None;
        self.info = None;
        self.failed = None;
    }

    fn clear_view(&mut self) {
        self.messages.clear();
        self.last_input = None;
        self.hidden = true;
        self.next_poll = None;
        self.fetch = None;
        self.info = None;
        self.notice = "View cleared · /refresh restores the session".into();
    }

    pub(super) fn new_local(&mut self, directory: String) -> Result<(), String> {
        let path = if self.is_local() {
            PathBuf::from(directory)
        } else {
            dirs::home_dir().ok_or("Choose /workspace PATH.")?
        };
        let mut target = Target::project(&path, (self.load_route)());
        if self.is_local()
            && target.route == Route::Ordinary
            && self.target.route == Route::Ordinary
        {
            target.model = self.target.model.clone();
            target.images = self.target.images;
            target.variants.clone_from(&self.target.variants);
        }
        self.switch(target)
    }

    fn submit(&mut self) -> Result<Next, String> {
        let text = self.editor.text();
        if let Some(slash) = text.trim().strip_prefix('/') {
            if slash.contains(['\r', '\n']) {
                return Err(
                    "Commands are one line. Clear with Ctrl+U or start a prompt with text.".into(),
                );
            }
            let (name, args) = slash.split_once(char::is_whitespace).unwrap_or((slash, ""));
            self.editor.replace("");
            let result = self.command(&name.to_ascii_lowercase(), args.trim());
            if result.is_err() {
                self.editor.replace(&text);
            }
            return result;
        }
        if self.editor.empty() {
            return Ok(Next::Stay);
        }
        self.delete = None;
        let turn = Turn::new(&self.target, &self.editor)?;
        if let Some(Work::Prompt(previous)) = &self.failed
            && previous.prompt.text == turn.prompt.text
            && previous.prompt.files == turn.prompt.files
        {
            return Err("Prompt unconfirmed. Ctrl+R retries with the original ID.".into());
        }
        self.start(Work::Prompt(Box::new(turn)))?;
        Ok(Next::Stay)
    }

    fn retry(&mut self) -> Result<(), String> {
        let previous = self
            .failed
            .clone()
            .ok_or("No unconfirmed action in this session.")?;
        if let Work::Prompt(old) = &previous
            && !old.background
        {
            let current = Turn::new(&self.target, &self.editor)?;
            if !old.same_draft(current) {
                return Err("Draft or destination changed. Inspect the session first.".into());
            }
        } else if !self.editor.empty() {
            return Err("A draft is open. Check the previous action before retrying.".into());
        }
        self.start(previous)
    }

    fn action(&mut self, kind: SessionAction) -> Result<(), String> {
        if let Some(Work::Action(old, _)) = &self.failed
            && old.kind == kind
            && !kind.is_read()
        {
            return Err("Action unconfirmed. Ctrl+R retries with the original ID.".into());
        }
        let action = Action::new(&self.target, kind)?;
        self.start(Work::Action(Box::new(action), None))
    }

    fn set_agent(&mut self, agent: String) -> Result<(), String> {
        if self.target.route.gateway() {
            return Err("Chat-only connection. Choose a regular model to use an agent.".into());
        }
        if self.target.id.is_some() {
            return self.action(SessionAction::Agent { agent });
        }
        if self.target.home && agent != "plan" {
            return Err("Home is read-only. Use /workspace PATH before switching agents.".into());
        }
        if !(SessionAction::Agent {
            agent: agent.clone(),
        })
        .valid()
        {
            return Err("Invalid agent name.".into());
        }
        self.target.agent = Some(agent);
        Ok(())
    }

    pub(super) fn set_modalities(&mut self, choice: Option<&Choice>) {
        if let Some(choice) = choice {
            self.target.images = choice.images;
            self.target.variants.clone_from(&choice.variants);
        }
    }

    fn model(&mut self, model: ModelRef, choice: Option<Box<Choice>>) -> Result<(), String> {
        if route::gateway_provider(&model.provider_id) {
            if self.target.id.is_some() || !self.is_local() {
                return Err("Use /new to open a local chat connection.".into());
            }
            let route = (self.load_route)();
            if !route.gateway() || route.model().as_ref() != Some(&model) {
                return Err(route::CHANGED.into());
            }
            self.target.route = route;
            self.target.model = Some(model);
            self.target.images = Some(false);
            self.target.variants.clear();
            return Ok(());
        }
        if self.target.id.is_none() {
            self.target.route = Route::Ordinary;
            self.target.model = Some(model);
            self.set_modalities(choice.as_deref());
            return Ok(());
        }
        if self.target.plan() {
            return Err("Use /new before changing the model for a Plan.".into());
        }
        let change = Action::new(&self.target, SessionAction::Model { model })?;
        self.start(Work::Action(Box::new(change), choice))
    }

    fn effort(&mut self, value: &str) -> Result<(), String> {
        let mut model = self
            .target
            .model
            .clone()
            .ok_or("Pick a model first with /model.")?;
        if !self.target.variants.iter().any(|v| v == value) {
            return Err("Choose a supported effort with /effort.".into());
        }
        model.variant = Some(value.into());
        self.model(model, None)
    }

    pub(super) fn pick(&mut self, pick: Pick) -> Result<(), String> {
        match pick {
            Pick::Command(text) => {
                if !self.editor.field.is_empty() && !self.editor.text().starts_with('/') {
                    return Err("Your draft is still here. Use Ctrl+U to clear it first.".into());
                }
                self.editor.replace(&format!("{text} "));
            }
            Pick::History(text) => {
                if !self.editor.empty() {
                    return Err("Clear the current draft before recalling a prompt.".into());
                }
                self.editor.replace(&text);
            }
            Pick::Session(session) => self.view_session(session)?,
            Pick::Effort(value) => self.effort(&value)?,
            Pick::Choice(kind, choice) => match kind {
                Catalog::Models => self.model(
                    choice.model.clone().ok_or("Missing model reference.")?,
                    Some(Box::new(choice)),
                )?,
                Catalog::Agents => self.set_agent(choice.id)?,
                Catalog::Skills => self.action(SessionAction::Skill { id: choice.id })?,
                Catalog::Commands => {
                    if !self.editor.field.is_empty() {
                        return Err("Clear the current prompt first.".into());
                    }
                    self.editor.replace(&format!("/command {} ", choice.id));
                }
            },
        }
        Ok(())
    }

    fn command(&mut self, name: &str, args: &str) -> Result<Next, String> {
        use SessionAction as A;
        use inspect::View;
        self.notice.clear();
        self.info = None;
        let id = commands::resolve(name);
        if id != "chats.delete" {
            self.delete = None;
        }
        match id {
            "quit" | "exit" => return Ok(Next::Quit),
            "" | "help" => self.menu = Some(Menu::commands(args)),
            "connect" => return Ok(Next::Reconnect),
            "refresh" => self.refresh(),
            "setup" | "chat.setup" => {
                self.info = Some(format!(
                    "Set up chat\n\nOpen Yylva on the desktop and choose New → Set up chat.\n\
                     Save the connection there, then use /new here.\n\
                     Existing chats keep their connection. Never paste keys here.\n\n\
                     Current chat · {}",
                    self.target.model_label()
                ));
                self.scroll = 0;
            }
            "chat.new" => self.new_local(self.target.workspace.clone())?,
            "chat.stop" => self.action(A::Interrupt {})?,
            "chat.retry" => self.retry()?,
            "chat.clear" => self.clear_view(),
            "chat.compact" => self.action(A::Compact {})?,
            "chats.rename" => self.action(A::Rename { title: args.into() })?,
            "view.export" => {
                let text = export::markdown(&self.messages)?;
                self.notice = export::save(&yylva_core::state_dir(), "md", text.as_bytes())?;
            }
            "session.export.json" => self.action(A::Export {})?,
            "chats.fork" | "chats.delete" if !self.editor.empty() => {
                return Err("Send or detach the draft images first.".into());
            }
            "chats.fork" => self.action(A::Fork {})?,
            "chats.delete" => {
                if !args.is_empty() {
                    self.delete = None;
                    return Err("/delete only applies to the open chat. Omit arguments.".into());
                }
                let session = self.target.id.as_deref().ok_or("Open a session first.")?;
                if self.delete.take().is_some_and(|(id, time)| {
                    id == session && time.elapsed() <= Duration::from_secs(10)
                }) {
                    self.action(A::Delete {})?;
                } else {
                    self.delete = Some((session.to_owned(), Instant::now()));
                    self.notice =
                        "Run /delete again within 10s to delete this chat. Esc cancels.".into();
                }
            }
            "session.archive" => self.action(A::Archive { archived: true })?,
            "job.list" => self.start(Work::Jobs(args.into()))?,
            "job.background" | "job.watch" => {
                if !self.editor.images.is_empty() {
                    return Err(
                        "Send or detach the images before starting a background prompt.".into(),
                    );
                }
                if let Some(Work::Prompt(old)) = &self.failed
                    && old.background
                    && old.prompt.text == args
                {
                    return Err("Unconfirmed background job. Clear this line with Esc and retry with Ctrl+R.".into());
                }
                let name = if id == "job.watch" {
                    "Watch"
                } else {
                    "Background"
                };
                let turn = Turn::background(&self.target, args, name)?;
                self.start(Work::Prompt(Box::new(turn)))?;
            }
            "chats.search" | "chats.find" => self.start(Work::Sessions(args.into()))?,
            "view.history" => self.menu = Some(Menu::history(&self.history)),
            "preset.workspace" => {
                let base = if self.is_local() {
                    self.workspace()
                } else {
                    ""
                };
                let path = session::workspace(args, base)?;
                self.switch(Target::project(&path, (self.load_route)()))?;
            }
            "agent.set" if !args.is_empty() => self.set_agent(args.into())?,
            "agent.set" => self.start(Work::Choices(Catalog::Agents, String::new()))?,
            "models.pick" => self.start(Work::Choices(Catalog::Models, args.into()))?,
            "effort" if !args.is_empty() => self.effort(args)?,
            "effort" if self.target.variants.is_empty() => {
                return Err("This model has no advertised effort choices.".into());
            }
            "effort" => self.menu = Some(Menu::efforts(&self.target.variants)),
            "skill.activate" => self.start(Work::Choices(Catalog::Skills, args.into()))?,
            "view.palette" => self.start(Work::Choices(Catalog::Commands, args.into()))?,
            "command" => {
                let (name, text) = args.split_once(' ').unwrap_or((args, ""));
                self.action(A::Command {
                    name: name.into(),
                    text: text.into(),
                })?;
            }
            "clipboard.insert" => self.start(Work::Clipboard(false))?,
            "clipboard.image" => self.start(Work::Clipboard(true))?,
            "attachment.add" => {
                let path = PathBuf::from(args);
                if !path.is_absolute() {
                    return Err("Use /attach followed by an absolute image path.".into());
                }
                self.start(Work::Image(path))?;
            }
            "attachment.clear" => {
                self.editor.detach(args)?;
            }
            "mcp.list" => self.start(Work::Inspect(View::Mcp))?,
            "plugin.list" => self.start(Work::Inspect(View::Plugins))?,
            "integration.list" => self.start(Work::Inspect(View::Integrations))?,
            "config.show" => self.start(Work::Inspect(View::Config))?,
            "service.show" => self.start(Work::Inspect(View::Service))?,
            "vcs.status" => self.start(Work::Inspect(View::Vcs))?,
            "worktree.list" => self.start(Work::Inspect(View::Worktrees))?,
            "session.diff" => self.action(A::Diff {})?,
            "stats.show" => self.action(A::ContextUsage {})?,
            "preset.safety" => self.action(A::Permissions {})?,
            "permission.allow" | "permission.deny" => {
                if args.is_empty() {
                    return Err("Specify a permission ID from /safety.".into());
                }
                let decision = if id == "permission.allow" {
                    Decision::Once
                } else {
                    Decision::Reject
                };
                self.action(A::Reply {
                    permission_id: args.into(),
                    decision,
                })?;
            }
            "form.answer" if args.is_empty() => self.action(A::Forms {})?,
            "form.answer" => {
                let usage = "Use /answer ID followed by a JSON object.";
                let (form_id, payload) = args.split_once(' ').ok_or(usage)?;
                let answer = serde_json::from_str(payload).map_err(|_| usage)?;
                self.action(A::FormReply {
                    form_id: form_id.into(),
                    answer,
                })?;
            }
            "form.cancel" => self.action(A::FormCancel {
                form_id: args.into(),
                message: "Cancelled in Yylva".into(),
            })?,
            "manager.inbox" => return Ok(Next::Dashboard(1)),
            "manager.chat" => self.menu = None,
            "view.agents" if args.is_empty() => return Ok(Next::Dashboard(2)),
            "git.changes" | "git" if args.is_empty() => return Ok(Next::Dashboard(4)),
            "ratchet" if args.is_empty() => return Ok(Next::Dashboard(5)),
            "review" if args.is_empty() => return Ok(Next::Dashboard(0)),
            "review" if !args.contains(' ') && !args.starts_with('-') => {
                return Ok(Next::Review(args.into()));
            }
            "manager.runs" | "orchestrator.open" if args.is_empty() => {
                return Ok(Next::Dashboard(0));
            }
            "manager.runs" => return Ok(Next::Run(args.into())),
            "orchestrator.team" | "orchestrator.boost" | "orchestrator.plan"
            | "orchestrator.open" => {
                if !self.is_local() || self.target.home || self.target.workspace.is_empty() {
                    return Err("Choose a local project with /workspace PATH first.".into());
                }
                if args.is_empty() {
                    self.editor.replace(&format!("/{name} "));
                    return Ok(Next::Stay);
                }
                if !self.editor.images.is_empty() {
                    return Err("Team runs take text only. Send or detach the images first.".into());
                }
                let plan = id == "orchestrator.plan";
                let mut command = vec![
                    "run".into(),
                    if plan { "plan".into() } else { "start".into() },
                    "--workspace".into(),
                    self.workspace().into(),
                ];
                if !plan {
                    command.push("--interactive".into());
                    if id == "orchestrator.boost" {
                        command.extend(["--mode".into(), "boost".into()]);
                    }
                    if self.target.route == Route::Ordinary
                        && let Some(m) = &self.target.model
                        && !route::gateway_provider(&m.provider_id)
                    {
                        command.extend(["--model".into(), format!("{}/{}", m.provider_id, m.id)]);
                    }
                }
                command.extend(["--".into(), args.into()]);
                return Ok(Next::Cli(command));
            }
            "cli" => return Ok(Next::Cli(commands::cli_args(args)?)),
            _ if matches!(
                name,
                "doctor"
                    | "status"
                    | "run"
                    | "ratchet"
                    | "manager"
                    | "projects"
                    | "opencode"
                    | "git"
                    | "review"
                    | "usage"
                    | "attention"
                    | "automation"
                    | "diagnostics"
                    | "messages"
                    | "devices"
            ) =>
            {
                return Ok(Next::Cli(commands::cli_args(&format!("{name} {args}"))?));
            }
            _ if commands::desktop(name) => {
                return Err(format!(
                    "/{name} is available in the desktop. Use /help for terminal commands."
                ));
            }
            _ => {
                return Err("Unknown command. Use /help or /commands for OpenCode actions.".into());
            }
        }
        Ok(Next::Stay)
    }
}
