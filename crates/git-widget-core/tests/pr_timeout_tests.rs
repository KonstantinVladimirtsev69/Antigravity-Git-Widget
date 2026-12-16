use git_widget_core::github_prs::{build_prs_curl_args, wait_command_output_with_timeout};
use std::{process::Stdio, time::{Duration, Instant}};
use tokio::process::Command;

#[test]
fn prs_curl_args_enforce_connect_and_max_timeouts() {
    let args = build_prs_curl_args("https://api.github.com/repos/a/b/pulls?state=open&per_page=15", true);
    assert!(args.windows(2).any(|w| w[0] == "--connect-timeout" && w[1].parse::<u64>().is_ok_and(|s| s <= 10)));
    assert!(args.windows(2).any(|w| w[0] == "--max-time" && w[1].parse::<u64>().is_ok_and(|s| s <= 15)));
    assert!(args.windows(2).any(|w| w[0] == "-K" && w[1] == "-"));
}

#[tokio::test]
async fn hung_subprocess_times_out_promptly_instead_of_blocking_forever() {
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 10"]);
        c
    } else {
        let mut c = Command::new("sleep");
        c.arg("10");
        c
    };
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let child = cmd.spawn().expect("spawn sleep process");
    let start = Instant::now();
    let out = wait_command_output_with_timeout(child, None, Duration::from_millis(150)).await;
    let elapsed = start.elapsed();

    assert!(out.is_none(), "expected None when subprocess exceeds timeout");
    assert!(elapsed < Duration::from_secs(3), "timeout took too long: {elapsed:?}");
}
