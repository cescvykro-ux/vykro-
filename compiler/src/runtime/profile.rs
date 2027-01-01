#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeProfile {
    Full,
    Server,
    WebAssembly,
    BareMetal,
}

impl RuntimeProfile {
    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Server => "server",
            Self::WebAssembly => "wasm",
            Self::BareMetal => "bare-metal",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "full" => Some(Self::Full),
            "server" => Some(Self::Server),
            "wasm" | "webassembly" => Some(Self::WebAssembly),
            "bare-metal" | "baremetal" | "freestanding" => Some(Self::BareMetal),
            _ => None,
        }
    }

    pub fn permits(self, capability: ProfileCapability) -> bool {
        match self {
            Self::Full => true,
            Self::Server => matches!(
                capability,
                ProfileCapability::Network
                    | ProfileCapability::Filesystem
                    | ProfileCapability::Database
                    | ProfileCapability::Cryptography
                    | ProfileCapability::Process
            ),
            Self::WebAssembly => matches!(
                capability,
                ProfileCapability::Network
                    | ProfileCapability::Graphics
                    | ProfileCapability::Motion
                    | ProfileCapability::Collections
            ),
            Self::BareMetal => matches!(
                capability,
                ProfileCapability::Collections
                    | ProfileCapability::Motion
                    | ProfileCapability::Graphics
                    | ProfileCapability::MemoryMappedIo
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileCapability {
    Network,
    Filesystem,
    Database,
    Cryptography,
    Process,
    Graphics,
    Motion,
    Collections,
    MemoryMappedIo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileManifest {
    pub profile: RuntimeProfile,
    pub required_features: Vec<ProfileCapability>,
}

impl ProfileManifest {
    pub fn validate(&self) -> Result<(), String> {
        for feature in &self.required_features {
            if !self.profile.permits(*feature) {
                return Err(format!(
                    "runtime profile '{}' does not permit {:?}",
                    self.profile.name(),
                    feature
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_profiles_and_permissions() {
        assert_eq!(
            RuntimeProfile::parse("wasm"),
            Some(RuntimeProfile::WebAssembly)
        );
        assert!(RuntimeProfile::Server.permits(ProfileCapability::Network));
        assert!(!RuntimeProfile::Server.permits(ProfileCapability::Graphics));
        assert!(RuntimeProfile::BareMetal.permits(ProfileCapability::MemoryMappedIo));
    }

    #[test]
    fn rejects_features_outside_profile() {
        let manifest = ProfileManifest {
            profile: RuntimeProfile::BareMetal,
            required_features: vec![ProfileCapability::Network],
        };
        assert!(manifest.validate().is_err());
    }
}
