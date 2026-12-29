mod ring;
mod session;

use std::ffi::{CString, c_char, c_int, c_void};
use std::mem::size_of;
use std::process::ExitCode;
use std::ptr;
use std::sync::atomic::Ordering;

use pw_aaudio_shm::{
    AF_UNIX, EFD_CLOEXEC, EFD_NONBLOCK, MAP_SHARED, PROT_READ, PROT_WRITE, PW_AAUDIO_FMT_F32_LE,
    PW_AAUDIO_SHM_MAGIC, PW_AAUDIO_SHM_VERSION, PW_SHM_RING_BYTES, PwAaudioShm, SOCK_CLOEXEC,
    SOCK_STREAM, SockaddrUn, build_unix_sockaddr,
};
use ring::{consume_ring_resampled, consume_ring_to_buf};
use session::{AudioBackend, CallbackState, RecoveryConfig, StreamSession, handle_client};

#[cfg(target_arch = "aarch64")]
const SYS_MEMFD_CREATE: i64 = 279;
#[cfg(target_arch = "x86_64")]
const SYS_MEMFD_CREATE: i64 = 319;

const AAUDIO_OK: i32 = 0;
const AAUDIO_DIRECTION_OUTPUT: i32 = 0;
const AAUDIO_FORMAT_PCM_I16: i32 = 1;
const AAUDIO_FORMAT_PCM_FLOAT: i32 = 2;
const AAUDIO_SHARING_MODE_SHARED: i32 = 1;
const AAUDIO_PERFORMANCE_MODE_NONE: i32 = 10;
const AAUDIO_USAGE_MEDIA: i32 = 1;
const AAUDIO_CONTENT_TYPE_MUSIC: i32 = 2;
const AAUDIO_CALLBACK_RESULT_CONTINUE: i32 = 0;
const AAUDIO_STREAM_STATE_UNKNOWN: i32 = 1;
const AAUDIO_STREAM_STATE_STARTING: i32 = 3;
const AAUDIO_STREAM_STATE_STARTED: i32 = 4;

type AAudioStream = c_void;
type AAudioStreamBuilder = c_void;

type AAudioDataCallback = unsafe extern "C" fn(
    stream: *mut AAudioStream,
    user_data: *mut c_void,
    audio_data: *mut c_void,
    num_frames: i32,
) -> i32;

type AAudioErrorCallback =
    unsafe extern "C" fn(stream: *mut AAudioStream, user_data: *mut c_void, error: i32);

