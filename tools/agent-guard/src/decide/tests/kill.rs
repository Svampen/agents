//! Process-kill commands.

use super::*;

// --- Process-kill commands: `readonly` denies every one outright;
// `git`/`build` allow killing a process by the PID the agent itself
// captured, but not by name, by pattern, or from a pipeline that
// never named a PID/InputObject on the killing stage itself. ---
#[test]
fn readonly_denies_kill_by_pid() {
    assert!(ro("kill 123").is_some());
}
#[test]
fn readonly_denies_kill_signal_pid() {
    assert!(ro("kill -9 123").is_some());
}
#[test]
fn readonly_denies_pkill() {
    assert!(ro("pkill -f node").is_some());
}
#[test]
fn readonly_denies_killall() {
    assert!(ro("killall node").is_some());
}
#[test]
fn readonly_denies_taskkill_by_pid() {
    // Denied for readonly even though the PID-only form is fine for
    // git/build: this role should never stop any process.
    assert!(ro("taskkill /PID 123 /F").is_some());
}
#[test]
fn readonly_denies_stop_process_by_id() {
    assert!(
        decide(
            "readonly",
            "Stop-Process -Id 123",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}
#[test]
fn readonly_denies_stop_process_by_id_list() {
    assert!(
        decide(
            "readonly",
            "Stop-Process -Id 1,2,3 -Force",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}
#[test]
fn readonly_denies_stop_process_alias_spps() {
    assert!(
        decide(
            "readonly",
            "spps -Name notepad",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}
#[test]
fn readonly_denies_kill_as_powershell_alias() {
    assert!(decide("readonly", "kill 123", WCWD, None, &env(&[]), "PowerShell").is_some());
}
#[test]
fn readonly_denies_wmic_process_delete() {
    assert!(ro(r#"wmic process where "name='pwsh.exe'" delete"#).is_some());
}
#[test]
fn readonly_denies_wmic_process_call_terminate() {
    assert!(ro(r#"wmic process where "processid=123" call terminate"#).is_some());
}
#[test]
fn readonly_denies_invoke_cimmethod_terminate() {
    assert!(
            decide(
                "readonly",
                "Get-CimInstance Win32_Process -Filter \"Name='pwsh.exe'\" | Invoke-CimMethod -MethodName Terminate",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
}
#[test]
fn readonly_denies_pkill_wrapped_in_bash_c() {
    assert!(ro(r#"bash -c "pkill -f node""#).is_some());
}

#[test]
fn git_allows_kill_by_pid() {
    assert_eq!(git_role("kill 123"), None);
}
#[test]
fn git_allows_stop_process_by_id() {
    assert_eq!(
        decide(
            "git",
            "Stop-Process -Id 123 -Force",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        ),
        None
    );
}
#[test]
fn git_allows_taskkill_by_pid() {
    assert_eq!(git_role("taskkill /PID 123 /T /F"), None);
}
#[test]
fn git_denies_stop_process_by_name() {
    assert!(
        decide(
            "git",
            "Stop-Process -Name pwsh",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}
#[test]
fn git_denies_stop_process_pipeline_without_id() {
    assert!(
        decide(
            "git",
            "Get-Process pwsh | Stop-Process",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}
#[test]
fn git_denies_taskkill_im() {
    assert!(git_role("taskkill /IM notepad.exe /F").is_some());
}
#[test]
fn git_denies_taskkill_fi_filter() {
    assert!(git_role(r#"taskkill /FI "IMAGENAME eq notepad.exe""#).is_some());
}
#[test]
fn git_denies_pkill() {
    assert!(git_role("pkill -f node").is_some());
}
#[test]
fn git_denies_killall() {
    assert!(git_role("killall node").is_some());
}
#[test]
fn git_denies_wmic_process_terminate() {
    assert!(git_role(r#"wmic process where "processid=123" call terminate"#).is_some());
}

#[test]
fn build_allows_kill_by_pid() {
    assert_eq!(build("kill 123", CWD), None);
}
#[test]
fn build_allows_kill_by_pid_variable() {
    assert_eq!(build("kill $pid", CWD), None);
}
#[test]
fn build_allows_stop_process_by_id_list() {
    assert_eq!(
        decide(
            "build",
            "Stop-Process -Id 1,2,3 -Force",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        ),
        None
    );
}
#[test]
fn build_allows_stop_process_sequenced_after_capturing_pid() {
    // Not a pipeline, and no -Name/-ProcessName: the by-PID exception
    // still applies when the PID was captured in an earlier command.
    assert_eq!(
        decide(
            "build",
            "$p = Get-Process -Id 123; Stop-Process -InputObject $p",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        ),
        None
    );
}
#[test]
fn build_denies_incident_shape_get_process_where_stop_process() {
    assert!(
        decide(
            "build",
            "Get-Process powershell,pwsh | Where-Object {$_.CPU -gt 0} | Stop-Process -Force",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}
#[test]
fn build_denies_stop_process_by_processname_alias() {
    assert!(
        decide(
            "build",
            "Stop-Process -ProcessName pwsh",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}
#[test]
fn build_denies_taskkill_im_lowercase_dash() {
    assert!(build("taskkill -im notepad.exe -f", CWD).is_some());
}
#[test]
fn build_denies_taskkill_fi_filter() {
    assert!(build(r#"taskkill /FI "IMAGENAME eq notepad.exe""#, CWD).is_some());
}
#[test]
fn build_denies_pkill_wrapped_in_timeout() {
    assert!(build("timeout 5 pkill -f node", CWD).is_some());
}
#[test]
fn build_denies_killall() {
    assert!(build("killall node", CWD).is_some());
}
#[test]
fn build_denies_wmic_process_delete() {
    assert!(build(r#"wmic process where "name='pwsh.exe'" delete"#, CWD).is_some());
}
