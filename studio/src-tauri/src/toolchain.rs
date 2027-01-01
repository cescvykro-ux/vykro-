use crate::paths::{find_on_path, find_vykro_bin};
use serde::Serialize;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellInfo {
    pub id: String,
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolchainReport {
    pub vykro_bin: Option<String>,
    pub vykro_version: Option<String>,
    pub vykro_ready: bool,
    pub vcvars: Option<String>,
    pub linker: Option<String>,
    pub native_ready: bool,
    pub native_error: Option<String>,
    pub node_bin: Option<String>,
    pub node_version: Option<String>,
    pub git_bin: Option<String>,
    pub git_version: Option<String>,
    pub python_bin: Option<String>,
    pub adb_bin: Option<String>,
    pub android_sdk: Option<String>,
    pub webview2_present: bool,
    pub shells: Vec<ShellInfo>,
}

pub fn run_short_version(program: &PathBuf, flag: &str) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.arg(flag);
    configure_no_window(&mut cmd);
    let output = cmd.output().ok()?;
    if output.status.success() {
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if text.is_empty() {
            Some(String::from_utf8_lossy(&output.stderr).trim().to_string())
        } else {
            Some(text.lines().next().unwrap_or("").to_string())
        }
    } else {
        None
    }
}

pub fn configure_no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

/// Runs a short command with a bounded timeout, killing it if it overruns.
pub fn run_bounded(program: &PathBuf, args: &[&str], cwd: Option<&std::path::Path>, timeout: Duration) -> std::io::Result<std::process::Output> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    configure_no_window(&mut cmd);
    let mut child = cmd.spawn()?;
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            // Drain remaining buffered output safely now that process exited (pipes small enough for short probes).
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            use std::io::Read;
            if let Some(mut out) = child.stdout.take() {
                let _ = out.read_to_end(&mut stdout);
            }
            if let Some(mut err) = child.stderr.take() {
                let _ = err.read_to_end(&mut stderr);
            }
            return Ok(std::process::Output {
                status,
                stdout,
                stderr,
            });
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("process '{}' exceeded {} ms timeout", program.display(), timeout.as_millis()),
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn detect_shells() -> Vec<ShellInfo> {
    let mut shells = Vec::new();
    #[cfg(windows)]
    {
        if let Some(ps) = find_on_path("powershell") {
            shells.push(ShellInfo {
                id: "powershell".to_string(),
                label: "Windows PowerShell".to_string(),
                program: ps.to_string_lossy().to_string(),
                args: vec!["-NoLogo".to_string()],
            });
        }
        if let Some(comspec) = std::env::var_os("COMSPEC")
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .or_else(|| {
                std::env::var_os("WINDIR")
                    .map(|w| PathBuf::from(w).join("System32").join("cmd.exe"))
                    .filter(|p| p.is_file())
            })
        {
            shells.push(ShellInfo {
                id: "cmd".to_string(),
                label: "Command Prompt".to_string(),
                program: comspec.to_string_lossy().to_string(),
                args: Vec::new(),
            });
        }
        for git_bash in [
            PathBuf::from(r"C:\Program Files\Git\bin\bash.exe"),
            PathBuf::from(r"C:\Program Files (x86)\Git\bin\bash.exe"),
        ] {
            if git_bash.is_file() {
                shells.push(ShellInfo {
                    id: "bash".to_string(),
                    label: "Git Bash".to_string(),
                    program: git_bash.to_string_lossy().to_string(),
                    args: vec!["--login".to_string(), "-i".to_string()],
                });
                break;
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(user_shell) = std::env::var_os("SHELL").map(PathBuf::from).filter(|p| p.is_file()) {
            let label = user_shell
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "Shell".to_string());
            shells.push(ShellInfo {
                id: "default".to_string(),
                label,
                program: user_shell.to_string_lossy().to_string(),
                args: Vec::new(),
            });
        }
        for candidate in ["/bin/bash", "/bin/sh"] {
            let p = PathBuf::from(candidate);
            if p.is_file() && !shells.iter().any(|s| s.program == candidate) {
                shells.push(ShellInfo {
                    id: candidate.to_string(),
                    label: candidate.to_string(),
                    program: candidate.to_string(),
                    args: Vec::new(),
                });
            }
        }
    }
    shells
}

pub fn probe_toolchain() -> ToolchainReport {
    let vykro_bin = find_vykro_bin();
    let vykro_version = vykro_bin
        .as_ref()
        .and_then(|bin| run_bounded(bin, &["--version"], None, Duration::from_secs(8)).ok())
        .and_then(|out| {
            out.status
                .success()
                .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        });
    let vykro_ready = vykro_version.is_some();

    let (vcvars, linker, native_ready, native_error) =
        match vykro::backend::cranelift::probe_native_toolchain() {
            Ok(tc) => (
                Some(tc.vcvars.to_string_lossy().to_string()),
                Some(tc.linker.to_string_lossy().to_string()),
                true,
                None,
            ),
            Err(err) => (None, None, false, Some(err.message)),
        };

    let node_bin = find_on_path("node");
    let node_version = node_bin.as_ref().and_then(|p| run_short_version(p, "--version"));
    let git_bin = find_on_path("git");
    let git_version = git_bin.as_ref().and_then(|p| run_short_version(p, "--version"));
    let python_bin = find_on_path("python")
        .or_else(|| find_on_path("python3"))
        .map(|p| p.to_string_lossy().to_string());
    let adb_bin = find_on_path("adb")
        .or_else(|| {
            std::env::var_os("ANDROID_HOME")
                .map(PathBuf::from)
                .map(|sdk| sdk.join("platform-tools").join(crate::paths::exe_name("adb")))
                .filter(|p| p.is_file())
        })
        .map(|p| p.to_string_lossy().to_string());
    let android_sdk = std::env::var_os("ANDROID_HOME")
        .or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))
        .map(|s| PathBuf::from(s).to_string_lossy().to_string());

    let webview2_present = cfg!(windows)
        && [
            r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application",
            r"C:\Program Files\Microsoft\EdgeWebView\Application",
        ]
        .iter()
        .any(|p| PathBuf::from(p).is_dir());

    ToolchainReport {
        vykro_bin: vykro_bin.map(|p| p.to_string_lossy().to_string()),
        vykro_version,
        vykro_ready,
        vcvars,
        linker,
        native_ready,
        native_error,
        node_bin: node_bin.map(|p| p.to_string_lossy().to_string()),
        node_version,
        git_bin: git_bin.map(|p| p.to_string_lossy().to_string()),
        git_version,
        python_bin,
        adb_bin,
        android_sdk,
        webview2_present,
        shells: detect_shells(),
    }
}

