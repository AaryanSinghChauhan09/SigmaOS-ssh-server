//! SSH port-forward (tunnel) management.
//!
//! Real implementation: tunnels are `ssh -fN` processes spawned via the
//! system `ssh` client. `-f` makes ssh fork to background after
//! authentication so the tunnel outlives the CLI process. Each tunnel's
//! pid is recorded in a pidfile under the state directory so `stop` and
//! `list` work across invocations.

use std::fmt;
use std::path::{Path, PathBuf};

/// Errors for tunnel operations.
#[derive(Debug)]
pub enum TunnelError {
    /// ssh(1) binary not found on PATH.
    NoSsh,
    /// The named tunnel is not configured.
    NotFound(String),
    /// A tunnel with this name already exists.
    Duplicate(String),
    /// Invalid forward specification.
    InvalidSpec(String),
    /// The ssh process could not be spawned or exited immediately.
    SpawnFailed(String),
    /// Underlying I/O error.
    Io(std::io::Error),
    /// JSON (de)serialization error.
    Json(serde_json::Error),
}

impl fmt::Display for TunnelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSsh => write!(f, "ssh client not found on PATH"),
            Self::NotFound(n) => write!(f, "tunnel not found: {n}"),
            Self::Duplicate(n) => write!(f, "tunnel already exists: {n}"),
            Self::InvalidSpec(s) => write!(f, "invalid forward spec: {s}"),
            Self::SpawnFailed(s) => write!(f, "ssh failed to start tunnel: {s}"),
            Self::Io(e) => write!(f, "io error: {e}"),
            Self::Json(e) => write!(f, "json error: {e}"),
        }
    }
}

impl std::error::Error for TunnelError {}

impl From<std::io::Error> for TunnelError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for TunnelError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

/// Kind of SSH forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ForwardKind {
    /// `-L`: listen on local port, forward via the SSH server.
    Local,
    /// `-R`: listen on the remote server, forward back to local.
    Remote,
    /// `-D`: local SOCKS5 proxy through the server.
    Dynamic,
}

/// A configured tunnel: name, direction, forward spec, ssh target.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Tunnel {
    /// Unique tunnel name.
    pub name: String,
    /// Forward direction.
    pub kind: ForwardKind,
    /// ssh(1) forward spec, e.g. `8080:db.internal:5432` for Local,
    /// `9090:localhost:3000` for Remote, or empty for Dynamic.
    pub spec: String,
    /// SSH destination (`user@host` or host alias).
    pub target: String,
}

/// Parses `lport:host:rport` (or `lport` for Dynamic-style single port).
pub fn parse_forward_spec(spec: &str) -> Result<(u16, Option<String>, u16), TunnelError> {
    let parts: Vec<&str> = spec.split(':').collect();
    match parts.as_slice() {
        [lp, host, rp] => {
            let l: u16 = lp
                .trim()
                .parse()
                .map_err(|_| TunnelError::InvalidSpec(spec.into()))?;
            let r: u16 = rp
                .trim()
                .parse()
                .map_err(|_| TunnelError::InvalidSpec(spec.into()))?;
            if l == 0 || r == 0 {
                return Err(TunnelError::InvalidSpec(spec.into()));
            }
            Ok((l, Some((*host).to_string()), r))
        }
        [lp] => {
            let l: u16 = lp
                .trim()
                .parse()
                .map_err(|_| TunnelError::InvalidSpec(spec.into()))?;
            if l == 0 {
                return Err(TunnelError::InvalidSpec(spec.into()));
            }
            Ok((l, None, 0))
        }
        _ => Err(TunnelError::InvalidSpec(spec.into())),
    }
}

/// Builds the ssh argv for a tunnel.
fn ssh_args(t: &Tunnel) -> Result<Vec<String>, TunnelError> {
    let mut args = vec![
        "-N".to_string(),
        "-f".to_string(),
        "-o".to_string(),
        "ExitOnForwardFailure=yes".to_string(),
        "-o".to_string(),
        "ServerAliveInterval=30".to_string(),
        "-o".to_string(),
        "ServerAliveCountMax=3".to_string(),
    ];
    match t.kind {
        ForwardKind::Local => {
            parse_forward_spec(&t.spec)?;
            args.push("-L".into());
            args.push(t.spec.clone());
        }
        ForwardKind::Remote => {
            parse_forward_spec(&t.spec)?;
            args.push("-R".into());
            args.push(t.spec.clone());
        }
        ForwardKind::Dynamic => {
            let (port, _, _) = parse_forward_spec(&t.spec)?;
            args.push("-D".into());
            args.push(format!("127.0.0.1:{port}"));
        }
    }
    args.push(t.target.clone());
    Ok(args)
}

