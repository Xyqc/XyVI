//! The title's telemetry, turned off at its config (`VICTORY_TELEMETRY_OFF`,
//! on by default; `=0` leaves the title as it is).
//!
//! What the title does (game_scarlett_master.exe 1.0.2.1, image offsets):
//!
//! - +0x3dc0730 reads its telemetry config: the `TelemetryConfig` object and
//!   its `IsTelemetryEnabled` bool (into [rsp+46h]). False: +0x3dc1b20 clears
//!   the manager's enabled byte (+0x80 of it) and the function returns done,
//!   reading nothing more. True: it goes on to `SendRetryCount`,
//!   `MetricsEnabledByDefault`, `TargetEnvironment`, `Version`, `ConfigId` and
//!   the `Metrics` list (each one `enabled`, `name`, `intervalMs`,
//!   `probability`, `filter`, `omit`), and stores the bool at +0x80 (+0x3dc19ed).
//! - +0x3dc3990, the loader of the config file (`EncryptedPath`, `Path`,
//!   `RawConfig`), checks for the same key and clears the byte through
//!   +0x3dc1b20 too on its failure path (+0x3dc3c04).
//!
//! Here the `jne` after `cmp byte [rsp+46h], 0` becomes a 6-byte `nop`, so the
//! title takes its own disabled path whatever the config says: no metric is
//! set up, nothing is collected for a send (which net.rs would block anyway).
//! The config is still read, and the 2 MB telemetrycache.dat is still opened
//! at start (+0x1dec9c0, once). The bytes are compared before anything is
//! written; a build whose bytes differ is left alone and said so.

/// Whether the switch is on (unset counts as on).
pub fn asked() -> bool {
    std::env::var_os("VICTORY_TELEMETRY_OFF").is_none_or(|v| v != "0")
}

/// +0x3dc0811: cmp byte [rsp+46h], 0 ; jne +0x3dc0a0e ; mov rcx, r13 ; call +0x3dc1b20
pub const AT: usize = 0x3dc0811;
pub const BYTES: [u8; 19] = [
    0x80, 0x7c, 0x24, 0x46, 0x00, 0x0f, 0x85, 0xf2, 0x01, 0x00, 0x00, 0x4c, 0x89, 0xe9, 0xe8, 0xfc, 0x12, 0x00, 0x00,
];
/// The `cmp` kept, the `jne` a `nop`.
pub const PATCH: [u8; 11] = [0x80, 0x7c, 0x24, 0x46, 0x00, 0x66, 0x0f, 0x1f, 0x44, 0x00, 0x00];

/// Patches the image of `size` bytes at `base`: `Ok` if done, why not
/// otherwise (said in the log too).
///
/// # Safety
/// The image stays mapped and no thread runs its code yet.
#[cfg(windows)]
pub unsafe fn apply(base: usize, size: usize) -> Result<(), &'static str> {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let done = (|| {
        if AT + BYTES.len() > size {
            return Err("outside the image");
        }
        let at = base + AT;
        // SAFETY: inside the mapped image (checked above).
        let there = unsafe { std::slice::from_raw_parts(at as *const u8, BYTES.len()) };
        if there != BYTES {
            return Err("the title's bytes there are not the ones expected (another build?)");
        }
        let mut old = 0;
        // SAFETY: the compare and branch, made writable for this and put
        // back; nothing runs them yet.
        unsafe {
            if VirtualProtect(at as *const _, PATCH.len(), PAGE_EXECUTE_READWRITE, &mut old) == 0 {
                return Err("Windows would not make it writable");
            }
            std::ptr::copy_nonoverlapping(PATCH.as_ptr(), at as *mut u8, PATCH.len());
            VirtualProtect(at as *const _, PATCH.len(), old, &mut old);
            FlushInstructionCache(GetCurrentProcess(), at as *const _, PATCH.len());
        }
        Ok(())
    })();
    match done {
        Ok(()) => tracing::info!(site = "0x3dc0811", "telemetry: the title's IsTelemetryEnabled check patched to its disabled path (VICTORY_TELEMETRY_OFF)"),
        Err(why) => tracing::warn!(site = "0x3dc0811", why, "telemetry: not patched"),
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_keeps_the_compare() {
        assert_eq!(PATCH[..5], BYTES[..5]);
        assert_eq!(PATCH.len(), 11);
    }
}
