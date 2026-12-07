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
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!(
            "usage: sigmaos-ssh-server <command>\ncommands: add list enable disable set-port path"
        );
        return Ok(());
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
