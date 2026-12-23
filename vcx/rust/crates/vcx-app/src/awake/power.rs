//! What macOS says of its power: IOKit has no crate here, so the few calls are declared by hand.

use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSObject, NSString};
use std::ffi::{c_char, c_void};

/// Hold system sleep for reasons that are no task: the display being on, audio playing.
const NOT_TASKS: [&str; 2] = ["powerd", "coreaudiod"];
const ASSERTION_ON: u32 = 255;
const LONGEST_NAME: u32 = 256;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(port: u32, matching: *mut c_void) -> u32;
    fn IORegistryEntryCreateCFProperty(entry: u32, key: *const c_void, allocator: *const c_void, options: u32) -> *mut NSObject;
    fn IOObjectRelease(object: u32) -> i32;
    fn IOPSCopyPowerSourcesInfo() -> *mut NSObject;
    fn IOPSCopyPowerSourcesList(info: *const NSObject) -> *mut NSArray<NSObject>;
    fn IOPSGetPowerSourceDescription(info: *const NSObject, source: *const NSObject) -> *const NSDictionary<NSString, NSObject>;
    fn IOPMCopyAssertionsByProcess(by_process: *mut *mut NSDictionary<NSNumber, NSArray<NSDictionary<NSString, NSObject>>>) -> i32;
    fn IOPMAssertionCreateWithName(kind: *const NSString, level: u32, name: *const NSString, id: *mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
}

/// Against idle sleep, until dropped.
pub struct Assertion(u32);

impl Assertion {
    pub fn take() -> Option<Self> {
        let mut id = 0;
        // SAFETY: both strings live for the call, which writes the id.
        let code = unsafe { IOPMAssertionCreateWithName(&*NSString::from_str("PreventUserIdleSystemSleep"), ASSERTION_ON, &*NSString::from_str("A VCX session is working"), &raw mut id) };
        (code == 0).then_some(Self(id))
    }
}

impl Drop for Assertion {
    fn drop(&mut self) {
        // SAFETY: the id is one this process was given and has not released.
        unsafe { IOPMAssertionRelease(self.0) };
    }
}

/// The battery's percentage while the Mac runs on it, none on mains power.
pub fn battery() -> Option<i64> {
    // SAFETY: the two Copy calls give objects this function owns; the description belongs to `info`, alive to the end.
    unsafe {
        let info = Retained::from_raw(IOPSCopyPowerSourcesInfo())?;
        let sources = Retained::from_raw(IOPSCopyPowerSourcesList(&*info))?;
        sources.iter().find_map(|source| {
            let description = IOPSGetPowerSourceDescription(&*info, &*source).as_ref()?;
            let number = |key: &str| description.objectForKey(&NSString::from_str(key))?.downcast::<NSNumber>().ok().map(|number| number.as_i64());
            let state = description.objectForKey(&NSString::from_str("Power Source State"))?.downcast::<NSString>().ok()?;
            let (now, full) = (number("Current Capacity")?, number("Max Capacity").filter(|full| *full > 0)?);
            (state.to_string() == "Battery Power").then_some(now * 100 / full)
        })
    }
}

pub fn lid_closed() -> bool {
    root_flag("AppleClamshellState")
}

pub fn lid_sleep_disabled() -> bool {
    root_flag("SleepDisabled")
}

fn root_flag(key: &str) -> bool {
    // SAFETY: the matching dictionary is consumed by the lookup, the property is owned here, the service is released.
    unsafe {
        let root = IOServiceGetMatchingService(0, IOServiceMatching(c"IOPMrootDomain".as_ptr()));
        let value = Retained::from_raw(IORegistryEntryCreateCFProperty(root, (&raw const *NSString::from_str(key)).cast(), std::ptr::null(), 0));
        IOObjectRelease(root);
        value.and_then(|value| value.downcast::<NSNumber>().ok()).is_some_and(|value| value.as_bool())
    }
}

/// Whether another program says a task of its own must not be cut by sleep: a download, a backup, a build.
pub fn others_at_work() -> bool {
    let mut by_process = std::ptr::null_mut();
    // SAFETY: the call writes a dictionary this function then owns.
    let Some(by_process) = (unsafe { (IOPMCopyAssertionsByProcess(&raw mut by_process) == 0).then(|| Retained::from_raw(by_process)).flatten() }) else { return false };
    let (pids, assertions) = by_process.to_vecs();
    pids.iter().zip(assertions).any(|(pid, held)| {
        let pid = pid.as_i32();
        pid != std::process::id() as i32 && held.iter().any(|assertion| holds_sleep(&assertion)) && !NOT_TASKS.contains(&name_of(pid).as_str())
    })
}

fn holds_sleep(assertion: &NSDictionary<NSString, NSObject>) -> bool {
    let kind = assertion.objectForKey(&NSString::from_str("AssertType")).and_then(|kind| kind.downcast::<NSString>().ok());
    kind.is_some_and(|kind| ["PreventUserIdleSystemSleep", "PreventSystemSleep"].contains(&kind.to_string().as_str()))
}

fn name_of(pid: i32) -> String {
    let mut name = [0_u8; LONGEST_NAME as usize];
    // SAFETY: the call writes at most the length it is given.
    let length = unsafe { libc::proc_name(pid, name.as_mut_ptr().cast(), LONGEST_NAME) };
    String::from_utf8_lossy(&name[..usize::try_from(length).unwrap_or(0)]).into_owned()
}

/// Whether Wi-Fi or Ethernet (`en…`) carries an address a router gave.
pub fn online() -> bool {
    let mut first = std::ptr::null_mut();
    // SAFETY: getifaddrs gives a list this function walks, then frees once.
    unsafe {
        if libc::getifaddrs(&raw mut first) != 0 {
            return false;
        }
        let mut found = false;
        let mut at = first;
        while let Some(entry) = at.as_ref() {
            found |= routed(entry);
            at = entry.ifa_next;
        }
        libc::freeifaddrs(first);
        found
    }
}

/// SAFETY: `entry` comes from a live `getifaddrs` list.
unsafe fn routed(entry: &libc::ifaddrs) -> bool {
    let running = (libc::IFF_UP | libc::IFF_RUNNING) as u32;
    // SAFETY: the name is a C string, and an AF_INET address is a sockaddr_in.
    unsafe {
        if entry.ifa_flags & running != running || !std::ffi::CStr::from_ptr(entry.ifa_name).to_bytes().starts_with(b"en") {
            return false;
        }
        entry.ifa_addr.as_ref().is_some_and(|address| match i32::from(address.sa_family) {
            libc::AF_INET => !std::net::Ipv4Addr::from(u32::from_be((*entry.ifa_addr.cast::<libc::sockaddr_in>()).sin_addr.s_addr)).is_link_local(),
            // An IPv6-only network: a global address, not the fe80 one every interface gives itself.
            libc::AF_INET6 => (*entry.ifa_addr.cast::<libc::sockaddr_in6>()).sin6_addr.s6_addr[0] & 0xe0 == 0x20,
            _ => false,
        })
    }
}
