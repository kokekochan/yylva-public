use super::MAX_TOOL_OUTPUT;
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid};
use serde_json::{Value, json};
use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncRead, AsyncReadExt};

struct CommandGroup(Option<Pid>);

impl CommandGroup {
    fn terminate(&mut self) {
        if let Some(pid) = self.0.take() {
            let _ = kill_process_group(pid, Signal::KILL);
        }
    }

    async fn finish(&mut self) -> std::io::Result<()> {
        let Some(pid) = self.0 else {
            return Ok(());
        };
        // Observe exit without reaping the leader. Its PID cannot be reused
        // while we stop descendants, including those still holding our pipes.
        let flags = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG;
        loop {
            match waitid(WaitId::Pid(pid), flags) {
                Ok(Some(_)) => {
                    self.terminate();
                    return Ok(());
                }
                Ok(None) => tokio::time::sleep(Duration::from_millis(10)).await,
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => {
                    if error == rustix::io::Errno::CHILD {
                        self.0 = None;
                    }
                    return Err(error.into());
                }
            }
        }
    }
}

impl Drop for CommandGroup {
    fn drop(&mut self) {
        self.terminate();
    }
}

// Continue draining after reaching the cap: otherwise a full pipe can stall
// the command. Lossy UTF-8 conversion can itself increase the byte count.
async fn capture(mut pipe: impl AsyncRead + Unpin) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    (&mut pipe)
        .take(MAX_TOOL_OUTPUT as u64 + 1)
        .read_to_end(&mut bytes)
        .await?;
    tokio::io::copy(&mut pipe, &mut tokio::io::sink()).await?;
    let text = String::from_utf8_lossy(&bytes);
    if text.len() <= MAX_TOOL_OUTPUT {
        return Ok(text.into_owned());
    }
    let end = text.floor_char_boundary(MAX_TOOL_OUTPUT);
    Ok(format!("{}\n[truncated]", &text[..end]))
}

pub(super) async fn execute(
    workspace: &str,
    command: &str,
    deadline: Duration,
) -> Result<Value, String> {
    let mut child = tokio::process::Command::new("/bin/sh")
        .process_group(0)
        .arg("-c")
        .arg(command)
        .current_dir(workspace)
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", workspace)
        .env("LANG", "C.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| error.to_string())?;
    // The guard is dropped before the child on timeout, cancellation or error.
    let mut group = CommandGroup(child.id().and_then(|id| Pid::from_raw(id as i32)));
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    tokio::time::timeout(deadline, async {
        let (stdout, stderr, ()) =
            tokio::try_join!(capture(stdout), capture(stderr), group.finish())?;
        let status = child.wait().await?;
        Ok::<_, std::io::Error>(json!({"status":status.code(), "stdout":stdout, "stderr":stderr}))
    })
    .await
    .map_err(|_| "command timed out".to_owned())?
    .map_err(|error| error.to_string())
}
