//! Re-exports the Vykro Package Manager from the `vykro-packages` crate.
//!
//! This module is a thin shim so existing callers (`crate::package_manager::*`)
//! continue to work while the VPM implementation lives in `packages/`.

pub use vykro_packages::*;
