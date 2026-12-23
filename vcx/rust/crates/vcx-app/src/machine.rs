//! The machine block under Models: how full the RAM and the startup disk are, and, while the block is open, what holds
//! the memory and which folders grew.

pub(crate) mod growth;
mod programs;

use growth::Growth;
use objc2_foundation::{NSArray, NSNumber, NSString, NSURL, NSURLResourceKey, NSURLVolumeAvailableCapacityForImportantUsageKey, NSURLVolumeTotalCapacityKey};
use serde_json::{Value, json};

/// The message a page gets: both levels, and with `open` the details under them. Slow with `open` (`programs::top`
/// samples the CPU twice), so never called on the main thread.
pub(crate) fn message(open: bool, growth: &Growth) -> Value {
    let (used, wired, total) = memory();
    let (free, capacity) = disk();
    let details = open.then(|| {
        let (ram, cpu) = programs::top();
        json!({"wired": wired, "ram": ram, "cpu": cpu, "growth": growth.report()})
    });
    json!({"type": "machine", "ram": {"used": used, "total": total}, "disk": {"free": free, "total": capacity}, "details": details})
}

/// Bytes in use, bytes wired and bytes installed. In use is what Activity Monitor calls Memory Used: the apps' own
/// pages, wired and compressed, without the file cache macOS drops on demand.
fn memory() -> (u64, u64, u64) {
    // SAFETY: vm_statistics64 is plain data, and the call writes at most `count` integers into it.
    let (stats, page) = unsafe {
        let mut stats: libc::vm_statistics64 = std::mem::zeroed();
        let mut count = libc::HOST_VM_INFO64_COUNT;
        #[allow(deprecated)]
        let host = libc::mach_host_self();
        if libc::host_statistics64(host, libc::HOST_VM_INFO64, (&raw mut stats).cast(), &raw mut count) != 0 {
            return (0, 0, installed());
        }
        (stats, u64::try_from(libc::sysconf(libc::_SC_PAGESIZE)).unwrap_or(0))
    };
    let apps = u64::from(stats.internal_page_count).saturating_sub(u64::from(stats.purgeable_count));
    let (wired, compressed) = (u64::from(stats.wire_count), u64::from(stats.compressor_page_count));
    ((apps + wired + compressed) * page, wired * page, installed())
}

fn installed() -> u64 {
    let (mut bytes, mut size) = (0_u64, std::mem::size_of::<u64>());
    // SAFETY: hw.memsize is a 64-bit integer, written into `bytes` whose size is given.
    unsafe { libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut bytes).cast(), &raw mut size, std::ptr::null_mut(), 0) };
    bytes
}

/// The startup volume's free and total bytes, the figure Finder shows: purgeable space counts as free.
pub(crate) fn disk() -> (u64, u64) {
    // SAFETY: both keys are constants Foundation exports.
    let (free, total) = unsafe { (NSURLVolumeAvailableCapacityForImportantUsageKey, NSURLVolumeTotalCapacityKey) };
    let keys = NSArray::<NSURLResourceKey>::from_slice(&[free, total]);
    let root = NSURL::fileURLWithPath(&NSString::from_str("/"));
    let Ok(values) = root.resourceValuesForKeys_error(&keys) else { return (0, 0) };
    let read = |key: &NSURLResourceKey| values.objectForKey(key).and_then(|value| value.downcast::<NSNumber>().ok()).map_or(0, |number| number.as_u64());
    (read(free), read(total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_levels_that_fit_in_what_the_mac_has() {
        let ((used, wired, total), (free, capacity)) = (memory(), disk());

        assert!(0 < wired && wired < used && used < total, "{wired} {used} {total}");
        assert!(0 < free && free < capacity, "{free} {capacity}");
    }

    #[test]
    fn gives_the_details_only_while_the_block_is_open() {
        let growth = Growth::default();

        let (closed, open) = (message(false, &growth), message(true, &growth));

        assert_eq!(closed["details"], Value::Null);
        assert!(open["details"]["ram"].as_array().is_some_and(|rows| !rows.is_empty()), "{open}");
    }
}
