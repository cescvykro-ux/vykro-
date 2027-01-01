use crate::process_mgr::capture_command;
use crate::workspace::WorkspaceState;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vykro::package_manager::{Dependency, Lockfile, Manifest, verify_lockfile};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VpmDependencyInfo {
    pub name: String,
    pub requirement: String,
    pub kind: String,
    pub locked_source: Option<String>,
    pub locked_digest: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VpmOverview {
    pub has_manifest: bool,
    pub package_name: Option<String>,
    pub package_version: Option<String>,
    pub application_targets: Option<Vec<String>>,
    pub manifest_error: Option<String>,
    pub dependencies: Vec<VpmDependencyInfo>,
    pub has_lockfile: bool,
    pub lockfile_count: usize,
    pub lockfile_error: Option<String>,
    pub signature_present: bool,
    pub public_key_present: bool,
    pub signature_valid: Option<bool>,
    pub signature_message: Option<String>,
    pub registry_env: Option<String>,
    pub cached_packages: Vec<String>,
    pub reason: Option<String>,
}

pub fn overview(root: &Path) -> VpmOverview {
    let manifest_path = root.join("vykro.toml");
    let has_manifest = manifest_path.is_file();
    let mut result = VpmOverview {
        has_manifest,
        package_name: None,
        package_version: None,
        application_targets: None,
        manifest_error: None,
        dependencies: Vec::new(),
        has_lockfile: false,
        lockfile_count: 0,
        lockfile_error: None,
        signature_present: false,
        public_key_present: false,
        signature_valid: None,
        signature_message: None,
        registry_env: std::env::var("VYKRO_REGISTRY")
            .ok()
            .or_else(|| std::env::var("VYKRO_REGISTRY_URL").ok()),
        cached_packages: Vec::new(),
        reason: None,
    };

    if !has_manifest {
        result.reason = Some(
            "no vykro.toml in the open folder — open a Vykro package to manage dependencies"
                .to_string(),
        );
        return result;
    }

    let mut parsed_manifest_ok = false;
    match Manifest::from_file(&manifest_path) {
        Ok(manifest) => {
            parsed_manifest_ok = true;
            result.package_name = Some(manifest.package.name);
            result.package_version = Some(manifest.package.version);
            result.application_targets = manifest.application.map(|a| a.targets);

            let lock_entries = Lockfile::read(&root.join("vykro.lock")).ok();
            for (name, dep) in &manifest.dependencies {
                let (requirement, kind) = match dep {
                    Dependency::Version(v) => (v.clone(), "version".to_string()),
                    Dependency::Local { path } => (path.clone(), "local".to_string()),
                    Dependency::Git { git, rev } => (
                        rev.as_ref().map(|r| format!("{git} (rev {r})")).unwrap_or_else(|| git.clone()),
                        "git".to_string(),
                    ),
                };
                let locked = lock_entries
                    .as_ref()
                    .and_then(|lf| lf.dependencies.iter().find(|e| e.name == *name));
                result.dependencies.push(VpmDependencyInfo {
                    name: name.clone(),
                    requirement,
                    kind,
                    locked_source: locked.map(|l| l.source.clone()),
                    locked_digest: locked.map(|l| l.digest.clone()),
                });
            }
        }
        Err(err) => {
            result.manifest_error = Some(err);
        }
    }

    let lock_path = root.join("vykro.lock");
    result.has_lockfile = lock_path.is_file();
    if result.has_lockfile {
        match Lockfile::read(&lock_path) {
            Ok(lockfile) => {
                result.lockfile_count = lockfile.dependencies.len();
                let vpm_dir = root.join(".vpm");
                let pub_path = vpm_dir.join("public.key");
                let sig_path = vpm_dir.join("vykro.lock.sig");
                result.public_key_present = pub_path.is_file();
                result.signature_present = sig_path.is_file();
                if result.public_key_present && result.signature_present {
                    let pub_hex = std::fs::read_to_string(&pub_path).unwrap_or_default();
                    let sig_hex = std::fs::read_to_string(&sig_path).unwrap_or_default();
                    match verify_lockfile(&lockfile, sig_hex.trim(), pub_hex.trim()) {
                        Ok(()) => {
                            result.signature_valid = Some(true);
                            result.signature_message = Some("lockfile signature verified".to_string());
                        }
                        Err(err) => {
                            result.signature_valid = Some(false);
                            result.signature_message = Some(err.message);
                        }
                    }
                } else {
                    result.signature_message =
                        Some("lockfile is not signed (run Sign Lockfile to sign locally)".to_string());
                }
            }
            Err(e) => result.lockfile_error = Some(e),
        }
    }

    // Probe optional local package cache under VYKRO_HOME/packages or ~/.vykro/packages.
    let cache_root = std::env::var_os("VYKRO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from))
        .map(|h| h.join(".vykro").join("packages"));
    if let Some(cache_dir) = cache_root
        && let Ok(entries) = std::fs::read_dir(&cache_dir)
    {
        let mut names: Vec<String> = entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        result.cached_packages = names;
    }

    if !parsed_manifest_ok {
        result.reason = result.manifest_error.clone();
    }
    result
}

/// Query real package metadata from `vykro` CLI if a search/list subcommand exists.
/// Currently `vykro` exposes no registry search command; we report that honestly.
pub fn registry_capability_note() -> Option<String> {
    Some(
        "Registry package search is not available in this build of `vykro` (no `vykro search` command). VPM commands (Lock, Install, Add, Remove, Sign, Verify) run the real `vykro` CLI."
            .to_string(),
    )
}

pub fn git_latest_tag(root: &PathBuf, url: &str) -> Result<String, String> {
    // Utility reserved for git-sourced dependency verification; not invoked by UI.
    let _ = (root, url);
    let _ = capture_command(
        &PathBuf::from("git"),
        &["--version".to_string()],
        root,
        Duration::from_secs(2),
    );
    Ok(String::new())
}

#[tauri::command]
pub fn get_vpm_overview(
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<VpmOverview, String> {
    let root = workspace.current_root()?;
    Ok(overview(&root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::temp_test_dir;

    #[test]
    fn vpm_overview_reads_real_manifest_lock_and_detects_signature_validity() {
        let dir = temp_test_dir("vpm_overview");
        assert!(!overview(&dir).has_manifest);

        std::fs::write(
            dir.join("vykro.toml"),
            "[package]\nname = \"sample_app\"\nversion = \"0.1.0\"\n\n[application]\ntargets = [\"native\"]\n\n[dependencies]\n",
        )
        .unwrap();
        let mut ov = overview(&dir);
        assert_eq!(ov.package_name.as_deref(), Some("sample_app"));
        assert_eq!(ov.package_version.as_deref(), Some("0.1.0"));
        assert!(!ov.has_lockfile);
        assert!(ov.manifest_error.is_none());

        // Write lockfile in exact Lockfile TOML format (no serde rename_all on LockEntry).
        std::fs::write(
            dir.join("vykro.lock"),
            "[[dependencies]]\nname = \"demo\"\nsource = \"registry\"\ndigest = \"abc\"\n",
        )
        .unwrap();
        ov = overview(&dir);
        assert!(ov.has_lockfile);
        assert_eq!(ov.lockfile_count, 1);
        assert_eq!(ov.signature_valid, None);

        std::fs::create_dir_all(dir.join(".vpm")).unwrap();
        std::fs::write(dir.join(".vpm").join("public.key"), "bad").unwrap();
        std::fs::write(dir.join(".vpm").join("vykro.lock.sig"), "bad").unwrap();
        ov = overview(&dir);
        assert_eq!(ov.signature_valid, Some(false));
        std::fs::remove_dir_all(&dir).ok();
    }
}
