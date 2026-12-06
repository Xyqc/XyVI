//! Where the memory and the processor time are, in every build.
//!
//! The diagnostics census (`crate::copystat::log_memory`) walks the address
//! space and what this crate holds by kind; it exists only in diagnostics
//! builds. A play session's log needs the few numbers that say whether the
//! card's memory or the PC's was the wall, and they are cheap to ask (one
//! DXGI query, one process query, one system query), so they are logged
//! here every few seconds in release too. Before this, a release log had no
//! memory line between the swap chain's making and the end: the Dec 3
//! gameplay run's 12.5 fps could not be attributed to VRAM or RAM pressure
//! from its log alone.

/// The process's memory in bytes: in physical memory, and committed
/// (private bytes).
pub(crate) fn process_memory() -> (u64, u64) {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: our own process and a sized structure.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    (c.WorkingSetSize as u64, c.PagefileUsage as u64)
}

/// The PC's memory in bytes: physical memory free, and what is left to
/// commit.
pub(crate) fn system_memory() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    unsafe { GlobalMemoryStatusEx(&mut m) };
    (m.ullAvailPhys, m.ullAvailPageFile)
}

/// The process's processor time so far (user, kernel), in microseconds.
pub(crate) fn process_times() -> (u64, u64) {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: our own process and four valid out pointers.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
    let micros = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) / 10;
    (micros(user), micros(kernel))
}

/// One line, every few seconds and in every build: where the memory is.
/// Asked by the host's five-second line (`crate::host::Meter`).
pub(crate) fn log_memory_short() {
    use std::sync::Mutex;
    let mb = |v: u64| v as f64 / (1 << 20) as f64;
    let (working, private) = process_memory();
    let (free, left) = system_memory();
    static CPU: Mutex<Option<(u64, u64, std::time::Instant)>> = Mutex::new(None);
    let now = std::time::Instant::now();
    let (user, kernel) = process_times();
    let cpu = {
        let mut last = CPU.lock().unwrap_or_else(|e| e.into_inner());
        let percent = last.map(|(u, k, at)| {
            let spent = user.saturating_sub(u) + kernel.saturating_sub(k);
            // Microseconds of processor time over the wall seconds between
            // lines, as percent of one core (20 threads can pass 100).
            spent as f64 / 1e4 / at.elapsed().as_secs_f64().max(0.001)
        });
        *last = Some((user, kernel, now));
        percent.unwrap_or(0.0)
    };
    let Some([budget, used, shared_budget, shared_used]) =
        crate::host::host().and_then(|h| h.video_memory())
    else {
        tracing::info!(
            "memory: the process {:.0} MB private, {:.0} MB in memory, {cpu:.0} % of one core; \
             the PC has {:.0} MB free and {:.0} MB left to commit; no card budget (no host)",
            mb(private),
            mb(working),
            mb(free),
            mb(left)
        );
        return;
    };
    tracing::info!(
        "memory: the card {:.0} MB in use of a budget of {:.0} MB ({:.0} MB of the PC's shared \
         memory in use of {:.0} MB); the process {:.0} MB private, {:.0} MB in memory, {cpu:.0} % \
         of one core; the PC has {:.0} MB free and {:.0} MB left to commit",
        mb(used),
        mb(budget),
        mb(shared_used),
        mb(shared_budget),
        mb(private),
        mb(working),
        mb(free),
        mb(left)
    );
}

#[cfg(test)]
mod tests {
    use super::{log_memory_short, process_memory, system_memory};

    /// The line is asked in every build: it must answer without a host and
    /// give real numbers for this process and this PC.
    #[test]
    fn the_short_memory_line_answers_without_a_host() {
        let (working, private) = process_memory();
        assert!(working > 0, "the process is in memory");
        assert!(private > 0, "the process is committed");
        let (free, left) = system_memory();
        assert!(free > 0, "the PC has memory free");
        assert!(left > 0, "the PC can commit more");
        log_memory_short();
    }
}
