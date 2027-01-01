#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FreestandingArchitecture {
    RiscV32,
    ArmCortexM,
    X86BareMetal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryRegion {
    pub base: usize,
    pub size: usize,
    pub executable: bool,
    pub writable: bool,
}

impl MemoryRegion {
    pub fn contains(&self, address: usize, size: usize) -> bool {
        let end = match address.checked_add(size) {
            Some(end) => end,
            None => return false,
        };
        let region_end = match self.base.checked_add(self.size) {
            Some(end) => end,
            None => return false,
        };
        address >= self.base && end <= region_end
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreestandingTarget {
    pub architecture: FreestandingArchitecture,
    pub memory_regions: Vec<MemoryRegion>,
}

impl FreestandingTarget {
    pub fn riscv32(flash_base: usize, flash_size: usize, ram_base: usize, ram_size: usize) -> Self {
        Self {
            architecture: FreestandingArchitecture::RiscV32,
            memory_regions: vec![
                MemoryRegion {
                    base: flash_base,
                    size: flash_size,
                    executable: true,
                    writable: false,
                },
                MemoryRegion {
                    base: ram_base,
                    size: ram_size,
                    executable: false,
                    writable: true,
                },
            ],
        }
    }

    pub fn validate_access(
        &self,
        address: usize,
        size: usize,
        writable: bool,
        executable: bool,
    ) -> Result<(), FreestandingError> {
        let region = self
            .memory_regions
            .iter()
            .find(|region| region.contains(address, size));
        match region {
            Some(region)
                if (!writable || region.writable) && (!executable || region.executable) =>
            {
                Ok(())
            }
            Some(_) => Err(FreestandingError {
                message: "memory region does not permit the requested access".to_string(),
            }),
            None => Err(FreestandingError {
                message: "address is outside declared freestanding memory regions".to_string(),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreestandingError {
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_freestanding_memory_access() {
        let target = FreestandingTarget::riscv32(0x1000, 0x1000, 0x2000, 0x1000);
        assert!(target.validate_access(0x1000, 128, false, true).is_ok());
        assert!(target.validate_access(0x2000, 128, true, false).is_ok());
        assert!(target.validate_access(0x3000, 128, true, false).is_err());
    }

    #[test]
    fn rejects_overflow_and_permission_mismatch() {
        let target = FreestandingTarget::riscv32(0x1000, 0x1000, 0x2000, 0x1000);
        assert!(target.validate_access(usize::MAX, 2, false, false).is_err());
        assert!(target.validate_access(0x1000, 128, true, false).is_err());
    }
}
