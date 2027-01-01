use crate::runtime::security::{Capability, CapabilitySet, PermissionDenied};
use std::process::Command;

#[derive(Debug)]
pub struct PythonError {
    pub message: String,
}

impl From<PermissionDenied> for PythonError {
    fn from(error: PermissionDenied) -> Self {
        Self {
            message: format!("Python interoperability denied: {:?}", error.capability),
        }
    }
}

pub struct PythonProcess {
    executable: String,
}

impl PythonProcess {
    pub fn detect() -> Option<Self> {
        for executable in ["python", "python3", "py"] {
            if matches!(
                Command::new(executable).arg("--version").output(),
                Ok(output) if output.status.success()
            ) {
                return Some(Self {
                    executable: executable.to_string(),
                });
            }
        }
        None
    }

    pub fn run(&self, capabilities: &CapabilitySet, script: &str) -> Result<String, PythonError> {
        crate::runtime::security::require(capabilities, Capability::Process)
            .map_err(PythonError::from)?;
        let output = Command::new(&self.executable)
            .arg("-I")
            .arg("-c")
            .arg(script)
            .output()
            .map_err(|error| PythonError {
                message: format!("could not start Python: {error}"),
            })?;
        if output.status.success() {
            String::from_utf8(output.stdout).map_err(|error| PythonError {
                message: format!("Python returned non-UTF-8 output: {error}"),
            })
        } else {
            Err(PythonError {
                message: format!(
                    "Python exited with {}: {}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr)
                ),
            })
        }
    }
}

#[cfg(test)]
mod python_tests {
    use super::*;

    #[test]
    fn python_execution_requires_process_capability() {
        if let Some(python) = PythonProcess::detect() {
            let denied = python.run(&CapabilitySet::none(), "print(42)");
            assert!(denied.is_err());
            let granted = CapabilitySet::none().grant(Capability::Process);
            let result = python.run(&granted, "print(42)");
            assert_eq!(result.unwrap().trim(), "42");
        }
    }
}