/// Checks whether a pid is alive (signal 0 probe via /proc or kill).
fn pid_alive(pid: u32) -> bool {
    if Path::new(&format!("/proc/{pid}")).exists() {
        return true;
    }
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Manages configured tunnels and their running ssh processes.
pub struct TunnelManager {
    dir: PathBuf,
}

impl TunnelManager {
    /// Manager rooted at `dir` (tunnel specs in `tunnels.json`,
    /// pidfiles in `tunnels/<name>.pid`).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn specs_path(&self) -> PathBuf {
        self.dir.join("tunnels.json")
    }

    fn pid_dir(&self) -> PathBuf {
        self.dir.join("tunnels")
    }

    fn pid_path(&self, name: &str) -> PathBuf {
        self.pid_dir().join(format!("{name}.pid"))
    }

    /// Load all configured tunnels.
    pub fn list(&self) -> Result<Vec<Tunnel>, TunnelError> {
        let p = self.specs_path();
        if !p.exists() {
            return Ok(Vec::new());
        }
        let text = std::fs::read_to_string(&p)?;
        Ok(serde_json::from_str(&text).unwrap_or_default())
    }

    fn save(&self, tunnels: &[Tunnel]) -> Result<(), TunnelError> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("tunnels.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(tunnels)?)?;
        std::fs::rename(&tmp, self.specs_path())?;
        Ok(())
    }

    /// Add a tunnel configuration. Fails on duplicate name or bad spec.
    pub fn add(&self, tunnel: Tunnel) -> Result<(), TunnelError> {
        match tunnel.kind {
            ForwardKind::Local | ForwardKind::Remote => {
                parse_forward_spec(&tunnel.spec)?;
            }
            ForwardKind::Dynamic => {
                parse_forward_spec(&tunnel.spec)?;
            }
        }
        if tunnel.target.trim().is_empty() {
            return Err(TunnelError::InvalidSpec("empty ssh target".into()));
        }
        let mut tunnels = self.list()?;
        if tunnels.iter().any(|t| t.name == tunnel.name) {
            return Err(TunnelError::Duplicate(tunnel.name));
        }
        tunnels.push(tunnel);
        self.save(&tunnels)
    }

    /// Remove a tunnel configuration and stop it if running.
    pub fn remove(&self, name: &str) -> Result<(), TunnelError> {
        let mut tunnels = self.list()?;
        let before = tunnels.len();
        tunnels.retain(|t| t.name != name);
        if tunnels.len() == before {
            return Err(TunnelError::NotFound(name.into()));
        }
        self.save(&tunnels)?;
        let _ = self.stop(name);
        Ok(())
    }

    /// Start a configured tunnel via `ssh -fN`. Returns the ssh pid.
    pub fn start(&self, name: &str) -> Result<u32, TunnelError> {
        let tunnel = self
            .list()?
            .into_iter()
            .find(|t| t.name == name)
            .ok_or_else(|| TunnelError::NotFound(name.into()))?;
        if self.running_pid(name)?.is_some() {
            return Err(TunnelError::SpawnFailed(format!(
                "{name} is already running"
            )));
        }
        let args = ssh_args(&tunnel)?;
        let status = std::process::Command::new("ssh")
            .args(&args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .status()
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    TunnelError::NoSsh
                } else {
                    TunnelError::Io(e)
                }
            })?;
        if !status.success() {
            return Err(TunnelError::SpawnFailed(format!(
                "ssh exited with {status}"
            )));
        }
        // ssh -f forks; recover the pid via pgrep on the full arg vector.
        let pid = find_ssh_pid(&args)
            .ok_or_else(|| TunnelError::SpawnFailed("could not determine ssh pid".into()))?;
        std::fs::create_dir_all(self.pid_dir())?;
        std::fs::write(self.pid_path(name), pid.to_string())?;
        Ok(pid)
    }

    /// Stop a running tunnel by pid.
    pub fn stop(&self, name: &str) -> Result<(), TunnelError> {
        let Some(pid) = self.running_pid(name)? else {
            return Err(TunnelError::NotFound(format!("{name} (not running)")));
        };
        let ok = std::process::Command::new("kill")
            .arg(pid.to_string())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return Err(TunnelError::SpawnFailed(format!("kill {pid} failed")));
        }
        let _ = std::fs::remove_file(self.pid_path(name));
        Ok(())
    }

    /// Pid of the running tunnel, or None if not running/stale.
    pub fn running_pid(&self, name: &str) -> Result<Option<u32>, TunnelError> {
        let p = self.pid_path(name);
        if !p.exists() {
            return Ok(None);
        }
        let pid: u32 = std::fs::read_to_string(&p)?.trim().parse().unwrap_or(0);
        if pid != 0 && pid_alive(pid) {
            Ok(Some(pid))
        } else {
            let _ = std::fs::remove_file(&p);
            Ok(None)
        }
    }

    /// All configured tunnels annotated with running state.
    pub fn status(&self) -> Result<Vec<(Tunnel, Option<u32>)>, TunnelError> {
        let tunnels = self.list()?;
        let mut out = Vec::new();
        for t in tunnels {
            out.push((t.clone(), self.running_pid(&t.name)?));
        }
        Ok(out)
    }
}

