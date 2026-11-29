use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::ptr;
use std::sync::Mutex;

use crate::dns::SockAddrIn;

const AF_INET: u16 = 2;
const IFF_UP: c_uint = 0x1;
const IFF_LOOPBACK: c_uint = 0x8;
const IFF_RUNNING: c_uint = 0x40;
const IFF_MULTICAST: c_uint = 0x1000;
const RTLD_NEXT: *mut c_void = (-1isize) as *mut c_void;

#[repr(C)]
pub struct IfAddrs {
    pub ifa_next: *mut IfAddrs,
    pub ifa_name: *mut c_char,
    pub ifa_flags: c_uint,
    pub ifa_addr: *mut SockAddrIn,
    pub ifa_netmask: *mut SockAddrIn,
    pub ifa_ifu: *mut SockAddrIn,
    pub ifa_data: *mut c_void,
}

#[repr(C)]
struct OwnedIfAddrs {
    ifaddrs: IfAddrs,
    addr: SockAddrIn,
    netmask: SockAddrIn,
    name: [u8; 16],
}

// SAFETY: `OwnedIfAddrs` is only accessed or dropped via `OWN_IFADDRS` after C calls `freeifaddrs`.
unsafe impl Send for OwnedIfAddrs {}

static OWN_IFADDRS: Mutex<Option<HashMap<usize, Vec<Box<OwnedIfAddrs>>>>> = Mutex::new(None);

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

type GetIfAddrsFn = unsafe extern "C" fn(*mut *mut IfAddrs) -> c_int;
type FreeIfAddrsFn = unsafe extern "C" fn(*mut IfAddrs);

/// Detects the active outbound IPv4 address using a connected UDP socket without netlink.
fn detect_local_ipv4() -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn make_sockaddr_in(ip: Ipv4Addr) -> SockAddrIn {
    SockAddrIn {
        sin_family: AF_INET,
        sin_port: 0,
        sin_addr: u32::from_ne_bytes(ip.octets()),
        sin_zero: [0; 8],
    }
}

fn build_owned_entry(
    name_bytes: &[u8],
    flags: c_uint,
    ip: Ipv4Addr,
    netmask: Ipv4Addr,
) -> Box<OwnedIfAddrs> {
    let mut name = [0u8; 16];
    let len = name_bytes.len().min(15);
    name[..len].copy_from_slice(&name_bytes[..len]);

    let mut boxed = Box::new(OwnedIfAddrs {
        ifaddrs: IfAddrs {
            ifa_next: ptr::null_mut(),
            ifa_name: ptr::null_mut(),
            ifa_flags: flags,
            ifa_addr: ptr::null_mut(),
            ifa_netmask: ptr::null_mut(),
            ifa_ifu: ptr::null_mut(),
            ifa_data: ptr::null_mut(),
        },
        addr: make_sockaddr_in(ip),
        netmask: make_sockaddr_in(netmask),
        name,
    });

    boxed.ifaddrs.ifa_name = boxed.name.as_mut_ptr().cast::<c_char>();
    boxed.ifaddrs.ifa_addr = &mut boxed.addr;
    boxed.ifaddrs.ifa_netmask = &mut boxed.netmask;
    boxed
}

fn has_non_loopback_ipv4(head: *mut IfAddrs) -> bool {
    let mut cur = head;
    while !cur.is_null() {
        // SAFETY: `cur` is a valid non-null `IfAddrs` node returned by libc `getifaddrs`.
        let node = unsafe { &*cur };
        if !node.ifa_addr.is_null() && (node.ifa_flags & IFF_LOOPBACK) == 0 {
            // SAFETY: `ifa_addr` is non-null and its first two bytes hold `sa_family`.
            let family = unsafe { (*node.ifa_addr).sin_family };
            if family == AF_INET {
                return true;
            }
        }
        cur = node.ifa_next;
    }
    false
}

