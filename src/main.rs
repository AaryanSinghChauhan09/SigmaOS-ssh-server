use std::env;
use std::fs;
use std::path::PathBuf;
fn state_path() -> PathBuf {
    dirs::state_dir()
        .map(|p| p.join("sigmaos/ssh.json"))
        .unwrap_or_else(|| PathBuf::from("/var/lib/sigmaos/ssh.json"))
}
fn load() -> sigmaos_ssh_server::SshConfig {
    let path = state_path();
    if path.exists() {
        sigmaos_ssh_server::SshConfig::from_json(&fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|_| sigmaos_ssh_server::SshConfig::new())
    } else {
        sigmaos_ssh_server::SshConfig::new()
    }
}
fn save(cfg: &sigmaos_ssh_server::SshConfig) -> Result<(), Box<dyn std::error::Error>> {
    let path = state_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, cfg.to_json()?)?;
    Ok(())
}
fn tunnels_dir() -> PathBuf {
    state_path()
        .parent()
        .map(|p| p.join("ssh-tunnels"))
        .unwrap_or_else(|| PathBuf::from("/var/lib/sigmaos/ssh-tunnels"))
}

fn tunnel_manager() -> sigmaos_ssh_server::TunnelManager {
    sigmaos_ssh_server::TunnelManager::new(tunnels_dir())
}

fn forward_cmd(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    use sigmaos_ssh_server::{ForwardKind, Tunnel};
    let mgr = tunnel_manager();
    match args.first().map(String::as_str) {
        Some("add") => {
            // forward add <name> <-L|-R|-D> <spec> <target>
            if args.len() != 5 {
                return Err("usage: forward add <name> <-L|-R|-D> <spec> <target>".into());
            }
            let kind = match args[2].as_str() {
                "-L" => ForwardKind::Local,
                "-R" => ForwardKind::Remote,
                "-D" => ForwardKind::Dynamic,
                other => return Err(format!("invalid forward kind: {other}").into()),
            };
            mgr.add(Tunnel {
                name: args[1].clone(),
                kind,
                spec: args[3].clone(),
                target: args[4].clone(),
            })?;
            println!("tunnel '{}' added", args[1]);
        }
        Some("list") => {
            for (t, pid) in mgr.status()? {
                let state = pid
                    .map(|p| format!("running (pid {p})"))
                    .unwrap_or_else(|| "stopped".into());
                println!(
                    "{}: {} {} -> {} [{}]",
                    t.name,
                    match t.kind {
                        ForwardKind::Local => "-L",
                        ForwardKind::Remote => "-R",
                        ForwardKind::Dynamic => "-D",
                    },
                    t.spec,
                    t.target,
                    state
                );
            }
        }
        Some("start") => {
            if args.len() != 2 {
                return Err("usage: forward start <name>".into());
            }
            let pid = mgr.start(&args[1])?;
            println!("tunnel '{}' started (pid {pid})", args[1]);
        }
        Some("stop") => {
            if args.len() != 2 {
                return Err("usage: forward stop <name>".into());
            }
            mgr.stop(&args[1])?;
            println!("tunnel '{}' stopped", args[1]);
        }
        Some("remove") => {
            if args.len() != 2 {
                return Err("usage: forward remove <name>".into());
            }
            mgr.remove(&args[1])?;
            println!("tunnel '{}' removed", args[1]);
        }
        _ => {
            return Err("usage: forward <add|list|start|stop|remove> ...\n\
                 \x20 add <name> <-L|-R|-D> <spec> <target>\n\
                 \x20   -L spec = lport:host:rport   -R spec = rport:host:lport\n\
                 \x20   -D spec = local socks port"
                .into());
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!(
            "usage: sigmaos-ssh-server <command>\ncommands: add list enable disable set-port path forward"
        );
        return Ok(());
    }
    if args[0] == "forward" {
        return forward_cmd(&args[1..]);
    }
    match args[0].as_str() {
        "add" => {
            if args.len() < 5 {
                return Err("usage: sigmaos-ssh-server add <id> <type> <key> <user>".into());
            }
            let mut cfg = load();
            cfg.add_key(sigmaos_ssh_server::SshKey {
                id: args[1].clone(),
                key_type: args[2].clone(),
                public_key: args[3].clone(),
                user: args[4].clone(),
            })?;
            save(&cfg)?;
            println!("key '{}' added", args[1]);
        }
        "list" => {
            for key in load().list_keys() {
                println!("{}: {} ({})", key.id, key.user, key.key_type);
            }
        }
        "enable" => {
            let mut cfg = load();
            cfg.enabled = true;
            save(&cfg)?;
            println!("ssh enabled");
        }
        "disable" => {
            let mut cfg = load();
            cfg.enabled = false;
            save(&cfg)?;
            println!("ssh disabled");
        }
        "set-port" => {
            if args.len() != 2 {
                return Err("usage: sigmaos-ssh-server set-port <port>".into());
            }
            let mut cfg = load();
            cfg.port = args[1].parse()?;
            save(&cfg)?;
            println!("port set to {}", args[1]);
        }
        "path" => println!("{}", state_path().display()),
        _ => return Err(format!("unknown command: {}", args[0]).into()),
    }
    Ok(())
}
