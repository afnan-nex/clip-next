use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

/// Monotonic high-resolution clock backed by Win32 `QueryPerformanceCounter`
/// in 100-nanosecond (HNS) units, matching WGC and WASAPI QPC timelines.
#[derive(Debug, Clone, Copy)]
pub struct QpcClock {
    frequency: i64,
}

impl QpcClock {
    /// Queries the system performance counter frequency and constructs a `QpcClock`.
    pub fn new() -> Self {
        let mut freq = 0i64;
        let ok = unsafe { QueryPerformanceFrequency(&mut freq) };
        debug_assert!(ok.is_ok(), "QueryPerformanceFrequency must succeed on Windows");
        Self {
            frequency: freq.max(1),
        }
    }

    /// Returns the QPC tick frequency in counts per second.
    pub fn frequency(&self) -> i64 {
        self.frequency
    }

    /// Reads the current raw QPC tick count.
    pub fn now_ticks(&self) -> i64 {
        let mut ticks = 0i64;
        let _ = unsafe { QueryPerformanceCounter(&mut ticks) };
        ticks
    }

    /// Converts raw QPC ticks into 100-nanosecond (HNS) units using `u128` math.
    pub fn ticks_to_hns(&self, ticks: i64) -> u64 {
        if ticks <= 0 {
            return 0;
        }
        let hns = (ticks as u128) * 10_000_000u128 / (self.frequency as u128);
        hns.min(u64::MAX as u128) as u64
    }

    /// Returns the current monotonic timestamp in 100-nanosecond (HNS) units.
    pub fn now_hns(&self) -> u64 {
        self.ticks_to_hns(self.now_ticks())
    }

    /// Returns elapsed 100-nanosecond (HNS) units since `start_hns` (saturating at 0).
    pub fn elapsed_hns_since(&self, start_hns: u64) -> u64 {
        self.now_hns().saturating_sub(start_hns)
    }
}

impl Default for QpcClock {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qpc_clock_is_positive_and_monotonic() {
        let clock = QpcClock::new();
        assert!(clock.frequency() > 0);

        let t0 = clock.now_hns();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let t1 = clock.now_hns();
        let t2 = clock.now_hns();

        assert!(t1 >= t0, "expected t1 ({t1}) >= t0 ({t0})");
        assert!(t2 >= t1, "expected t2 ({t2}) >= t1 ({t1})");
        assert!(clock.elapsed_hns_since(t0) >= t1 - t0);
    }
}
