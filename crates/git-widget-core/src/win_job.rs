//! Win32 Job Object guard that terminates an entire child process tree on drop.

#[cfg(windows)]
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        },
        Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE},
    },
};

#[cfg(windows)]
pub struct ChildJobGuard(HANDLE);

#[cfg(windows)]
unsafe impl Send for ChildJobGuard {}
#[cfg(windows)]
unsafe impl Sync for ChildJobGuard {}

#[cfg(windows)]
impl Drop for ChildJobGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = TerminateJobObject(self.0, 1);
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(not(windows))]
pub struct ChildJobGuard;

/// Assigns `pid` to a kill-on-close Win32 Job Object so dropping the returned guard
/// terminates the process and every descendant process (`mingw64\bin\git.exe`, `ssh.exe`, etc.).
/// Returns `None` gracefully if the process already exited or job assignment is unavailable.
#[cfg(windows)]
pub fn assign_child_to_kill_on_drop_job(pid: u32) -> Option<ChildJobGuard> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let job = CreateJobObjectW(None, None).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if ok.is_err() {
            let _ = CloseHandle(job);
            return None;
        }
        let Ok(proc_handle) = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, false, pid) else {
            let _ = CloseHandle(job);
            return None;
        };
        let assign_res = AssignProcessToJobObject(job, proc_handle);
        let _ = CloseHandle(proc_handle);
        if assign_res.is_err() {
            let _ = CloseHandle(job);
            return None;
        }
        Some(ChildJobGuard(job))
    }
}

#[cfg(not(windows))]
pub fn assign_child_to_kill_on_drop_job(_pid: u32) -> Option<ChildJobGuard> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::assign_child_to_kill_on_drop_job;
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    use windows::Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0},
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    #[test]
    fn dropping_job_guard_kills_child_and_grandchild() {
        let dir = tempfile::tempdir().expect("tempdir");
        let pid_file = dir.path().join("grandchild.pid");
        let ps_cmd = format!(
            "$p = Start-Process -FilePath ping.exe -ArgumentList '-n','30','127.0.0.1' -WindowStyle Hidden -PassThru; Set-Content -Path '{}' -Value $p.Id; Start-Sleep -Seconds 30",
            pid_file.display()
        );
        let child = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .expect("spawn powershell");

        struct KillOnPanic(Option<std::process::Child>, Option<u32>);
        impl Drop for KillOnPanic {
            fn drop(&mut self) {
                if let Some(gp) = self.1 {
                    let _ = Command::new("taskkill")
                        .args(["/F", "/T", "/PID", &gp.to_string()])
                        .creation_flags(CREATE_NO_WINDOW)
                        .output();
                }
                if let Some(ref mut c) = self.0 {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
        }

        let pid = child.id();
        let mut cleanup = KillOnPanic(Some(child), None);

        let job = assign_child_to_kill_on_drop_job(pid)
            .expect("expected Some(ChildJobGuard) on Windows");

        // Wait up to 15s for grandchild ping.exe PID file.
        let start = Instant::now();
        let mut grandchild_pid: Option<u32> = None;
        while start.elapsed() < Duration::from_secs(15) {
            if let Ok(raw) = std::fs::read_to_string(&pid_file) {
                if let Ok(parsed) = raw.trim().parse::<u32>() {
                    grandchild_pid = Some(parsed);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let gp = grandchild_pid.expect("grandchild PID file should be written");
        cleanup.1 = Some(gp);

        let child_handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }
            .expect("open child for wait");
        let gc_handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, gp) }
            .expect("open grandchild for wait");

        drop(job);

        let child_wait = unsafe { WaitForSingleObject(child_handle, 5000) };
        let gc_wait = unsafe { WaitForSingleObject(gc_handle, 5000) };
        unsafe {
            let _ = CloseHandle(child_handle);
            let _ = CloseHandle(gc_handle);
        }
        assert_eq!(child_wait, WAIT_OBJECT_0, "dropping ChildJobGuard must terminate child promptly");
        assert_eq!(gc_wait, WAIT_OBJECT_0, "dropping ChildJobGuard must terminate grandchild promptly");

        if let Some(mut c) = cleanup.0.take() {
            let status = c.wait().expect("reap child");
            assert!(!status.success());
        }
        cleanup.1 = None;
    }

    #[test]
    fn assign_job_returns_none_for_invalid_pid() {
        assert!(assign_child_to_kill_on_drop_job(u32::MAX - 1).is_none());
    }
}
