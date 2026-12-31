//! Launch with Windows.
//!
//! Settings → Connection → "Launch with Windows — start hidden on system boot".
//!
//! The only thing in `sys/` that needs no elevation: the `Run` key lives under
//! `HKEY_CURRENT_USER`.

use crate::error::{Error, Result};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "BterNet";

/// Read the Windows registration instead of mirroring a saved toggle.
pub fn is_enabled() -> Result<bool> {
    use std::io::ErrorKind::NotFound;
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    let key = match RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY) {
        Ok(key) => key,
        Err(error) if error.kind() == NotFound => return Ok(false),
        Err(error) => return Err(Error::Other(format!("cannot read the Run key: {error}"))),
    };
    match key.get_value::<String, _>(VALUE_NAME) {
        Ok(value) => Ok(!value.trim().is_empty()),
        Err(error) if error.kind() == NotFound => Ok(false),
        Err(error) => Err(Error::Other(format!("cannot read BterNet's startup entry: {error}"))),
    }
}

/// Register or unregister the current executable in the user's Run key.
pub fn set_enabled(enabled: bool, hidden: bool) -> Result<()> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_WRITE};
    let (key, _) = winreg::RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey_with_flags(RUN_KEY, KEY_WRITE)
        .map_err(|error| Error::Other(format!("cannot open the Run key: {error}")))?;
    if enabled {
        let exe = std::env::current_exe()?;
        let args = if hidden { " --hidden" } else { "" };
        key.set_value(VALUE_NAME, &format!("\"{}\"{args}", exe.display()))
            .map_err(|e| Error::Other(format!("cannot write the Run key: {e}")))
    } else {
        match key.delete_value(VALUE_NAME) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::Other(format!("cannot clear the Run key: {e}"))),
        }
    }
}

/// Was this launch the hidden autostart one?
pub fn launched_hidden() -> bool {
    std::env::args().any(|a| a == "--hidden")
}
