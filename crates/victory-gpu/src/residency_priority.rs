//! WDDM video-memory residency priorities (`ID3D12Device1::SetResidencyPriority`),
//! ported from the larp/Darner #1450 change.
//!
//! Every D3D12 heap and committed resource starts at WDDM's `NORMAL` priority.
//! On a card under memory pressure (this 6 GB laptop runs its texture queue at
//! 82 % of a 5,226 MB budget, with thousands of textures waiting), the video
//! memory manager treats a hot render target or depth buffer the same as a cold
//! streamed texture, so it can evict the target and stall the next frame
//! bringing it back. Tagging the hot places above the streamed ones makes
//! VidMm trim the cold textures first:
//!
//! - [`Priority::Critical`] (`D3D12_RESIDENCY_PRIORITY_HIGH`): committed render
//!   targets, depth-stencil textures and depth twins.
//! - [`Priority::Elevated`] (midpoint between `NORMAL` and `HIGH`): committed
//!   unordered-access textures, which our shaders write.
//! - *(untouched `NORMAL`)*: read-only streamed and sampled textures, so WDDM
//!   trims those before the targets above.
//! - [`Priority::Low`] (`D3D12_RESIDENCY_PRIORITY_LOW`): kept for callers that
//!   tag system-memory staging; the host's upload buffers are CPU-visible and
//!   not tagged today.
//!
//! D3D12 requires the call on committed resources, never on placed ones (a
//! placed resource is covered by its heap, which this module does not tag yet:
//! our texture pool's blocks hold cold streamed textures too, and raising them
//! would defeat the hierarchy).
//!
//! On by default; `VICTORY_RESIDENCY_PRIORITY=0` (or `off`/`false`/`no`) leaves
//! every priority at `NORMAL`, as before, for an A/B on one route.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use windows::Win32::Foundation::{E_NOINTERFACE, E_NOTIMPL};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESIDENCY_PRIORITY, D3D12_RESIDENCY_PRIORITY_HIGH, D3D12_RESIDENCY_PRIORITY_LOW,
    ID3D12Device, ID3D12Device1, ID3D12Pageable, ID3D12Resource,
};
use windows::core::Interface;

/// Midpoint between `D3D12_RESIDENCY_PRIORITY_NORMAL` (`0x7800_0000`) and
/// `D3D12_RESIDENCY_PRIORITY_HIGH` (`0xA001_0000`).
const PRIORITY_ELEVATED: D3D12_RESIDENCY_PRIORITY = D3D12_RESIDENCY_PRIORITY(0x9000_0000_u32 as i32);

/// Residency tier for a committed resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Priority {
    /// Render targets, depth-stencil textures and depth twins.
    Critical,
    /// Shader-writable (unordered-access) textures.
    Elevated,
    /// System-memory staging, if a caller tags it.
    Low,
}

impl Priority {
    const fn raw(self) -> D3D12_RESIDENCY_PRIORITY {
        match self {
            Self::Critical => D3D12_RESIDENCY_PRIORITY_HIGH,
            Self::Elevated => PRIORITY_ELEVATED,
            Self::Low => D3D12_RESIDENCY_PRIORITY_LOW,
        }
    }

    const fn bucket(self) -> usize {
        match self {
            Self::Critical => 0,
            Self::Elevated => 1,
            Self::Low => 2,
        }
    }
}

/// Priorities set by tier (`[Critical, Elevated, Low]`), then failures.
static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// Cleared once if the runtime or driver has no `SetResidencyPriority`.
static SUPPORTED: AtomicBool = AtomicBool::new(true);

/// `VICTORY_RESIDENCY_PRIORITY`: on unless it names 0/off/false/no.
fn flag_on(value: Option<&std::ffi::OsStr>) -> bool {
    value
        .and_then(|v| v.to_str())
        .map(str::trim)
        .is_none_or(|v| {
            v != "0"
                && !v.eq_ignore_ascii_case("off")
                && !v.eq_ignore_ascii_case("false")
                && !v.eq_ignore_ascii_case("no")
        })
}

/// Whether WDDM residency priorities are on (says so once).
pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = flag_on(std::env::var_os("VICTORY_RESIDENCY_PRIORITY").as_deref());
        tracing::info!(
            on,
            "residency: WDDM priorities for render targets, depth and unordered-access textures \
             (VICTORY_RESIDENCY_PRIORITY=0: off)"
        );
        on
    })
}

/// Classifies a committed texture's flags into a tier, or `None` to leave a
/// read-only streamed texture at WDDM's `NORMAL`.
///
/// The bits are `D3D12_RESOURCE_FLAGS`: `0x1` render target, `0x2`
/// depth-stencil, `0x4` unordered access.
pub(crate) const fn for_texture_flags(flags: u32) -> Option<Priority> {
    const ALLOW_RENDER_TARGET: u32 = 1;
    const ALLOW_DEPTH_STENCIL: u32 = 2;
    const ALLOW_UNORDERED_ACCESS: u32 = 4;
    if flags & (ALLOW_RENDER_TARGET | ALLOW_DEPTH_STENCIL) != 0 {
        Some(Priority::Critical)
    } else if flags & ALLOW_UNORDERED_ACCESS != 0 {
        Some(Priority::Elevated)
    } else {
        None
    }
}