unsafe extern "C" {
    fn syscall(number: i64, ...) -> i64;
    fn ftruncate(fd: c_int, length: isize) -> c_int;
    fn mmap(
        addr: *mut c_void,
        length: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        offset: isize,
    ) -> *mut c_void;
    fn socket(domain: c_int, ty: c_int, protocol: c_int) -> c_int;
    fn bind(sockfd: c_int, addr: *const SockaddrUn, addrlen: u32) -> c_int;
    fn listen(sockfd: c_int, backlog: c_int) -> c_int;
    fn accept(sockfd: c_int, addr: *mut c_void, addrlen: *mut u32) -> c_int;
    fn eventfd(initval: u32, flags: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn unlink(pathname: *const c_char) -> c_int;

    fn AAudio_createStreamBuilder(builder: *mut *mut AAudioStreamBuilder) -> i32;
    fn AAudioStreamBuilder_delete(builder: *mut AAudioStreamBuilder) -> i32;
    fn AAudioStreamBuilder_openStream(
        builder: *mut AAudioStreamBuilder,
        stream: *mut *mut AAudioStream,
    ) -> i32;
    fn AAudioStreamBuilder_setDirection(builder: *mut AAudioStreamBuilder, direction: i32);
    fn AAudioStreamBuilder_setSharingMode(builder: *mut AAudioStreamBuilder, sharing_mode: i32);
    fn AAudioStreamBuilder_setPerformanceMode(builder: *mut AAudioStreamBuilder, mode: i32);
    fn AAudioStreamBuilder_setUsage(builder: *mut AAudioStreamBuilder, usage: i32);
    fn AAudioStreamBuilder_setContentType(builder: *mut AAudioStreamBuilder, content_type: i32);
    fn AAudioStreamBuilder_setChannelCount(builder: *mut AAudioStreamBuilder, channel_count: i32);
    fn AAudioStreamBuilder_setFormat(builder: *mut AAudioStreamBuilder, format: i32);
    fn AAudioStreamBuilder_setBufferCapacityInFrames(
        builder: *mut AAudioStreamBuilder,
        num_frames: i32,
    );
    fn AAudioStreamBuilder_setDataCallback(
        builder: *mut AAudioStreamBuilder,
        callback: AAudioDataCallback,
        user_data: *mut c_void,
    );
    fn AAudioStreamBuilder_setErrorCallback(
        builder: *mut AAudioStreamBuilder,
        callback: AAudioErrorCallback,
        user_data: *mut c_void,
    );
    fn AAudioStream_requestStart(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_requestStop(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_close(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_getSampleRate(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_waitForStateChange(
        stream: *mut AAudioStream,
        input_state: i32,
        next_state: *mut i32,
        timeout_nanoseconds: i64,
    ) -> i32;
}

unsafe extern "C" fn aaudio_data_cb(
    _stream: *mut AAudioStream,
    user_data: *mut c_void,
    audio_data: *mut c_void,
    num_frames: i32,
) -> i32 {
    // SAFETY: `user_data` is `&CallbackState` pointing to a heap-boxed `CallbackState`
    // that outlives the stream.
    let cb = unsafe { &*(user_data as *const CallbackState) };
    cb.record_callback();
    // SAFETY: `cb.shm` is a valid shared-memory mapping initialized before opening the stream.
    let shm = unsafe { &mut *cb.shm };
    let frame_size = (shm.frame_size as usize).max(4);
    let want_bytes = (num_frames.max(0) as usize) * frame_size;
    // SAFETY: AAudio guarantees `audio_data` is writable for `num_frames * frame_size` bytes during this callback.
    let out = unsafe { std::slice::from_raw_parts_mut(audio_data.cast::<u8>(), want_bytes) };

    let frames = num_frames.max(0) as usize;
    let prev_flush_seq = cb.last_flush_seq.load(Ordering::Acquire);
    let mut last_flush_seq = prev_flush_seq;
    let device_sample_rate = cb.device_sample_rate.load(Ordering::Acquire);
    let consumed = if device_sample_rate == 0 || device_sample_rate == shm.sample_rate {
        consume_ring_to_buf(shm, out, &mut last_flush_seq)
    } else {
        consume_ring_resampled(
            shm,
            out,
            frames,
            shm.sample_rate,
            device_sample_rate,
            &mut last_flush_seq,
        )
    };
    if last_flush_seq != prev_flush_seq {
        cb.last_flush_seq.store(last_flush_seq, Ordering::Release);
    }
    if consumed {
        cb.kick_wake();
    }
    AAUDIO_CALLBACK_RESULT_CONTINUE
}

unsafe extern "C" fn aaudio_error_cb(
    _stream: *mut AAudioStream,
    user_data: *mut c_void,
    err: i32,
) {
    // SAFETY: `user_data` is `&CallbackState` pointing to a heap-boxed `CallbackState`
    // that outlives the stream. Never call AAudioStream_requestStop/close here.
    let cb = unsafe { &*(user_data as *const CallbackState) };
    cb.signal_error(err);
}

struct AAudioBackend {
    stream: *mut AAudioStream,
}

impl AAudioBackend {
    fn new() -> Self {
        Self {
            stream: ptr::null_mut(),
        }
    }
}

impl AudioBackend for AAudioBackend {
    fn open_stream(&mut self, cb: &CallbackState) -> Result<u32, String> {
        self.close_stream();

        let mut builder: *mut AAudioStreamBuilder = ptr::null_mut();
        // SAFETY: `&mut builder` is a valid out-pointer to receive a newly allocated `AAudioStreamBuilder`.
        let res = unsafe { AAudio_createStreamBuilder(&mut builder) };
        if res != AAUDIO_OK || builder.is_null() {
            return Err(format!("createStreamBuilder failed: {res}"));
        }

        // SAFETY: `cb.shm` is a valid mapped `PwAaudioShm` alive for the process lifetime.
        let shm = unsafe { &*cb.shm };
        let fmt = if shm.format == PW_AAUDIO_FMT_F32_LE {
            AAUDIO_FORMAT_PCM_FLOAT
        } else {
            AAUDIO_FORMAT_PCM_I16
        };
        let user_data = (cb as *const CallbackState) as *mut c_void;

        // SAFETY: `builder` is valid and `cb` is heap-boxed for the process lifetime,
        // outliving any stream opened from `builder`.
        unsafe {
            AAudioStreamBuilder_setDirection(builder, AAUDIO_DIRECTION_OUTPUT);
            AAudioStreamBuilder_setSharingMode(builder, AAUDIO_SHARING_MODE_SHARED);
            AAudioStreamBuilder_setPerformanceMode(builder, AAUDIO_PERFORMANCE_MODE_NONE);
            AAudioStreamBuilder_setUsage(builder, AAUDIO_USAGE_MEDIA);
            AAudioStreamBuilder_setContentType(builder, AAUDIO_CONTENT_TYPE_MUSIC);
            AAudioStreamBuilder_setChannelCount(builder, shm.channels as i32);
            AAudioStreamBuilder_setFormat(builder, fmt);
            AAudioStreamBuilder_setBufferCapacityInFrames(
                builder,
                (shm.sample_rate as i32 / 5).max(4096),
            );
            AAudioStreamBuilder_setDataCallback(builder, aaudio_data_cb, user_data);
            AAudioStreamBuilder_setErrorCallback(builder, aaudio_error_cb, user_data);
        }

        // SAFETY: `builder` and `&mut self.stream` are valid pointers; `builder` is deleted immediately after.
        let res = unsafe { AAudioStreamBuilder_openStream(builder, &mut self.stream) };
        // SAFETY: `builder` is no longer needed after `openStream`.
        unsafe { AAudioStreamBuilder_delete(builder) };
        if res != AAUDIO_OK || self.stream.is_null() {
            self.stream = ptr::null_mut();
            return Err(format!("openStream failed: {res}"));
        }

        // SAFETY: `self.stream` is valid and open.
        Ok(unsafe { AAudioStream_getSampleRate(self.stream) }.max(1) as u32)
    }

    fn start_stream(&mut self) -> Result<(), String> {
        if self.stream.is_null() {
            return Err("stream not open".to_string());
        }
        // SAFETY: `self.stream` is non-null and open.
        let res = unsafe { AAudioStream_requestStart(self.stream) };
        if res != AAUDIO_OK {
            return Err(format!("requestStart failed: {res}"));
        }
        Ok(())
    }

    fn stop_stream(&mut self) -> Result<(), String> {
        if self.stream.is_null() {
            return Ok(());
        }
        // SAFETY: `self.stream` is non-null and open.
        let res = unsafe { AAudioStream_requestStop(self.stream) };
        if res != AAUDIO_OK {
            return Err(format!("requestStop failed: {res}"));
        }
        Ok(())
    }

    fn close_stream(&mut self) {
        if !self.stream.is_null() {
            // SAFETY: `self.stream` is a valid non-null `AAudioStream` previously opened
            // by `AAudioStreamBuilder_openStream`.
            unsafe {
                AAudioStream_requestStop(self.stream);
                AAudioStream_close(self.stream);
            }
            self.stream = ptr::null_mut();
        }
    }

    fn is_open(&self) -> bool {
        !self.stream.is_null()
    }

    fn is_healthy_running(&mut self) -> bool {
        if self.stream.is_null() {
            return false;
        }
        let mut next_state = AAUDIO_STREAM_STATE_UNKNOWN;
        // SAFETY: `self.stream` is non-null and open; `&mut next_state` is a valid out-pointer.
        let res = unsafe {
            AAudioStream_waitForStateChange(
                self.stream,
                AAUDIO_STREAM_STATE_UNKNOWN,
                &mut next_state,
                0,
            )
        };
        res == AAUDIO_OK
            && (next_state == AAUDIO_STREAM_STATE_STARTING
                || next_state == AAUDIO_STREAM_STATE_STARTED)
    }
}

fn create_shm() -> Result<(c_int, *mut PwAaudioShm), String> {
    // SAFETY: `memfd_create` syscall with static NUL-terminated name and `MFD_CLOEXEC` (1).
    let shm_fd = unsafe { syscall(SYS_MEMFD_CREATE, c"pw_aaudio_shm".as_ptr(), 1u32) } as c_int;
    if shm_fd < 0 {
        return Err(format!("memfd_create failed: {}", std::io::Error::last_os_error()));
    }
    // SAFETY: `shm_fd` is a valid memfd descriptor returned by `memfd_create`.
    if unsafe { ftruncate(shm_fd, size_of::<PwAaudioShm>() as isize) } != 0 {
        // SAFETY: Closing `shm_fd` after `ftruncate` failure.
        unsafe { close(shm_fd) };
        return Err(format!("ftruncate failed: {}", std::io::Error::last_os_error()));
    }

    // SAFETY: Mapping `size_of::<PwAaudioShm>()` bytes backed by `shm_fd` with `MAP_SHARED`.
    let shm_ptr = unsafe {
        mmap(
            ptr::null_mut(),
            size_of::<PwAaudioShm>(),
            PROT_READ | PROT_WRITE,
            MAP_SHARED,
            shm_fd,
            0,
        )
    } as *mut PwAaudioShm;
    if shm_ptr as usize == usize::MAX {
        // SAFETY: Closing `shm_fd` after `mmap` failure.
        unsafe { close(shm_fd) };
        return Err(format!("mmap failed: {}", std::io::Error::last_os_error()));
    }

    // SAFETY: `shm_ptr` is a valid, freshly zeroed/mapped `PwAaudioShm` exclusively owned at startup.
    unsafe {
        ptr::write_bytes(shm_ptr, 0, 1);
        (*shm_ptr).magic = PW_AAUDIO_SHM_MAGIC;
        (*shm_ptr).version = PW_AAUDIO_SHM_VERSION;
        (*shm_ptr).volume_q16 = 0x10000;
        (*shm_ptr).ring_bytes = PW_SHM_RING_BYTES as u32;
    }
    Ok((shm_fd, shm_ptr))
}

fn bind_unix_socket(sock_path: &str) -> Result<c_int, String> {
    if !sock_path.starts_with('@') {
        let c_sock = CString::new(sock_path).map_err(|e| e.to_string())?;
        // SAFETY: `c_sock` is a valid NUL-terminated path string.
        unsafe { unlink(c_sock.as_ptr()) };
    }
    let (addr, addrlen) =
        build_unix_sockaddr(sock_path).ok_or_else(|| "socket path invalid or too long".to_string())?;
    // SAFETY: Standard POSIX `socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0)`.
    let listen_fd = unsafe { socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0) };
    if listen_fd < 0 {
        return Err(format!("socket failed: {}", std::io::Error::last_os_error()));
    }
    // SAFETY: `listen_fd` and `&addr` with `addrlen <= sizeof(SockaddrUn)` are valid.
    if unsafe { bind(listen_fd, &addr, addrlen) } != 0 {
        // SAFETY: Closing `listen_fd` after `bind` failure.
        unsafe { close(listen_fd) };
        return Err(format!("bind({}) failed: {}", sock_path, std::io::Error::last_os_error()));
    }
    // SAFETY: `listen_fd` is bound and valid.
    if unsafe { listen(listen_fd, 4) } != 0 {
        // SAFETY: Closing `listen_fd` after `listen` failure.
        unsafe { close(listen_fd) };
        return Err(format!("listen failed: {}", std::io::Error::last_os_error()));
    }
    Ok(listen_fd)
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let sock_path = args
        .windows(2)
        .find(|w| w[0] == "--socket")
        .map(|w| w[1].clone())
        .ok_or_else(|| format!("Usage: {} --socket <path>", args[0]))?;

    let (shm_fd, shm_ptr) = create_shm()?;
    let listen_fd = bind_unix_socket(&sock_path)?;

    // SAFETY: `eventfd` syscall with `EFD_NONBLOCK | EFD_CLOEXEC`.
    let wake_efd = unsafe { eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC) };
    if wake_efd < 0 {
        return Err(format!("eventfd(wake) failed: {}", std::io::Error::last_os_error()));
    }
    // SAFETY: `eventfd` syscall with `EFD_NONBLOCK | EFD_CLOEXEC`.
    let error_efd = unsafe { eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC) };
    if error_efd < 0 {
        return Err(format!("eventfd(error) failed: {}", std::io::Error::last_os_error()));
    }

    let cb = Box::new(CallbackState::new(shm_ptr, wake_efd, error_efd));
    let mut session = StreamSession::new(AAudioBackend::new(), RecoveryConfig::default());

    loop {
        // SAFETY: `listen_fd` is a valid listening socket.
        let client_fd = unsafe { accept(listen_fd, ptr::null_mut(), ptr::null_mut()) };
        if client_fd >= 0 {
            handle_client(client_fd, shm_fd, &cb, &mut session);
        }
    }
}

fn main() -> ExitCode {
    if let Err(err) = run() {
        eprintln!("aaudio_sink: {}", err);
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
