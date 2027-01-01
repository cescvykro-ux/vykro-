use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum FileError {
    OutsideAllowedRoot(PathBuf),
    Io(std::io::Error),
}

pub struct AllowedRoot {
    root: PathBuf,
}

impl AllowedRoot {
    pub fn new(root: impl Into<PathBuf>) -> std::io::Result<Self> {
        Ok(Self {
            root: fs::canonicalize(root.into())?,
        })
    }

    pub fn read_text(&self, relative: &Path) -> Result<String, FileError> {
        let full = self.resolve(relative)?;
        fs::read_to_string(full).map_err(FileError::Io)
    }

    pub fn write_text(&self, relative: &Path, contents: &str) -> Result<(), FileError> {
        let full = self.resolve(relative)?;
        fs::write(full, contents).map_err(FileError::Io)
    }

    fn resolve(&self, relative: &Path) -> Result<PathBuf, FileError> {
        if relative.is_absolute() {
            return Err(FileError::OutsideAllowedRoot(relative.to_path_buf()));
        }
        if relative.components().any(|component| {
            matches!(
                component,
                std::path::Component::Prefix(_)
                    | std::path::Component::RootDir
                    | std::path::Component::ParentDir
            )
        }) {
            return Err(FileError::OutsideAllowedRoot(relative.to_path_buf()));
        }

        let full = self.root.join(relative);
        if full.exists() {
            let canonical = fs::canonicalize(&full).map_err(FileError::Io)?;
            return if canonical.starts_with(&self.root) {
                Ok(canonical)
            } else {
                Err(FileError::OutsideAllowedRoot(canonical))
            };
        }

        let mut ancestor = full.as_path();
        let mut missing = Vec::new();
        while !ancestor.exists() {
            if let Some(name) = ancestor.file_name() {
                missing.push(name.to_os_string());
            }
            ancestor = ancestor
                .parent()
                .ok_or_else(|| FileError::OutsideAllowedRoot(full.clone()))?;
        }
        let canonical_ancestor = fs::canonicalize(ancestor).map_err(FileError::Io)?;
        if !canonical_ancestor.starts_with(&self.root) {
            return Err(FileError::OutsideAllowedRoot(full));
        }
        let mut resolved = canonical_ancestor;
        for component in missing.iter().rev() {
            resolved.push(component);
        }
        Ok(resolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_root() -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("vykro-root-{unique}"));
        fs::create_dir_all(&root).expect("root should be created");
        root
    }

    #[test]
    fn rejects_absolute_and_parent_traversal() {
        let root = temporary_root();
        let allowed = AllowedRoot::new(&root).expect("root should be valid");
        assert!(matches!(
            allowed.resolve(Path::new("../outside.txt")),
            Err(FileError::OutsideAllowedRoot(_))
        ));
        assert!(matches!(
            allowed.resolve(Path::new("/absolute.txt")),
            Err(FileError::OutsideAllowedRoot(_))
        ));
        fs::remove_dir_all(root).expect("temporary root should be removable");
    }

    #[test]
    fn allows_nonexistent_destination_beneath_root() {
        let root = temporary_root();
        let allowed = AllowedRoot::new(&root).expect("root should be valid");
        let resolved = allowed
            .resolve(Path::new("nested/output.txt"))
            .expect("nested destination should resolve");
        assert!(resolved.starts_with(root.canonicalize().unwrap()));
        fs::remove_dir_all(root).expect("temporary root should be removable");
    }

    #[test]
    fn rejects_symlink_escape_when_supported() {
        let root = temporary_root();
        let outside = root.with_file_name(format!(
            "{}-outside",
            root.file_name().unwrap().to_string_lossy()
        ));
        fs::create_dir_all(&outside).expect("outside root should be created");
        let link = root.join("escape");
        let created = std::os::windows::fs::symlink_dir(&outside, &link);
        if created.is_ok() {
            let allowed = AllowedRoot::new(&root).expect("root should be valid");
            assert!(matches!(
                allowed.resolve(Path::new("escape/file.txt")),
                Err(FileError::OutsideAllowedRoot(_))
            ));
        }
        let _ = fs::remove_dir_all(&outside);
        let _ = fs::remove_dir_all(&root);
    }
}
