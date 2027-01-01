use std::path::{Path, PathBuf};

/// Canonicalizes a path and strips the Windows `\\?\` verbatim prefix so string
/// comparisons and URI conversions behave predictably across Windows APIs.
pub fn canonical_clean(path: &Path) -> std::io::Result<PathBuf> {
    let canonical = std::fs::canonicalize(path)?;
    Ok(strip_verbatim(&canonical))
}

pub fn strip_verbatim(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

pub fn normalize_key(path: &Path) -> String {
    strip_verbatim(path)
        .to_string_lossy()
        .replace('/', "\\")
        .to_lowercase()
}

pub fn path_eq(a: &Path, b: &Path) -> bool {
    normalize_key(a) == normalize_key(b)
}

pub fn is_within(root: &Path, target: &Path) -> bool {
    let root_key = normalize_key(root);
    let target_key = normalize_key(target);
    target_key == root_key
        || target_key
            .strip_prefix(&root_key)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// Percent-encodes an absolute path into a standard `file://` URI for LSP/DAP.
pub fn path_to_file_uri(path: &Path) -> String {
    let clean = strip_verbatim(path);
    let raw = clean.to_string_lossy().replace('\\', "/");
    let prefixed = if raw.starts_with('/') {
        raw
    } else {
        format!("/{raw}")
    };
    let mut out = String::from("file://");
    for byte in prefixed.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '/' | ':' | '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let mut percent_decoded = Vec::new();
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            let value = u8::from_str_radix(hex, 16).ok()?;
            percent_decoded.push(value);
            i += 3;
        } else {
            percent_decoded.push(bytes[i]);
            i += 1;
        }
    }
    let decoded = String::from_utf8(percent_decoded).ok()?;
    #[cfg(windows)]
    {
        let trimmed = decoded.trim_start_matches('/');
        if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
            return Some(PathBuf::from(trimmed.replace('/', "\\")));
        }
    }
    Some(PathBuf::from(decoded))
}

pub fn find_on_path(exe_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let base = PathBuf::from(exe_name);
    if base.is_absolute() || exe_name.contains('\\') || exe_name.contains('/') {
        return base.is_file().then_some(base);
    }
    for dir in std::env::split_paths(&path_var) {
        #[cfg(windows)]
        {
            let candidate = dir.join(format!("{exe_name}.exe"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        #[cfg(not(windows))]
        {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Resolves the authoritative `vykro` compiler executable without any shell.
pub fn find_vykro_bin() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("VYKRO_BIN") {
        let candidate = PathBuf::from(custom);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let exe = exe_name("vykro");
    let mut search_roots: Vec<PathBuf> = Vec::new();
    if let Ok(current) = std::env::current_exe()
        && let Some(dir) = current.parent()
    {
        // Side-by-side bundled binary (target/release/vykro.exe next to Studio).
        let direct = dir.join(&exe);
        if direct.is_file() {
            return Some(direct);
        }
        for ancestor in dir.ancestors() {
            search_roots.push(ancestor.to_path_buf());
        }
    }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for ancestor in manifest_dir.ancestors() {
        search_roots.push(ancestor.to_path_buf());
    }
    for root in &search_roots {
        for profile in ["release", "debug"] {
            let candidate = root.join("target").join(profile).join(&exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    find_on_path("vykro")
}

#[cfg(test)]
pub fn temp_test_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "vykro_studio_test_{tag}_{}_{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uri_roundtrip_handles_spaces_and_drive_letters() {
        let path = PathBuf::from(if cfg!(windows) {
            r"C:\Users\Some One\project\main.vyk"
        } else {
            "/tmp/Some One/main.vyk"
        });
        let uri = path_to_file_uri(&path);
        assert!(uri.starts_with("file:///"));
        let back = file_uri_to_path(&uri).unwrap();
        assert_eq!(normalize_key(&back), normalize_key(&path));
    }

    #[test]
    fn is_within_rejects_sibling_prefix_tricks() {
        let root = PathBuf::from(if cfg!(windows) { r"C:\work\app" } else { "/work/app" });
        let sibling = PathBuf::from(if cfg!(windows) { r"C:\work\app2\x.vyk" } else { "/work/app2/x.vyk" });
        let inside = PathBuf::from(if cfg!(windows) { r"C:\work\app\src\x.vyk" } else { "/work/app/src/x.vyk" });
        assert!(is_within(&root, &inside));
        assert!(!is_within(&root, &sibling));
        assert!(is_within(&root, &root));
    }
}
