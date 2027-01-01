#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    ReadFiles,
    WriteFiles,
    Network,
    Process,
}

#[derive(Debug, Clone, Default)]
pub struct CapabilitySet {
    capabilities: Vec<Capability>,
}

impl CapabilitySet {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn grant(mut self, capability: Capability) -> Self {
        if !self.capabilities.contains(&capability) {
            self.capabilities.push(capability);
        }
        self
    }

    pub fn has(&self, capability: Capability) -> bool {
        self.capabilities.contains(&capability)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionDenied {
    pub capability: Capability,
}

pub fn require(
    capabilities: &CapabilitySet,
    capability: Capability,
) -> Result<(), PermissionDenied> {
    if capabilities.has(capability) {
        Ok(())
    } else {
        Err(PermissionDenied { capability })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_are_denied_by_default() {
        let capabilities = CapabilitySet::none();
        assert!(require(&capabilities, Capability::Network).is_err());
        let capabilities = capabilities.grant(Capability::Network);
        assert!(require(&capabilities, Capability::Network).is_ok());
    }
}
