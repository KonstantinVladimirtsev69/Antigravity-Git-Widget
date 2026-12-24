//! CLI argument parsing for multi-host installer, self-updater, and standalone server mode.

use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallTarget {
    Antigravity,
    T3Code,
    Both,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliMode {
    Serve {
        port: u16,
        port_file: Option<PathBuf>,
        watch_parent: Option<u32>,
    },
    Install {
        target: Option<InstallTarget>,
        t3_dir: Option<PathBuf>,
        explicit_flag: bool,
        auto_close_t3: bool,
    },
    UninstallT3 {
        t3_dir: Option<PathBuf>,
    },
    EnsureT3Patched {
        t3_dir: Option<PathBuf>,
        watch_update: bool,
    },
    SelfUpdate {
        parent_pid: u32,
        serve_port: Option<u16>,
        port_file: Option<PathBuf>,
        watch_parent: Option<u32>,
        ag_dir: Option<PathBuf>,
        t3_local_dir: Option<PathBuf>,
    },
}

fn next_value(args: &[String], idx: &mut usize, flag: &str) -> Result<String, String> {
    *idx += 1;
    args.get(*idx)
        .cloned()
        .ok_or_else(|| format!("Missing value for {flag}"))
}

fn parse_target(raw: &str) -> Result<InstallTarget, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "antigravity" | "ag" | "agy" => Ok(InstallTarget::Antigravity),
        "t3code" | "t3" | "t3-code" => Ok(InstallTarget::T3Code),
        "both" | "all" => Ok(InstallTarget::Both),
        other => Err(format!(
            "Invalid --target '{other}' (expected: antigravity | t3code | both)"
        )),
    }
}

fn parse_num<T: std::str::FromStr>(val: &str, flag: &str) -> Result<T, String> {
    val.parse::<T>()
        .map_err(|_| format!("Invalid {flag} value: '{val}'"))
}

