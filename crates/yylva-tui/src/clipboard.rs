//! Explicit paste and file selection only. Clipboard data stays in memory.
use base64::{Engine, engine::general_purpose::STANDARD};
use rustix::fs::{Mode, OFlags, fcntl_setfl, open};
use rustix::process::{Pid, Signal, kill_process_group};
use serde_json::{Value, json};
use std::env;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

// Axum's 2 MiB JSON limit includes base64 expansion, prompt text and envelope.
pub(crate) const MAX_BYTES: usize = 1024 * 1024;
const MAX_TEXT: usize = 64 * 1024;
const IMAGES: [(&str, &str); 3] = [
    ("image/png", "png"),
    ("image/jpeg", "jpg"),
    ("image/webp", "webp"),
];

pub(crate) enum Paste {
    Image(Image),
    Text(String),
}

pub(crate) struct Image {
    pub name: String,
    pub mime: String,
    pub bytes: usize,
    pub file: Value,
}

// Private Qt subprocess contract. A forced image paste must never fetch
// clipboard text, even when it is the only type on offer.
pub(crate) fn desktop_image(path: Option<&Path>) -> Result<Value, String> {
    let image = match path {
        Some(path) => read_path(path, true)?,
        None => match paste(true)? {
            Paste::Image(image) => image,
            Paste::Text(_) => return Err("No clipboard image".into()),
        },
    };
    Ok(json!({"file":image.file,"mime":image.mime,"bytes":image.bytes}))
}

pub(crate) fn paste(image_only: bool) -> Result<Paste, String> {
    let wayland = env::var_os("WAYLAND_DISPLAY").is_some()
        || env::var_os("WAYLAND_SOCKET").is_some()
        || env::var_os("XDG_SESSION_TYPE").is_some_and(|session| session == "wayland");
    if !wayland && env::var_os("DISPLAY").is_none() {
        return Err("No desktop clipboard available. Use terminal paste or attach a file.".into());
    }
    read_clipboard(
        |target| command(wayland, target),
        Duration::from_secs(2),
        image_only,
    )
}

fn command(wayland: bool, target: Option<&str>) -> Command {
    let mut cmd = if wayland {
        let mut cmd = Command::new("wl-paste");
        match target {
            None => cmd.arg("--list-types"),
            Some(mime) => cmd.args(["--no-newline", "--type", mime]),
        };
        cmd
    } else {
        let mut cmd = Command::new("xclip");
        cmd.args([
            "-selection",
            "clipboard",
            "-out",
            "-target",
            target.unwrap_or("TARGETS"),
        ]);
        cmd
    };
    cmd.env_clear();
    for key in [
        "PATH",
        "HOME",
        "XDG_RUNTIME_DIR",
        "WAYLAND_DISPLAY",
        "WAYLAND_SOCKET",
        "DISPLAY",
        "XAUTHORITY",
    ] {
        if let Some(value) = env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd
}

fn read_clipboard(
    make: impl Fn(Option<&str>) -> Command,
    timeout: Duration,
    image_only: bool,
) -> Result<Paste, String> {
    let deadline = Instant::now() + timeout;
    let types = capture(make(None), 8192, deadline)?;
    let types = std::str::from_utf8(&types).map_err(|_| "Invalid clipboard types")?;
    let offered = |mime: &str| types.lines().any(|line| line == mime);
    for (mime, ext) in IMAGES {
        if offered(mime) {
            let bytes = capture(make(Some(mime)), MAX_BYTES, deadline)?;
            return image(&format!("clipboard.{ext}"), mime, &bytes).map(Paste::Image);
        }
    }
    if image_only {
        return Err("Clipboard has no PNG, JPEG or WebP image".into());
    }
    let text = [
        "text/plain;charset=utf-8",
        "text/plain;charset=UTF-8",
        "UTF8_STRING",
        "text/plain",
        "STRING",
    ]
    .into_iter()
    .find(|mime| offered(mime))
    .ok_or("Clipboard has no supported text or PNG, JPEG or WebP image")?;
    let text = String::from_utf8(capture(make(Some(text)), MAX_TEXT, deadline)?)
        .map_err(|_| "Clipboard text must be UTF-8")?;
    if text.is_empty()
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return Err("Clipboard text is empty or contains control characters".into());
    }
    Ok(Paste::Text(text))
}