#[tauri::command]
pub async fn get_toolchain_report() -> Result<ToolchainReport, String> {
    tauri::async_runtime::spawn_blocking(probe_toolchain)
        .await
        .map_err(|e| format!("toolchain probe task failed: {e}"))
}

#[tauri::command]
pub fn list_available_shells() -> Vec<ShellInfo> {
    detect_shells()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidDeviceProbe {
    pub adb_path: Option<String>,
    pub ran_adb: bool,
    pub devices: Vec<String>,
    pub message: String,
}

#[tauri::command]
pub async fn probe_android_devices() -> Result<AndroidDeviceProbe, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let adb = find_on_path("adb").or_else(|| {
            std::env::var_os("ANDROID_HOME")
                .map(PathBuf::from)
                .map(|sdk| sdk.join("platform-tools").join(crate::paths::exe_name("adb")))
                .filter(|p| p.is_file())
        });
        let Some(adb_path) = adb else {
            return AndroidDeviceProbe {
                adb_path: None,
                ran_adb: false,
                devices: Vec::new(),
                message: "Android platform-tools `adb` was not found on PATH or in ANDROID_HOME — no Android device probe available.".to_string(),
            };
        };
        let path_str = adb_path.to_string_lossy().to_string();
        match run_bounded(&adb_path, &["devices"], None, Duration::from_secs(8)) {
            Ok(out) => {
                let text = String::from_utf8_lossy(&out.stdout);
                let mut devices = Vec::new();
                for line in text.lines().skip(1) {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if let Some((serial, state)) = trimmed.split_once(char::is_whitespace)
                        && state.trim() == "device"
                    {
                        devices.push(serial.to_string());
                    }
                }
                let devices_is_empty = devices.is_empty();
                let devices_len = devices.len();
                AndroidDeviceProbe {
                    adb_path: Some(path_str),
                    ran_adb: true,
                    devices,
                    message: if devices_is_empty {
                        "adb ran successfully; 0 authorized Android devices attached.".to_string()
                    } else {
                        format!("adb reported {} attached device(s).", devices_len)
                    },
                }
            }
            Err(e) => AndroidDeviceProbe {
                adb_path: Some(path_str),
                ran_adb: false,
                devices: Vec::new(),
                message: format!("could not execute `adb devices`: {e}"),
            },
        }
    })
    .await
    .map_err(|e| format!("Android device probe task failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_reports_truthful_consistent_flags() {
        let report = probe_toolchain();
        assert_eq!(report.vykro_ready, report.vykro_version.is_some());
        if report.native_ready {
            assert!(report.vcvars.is_some() && report.linker.is_some());
        } else {
            assert!(report.native_error.is_some());
        }
        assert!(!report.shells.is_empty(), "at least one real OS shell should be detected");
    }
}
