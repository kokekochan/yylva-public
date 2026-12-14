//! An interactive prompt over the same authenticated daemon and CLI.
mod chat;
mod clipboard;
mod dashboard;
mod forest;
mod git;
mod ratchet;
mod review;
mod screen;

use chat::{Chat, Next};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use dashboard::{Dashboard, Exit};
use screen::Screen;
use std::{
    io::{self, IsTerminal},
    process::ExitCode,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use yylva_client::Client;
use yylva_core::AttentionStatus;

fn discover() -> Result<Arc<Client>, String> {
    Client::discover(Duration::from_secs(8)).map(Arc::new)
}

struct Inbox {
    next: Instant,
    pending: Option<mpsc::Receiver<Option<usize>>>,
}

impl Inbox {
    fn new() -> Self {
        Self {
            next: Instant::now(),
            pending: None,
        }
    }

    fn update(&mut self, chat: &mut Chat, now: Instant) -> bool {
        if let Some(rx) = &self.pending {
            if let Ok(value) = rx.try_recv() {
                self.pending = None;
                if let Some(count) = value {
                    let changed = count != chat.waiting;
                    chat.waiting = count;
                    return changed;
                }
            }
        } else if self.next <= now
            && let Some(client) = chat.client.clone()
        {
            let (tx, rx) = mpsc::sync_channel(1);
            self.pending = Some(rx);
            self.next = now + Duration::from_secs(5);
            std::thread::spawn(move || {
                let count = client.manager_inbox().ok().and_then(|value| {
                    Some(
                        value["items"]
                            .as_array()?
                            .iter()
                            .filter(|row| {
                                serde_json::from_value::<AttentionStatus>(row["status"].clone())
                                    .ok()
                                    == Some(AttentionStatus::Open)
                            })
                            .count(),
                    )
                });
                let _ = tx.send(count);
            });
        }
        false
    }
}

fn run(dashboard: bool) -> io::Result<()> {
    let mut view = Screen::begin()?;
    let mut chat = Chat::new(discover().ok());
    let mut inbox = Inbox::new();
    let mut board = Dashboard::default();
    let mut open = false;
    let mut focused = true;
    let mut too_small = false;
    let mut dirty = true;
    if dashboard && let Some(client) = chat.client.as_deref() {
        board.open(client, 0, chat.workspace());
        open = true;
    }
    let start = Instant::now();
    let mut next_refresh = start + Duration::from_secs(5);
    let mut next_frame = start;
    loop {
        let now = Instant::now();
        let animate =
            focused && !open && chat.animated && (chat.forest_visible() || chat.is_pending());
        if open {
            if now >= next_refresh
                && let Some(client) = chat.client.as_deref()
            {
                board.refresh(client);
                next_refresh = now + Duration::from_secs(5);
                dirty = true;
            }
            chat.waiting = board.waiting();
        } else {
            dirty |= chat.tick(now);
            dirty |= inbox.update(&mut chat, now);
        }
        if dirty || (animate && now >= next_frame) {
            view.set_waiting(chat.waiting)?;
            view.terminal.draw(|frame| {
                too_small = screen::too_small(frame.area());
                if open && !too_small {
                    board.draw(frame);
                } else {
                    chat.draw(frame, start.elapsed());
                }
                screen::monochrome(frame.buffer_mut());
            })?;
            next_frame = now + Duration::from_millis(110);
            dirty = false;
        }
        let interval = if animate {
            next_frame.saturating_duration_since(Instant::now())
        } else if chat.is_pending() {
            Duration::from_millis(75)
        } else {
            Duration::from_millis(300)
        };
        if !event::poll(interval)? {
            continue;
        }
        dirty = true;
        let next = match event::read()? {
            // A resize must never leave a hidden approval or Send button
            // active. Keep focus, resize and emergency quit working.
            Event::Key(key) if too_small => {
                if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                    break;
                }
                Next::Stay
            }
            Event::Paste(_) if too_small => Next::Stay,
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if open && let Some(client) = chat.client.as_deref() {
                    if key.code == KeyCode::Char('c')
                        && key.modifiers.contains(KeyModifiers::CONTROL)
                    {
                        break;
                    }
                    match board.key(key, client) {
                        Exit::Stay => {}
                        Exit::Chat => {
                            open = false;
                            chat.refresh();
                        }
                        Exit::Quit => break,
                        Exit::Session(session) => {
                            open = false;
                            if let Err(error) = chat.view_session(*session) {
                                chat.notice = error;
                            }
                        }
                    }
                    Next::Stay
                } else {
                    chat.key(key)
                }
            }
            Event::Paste(text) => {
                if open {
                    board.paste(&text);
                } else {
                    chat.paste(text);
                }
                Next::Stay
            }
            Event::FocusLost => {
                focused = false;
                Next::Stay
            }
            Event::FocusGained => {
                focused = true;
                Next::Stay
            }
            _ => Next::Stay,
        };
        match next {
            Next::Stay => {}
            Next::Quit => break,
            Next::Reconnect => {
                match discover().and_then(|client| {
                    client.health()?;
                    Ok(client)
                }) {
                    Ok(client) => {
                        chat.client = Some(client);
                        chat.notice = "Reconnected".into();
                        inbox = Inbox::new();
                        chat.refresh();
                    }
                    Err(_) => {
                        chat.notice =
                            "Cannot reach the matched Yylva daemon. Check yylva status.".into()
                    }
                }
            }
            Next::Cli(args) => {
                if !chat.is_local() {
                    chat.notice =
                        "The CLI is local. Open /new before running a CLI command.".into();
                    continue;
                }
                chat.notice = view.run_cli(&args, chat.workspace())?;
                chat.refresh();
                inbox = Inbox::new();
            }
            Next::Dashboard(_) | Next::Run(_) | Next::Review(_) => {
                let Some(client) = chat.client.as_deref() else {
                    chat.notice = "Daemon offline. Use /connect to retry.".into();
                    continue;
                };
                if !chat.is_local() {
                    chat.notice =
                        "The dashboard is local. Open /new to return to this device.".into();
                    continue;
                }
                match next {
                    Next::Dashboard(tab) => board.open(client, tab, chat.workspace()),
                    Next::Run(id) => board.open_run(client, &id),
                    Next::Review(id) => board.review(client, &id),
                    _ => unreachable!(),
                }
                open = true;
                next_refresh = Instant::now() + Duration::from_secs(5);
            }
        }
    }
    Ok(())
}

