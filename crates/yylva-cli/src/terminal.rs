//! Launch the installed CLI's own TUI without an intervening shell.
use std::env;
use std::ffi::OsStr;
use std::io::{self, IsTerminal, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const FOOT_WINDOW: &str = "YYLVA_DEDICATED_FOOT";
// Foot's OSC 11 supports explicit opacity. This paints the emulator's padding,
// including the fractional cell at the bottom, without changing its config.
const FOOT_COLORS: &[u8] = b"\x1b]10;#ffffff\x1b\\\x1b]11;[100]#000000\x1b\\\x1b]12;#ffffff\x1b\\";

struct Terminal {
    desktop: &'static str,
    binary: &'static str,
    args: &'static [&'static str],
}

// omarchy-default-terminal writes one of these IDs to xdg-terminals.list.
// omarchy-launch-tui derives the class from the command basename, so use the
// selected emulator directly to distinguish this window from the GUI.
const TERMINALS: &[Terminal] = &[
    Terminal {
        desktop: "foot.desktop",
        binary: "foot",
        // The color section names changed in 1.26. Use the stable terminal
        // control sequences below once the dedicated window exists.
        args: &["--app-id=yylva-terminal"],
    },
    Terminal {
        desktop: "kitty.desktop",
        binary: "kitty",
        args: &[
            "--class",
            "yylva-terminal",
            "-o",
            "background=#000000",
            "-o",
            "foreground=#ffffff",
            "-o",
            "background_opacity=1.0",
        ],
    },
    Terminal {
        desktop: "com.mitchellh.ghostty.desktop",
        binary: "ghostty",
        // GTK requires a dotted application ID. -e starts a separate
        // instance and disables command shell expansion.
        args: &[
            "--class=org.omarchy.yylva-terminal",
            "--background=000000",
            "--foreground=ffffff",
            "--background-opacity=1",
            "-e",
        ],
    },
    Terminal {
        desktop: "Alacritty.desktop",
        binary: "alacritty",
        args: &[
            "--class",
            "yylva-terminal",
            "-o",
            "colors.primary.background='#000000'",
            "-o",
            "colors.primary.foreground='#ffffff'",
            "-o",
            "window.opacity=1.0",
            "-e",
        ],
    },
];

fn command(cli: &Path, path: &OsStr, preferences: &str) -> Result<Command, String> {
    let preferred = preferences
        .lines()
        .filter_map(|line| TERMINALS.iter().find(|t| t.desktop == line.trim()));
    for terminal in preferred.chain(TERMINALS) {
        let binary = env::split_paths(path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(terminal.binary))
            .find(|file| {
                file.metadata()
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            });
        if let Some(binary) = binary {
            let mut command = Command::new(binary);
            if terminal.binary == "foot" {
                command.env(FOOT_WINDOW, "1");
            } else {
                command.env_remove(FOOT_WINDOW);
            }
            command.args(terminal.args).arg(cli).arg("tui");
            return Ok(command);
        }
    }
    Err("no supported terminal found on PATH (foot, kitty, ghostty or alacritty)".into())
}

// tools/install-profile puts development state under a private runtime
// directory. Only the compositor socket still lives one directory above.
fn development_display(runtime: &Path, display: &Path) -> Option<PathBuf> {
    if runtime.is_absolute()
        && runtime.ends_with("yylva-dev")
        && display.file_name()? == display.as_os_str()
    {
        return Some(runtime.parent()?.join(display));
    }
    None
}

fn wayland_in_profile(command: &mut Command) {
    if env::var("YYLVA_PROFILE").as_deref() == Ok("development")
        && let Some(runtime) = env::var_os("XDG_RUNTIME_DIR")
        && let Some(display) = env::var_os("WAYLAND_DISPLAY")
        && let Some(socket) = development_display(Path::new(&runtime), Path::new(&display))
    {
        command.env("WAYLAND_DISPLAY", socket);
    }
}