fn capture(mut cmd: Command, limit: usize, deadline: Instant) -> Result<Vec<u8>, String> {
    let mut child = cmd
        .process_group(0)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "Clipboard unavailable. Install wl-clipboard on Wayland or xclip on X11.")?;
    match drain(&mut child, limit, deadline) {
        Ok((status, bytes)) if status.success() => Ok(bytes),
        Ok(_) => Err("Clipboard read failed".into()),
        Err(error) => {
            // The leader has not been reaped. Stop helpers holding the pipe open too.
            if let Some(pid) = Pid::from_raw(child.id() as i32) {
                let _ = kill_process_group(pid, Signal::KILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            Err(error.into())
        }
    }
}

fn drain(
    child: &mut Child,
    limit: usize,
    deadline: Instant,
) -> Result<(ExitStatus, Vec<u8>), &'static str> {
    let mut pipe = child.stdout.take().ok_or("Missing clipboard stream")?;
    fcntl_setfl(&pipe, OFlags::NONBLOCK).map_err(|_| "Cannot bound clipboard read")?;
    let mut bytes = Vec::new();
    let mut buffer = [0; 16384];
    let mut eof = false;
    while Instant::now() < deadline {
        if eof {
            if let Some(status) = child.try_wait().map_err(|_| "Clipboard helper failed")? {
                return Ok((status, bytes));
            }
        } else {
            match pipe.read(&mut buffer) {
                Ok(0) => eof = true,
                Ok(n) if n > limit - bytes.len() => return Err("Clipboard exceeds the size limit"),
                Ok(n) => {
                    bytes.extend_from_slice(&buffer[..n]);
                    continue;
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Err("Clipboard read failed"),
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Err("Clipboard read timed out")
}

pub(crate) fn from_path(path: &Path) -> Result<Image, String> {
    read_path(path, false)
}

fn read_path(path: &Path, desktop: bool) -> Result<Image, String> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| s.len() <= 255 && !s.chars().any(char::is_control))
        .ok_or("Invalid image name")?;
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let mime = match extension.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" if desktop => "image/gif",
        "bmp" if desktop => "image/bmp",
        _ if desktop => return Err("Choose a PNG, JPEG, WebP, GIF or BMP file".into()),
        _ => return Err("Choose a PNG, JPEG or WebP file".into()),
    };
    let flags =
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOCTTY;
    let file = File::from(open(path, flags, Mode::empty()).map_err(|_| "Cannot open image file")?);
    let meta = file.metadata().map_err(|_| "Cannot inspect image file")?;
    if !meta.is_file() || !(1..=MAX_BYTES as u64).contains(&meta.len()) {
        return Err("Choose a nonempty regular image file up to 1 MiB".into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read image file")?;
    if bytes.len() as u64 != meta.len() {
        return Err("Image changed while reading".into());
    }
    image(name, mime, &bytes)
}

fn image(name: &str, mime: &str, bytes: &[u8]) -> Result<Image, String> {
    let matches = match mime {
        "image/png" => {
            bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
                && bytes.ends_with(b"IEND\xaeB`\x82")
        }
        "image/jpeg" => bytes.starts_with(b"\xff\xd8\xff") && bytes.ends_with(b"\xff\xd9"),
        "image/gif" => {
            bytes.len() > 13
                && matches!(&bytes[..6], b"GIF87a" | b"GIF89a")
                && bytes[6..8] != [0, 0]
                && bytes[8..10] != [0, 0]
                && bytes.ends_with(b";")
        }
        "image/bmp" => {
            bytes.len() >= 26
                && bytes.starts_with(b"BM")
                && bytes[2..6] == (bytes.len() as u32).to_le_bytes()
                && bytes[6..10] == [0; 4]
                && {
                    let offset = u32::from_le_bytes(bytes[10..14].try_into().unwrap());
                    let header = u32::from_le_bytes(bytes[14..18].try_into().unwrap());
                    matches!(header, 12 | 40 | 52 | 56 | 64 | 108 | 124)
                        && offset >= 14 + header
                        && offset < bytes.len() as u32
                }
        }
        "image/webp" => {
            bytes.len() >= 20
                && bytes.starts_with(b"RIFF")
                && bytes[4..8] == (bytes.len() as u32 - 8).to_le_bytes()
                && matches!(&bytes[8..16], b"WEBPVP8 " | b"WEBPVP8L" | b"WEBPVP8X")
        }
        _ => false,
    };
    if !matches {
        return Err("Image does not match the advertised format".into());
    }
    let mut uri = format!("data:{mime};base64,");
    STANDARD.encode_string(bytes, &mut uri);
    Ok(Image {
        name: name.into(),
        mime: mime.into(),
        bytes: bytes.len(),
        file: json!({"uri":uri,"name":name,"source":{"type":"inline"}}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;
    use std::fs;
    use std::os::unix::fs::symlink;

    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

    // Stub both utility invocations with deterministic subprocesses. No desktop required.
    fn output(bytes: &[u8]) -> Command {
        let mut cmd = Command::new("printf");
        let mut escaped = String::new();
        for b in bytes {
            write!(escaped, "\\0{b:03o}").unwrap();
        }
        cmd.args(["%b", &escaped]);
        cmd
    }

    fn fake(types: &str, expected: &str, bytes: &[u8]) -> Result<Paste, String> {
        read_clipboard(
            |target| match target {
                None => output(types.as_bytes()),
                Some(mime) => {
                    assert_eq!(mime, expected);
                    output(bytes)
                }
            },
            Duration::from_secs(2),
            false,
        )
    }

    #[test]
    fn image_only_never_requests_text() {
        let response = read_clipboard(
            |target| {
                assert!(target.is_none(), "must not request a text payload");
                output(b"text/plain\nUTF8_STRING\n")
            },
            Duration::from_secs(2),
            true,
        );
        assert!(response.is_err());
    }

    #[test]
    fn desktop_picker_keeps_gif_and_bmp_but_no_path() {
        let root = tempfile::tempdir().unwrap();
        let gif = STANDARD
            .decode("R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==")
            .unwrap();
        let mut bmp = vec![0_u8; 58];
        bmp[..2].copy_from_slice(b"BM");
        bmp[2] = 58;
        bmp[10] = 54;
        bmp[14] = 40;
        bmp[18] = 1;
        bmp[22] = 1;
        bmp[26] = 1;
        bmp[28] = 24;
        for (ext, mut bytes) in [("gif", gif), ("bmp", bmp)] {
            let path = root.path().join(format!("tiny.{ext}"));
            fs::write(&path, &bytes).unwrap();
            let result = desktop_image(Some(&path)).unwrap();
            assert_eq!(result["bytes"], bytes.len());
            assert_eq!(result["mime"], format!("image/{ext}"));
            assert_eq!(result["file"]["name"], format!("tiny.{ext}"));
            assert_eq!(result["file"]["source"]["type"], "inline");
            assert!(!result.to_string().contains(root.path().to_str().unwrap()));
            assert!(from_path(&path).is_err());
            bytes.pop();
            fs::write(&path, bytes).unwrap();
            assert!(desktop_image(Some(&path)).is_err());
        }
    }

    #[test]
    fn helpers_use_exact_targets_without_a_shell() {
        let args = |cmd: Command| cmd.get_args().map(|s| s.to_owned()).collect::<Vec<_>>();
        assert_eq!(command(true, None).get_program(), "wl-paste");
        assert_eq!(command(false, None).get_program(), "xclip");
        assert_eq!(args(command(true, None)), ["--list-types"]);
        assert_eq!(
            args(command(true, Some("image/png"))),
            ["--no-newline", "--type", "image/png"]
        );
        assert_eq!(
            args(command(false, None)),
            ["-selection", "clipboard", "-out", "-target", "TARGETS"]
        );
        assert_eq!(
            args(command(false, Some("UTF8_STRING"))),
            ["-selection", "clipboard", "-out", "-target", "UTF8_STRING"]
        );
    }

    #[test]
    fn png_precedes_text_and_uses_the_inline_v10_file_shape() {
        let png = STANDARD.decode(PNG).unwrap();
        let Paste::Image(image) = fake("text/plain\nimage/png\n", "image/png", &png).unwrap()
        else {
            panic!()
        };
        assert_eq!(image.name, "clipboard.png");
        assert_eq!(image.mime, "image/png");
        assert_eq!(image.bytes, png.len());
        assert_eq!(
            image.file,
            json!({
                "uri": format!("data:image/png;base64,{PNG}"),
                "source": {"type":"inline"}, "name":"clipboard.png",
            })
        );
    }

    #[test]
    fn full_raw_budget_fits_axums_default_json_limit() {
        let files = [MAX_BYTES / 2, MAX_BYTES / 4, MAX_BYTES / 4]
            .into_iter()
            .map(|size| {
                let mut bytes = vec![0; size];
                bytes[..3].copy_from_slice(b"\xff\xd8\xff");
                bytes[size - 2..].copy_from_slice(b"\xff\xd9");
                image("test.jpg", "image/jpeg", &bytes).unwrap().file
            })
            .collect();
        let request = yylva_core::ContinueSessionRequest {
            session_id: "session".into(),
            text: "\n".repeat(MAX_TEXT),
            files,
            model: None,
            agent: None,
            device_id: Some("local".into()),
            request_id: "request".into(),
        };
        assert!(serde_json::to_vec(&request).unwrap().len() < 2 * 1024 * 1024);
    }

    #[test]
    fn preserves_plain_text_and_rejects_nontext() {
        let content = "  α\tβ\n";
        let Paste::Text(text) = fake("UTF8_STRING\n", "UTF8_STRING", content.as_bytes()).unwrap()
        else {
            panic!()
        };
        assert_eq!(text, content);
        for invalid in [b"".as_slice(), b"\0", b"\xff", b"\x1b[2J"] {
            assert!(fake("text/plain", "text/plain", invalid).is_err());
        }
        assert!(fake("text/html\nimage/svg+xml\n", "", b"").is_err());
    }

    #[test]
    fn rejects_spoofed_images_without_falling_back_to_text() {
        for (mime, _) in IMAGES {
            let error = fake(&format!("{mime}\ntext/plain"), mime, b"private text")
                .err()
                .unwrap();
            assert!(!error.contains("private text"));
        }
        assert!(fake("image/jpeg", "image/jpeg", &STANDARD.decode(PNG).unwrap()).is_err());
        assert!(
            fake(
                "image/webp",
                "image/webp",
                b"RIFF\x7f\0\0\0WEBPVP8L\0\0\0\0"
            )
            .is_err()
        );
    }

    #[test]
    fn failed_hanging_and_unbounded_helpers_do_not_return_partial_bytes() {
        let deadline = || Instant::now() + Duration::from_secs(2);
        assert!(capture(Command::new("false"), 64, deadline()).is_err());
        assert!(
            capture(Command::new("yes"), MAX_BYTES, deadline())
                .unwrap_err()
                .contains("size")
        );
        assert!(capture(output(b"12345"), 4, deadline()).is_err());
        assert_eq!(capture(output(b"1234"), 4, deadline()).unwrap(), b"1234");
        let mut sleep = Command::new("sleep");
        sleep.arg("10");
        let now = Instant::now();
        assert!(
            capture(sleep, 1024, now + Duration::from_millis(100))
                .unwrap_err()
                .contains("timed out")
        );
        assert!(now.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn selected_files_must_be_regular_bounded_images_and_only_send_the_basename() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("pixel.PNG");
        fs::write(&path, STANDARD.decode(PNG).unwrap()).unwrap();
        let image = from_path(&path).unwrap();
        assert_eq!(image.name, "pixel.PNG");
        assert_eq!(image.file["name"], "pixel.PNG");
        assert!(
            !image
                .file
                .to_string()
                .contains(root.path().to_str().unwrap())
        );
        let link = root.path().join("link.png");
        symlink(&path, &link).unwrap();
        assert!(from_path(&link).is_err());
        let directory = root.path().join("dir.png");
        fs::create_dir(&directory).unwrap();
        assert!(from_path(&directory).is_err());
        fs::write(&path, b"not a PNG").unwrap();
        assert!(from_path(&path).is_err());
        File::create(&path)
            .unwrap()
            .set_len(MAX_BYTES as u64 + 1)
            .unwrap();
        assert!(from_path(&path).is_err());
    }

    #[test]
    fn jpeg_and_webp_headers_map_to_standard_mimes() {
        let jpg = b"\xff\xd8\xff\xe0\0\x04xy\xff\xd9";
        let webp = b"RIFF\x0e\0\0\0WEBPVP8L\x02\0\0\0\x2f\0";
        for (mime, bytes) in [
            ("image/jpeg", jpg.as_slice()),
            ("image/webp", webp.as_slice()),
        ] {
            let Paste::Image(image) = fake(mime, mime, bytes).unwrap() else {
                panic!()
            };
            assert_eq!(image.mime, mime);
            assert_eq!(image.bytes, bytes.len());
        }
    }
}