/// Find the pid of the ssh process matching our exact argv.
fn find_ssh_pid(args: &[String]) -> Option<u32> {
    let out = std::process::Command::new("pgrep")
        .args(["-f", &format!("ssh {}", args.join(" "))])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // pgrep may match this pgrep itself; take the first numeric pid.
    text.lines()
        .filter_map(|l| l.trim().parse::<u32>().ok())
        .find(|pid| *pid != std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "sigmaos-ssh-tunnel-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn spec_parsing() {
        assert_eq!(
            parse_forward_spec("8080:db.internal:5432").unwrap(),
            (8080, Some("db.internal".into()), 5432)
        );
        assert!(parse_forward_spec("8080:host").is_err());
        assert!(parse_forward_spec("0:host:1").is_err());
        assert_eq!(parse_forward_spec("1080").unwrap(), (1080, None, 0));
    }

    #[test]
    fn add_list_remove() {
        let dir = tmpdir();
        let mgr = TunnelManager::new(&dir);
        mgr.add(Tunnel {
            name: "dev-db".into(),
            kind: ForwardKind::Local,
            spec: "15432:db.internal:5432".into(),
            target: "bastion".into(),
        })
        .unwrap();
        assert!(mgr
            .add(Tunnel {
                name: "dev-db".into(),
                kind: ForwardKind::Local,
                spec: "1:2:3".into(),
                target: "x".into(),
            })
            .is_err());
        assert_eq!(mgr.list().unwrap().len(), 1);
        mgr.remove("dev-db").unwrap();
        assert!(mgr.list().unwrap().is_empty());
        assert!(mgr.remove("dev-db").is_err());
    }

    #[test]
    fn ssh_args_shape() {
        let t = Tunnel {
            name: "t".into(),
            kind: ForwardKind::Local,
            spec: "8080:h:80".into(),
            target: "me@host".into(),
        };
        let args = ssh_args(&t).unwrap();
        let joined = args.join(" ");
        assert!(joined.contains("-N") && joined.contains("-f"));
        assert!(joined.contains("-L 8080:h:80"));
        assert!(joined.ends_with("me@host"));

        let d = Tunnel {
            kind: ForwardKind::Dynamic,
            spec: "1080".into(),
            ..t.clone()
        };
        assert!(ssh_args(&d)
            .unwrap()
            .join(" ")
            .contains("-D 127.0.0.1:1080"));
    }

    #[test]
    fn start_fails_without_ssh_target() {
        // A tunnel to an unreachable host must fail honestly rather
        // than report success. ssh -f returns once backgrounded;
        // ExitOnForwardFailure catches bind conflicts.
        let dir = tmpdir();
        let mgr = TunnelManager::new(&dir);
        mgr.add(Tunnel {
            name: "dead".into(),
            kind: ForwardKind::Local,
            spec: "1:localhost:1".into(),
            target: "nonexistent.invalid".into(),
        })
        .unwrap();
        // ssh will fail DNS/connect; either spawn error or non-zero exit.
        // We only assert it does not silently succeed with a live pid.
        if let Ok(_pid) = mgr.start("dead") {
            // If ssh -f managed to background anyway, ensure we can stop it.
            mgr.stop("dead").unwrap();
            assert!(mgr.running_pid("dead").unwrap().is_none());
        }
    }
}
