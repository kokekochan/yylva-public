# Choose a chat connection

Click **ᛉ** beside **yylva_** or press **Ctrl+N** for a fresh chat. At
Home, Yylva asks “What repo are we working in today?” Choose a recent
project, enter a path, or stay in a local read-only Plan. In a project
Yylva asks what should change. Opening a chat or picking a project
doesn't send a prompt. Starting a new chat leaves previous work running.

## Plan together

Choose **Plan together** in a local project or open the run setup with
**Ctrl+Shift+O**. Give the run a goal. The optional interview asks about
scope, users, constraints, tests, open decisions and responsibilities.
Press Enter to advance. Skip a question, finish early, review the answers
or clear them. The answers stay in the local draft until you start the
run. A change of project resets the interview.

For example, “Migrate the search API” might need answers to three
questions before work starts.

- Which clients still need the old response format?
- Who owns the client changes, and what can proceed in parallel?
- Which compatibility test must pass before switching traffic?

A fresh default local chat gets guidance to ask follow-up questions
when planning, use earlier answers and respect a request to proceed
with assumptions. Direct questions should still get direct answers.
Model behavior varies. A plan or a suggested action grants no permission
to execute or apply code. The run controls still govern those decisions.

## Select the destination

The first-run invitation is optional. Reopen **Chat setup** from
**Ctrl+Shift+P** or enter `/setup` in desktop chat. Use **This device**.
The [terminal](terminal.md) reads the same saved default for new local
conversations. Its `/setup` command points back to the desktop editor.

| Choice | What to provide | What receives the chat |
| --- | --- | --- |
| Managed | Choose a configured provider and model | The local OpenCode or native backend |
| Hermes, OpenClaw or Dot | An existing OpenAI-compatible API base and exact model ID | The gateway you specify |
| OpenAI-compatible | An API base such as `https://provider.example/v1` and model ID | The base plus `/chat/completions` |
| Anthropic | A Messages API base and model ID | The base plus `/messages` |

Choose **Managed** to keep an existing subscription connection. The
agent presets use **Gateway or API key**. They require a compatible
listener that you already operate or trust. Yylva does not launch those
agents or import their logins. A gateway handles chat only. Team runs,
automation and Codex goals keep their configured backend. A gateway
receives no local tools from Yylva, but a service may have its own tools,
retention policy and charges.

Use an HTTPS API base with a key. Numeric loopback also allows HTTP
and a keyless listener, for example `http://127.0.0.1:8080/v1` or
`http://[::1]:8080/v1`. Check the host, port and path. Omit credentials,
query parameters, fragments and the final method path. No inference
request is needed to save the settings.

Check the **provider** as well as the **model**. The same Claude model
can be available directly through Anthropic and through Amazon Bedrock
in different regions. The picker distinguishes those routes, including
in the orchestration roles. The labels come from the service catalog.
Check the provider account to confirm billing.

## Share project instructions

1. Select the destination first. Give the exact local project directory.
2. Choose **Preview AGENTS.md**. Read the text and remove private details
   in the source file first. The preview is local.
3. Check **Share this AGENTS.md with this connection** and choose **Save**.
   Start a new chat in that project.

One local profile can hold one project approval. Yylva reads that
directory's regular `AGENTS.md` up to 32 KiB. It skips unrelated projects.
Home, symlinks, hidden paths and sensitive directories cannot grant
approval. After an edit or a route change, preview and approve the new
combination before sharing it. Nothing grants access to the rest of the
repository. A managed agent can still read files under its own policy.

Yylva checks the reviewed contents before forwarding them. Native and
gateway calls use transient instructions. OpenCode gets a preface on
the first message and may keep it in conversation history. A shared
managed conversation stays pinned to its route. Start a new chat for
another provider. Neither clearing the settings nor changing the file
can recall anything a service has already received.

## Replace or forget a connection

The key travels to the local helper over standard input. The private
`chat-profile.secrets.json` file uses owner-only permissions (0600)
inside a private directory (0700). It is **plaintext on disk**. Protect
the local account and its backups. The key stays out of UI preferences,
command arguments, catalogs and run records.

A replacement key can keep the same connection. Changing destinations
does not transfer the old key or transcript. **Forget** removes the
saved connection, key and sharing approval. Old gateway history can
remain on disk. A conversation that has lost its destination cannot
silently resume through another provider. Select a model in a new chat.

For local diagnostics, `yylva chat-profile show` omits the key, though
the output can include a private project path or host. Keep it private.
The CLI's `preview` and `save` actions accept JSON on stdin. The desktop
is the easiest way to review the destination before saving it.

[Usage advice](usage-advisor.md) · [Trust boundaries](security/threat-model.md)