fn image_result(path: Option<&std::path::Path>) -> ExitCode {
    use std::io::Write;
    if io::stdout().is_terminal() {
        eprintln!("yylva-tui: image output requires a pipe.");
        return ExitCode::FAILURE;
    }
    match clipboard::desktop_image(path) {
        Ok(value) => {
            if writeln!(io::stdout().lock(), "{value}").is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(message) => {
            eprintln!("yylva-tui: {message}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [flag] if flag == "--clipboard-image" => return image_result(None),
        [flag, path] if flag == "--image-file" && !path.is_empty() => {
            return image_result(Some(std::path::Path::new(path)));
        }
        _ => {}
    }
    let mut dashboard = false;
    for argument in args {
        if argument == "--help" || argument == "-h" {
            println!(
                "yylva-tui [--dashboard] — chat with Yylva in this terminal\n\nBare yylva or yylva tui opens chat. F1 searches commands. Ctrl+V pastes an image or text.\nUse --dashboard for runs, inbox, usage, sessions, Git and Ratchet. Ctrl+C exits."
            );
            return ExitCode::SUCCESS;
        }
        if argument == "--version" || argument == "-V" {
            println!("yylva-tui {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        if argument == "--dashboard" {
            dashboard = true;
        } else {
            eprintln!("yylva-tui: unknown option. Use --help.");
            return ExitCode::FAILURE;
        }
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        eprintln!("yylva-tui: interactive input and output require a terminal.");
        return ExitCode::FAILURE;
    }
    if let Err(error) = run(dashboard) {
        eprintln!("yylva-tui: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
