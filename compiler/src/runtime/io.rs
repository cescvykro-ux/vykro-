use crate::runtime::security::{Capability, CapabilitySet, PermissionDenied};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

#[derive(Debug)]
pub enum IoError {
    Permission(PermissionDenied),
    Io(std::io::Error),
}

impl From<PermissionDenied> for IoError {
    fn from(error: PermissionDenied) -> Self {
        Self::Permission(error)
    }
}

impl From<std::io::Error> for IoError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

pub struct FileReader {
    reader: fs::File,
}

impl FileReader {
    pub fn open(capabilities: &CapabilitySet, path: &Path) -> Result<Self, IoError> {
        crate::runtime::security::require(capabilities, Capability::ReadFiles)?;
        Ok(Self {
            reader: fs::File::open(path)?,
        })
    }

    pub fn read_to_end(&mut self) -> Result<Vec<u8>, IoError> {
        let mut contents = Vec::new();
        self.reader.read_to_end(&mut contents)?;
        Ok(contents)
    }
}

pub struct FileWriter {
    writer: fs::File,
}

impl FileWriter {
    pub fn create(capabilities: &CapabilitySet, path: &Path) -> Result<Self, IoError> {
        crate::runtime::security::require(capabilities, Capability::WriteFiles)?;
        Ok(Self {
            writer: fs::File::create(path)?,
        })
    }

    pub fn write_all(&mut self, bytes: &[u8]) -> Result<(), IoError> {
        self.writer.write_all(bytes)?;
        self.writer.flush()?;
        Ok(())
    }
}

pub fn read_text(capabilities: &CapabilitySet, path: &Path) -> Result<String, IoError> {
    crate::runtime::security::require(capabilities, Capability::ReadFiles)?;
    Ok(fs::read_to_string(path)?)
}

pub fn write_text(capabilities: &CapabilitySet, path: &Path, text: &str) -> Result<(), IoError> {
    crate::runtime::security::require(capabilities, Capability::WriteFiles)?;
    fs::write(path, text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_file(extension: &str) -> std::path::PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        std::env::temp_dir().join(format!("vykro-{unique}.{extension}"))
    }

    #[test]
    fn file_io_requires_capabilities() {
        let path = temporary_file("txt");
        let denied = read_text(&CapabilitySet::none(), &path);
        assert!(matches!(denied, Err(IoError::Permission(_))));

        let granted = CapabilitySet::none()
            .grant(Capability::ReadFiles)
            .grant(Capability::WriteFiles);
        write_text(&granted, &path, "hello").expect("write should succeed");
        assert_eq!(read_text(&granted, &path).unwrap(), "hello");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn file_reader_and_writer_use_real_streams() {
        let path = temporary_file("bin");
        let capabilities = CapabilitySet::none()
            .grant(Capability::ReadFiles)
            .grant(Capability::WriteFiles);
        let mut writer = FileWriter::create(&capabilities, &path).unwrap();
        writer.write_all(&[1, 2, 3]).unwrap();
        let mut reader = FileReader::open(&capabilities, &path).unwrap();
        assert_eq!(reader.read_to_end().unwrap(), vec![1, 2, 3]);
        fs::remove_file(path).unwrap();
    }
}