pub fn parse_cli_args(args: &[String], has_antigravity_port_env: bool) -> Result<CliMode, String> {
    let mut is_install = false;
    let mut is_serve = false;
    let mut is_uninstall_t3 = false;
    let mut is_ensure_t3 = false;
    let mut watch_update = false;
    let mut is_self_update = false;
    let mut auto_close_t3 = false;
    let mut target: Option<InstallTarget> = None;
    let mut t3_dir: Option<PathBuf> = None;
    let mut port: Option<u16> = None;
    let mut port_file: Option<PathBuf> = None;
    let mut parent_pid: Option<u32> = None;
    let mut watch_parent: Option<u32> = None;
    let mut serve_port: Option<u16> = None;
    let mut ag_dir: Option<PathBuf> = None;
    let mut t3_local_dir: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--install" => is_install = true,
            "--serve" => is_serve = true,
            "--uninstall-t3" => is_uninstall_t3 = true,
            "--ensure-t3-patched" => is_ensure_t3 = true,
            "--watch-update" => watch_update = true,
            "--self-update" => is_self_update = true,
            "--auto-close-t3" => auto_close_t3 = true,
            "--target" => target = Some(parse_target(&next_value(args, &mut i, "--target")?)?),
            "--t3-dir" => t3_dir = Some(PathBuf::from(next_value(args, &mut i, "--t3-dir")?)),
            "--port" => port = Some(parse_num(&next_value(args, &mut i, "--port")?, "--port")?),
            "--port-file" => {
                port_file = Some(PathBuf::from(next_value(args, &mut i, "--port-file")?));
            }
            "--parent-pid" => {
                parent_pid = Some(parse_num(
                    &next_value(args, &mut i, "--parent-pid")?,
                    "--parent-pid",
                )?);
            }
            "--watch-parent" => {
                watch_parent = Some(parse_num(
                    &next_value(args, &mut i, "--watch-parent")?,
                    "--watch-parent",
                )?);
            }
            "--serve-port" => {
                serve_port = Some(parse_num(
                    &next_value(args, &mut i, "--serve-port")?,
                    "--serve-port",
                )?);
            }
            "--ag-dir" => ag_dir = Some(PathBuf::from(next_value(args, &mut i, "--ag-dir")?)),
            "--t3-local-dir" => {
                t3_local_dir = Some(PathBuf::from(next_value(args, &mut i, "--t3-local-dir")?));
            }
            other if other.starts_with("--target=") => {
                target = Some(parse_target(&other["--target=".len()..])?);
            }
            other if other.starts_with("--t3-dir=") => {
                t3_dir = Some(PathBuf::from(&other["--t3-dir=".len()..]));
            }
            other if other.starts_with("--port=") => {
                port = Some(parse_num(&other["--port=".len()..], "--port")?);
            }
            other if other.starts_with("--port-file=") => {
                port_file = Some(PathBuf::from(&other["--port-file=".len()..]));
            }
            other if other.starts_with("--parent-pid=") => {
                parent_pid = Some(parse_num(&other["--parent-pid=".len()..], "--parent-pid")?);
            }
            other if other.starts_with("--watch-parent=") => {
                watch_parent = Some(parse_num(
                    &other["--watch-parent=".len()..],
                    "--watch-parent",
                )?);
            }
            other if other.starts_with("--serve-port=") => {
                serve_port = Some(parse_num(&other["--serve-port=".len()..], "--serve-port")?);
            }
            other if other.starts_with("--ag-dir=") => {
                ag_dir = Some(PathBuf::from(&other["--ag-dir=".len()..]));
            }
            other if other.starts_with("--t3-local-dir=") => {
                t3_local_dir = Some(PathBuf::from(&other["--t3-local-dir=".len()..]));
            }
            _ => {}
        }
        i += 1;
    }

    if is_self_update {
        let pid = parent_pid
            .ok_or_else(|| "Missing required --parent-pid for --self-update".to_string())?;
        return Ok(CliMode::SelfUpdate {
            parent_pid: pid,
            serve_port,
            port_file,
            watch_parent,
            ag_dir,
            t3_local_dir,
        });
    }
    if is_uninstall_t3 {
        return Ok(CliMode::UninstallT3 { t3_dir });
    }
    if is_ensure_t3 {
        return Ok(CliMode::EnsureT3Patched {
            t3_dir,
            watch_update,
        });
    }
    if is_serve {
        return Ok(CliMode::Serve {
            port: port.unwrap_or(39871),
            port_file,
            watch_parent,
        });
    }
    if is_install || !has_antigravity_port_env {
        return Ok(CliMode::Install {
            target,
            t3_dir,
            explicit_flag: is_install,
            auto_close_t3,
        });
    }

    let env_port = std::env::var("ANTIGRAVITY_SIDECAR_WEB_PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(39871);
    Ok(CliMode::Serve {
        port: port.unwrap_or(env_port),
        port_file,
        watch_parent,
    })
}

#[cfg(test)]
mod tests {
    use super::{parse_cli_args, CliMode};

    #[test]
    fn parses_watch_parent_in_serve_and_self_update_modes() {
        let serve: Vec<String> = vec![
            "bin".into(),
            "--serve".into(),
            "--port".into(),
            "0".into(),
            "--watch-parent".into(),
            "54321".into(),
        ];
        assert_eq!(
            parse_cli_args(&serve, false).unwrap(),
            CliMode::Serve {
                port: 0,
                port_file: None,
                watch_parent: Some(54321),
            }
        );

        let upd: Vec<String> = vec![
            "bin".into(),
            "--self-update".into(),
            "--parent-pid=111".into(),
            "--watch-parent=222".into(),
        ];
        assert_eq!(
            parse_cli_args(&upd, false).unwrap(),
            CliMode::SelfUpdate {
                parent_pid: 111,
                serve_port: None,
                port_file: None,
                watch_parent: Some(222),
                ag_dir: None,
                t3_local_dir: None,
            }
        );
    }
}
