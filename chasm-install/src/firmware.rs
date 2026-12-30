//! The firmware's variables, as the running system reaches them.

use crate::Result;

/// `EFI_GLOBAL_VARIABLE`.
pub const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
/// `EFI_IMAGE_SECURITY_DATABASE_GUID`: `db` and `dbx`.
pub const SECURITY: &str = "d719b2cb-3d3a-4596-a3bc-dad00e67656f";
/// Non-volatile, for boot services and at runtime: what boot entries are.
pub(crate) const ATTRIBUTES: u32 = 7;

pub trait Firmware {
    /// A variable's data; `None` when there is no such variable.
    ///
    /// # Errors
    /// If the system refuses.
    fn get(&self, name: &str, vendor: &str) -> Result<Option<Vec<u8>>>;

    /// Store a global variable.
    ///
    /// # Errors
    /// If the system or the firmware refuses.
    fn set(&mut self, name: &str, data: &[u8]) -> Result<()>;

    /// Delete a global variable.
    ///
    /// # Errors
    /// If the system or the firmware refuses.
    fn delete(&mut self, name: &str) -> Result<()>;
}
