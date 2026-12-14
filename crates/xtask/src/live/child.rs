//! Only direct children, never a PID read from a service descriptor.
//! Observe exit without reaping as in yylva-runtime's shell guard. Keep
//! the leader reserved until the last signal to its process group.
use super::{Outcome, Timer};
use landlock::{
    AccessNet, CompatLevel, Compatible, NetPort, Ruleset, RulesetAttr, RulesetCreatedAttr,
    RulesetStatus, Scope,
};
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const POLICY: &str = "Landlock network and IPC restrictions unavailable";

pub(super) fn restrict(port: u16) -> Outcome<()> {
    let rules = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessNet::ConnectTcp | AccessNet::BindTcp)
        .map_err(|_| POLICY)?
        .scope(Scope::AbstractUnixSocket | Scope::Signal)
        .map_err(|_| POLICY)?
        .create()
        .map_err(|_| POLICY)?
        .add_rule(NetPort::new(0, AccessNet::BindTcp))
        .map_err(|_| POLICY)?
        .add_rule(NetPort::new(port, AccessNet::ConnectTcp))
        .map_err(|_| POLICY)?
        .restrict_self()
        .map_err(|_| POLICY)?;
    if rules.ruleset != RulesetStatus::FullyEnforced || !rules.no_new_privs {
        return Err(POLICY);
    }
    Ok(())
}

pub(super) struct OwnedChild {
    pub child: Child,
    group: Option<Pid>,
    lease: Option<mpsc::Sender<()>>,
}

impl OwnedChild {
    pub fn spawn(mut command: Command, stage: &'static str) -> Outcome<Self> {
        let child = command.process_group(0).spawn().map_err(|_| stage)?;
        let group = Pid::from_raw(child.id() as i32);
        Ok(Self {
            child,
            group,
            lease: None,
        })
    }

    pub fn limited(command: Command, port: u16, stage: &'static str) -> Outcome<Self> {
        // Restrict only the spawning thread and its children. The owner
        // needs to connect to the private daemon. Keep the parent thread
        // alive until teardown for --die-with-parent and --pdeathsig.
        let (ready, receive) = mpsc::sync_channel(0);
        let (lease, done) = mpsc::channel();
        std::thread::spawn(move || {
            let child = restrict(port).and_then(|_| Self::spawn(command, stage));
            if ready.send(child).is_ok() {
                let _ = done.recv();
            }
        });
        let mut child = receive.recv().map_err(|_| stage)??;
        child.lease = Some(lease);
        Ok(child)
    }

    pub fn running(&mut self) -> bool {
        let flags = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG;
        let Some(pid) = self.group else {
            return false;
        };
        loop {
            match waitid(WaitId::Pid(pid), flags) {
                Ok(status) => return status.is_none(),
                Err(rustix::io::Errno::INTR) => continue,
                Err(rustix::io::Errno::CHILD) => {
                    self.group = None;
                    return false;
                }
                Err(_) => return false,
            }
        }
    }

    pub fn stop(&mut self) -> Outcome<()> {
        if let Some(pid) = self.group.take() {
            let _ = kill_process_group(pid, Signal::KILL);
            let _ = self.child.kill();
            self.child.wait().map_err(|_| "child cleanup failed")?;
        }
        self.lease.take();
        Ok(())
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

pub(super) fn capture(mut cmd: Command, timer: &Timer) -> Outcome<Vec<u8>> {
    const MAX: u64 = 65536;
    const FAILED: &str = "inspect disposable Git fixture";
    timer.check()?;
    cmd.stdout(Stdio::piped());
    let mut group = OwnedChild::spawn(cmd, FAILED)?;
    let stdout = group.child.stdout.take().ok_or(FAILED)?;
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut output = Vec::new();
        if stdout.take(MAX + 1).read_to_end(&mut output).is_ok() {
            let _ = send.send(output);
        }
    });
    let started = Instant::now();
    while group.running() {
        timer.check()?;
        if started.elapsed() > Duration::from_secs(10) {
            return Err("Git deadline exceeded");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    group.stop()?;
    let out = receive
        .recv_timeout(Duration::from_secs(1))
        .map_err(|_| FAILED)?;
    let status = group.child.wait().map_err(|_| FAILED)?;
    (status.success() && out.len() <= MAX as usize)
        .then_some(out)
        .ok_or(FAILED)
}
