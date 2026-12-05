//! The wake check: every `DaemonConfig::wake_check` the Daemon looks for a
//! wake (the wall clock moved much more than the monotonic clock) and for a
//! network change (the set of local addresses changed). On either, it
//! connects each Link that is not connected at once.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// How much more than the monotonic clock the wall clock must move between
/// two checks to count as a wake.
pub const WAKE_SLACK: Duration = Duration::from_secs(10);

/// The two clocks the wake check compares. A seam: tests give a fake one.
pub trait Clock: Send + Sync + 'static {
    /// The wall clock: it moves on while the machine sleeps.
    fn wall(&self) -> SystemTime;
    /// The monotonic clock: it may stop while the machine sleeps.
    fn monotonic(&self) -> Instant;
}

/// The local addresses the network change check compares. A seam: tests
/// give a fake one.
pub trait AddressSource: Send + Sync + 'static {
    fn addresses(&self) -> BTreeSet<IpAddr>;
}

/// The real clocks.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn wall(&self) -> SystemTime {
        SystemTime::now()
    }
    fn monotonic(&self) -> Instant {
        Instant::now()
    }
}

/// The addresses of the local interfaces, from `getifaddrs` (Linux and
/// macOS).
#[derive(Debug, Clone, Copy, Default)]
pub struct Interfaces;

impl AddressSource for Interfaces {
    fn addresses(&self) -> BTreeSet<IpAddr> {
        let mut set = BTreeSet::new();
        let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
        // SAFETY: getifaddrs fills `list`; it is freed below with
        // freeifaddrs, and each entry is read only while the list lives.
        unsafe {
            if libc::getifaddrs(&mut list) != 0 {
                return set;
            }
            let mut p = list;
            while !p.is_null() {
                let addr = (*p).ifa_addr;
                if !addr.is_null() {
                    match i32::from((*addr).sa_family) {
                        libc::AF_INET => {
                            let a = &*(addr as *const libc::sockaddr_in);
                            set.insert(IpAddr::from(u32::from_be(a.sin_addr.s_addr).to_be_bytes()));
                        }
                        libc::AF_INET6 => {
                            let a = &*(addr as *const libc::sockaddr_in6);
                            set.insert(IpAddr::from(a.sin6_addr.s6_addr));
                        }
                        _ => {}
                    }
                }
                p = (*p).ifa_next;
            }
            libc::freeifaddrs(list);
        }
        set
    }
}

/// What one check saw.
struct Seen {
    wall: SystemTime,
    monotonic: Instant,
    addresses: BTreeSet<IpAddr>,
}

impl Seen {
    fn now(clock: &dyn Clock, source: &dyn AddressSource) -> Seen {
        Seen {
            wall: clock.wall(),
            monotonic: clock.monotonic(),
            addresses: source.addresses(),
        }
    }
}

/// True when the wall clock moved more than `WAKE_SLACK` past the monotonic
/// clock between `before` and `after`. A wall clock set back is no wake.
fn is_wake(before: &Seen, after: &Seen) -> bool {
    let wall = after.wall.duration_since(before.wall).unwrap_or_default();
    let mono = after.monotonic.saturating_duration_since(before.monotonic);
    wall > mono + WAKE_SLACK
}

/// Checks every `every`, and calls `event` after a wake or a network change.
/// Runs until the task is aborted.
pub(super) async fn watch(
    clock: Arc<dyn Clock>,
    source: Arc<dyn AddressSource>,
    every: Duration,
    event: impl Fn(),
) {
    let mut before = Seen::now(clock.as_ref(), source.as_ref());
    loop {
        tokio::time::sleep(every).await;
        let after = Seen::now(clock.as_ref(), source.as_ref());
        let wake = is_wake(&before, &after);
        let network = after.addresses != before.addresses;
        if wake || network {
            tracing::info!(
                "{}: connecting the Links that are not connected",
                if wake { "wake" } else { "network change" }
            );
            event();
        }
        before = after;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(wall: u64, mono: Instant, mono_secs: u64) -> Seen {
        Seen {
            wall: SystemTime::UNIX_EPOCH + Duration::from_secs(wall),
            monotonic: mono + Duration::from_secs(mono_secs),
            addresses: BTreeSet::new(),
        }
    }

    #[test]
    fn a_wake_is_a_wall_clock_more_than_ten_seconds_ahead() {
        let m = Instant::now();
        assert!(!is_wake(&seen(100, m, 0), &seen(105, m, 5)));
        assert!(!is_wake(&seen(100, m, 0), &seen(115, m, 5)));
        assert!(is_wake(&seen(100, m, 0), &seen(116, m, 5)));
        // A wall clock set back is no wake.
        assert!(!is_wake(&seen(100, m, 0), &seen(50, m, 5)));
    }

    #[test]
    fn the_interfaces_include_loopback() {
        let set = Interfaces.addresses();
        assert!(set.iter().any(IpAddr::is_loopback), "{set:?}");
    }
}