/// Sets the WDDM priority of a committed resource. Never fails the caller:
/// the call is advisory and an unsupported runtime is remembered once.
pub(crate) fn set_resource(device: &ID3D12Device, resource: &ID3D12Resource, priority: Priority) {
    if !enabled() || !SUPPORTED.load(Ordering::Relaxed) {
        return;
    }
    let Ok(pageable) = resource.cast::<ID3D12Pageable>() else {
        return;
    };
    let Ok(device1) = device.cast::<ID3D12Device1>() else {
        if SUPPORTED.swap(false, Ordering::Relaxed) {
            tracing::info!(
                "residency: ID3D12Device1 unavailable; leaving default residency priorities"
            );
        }
        return;
    };
    let objects = [Some(pageable)];
    let priorities = [priority.raw()];
    // SAFETY: both arrays are live, have one element, and the pageable is a
    // live resource of this device.
    let result = unsafe {
        device1.SetResidencyPriority(1, objects.as_ptr(), priorities.as_ptr())
    };
    match result {
        Ok(()) => {
            let n = COUNTS[priority.bucket()].fetch_add(1, Ordering::Relaxed) + 1;
            static SAID: AtomicU64 = AtomicU64::new(0);
            let total = COUNTS[0].load(Ordering::Relaxed)
                + COUNTS[1].load(Ordering::Relaxed)
                + COUNTS[2].load(Ordering::Relaxed);
            if n % 1000 == 0 || total >= 1000 * (SAID.load(Ordering::Relaxed) + 1) {
                if total >= 1000 * (SAID.load(Ordering::Relaxed) + 1) {
                    SAID.store(total / 1000, Ordering::Relaxed);
                }
                tracing::info!(
                    critical = COUNTS[0].load(Ordering::Relaxed),
                    elevated = COUNTS[1].load(Ordering::Relaxed),
                    low = COUNTS[2].load(Ordering::Relaxed),
                    failed = COUNTS[3].load(Ordering::Relaxed),
                    "residency priorities set since the start (VICTORY_RESIDENCY_PRIORITY)"
                );
            }
        }
        Err(e) if e.code() == E_NOTIMPL || e.code() == E_NOINTERFACE => {
            if SUPPORTED.swap(false, Ordering::Relaxed) {
                tracing::info!(
                    error = %e,
                    "residency: SetResidencyPriority unsupported; leaving default priorities"
                );
            }
        }
        Err(e) => {
            COUNTS[3].fetch_add(1, Ordering::Relaxed);
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                tracing::debug!(error = %e, ?priority, "residency: SetResidencyPriority failed (said once)");
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn counts() -> [u64; 4] {
    COUNTS.each_ref().map(|c| c.load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use windows::Win32::Graphics::Direct3D12::{
        D3D12_RESIDENCY_PRIORITY_HIGH, D3D12_RESIDENCY_PRIORITY_LOW, D3D12_RESIDENCY_PRIORITY_MAXIMUM,
        D3D12_RESIDENCY_PRIORITY_MINIMUM, D3D12_RESIDENCY_PRIORITY_NORMAL,
    };

    use super::{Priority, flag_on, for_texture_flags};

    #[test]
    fn the_switch_defaults_on_and_reads_off_values() {
        assert!(flag_on(None));
        assert!(flag_on(Some(OsStr::new(""))));
        assert!(flag_on(Some(OsStr::new("1"))));
        assert!(flag_on(Some(OsStr::new("on"))));
        for off in ["0", "off", "OFF", "false", "FALSE", "no", "NO", " 0 ", "off\r\n", "\tfalse "] {
            assert!(!flag_on(Some(OsStr::new(off))), "{off:?} should disable the priorities");
        }
    }

    #[test]
    fn priorities_stay_inside_the_guaranteed_range() {
        let min = D3D12_RESIDENCY_PRIORITY_MINIMUM.0 as u32;
        let low = Priority::Low.raw().0 as u32;
        let normal = D3D12_RESIDENCY_PRIORITY_NORMAL.0 as u32;
        let elevated = Priority::Elevated.raw().0 as u32;
        let critical = Priority::Critical.raw().0 as u32;
        let max = D3D12_RESIDENCY_PRIORITY_MAXIMUM.0 as u32;
        assert_eq!(low, D3D12_RESIDENCY_PRIORITY_LOW.0 as u32);
        assert_eq!(critical, D3D12_RESIDENCY_PRIORITY_HIGH.0 as u32);
        assert!(min < low && low < normal && normal < elevated && elevated < critical && critical < max);
    }

    #[test]
    fn texture_flags_classify_targets_uavs_and_streamed_textures() {
        // Read-only and deny-shader-resource textures keep WDDM NORMAL.
        assert_eq!(for_texture_flags(0), None);
        assert_eq!(for_texture_flags(0x8), None);
        // Targets and depth are critical, with or without UAV.
        assert_eq!(for_texture_flags(0x1), Some(Priority::Critical));
        assert_eq!(for_texture_flags(0x2), Some(Priority::Critical));
        assert_eq!(for_texture_flags(0x1 | 0x4), Some(Priority::Critical));
        assert_eq!(for_texture_flags(0x2 | 0x4), Some(Priority::Critical));
        // UAV-only textures are elevated.
        assert_eq!(for_texture_flags(0x4), Some(Priority::Elevated));
    }
}
