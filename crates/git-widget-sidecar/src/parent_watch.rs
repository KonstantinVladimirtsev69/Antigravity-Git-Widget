//! Parent-process watchdog ensuring sidecar exits promptly if its host crashes or restarts.

use std::path::Path;

/// Returns the current process's parent PID using Win32 Toolhelp snapshot.
#[cfg(windows)]
pub fn current_parent_pid() -> Option<u32> {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
    };

    let self_pid = std::process::id();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut result = None;
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                if entry.th32ProcessID == self_pid {
                    if entry.th32ParentProcessID > 0 {
                        result = Some(entry.th32ParentProcessID);
                    }
                    break;
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        result
    }
}

#[cfg(not(windows))]
pub fn current_parent_pid() -> Option<u32> {
    None
}

/// Extracts `<pid>` from `t3-sidecar-<pid>.port` filename as a backward-compatible fallback.
pub fn extract_pid_from_port_file(port_file: &Path) -> Option<u32> {
    let name = port_file.file_name()?.to_str()?;
    let inner = name.strip_prefix("t3-sidecar-")?.strip_suffix(".port")?;
    let pid = inner.parse::<u32>().ok()?;
    (pid > 0).then_some(pid)
}

/// Resolves which parent PID to monitor:
/// 1. Explicit `--watch-parent <pid>`
/// 2. `t3-sidecar-<pid>.port` filename
/// 3. Immediate OS parent PID when launched by Antigravity (`ANTIGRAVITY_SIDECAR_WEB_PORT`)
pub fn resolve_watch_parent_pid(
    explicit: Option<u32>,
    has_ag_env: bool,
    port_file: Option<&Path>,
) -> Option<u32> {
    explicit
        .filter(|&p| p > 0)
        .or_else(|| port_file.and_then(extract_pid_from_port_file))
        .or_else(|| if has_ag_env { current_parent_pid() } else { None })
}

#[cfg(windows)]
fn filetime_to_u64(ft: windows::Win32::Foundation::FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

#[cfg(windows)]
fn creation_time_u64(handle: windows::Win32::Foundation::HANDLE) -> Option<u64> {
    use windows::Win32::{Foundation::FILETIME, System::Threading::GetProcessTimes};
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user).ok()?;
    }
    Some(filetime_to_u64(created))
}

/// Monitors `parent_pid` on a dedicated 0%-CPU blocking OS thread and invokes `on_exit`
/// when the parent terminates (or immediately if already gone or PID was reused).
#[cfg(windows)]
pub fn spawn_parent_watchdog_with<F>(parent_pid: u32, check_creation_time: bool, on_exit: F)
where
    F: FnOnce() + Send + 'static,
{
    use std::ffi::c_void;
    use windows::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::Threading::{
            GetCurrentProcess, OpenProcess, WaitForSingleObject, INFINITE,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        },
    };

    if parent_pid == 0 {
        on_exit();
        return;
    }

    let handle = unsafe {
        OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            parent_pid,
        )
        .or_else(|_| OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid))
    };

    let Ok(handle) = handle else {
        on_exit();
        return;
    };

    if check_creation_time {
        let parent_created = creation_time_u64(handle);
        let self_created = unsafe { creation_time_u64(GetCurrentProcess()) };
        if let (Some(pc), Some(sc)) = (parent_created, self_created) {
            if pc > sc {
                unsafe {
                    let _ = CloseHandle(handle);
                }
                on_exit();
                return;
            }
        }
    }

    let raw = handle.0 as usize;
    let spawn_res = std::thread::Builder::new()
        .name("parent-watchdog".to_string())
        .spawn(move || {
            let h = HANDLE(raw as *mut c_void);
            unsafe {
                let _ = WaitForSingleObject(h, INFINITE);
                let _ = CloseHandle(h);
            }
            on_exit();
        });
    if spawn_res.is_err() {
        unsafe {
            let _ = CloseHandle(handle);
        }
    }
}

