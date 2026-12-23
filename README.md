# SigmaOS-ssh-server

> SigmaOS integration for OpenSSH server — package management, config deployment, CLI helpers

Manages the OpenSSH daemon for SigmaOS: package installation, `sshd_config`
deployment, service lifecycle, and SSH tunnel helpers.

## Details

- **Kind:** binary (`sigmaos_ssh_server`, module `tunnel`)
- **Language:** Rust (package-manifest driven)
- **Maturity:** Implemented — `test.sh`: syntax + metadata + isolated-HOME
  lifecycle checks
- **License:** GPL-3.0-or-later

## Build & Test

```sh
cargo build --release
cargo test
test.sh                  # syntax + metadata + isolated-HOME checks
```

## Usage

```sh
sigmaos-ssh-server <add|list|remove|enable|disable|start|stop> [name] [path]
sigmaos-ssh-server <set-port|forward|ssh-tunnels> ...
sigmaos-ssh-server --help
```

## What's next

- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

## See Also

- [SigmaOS-ssh-server](https://github.com/AaryanSinghChauhan09/SigmaOS-ssh-server)
- [SigmaOS-ssh-server](https://github.com/AaryanSinghChauhan09/SigmaOS-ssh-server)