pub(crate) fn tui(
    dashboard: bool,
    clipboard_image: bool,
    image_file: Option<&Path>,
) -> Result<(), String> {
    let executable = env::current_exe()
        .map_err(|error| error.to_string())?
        .with_file_name("yylva-tui");
    let mut command = Command::new(&executable);
    wayland_in_profile(&mut command);
    if clipboard_image {
        command.arg("--clipboard-image");
    } else if let Some(path) = image_file {
        command.arg("--image-file").arg(path);
    } else if env::var_os(FOOT_WINDOW).as_deref() == Some(OsStr::new("1"))
        && io::stdin().is_terminal()
        && io::stdout().is_terminal()
    {
        let mut output = io::stdout().lock();
        output
            .write_all(FOOT_COLORS)
            .and_then(|()| output.flush())
            .map_err(|e| e.to_string())?;
    }
    command.env_remove(FOOT_WINDOW);
    command.env(
        "YYLVA_ACCENT",
        format!("#{}", crate::icons::desktop_color()),
    );
    if dashboard {
        command.arg("--dashboard");
    }
    Err(format!("{}: {}", executable.display(), command.exec()))
}

pub(crate) fn launch() -> Result<(), String> {
    // Use the current libexec binary, preserving the wrapper's isolated
    // profile instead of resolving another installation or wrapping twice.
    let cli = env::current_exe().map_err(|error| error.to_string())?;
    let path = env::var_os("PATH").unwrap_or_default();
    let preferences = dirs::config_dir()
        .filter(|dir| dir.is_absolute())
        .and_then(|dir| std::fs::read_to_string(dir.join("xdg-terminals.list")).ok())
        .unwrap_or_default();
    let mut terminal = command(&cli, &path, &preferences)?;
    // A shell widget may have inherited the compositor's working directory.
    // A terminal opened from the bar should always start in local Plan.
    if let Some(home) = dirs::home_dir().filter(|dir| dir.is_absolute()) {
        terminal.current_dir(home);
    }
    wayland_in_profile(&mut terminal);
    Err(terminal.exec().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn stub(dir: &Path, name: &str) {
        let path = dir.join(name);
        fs::write(&path, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn terminal_dev_profile_resolves_only_relative_display_names() {
        let runtime = Path::new("/run/example/yylva-dev");
        assert_eq!(
            development_display(runtime, Path::new("wayland-1")),
            Some(PathBuf::from("/run/example/wayland-1"))
        );
        assert_eq!(
            development_display(Path::new("/run/example"), Path::new("wayland-1")),
            None
        );
        for name in ["/other/display", "../display", "dir/display", ""] {
            assert_eq!(development_display(runtime, Path::new(name)), None);
        }
    }

    #[test]
    fn terminal_desktop_ids_select_the_correct_class_and_literal_command() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("space; $(false)/yylva");
        for terminal in TERMINALS {
            stub(dir.path(), terminal.binary);
        }
        for (desktop, binary, class) in [
            ("foot.desktop", "foot", "--app-id=yylva-terminal"),
            ("kitty.desktop", "kitty", "yylva-terminal"),
            ("Alacritty.desktop", "alacritty", "yylva-terminal"),
            (
                "com.mitchellh.ghostty.desktop",
                "ghostty",
                "--class=org.omarchy.yylva-terminal",
            ),
        ] {
            let list = format!("# preference order\n\nunknown.desktop\n{desktop}\n");
            let mut cmd = command(&cli, dir.path().as_os_str(), &list).unwrap();
            assert_eq!(cmd.get_program(), dir.path().join(binary));
            assert_eq!(
                cmd.get_envs().find(|(k, _)| *k == FOOT_WINDOW).unwrap().1,
                (binary == "foot").then_some(OsStr::new("1"))
            );
            let out = cmd.env_clear().output().unwrap();
            assert!(out.status.success());
            let text = String::from_utf8(out.stdout).unwrap();
            let args = text.lines().collect::<Vec<_>>();
            assert!(args.contains(&class));
            assert!(args.ends_with(&[cli.to_str().unwrap(), "tui"]));
        }
    }

    #[test]
    fn terminal_selection_skips_missing_non_executable_and_untrusted_entries() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("yylva");
        let path = env::join_paths([Path::new("."), dir.path()]).unwrap();
        let preferences = "kitty.desktop\nfoot.desktop\ncustom --option\n";
        fs::write(dir.path().join("kitty"), "").unwrap();
        fs::create_dir(dir.path().join("foot")).unwrap();
        stub(dir.path(), "custom");
        assert!(
            command(&cli, &path, preferences)
                .unwrap_err()
                .contains("no supported terminal")
        );
        stub(dir.path(), "alacritty");
        let cmd = command(&cli, &path, preferences).unwrap();
        assert_eq!(cmd.get_program(), dir.path().join("alacritty"));
    }
}
