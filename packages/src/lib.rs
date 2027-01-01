//! Vykro Package Manager (VPM) core.
//!
//! Manifest parsing, SemVer dependency resolution, local filesystem registry,
//! lockfile read/write, and Ed25519 lock signing & verification.

use ed25519_dalek::{Signer, SigningKey, Verifier, VerifyingKey};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Manifest {
    pub package: Package,
    #[serde(default)]
    pub dependencies: BTreeMap<String, Dependency>,
    #[serde(default)]
    pub application: Option<Application>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Application {
    pub targets: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Dependency {
    Version(String),
    Local { path: String },
    Git { git: String, rev: Option<String> },
}

impl Manifest {
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("could not read '{}': {error}", path.display()))?;
        toml::from_str(&text).map_err(|error| format!("invalid '{}': {error}", path.display()))
    }

    pub fn dependency_count(&self) -> usize {
        self.dependencies.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SemVer {
    pub fn parse(text: &str) -> Result<Self, String> {
        let parts: Vec<&str> = text.split('.').collect();
        if parts.len() != 3 {
            return Err(format!("invalid semantic version '{text}'"));
        }
        let major = parts[0]
            .parse::<u64>()
            .map_err(|_| format!("invalid major version in '{text}'"))?;
        let minor = parts[1]
            .parse::<u64>()
            .map_err(|_| format!("invalid minor version in '{text}'"))?;
        let patch = parts[2]
            .parse::<u64>()
            .map_err(|_| format!("invalid patch version in '{text}'"))?;
        Ok(Self {
            major,
            minor,
            patch,
        })
    }

    pub fn matches(&self, requirement: &str) -> bool {
        let requirement = requirement.trim();
        if let Ok(exact) = SemVer::parse(requirement) {
            return self == &exact;
        }
        if let Some(range) = requirement.strip_prefix("^") {
            if let Ok(base) = SemVer::parse(range.trim()) {
                let upper = if base.major > 0 {
                    SemVer {
                        major: base.major + 1,
                        minor: 0,
                        patch: 0,
                    }
                } else if base.minor > 0 {
                    SemVer {
                        major: 0,
                        minor: base.minor + 1,
                        patch: 0,
                    }
                } else {
                    SemVer {
                        major: 0,
                        minor: 0,
                        patch: base.patch + 1,
                    }
                };
                return *self >= base && *self < upper;
            }
        }
        if let Some(range) = requirement.strip_prefix("~") {
            if let Ok(base) = SemVer::parse(range.trim()) {
                let upper = SemVer {
                    major: base.major,
                    minor: base.minor + 1,
                    patch: 0,
                };
                return *self >= base && *self < upper;
            }
        }
        if let Some(prefix) = requirement.strip_suffix('*') {
            let parts: Vec<&str> = prefix.trim_end_matches('.').split('.').collect();
            return match parts.as_slice() {
                ["*"] => true,
                [major, ..] => major.parse::<u64>().ok() == Some(self.major),
                _ => false,
            };
        }
        false
    }
}

impl std::fmt::Display for SemVer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

pub struct LocalRegistry {
    root: PathBuf,
}

impl LocalRegistry {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, String> {
        let root = root.as_ref();
        if !root.is_dir() {
            return Err(format!(
                "local registry '{}' is not a directory",
                root.display()
            ));
        }
        Ok(Self {
            root: root.to_path_buf(),
        })
    }

    pub fn resolve(&self, name: &str, requirement: &str) -> Result<(SemVer, PathBuf), String> {
        let package_root = self.root.join(name);
        if !package_root.is_dir() {
            return Err(format!("package '{name}' was not found in local registry"));
        }
        let mut candidates = Vec::new();
        for entry in std::fs::read_dir(&package_root).map_err(|error| {
            format!("could not inspect local registry package '{name}': {error}")
        })? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            if path.is_dir() {
                let manifest_path = path.join("vykro.toml");
                if manifest_path.is_file() {
                    if let Ok(manifest) = Manifest::from_file(&manifest_path) {
                        if let Ok(version) = SemVer::parse(&manifest.package.version) {
                            if version.matches(requirement) {
                                candidates.push((version, path));
                            }
                        }
                    }
                }
            }
        }
        candidates.sort_by(|left, right| right.0.cmp(&left.0));
        candidates
            .into_iter()
            .next()
            .ok_or_else(|| format!("no package '{name}' in local registry matches '{requirement}'"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LockEntry {
    pub name: String,
    pub source: String,
    pub digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Lockfile {
    pub dependencies: Vec<LockEntry>,
}

impl Lockfile {
    pub fn resolve(root: &Path, manifest: &Manifest) -> Result<Self, String> {
        let mut dependencies = Vec::new();
        for (name, dependency) in &manifest.dependencies {
            match dependency {
                Dependency::Version(version) => {
                    SemVer::parse(version)
                        .map_err(|error| format!("dependency '{name}': {error}"))?;
                    if let Ok(registry_root) = std::env::var("VYKRO_REGISTRY") {
                        let registry = LocalRegistry::open(Path::new(&registry_root))?;
                        let resolved = registry.resolve(name, version)?;
                        dependencies.push(LockEntry {
                            name: name.clone(),
                            source: format!("registry:{}:{}", registry_root, resolved.0),
                            digest: sha256_path(&resolved.1)?,
                        });
                    } else {
                        dependencies.push(LockEntry {
                            name: name.clone(),
                            source: format!("registry:{} (not downloaded)", version),
                            digest: "unresolved".to_string(),
                        });
                    }
                }

                Dependency::Local { path } => {
                    let dependency_root = root.join(path);
                    let canonical = dependency_root.canonicalize().map_err(|error| {
                        format!(
                            "local dependency '{name}' at '{}': {error}",
                            dependency_root.display()
                        )
                    })?;
                    let dependency_manifest = canonical.join("vykro.toml");
                    if !dependency_manifest.is_file() {
                        return Err(format!(
                            "local dependency '{name}' has no vykro.toml at '{}'",
                            dependency_manifest.display()
                        ));
                    }
                    let resolved = Manifest::from_file(&dependency_manifest)?;
                    SemVer::parse(&resolved.package.version)
                        .map_err(|error| format!("local dependency '{name}': {error}"))?;
                    dependencies.push(LockEntry {
                        name: name.clone(),
                        source: format!("local:{}", canonical.display()),
                        digest: sha256_path(&canonical)?,
                    });
                }
                Dependency::Git { git, rev } => {
                    if git.trim().is_empty() {
                        return Err(format!("Git dependency '{name}' has an empty repository"));
                    }
                    let cache = root.join(".vykro").join("git").join(name);
                    std::fs::create_dir_all(cache.parent().unwrap_or(root))
                        .map_err(|error| format!("could not create Git cache: {error}"))?;
                    if cache.join(".git").is_dir() {
                        let status = std::process::Command::new("git")
                            .args(["-C"])
                            .arg(&cache)
                            .arg("fetch")
                            .arg("--force")
                            .arg("--tags")
                            .arg("origin")
                            .status();
                        if !status.is_ok_and(|status| status.success()) {
                            return Err(format!("could not fetch Git dependency '{name}'"));
                        }
                    } else {
                        let status = std::process::Command::new("git")
                            .args(["clone", "--depth", "1"])
                            .arg(git)
                            .arg(&cache)
                            .status();
                        if !status.is_ok_and(|status| status.success()) {
                            return Err(format!("could not clone Git dependency '{name}'"));
                        }
                    }
                    if let Some(rev) = rev {
                        let status = std::process::Command::new("git")
                            .args(["-C"])
                            .arg(&cache)
                            .arg("checkout")
                            .arg("--detach")
                            .arg(rev)
                            .status();
                        if !status.is_ok_and(|status| status.success()) {
                            return Err(format!(
                                "could not checkout revision '{rev}' for '{name}'"
                            ));
                        }
                    }
                    let digest = sha256_path(&cache)?;
                    dependencies.push(LockEntry {
                        name: name.clone(),
                        source: format!(
                            "git:{git}{}",
                            rev.as_ref()
                                .map(|rev| format!("#{rev}"))
                                .unwrap_or_default()
                        ),
                        digest,
                    });
                }
            }
        }
        dependencies.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(Self { dependencies })
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        let text = toml::to_string_pretty(self)
            .map_err(|error| format!("could not serialize lockfile: {error}"))?;
        std::fs::write(path, text)
            .map_err(|error| format!("could not write '{}': {error}", path.display()))
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("could not read '{}': {error}", path.display()))?;
        toml::from_str(&text).map_err(|error| format!("invalid '{}': {error}", path.display()))
    }
}

#[derive(Debug)]
pub struct PackageSignatureError {
    pub message: String,
}

pub fn generate_signing_key() -> SigningKey {
    SigningKey::generate(&mut OsRng)
}

pub fn sign_lockfile(lockfile: &Lockfile, signing_key: &SigningKey) -> (String, String) {
    let encoded = toml::to_string_pretty(lockfile).unwrap_or_default();
    let signature = signing_key.sign(encoded.as_bytes());
    (
        hex::encode(signature.to_bytes()),
        hex::encode(signing_key.verifying_key().to_bytes()),
    )
}

pub fn verify_lockfile(
    lockfile: &Lockfile,
    signature_hex: &str,
    public_key_hex: &str,
) -> Result<(), PackageSignatureError> {
    let public_bytes = hex::decode(public_key_hex).map_err(|error| PackageSignatureError {
        message: format!("invalid public key: {error}"),
    })?;
    let public_array: [u8; 32] = public_bytes.try_into().map_err(|_| PackageSignatureError {
        message: "public key must contain 32 bytes".to_string(),
    })?;
    let public_key =
        VerifyingKey::from_bytes(&public_array).map_err(|error| PackageSignatureError {
            message: format!("invalid public key: {error}"),
        })?;
    let signature_bytes = hex::decode(signature_hex).map_err(|error| PackageSignatureError {
        message: format!("invalid signature: {error}"),
    })?;
    let signature_array: [u8; 64] =
        signature_bytes
            .try_into()
            .map_err(|_| PackageSignatureError {
                message: "signature must contain 64 bytes".to_string(),
            })?;
    let signature = ed25519_dalek::Signature::from_bytes(&signature_array);
    let encoded = toml::to_string_pretty(lockfile).map_err(|error| PackageSignatureError {
        message: format!("could not encode lockfile: {error}"),
    })?;
    public_key
        .verify(encoded.as_bytes(), &signature)
        .map_err(|error| PackageSignatureError {
            message: format!("lockfile signature verification failed: {error}"),
        })
}

fn sha256_path(path: &Path) -> Result<String, String> {
    let mut files = Vec::new();
    collect_files(path, &mut files)?;
    let mut hasher = Sha256::new();
    for file in files {
        let relative = file.strip_prefix(path).map_err(|error| error.to_string())?;
        let relative = relative.to_string_lossy().replace('\\', "/");
        hasher.update(relative.as_bytes());
        let contents = std::fs::read(&file)
            .map_err(|error| format!("could not hash '{}': {error}", file.display()))?;
        hasher.update(contents);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn collect_files(directory: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in std::fs::read_dir(directory)
        .map_err(|error| format!("could not read '{}': {error}", directory.display()))?
    {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|name| name.to_str()) != Some("target") {
                collect_files(&path, files)?;
            }
        } else {
            files.push(path);
        }
    }
    files.sort();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parses_manifest_and_dependencies() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("vykro-{unique}.toml"));
        std::fs::write(
            &path,
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[dependencies]\ncore = \"1.0.0\"\nlocal = { path = \"../local\" }\n",
        )
        .expect("manifest should be writable");
        let manifest = Manifest::from_file(&path).expect("manifest should parse");
        assert_eq!(manifest.package.name, "demo");
        assert_eq!(manifest.dependency_count(), 2);
        std::fs::remove_file(path).expect("temp manifest should be removable");
    }

    #[test]
    fn parses_semantic_versions_and_exact_matches() {
        let version = SemVer::parse("1.2.3").unwrap();
        assert_eq!(
            version,
            SemVer {
                major: 1,
                minor: 2,
                patch: 3
            }
        );
        assert!(version.matches("1.2.3"));
        assert!(version.matches("1.*"));
        assert!(!version.matches("2.*"));
        assert!(SemVer::parse("1.2").is_err());
    }

    #[test]
    fn parses_caret_and_tilde_ranges() {
        let version = SemVer::parse("1.4.2").unwrap();
        assert!(version.matches("^1.2.0"));
        assert!(!version.matches("^2.0.0"));
        assert!(version.matches("~1.4.0"));
        assert!(!version.matches("~1.3.0"));
        assert!(SemVer::parse("0.2.9").unwrap().matches("^0.2.3"));
        assert!(!SemVer::parse("0.3.0").unwrap().matches("^0.2.3"));
    }

    #[test]
    fn resolves_and_hashes_local_dependency() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("vykro-vpm-{unique}"));
        let dependency = root.join("dependency");
        std::fs::create_dir_all(&dependency).unwrap();
        std::fs::write(
            dependency.join("vykro.toml"),
            "[package]\nname = \"local-core\"\nversion = \"1.2.0\"\n",
        )
        .unwrap();
        let manifest = Manifest {
            package: Package {
                name: "app".to_string(),
                version: "0.1.0".to_string(),
            },
            dependencies: BTreeMap::from([(
                "local-core".to_string(),
                Dependency::Local {
                    path: "dependency".to_string(),
                },
            )]),
            application: None,
        };
        let lockfile = Lockfile::resolve(&root, &manifest).unwrap();
        assert_eq!(lockfile.dependencies.len(), 1);
        assert!(lockfile.dependencies[0].digest.len() == 64);
        let lock_path = root.join("vykro.lock");
        lockfile.write(&lock_path).unwrap();
        assert_eq!(Lockfile::read(&lock_path).unwrap(), lockfile);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn resolves_highest_matching_local_registry_version() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let registry = std::env::temp_dir().join(format!("vykro-registry-{unique}"));
        for (directory, version) in [("1.2.0", "1.2.0"), ("1.4.0", "1.4.0")] {
            let package = registry.join("demo").join(directory);
            std::fs::create_dir_all(&package).unwrap();
            std::fs::write(
                package.join("vykro.toml"),
                format!("[package]\nname = \"demo\"\nversion = \"{version}\"\n"),
            )
            .unwrap();
        }
        let local_registry = LocalRegistry::open(&registry).unwrap();
        let (resolved, path) = local_registry.resolve("demo", "^1.0.0").unwrap();
        assert_eq!(
            resolved,
            SemVer {
                major: 1,
                minor: 4,
                patch: 0
            }
        );
        assert!(path.ends_with("1.4.0"));
        std::fs::remove_dir_all(registry).unwrap();
    }

    #[test]
    fn signs_and_verifies_lockfile() {
        let lockfile = Lockfile {
            dependencies: vec![LockEntry {
                name: "demo".to_string(),
                source: "local:demo".to_string(),
                digest: "a".repeat(64),
            }],
        };
        let signing_key = generate_signing_key();
        let (signature, public_key) = sign_lockfile(&lockfile, &signing_key);
        assert!(verify_lockfile(&lockfile, &signature, &public_key).is_ok());
        let mut changed = lockfile.clone();
        changed.dependencies[0].digest = "b".repeat(64);
        assert!(verify_lockfile(&changed, &signature, &public_key).is_err());
    }
}