#[cfg(not(windows))]
pub fn spawn_parent_watchdog_with<F>(_parent_pid: u32, _check_creation_time: bool, _on_exit: F)
where
    F: FnOnce() + Send + 'static,
{
}

/// Production watchdog that exits the sidecar process cleanly when `parent_pid` terminates.
/// Uses non-panicking raw `write_all` because `eprintln!` panics with `BrokenPipe` if the
/// host closes the stderr pipe before or during exit, which would unwind the watchdog thread
/// and prevent `std::process::exit(0)` from running.
pub fn spawn_parent_watchdog(parent_pid: u32, check_creation_time: bool) {
    spawn_parent_watchdog_with(parent_pid, check_creation_time, move || {
        let msg = format!("[git-widget-sidecar] parent PID {parent_pid} exited; shutting down\n");
        let _ = std::io::Write::write_all(&mut std::io::stderr(), msg.as_bytes());
        std::process::exit(0);
    });
}

#[cfg(test)]
mod tests {
    use super::{extract_pid_from_port_file, resolve_watch_parent_pid};
    use std::path::Path;

    #[test]
    fn extracts_pid_from_t3_port_file_name() {
        assert_eq!(
            extract_pid_from_port_file(Path::new(r"C:\Users\u\AppData\Local\git-widget\t3-sidecar-171356.port")),
            Some(171356)
        );
        assert_eq!(
            extract_pid_from_port_file(Path::new(r"C:\temp\custom.port")),
            None
        );
        assert_eq!(
            extract_pid_from_port_file(Path::new(r"C:\temp\t3-sidecar-notapid.port")),
            None
        );
        assert_eq!(
            extract_pid_from_port_file(Path::new(r"C:\temp\t3-sidecar-0.port")),
            None
        );
    }

    #[test]
    fn resolves_parent_pid_with_expected_precedence() {
        let t3_pf = Path::new(r"C:\temp\t3-sidecar-4242.port");
        let custom_pf = Path::new(r"C:\temp\custom.port");

        assert_eq!(resolve_watch_parent_pid(Some(999), true, Some(t3_pf)), Some(999));
        assert_eq!(resolve_watch_parent_pid(None, true, Some(t3_pf)), Some(4242));
        assert_eq!(resolve_watch_parent_pid(None, false, Some(custom_pf)), None);
        assert_eq!(resolve_watch_parent_pid(None, false, None), None);
        #[cfg(windows)]
        assert!(resolve_watch_parent_pid(None, true, None).is_some());
    }

    #[cfg(windows)]
    #[test]
    fn watchdog_fires_promptly_when_parent_dies_and_immediately_for_dead_pid() {
        use super::spawn_parent_watchdog_with;
        use std::{
            os::windows::process::CommandExt,
            process::{Command, Stdio},
            sync::mpsc,
            time::Duration,
        };
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        // 1. Live parent -> watchdog must wait until killed.
        let mut dummy = Command::new("cmd.exe")
            .args(["/C", "ping -n 30 127.0.0.1 >nul"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .expect("spawn dummy parent");
        let dummy_pid = dummy.id();

        let (tx, rx) = mpsc::channel();
        spawn_parent_watchdog_with(dummy_pid, false, move || {
            let _ = tx.send(());
        });

        assert!(
            rx.recv_timeout(Duration::from_millis(150)).is_err(),
            "watchdog must not fire while parent is alive"
        );
        let _ = dummy.kill();
        let _ = dummy.wait();
        assert!(
            rx.recv_timeout(Duration::from_secs(2)).is_ok(),
            "watchdog must fire promptly after parent exits"
        );

        // 2. Dead / already-exited PID -> watchdog must fire immediately.
        let (tx2, rx2) = mpsc::channel();
        spawn_parent_watchdog_with(u32::MAX - 1, false, move || {
            let _ = tx2.send(());
        });
        assert!(
            rx2.recv_timeout(Duration::from_secs(1)).is_ok(),
            "watchdog must fire immediately for non-existent PID"
        );
    }
}