/// Provides `getifaddrs` fallback on Android where netlink `RTM_GETADDR` is blocked by SELinux.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getifaddrs(ifap: *mut *mut IfAddrs) -> c_int {
    if ifap.is_null() {
        return -1;
    }

    // SAFETY: `RTLD_NEXT` and static C string literal `"getifaddrs"` are valid arguments to `dlsym`.
    let real_get_sym = unsafe { dlsym(RTLD_NEXT, c"getifaddrs".as_ptr()) };
    // SAFETY: `RTLD_NEXT` and static C string literal `"freeifaddrs"` are valid arguments to `dlsym`.
    let real_free_sym = unsafe { dlsym(RTLD_NEXT, c"freeifaddrs".as_ptr()) };

    if !real_get_sym.is_null() {
        // SAFETY: `real_get_sym` is the libc `getifaddrs` function pointer.
        let real_get: GetIfAddrsFn = unsafe { std::mem::transmute(real_get_sym) };
        let mut real_list: *mut IfAddrs = ptr::null_mut();
        // SAFETY: `real_list` is a valid out-pointer.
        let rc = unsafe { real_get(&mut real_list) };
        if rc == 0 && !real_list.is_null() && has_non_loopback_ipv4(real_list) {
            // SAFETY: `ifap` was checked non-null above.
            unsafe { *ifap = real_list };
            return 0;
        }
        if !real_list.is_null() && !real_free_sym.is_null() {
            // SAFETY: `real_free_sym` is the libc `freeifaddrs` pointer and `real_list` came from `real_get`.
            let real_free: FreeIfAddrsFn = unsafe { std::mem::transmute(real_free_sym) };
            // SAFETY: Freeing the incomplete/empty list before returning synthetic entries.
            unsafe { real_free(real_list) };
        }
    }

    let mut entries = Vec::new();
    if let Some(local_ip) = detect_local_ipv4() {
        entries.push(build_owned_entry(
            b"wlan0",
            IFF_UP | IFF_RUNNING | IFF_MULTICAST,
            local_ip,
            Ipv4Addr::new(255, 255, 255, 0),
        ));
    }
    entries.push(build_owned_entry(
        b"lo",
        IFF_UP | IFF_LOOPBACK | IFF_RUNNING,
        Ipv4Addr::LOCALHOST,
        Ipv4Addr::new(255, 0, 0, 0),
    ));

    for idx in 0..entries.len().saturating_sub(1) {
        let next_ptr: *mut IfAddrs = &mut entries[idx + 1].ifaddrs;
        entries[idx].ifaddrs.ifa_next = next_ptr;
    }

    let head_ptr: *mut IfAddrs = &mut entries[0].ifaddrs;
    // SAFETY: `ifap` was checked non-null above.
    unsafe { *ifap = head_ptr };

    if let Ok(mut guard) = OWN_IFADDRS.lock() {
        guard
            .get_or_insert_with(HashMap::new)
            .insert(head_ptr as usize, entries);
    }
    0
}

/// Frees synthetic `IfAddrs` lists allocated by `getifaddrs`, or delegates to libc `freeifaddrs`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn freeifaddrs(ifa: *mut IfAddrs) {
    if ifa.is_null() {
        return;
    }
    if let Ok(mut guard) = OWN_IFADDRS.lock()
        && let Some(map) = guard.as_mut()
        && map.remove(&(ifa as usize)).is_some()
    {
        return;
    }
    // SAFETY: `RTLD_NEXT` and static C string literal `"freeifaddrs"` are valid arguments to `dlsym`.
    let real_free_sym = unsafe { dlsym(RTLD_NEXT, CStr::from_bytes_with_nul(b"freeifaddrs\0").unwrap().as_ptr()) };
    if !real_free_sym.is_null() {
        // SAFETY: `real_free_sym` is the libc `freeifaddrs` function pointer.
        let real_free: FreeIfAddrsFn = unsafe { std::mem::transmute(real_free_sym) };
        // SAFETY: `ifa` was not in `OWN_IFADDRS`, so it belongs to libc `getifaddrs`.
        unsafe { real_free(ifa) };
    }
}
