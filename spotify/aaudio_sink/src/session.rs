use std::ffi::{c_int, c_ulong, c_void};
use std::io::ErrorKind;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use pw_aaudio_shm::{
    PW_AAUDIO_CMD_ACTIVE, PW_AAUDIO_CMD_CONFIG, PW_AAUDIO_CMD_QUIT, PwAaudioShm,
};

use crate::ring::send_shm_fds;

const POLLIN: i16 = 0x0001;
const POLLERR: i16 = 0x0008;
const POLLHUP: i16 = 0x0010;
const POLLNVAL: i16 = 0x0020;

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

unsafe extern "C" {
    fn poll(fds: *mut PollFd, nfds: c_ulong, timeout: c_int) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
    fn recv(sockfd: c_int, buf: *mut c_void, len: usize, flags: c_int) -> isize;
    fn close(fd: c_int) -> c_int;
}

/// Shared callback state accessed across the main loop, AAudio data callback,
/// and AAudio error callback. All cross-thread fields are atomic or fds.
pub struct CallbackState {
    pub shm: *mut PwAaudioShm,
    pub wake_efd: c_int,
    pub error_efd: c_int,
    pub last_flush_seq: AtomicU32,
    pub device_sample_rate: AtomicU32,
    pub callback_count: AtomicU64,
    pub stream_broken: AtomicBool,
    pub last_error: AtomicI32,
}

// SAFETY: `shm` is mapped once for the process lifetime (or null in unit tests)
// and all fields mutated across threads are atomics or non-blocking eventfds.
unsafe impl Sync for CallbackState {}
// SAFETY: Same invariant as `Sync`; `CallbackState` owns no non-Send interior state.
unsafe impl Send for CallbackState {}

impl CallbackState {
    pub fn new(shm: *mut PwAaudioShm, wake_efd: c_int, error_efd: c_int) -> Self {
        Self {
            shm,
            wake_efd,
            error_efd,
            last_flush_seq: AtomicU32::new(0),
            device_sample_rate: AtomicU32::new(0),
            callback_count: AtomicU64::new(0),
            stream_broken: AtomicBool::new(false),
            last_error: AtomicI32::new(0),
        }
    }

    pub fn signal_error(&self, err: i32) {
        self.last_error.store(err, Ordering::Relaxed);
        self.stream_broken.store(true, Ordering::Release);
        if self.error_efd >= 0 {
            let one: u64 = 1;
            // SAFETY: `self.error_efd` is a valid non-blocking eventfd and `&one` is 8 bytes.
            let _ = unsafe { write(self.error_efd, (&one as *const u64).cast::<c_void>(), 8) };
        }
    }

    pub fn drain_error_signal(&self) -> Option<i32> {
        if self.error_efd >= 0 {
            let mut count: u64 = 0;
            // SAFETY: `self.error_efd` is a valid non-blocking eventfd and `&mut count` is 8 bytes.
            while unsafe { read(self.error_efd, (&mut count as *mut u64).cast::<c_void>(), 8) } > 0
            {
            }
        }
        if self.stream_broken.swap(false, Ordering::AcqRel) {
            Some(self.last_error.load(Ordering::Relaxed))
        } else {
            None
        }
    }

    pub fn clear_error_signal(&self) {
        if self.error_efd >= 0 {
            let mut count: u64 = 0;
            // SAFETY: `self.error_efd` is a valid non-blocking eventfd and `&mut count` is 8 bytes.
            while unsafe { read(self.error_efd, (&mut count as *mut u64).cast::<c_void>(), 8) } > 0
            {
            }
        }
        self.stream_broken.store(false, Ordering::Release);
    }

    pub fn is_broken(&self) -> bool {
        self.stream_broken.load(Ordering::Acquire)
    }

    pub fn is_active(&self) -> bool {
        if self.shm.is_null() {
            return false;
        }
        // SAFETY: `self.shm` is non-null and points to a valid mapped `PwAaudioShm`
        // whose `active` field is an aligned `u32`.
        unsafe { AtomicU32::from_ptr(&mut (*self.shm).active) }.load(Ordering::Acquire) != 0
    }

    pub fn kick_wake(&self) {
        if self.wake_efd >= 0 {
            let one: u64 = 1;
            // SAFETY: `self.wake_efd` is a valid non-blocking eventfd and `&one` is 8 bytes.
            let _ = unsafe { write(self.wake_efd, (&one as *const u64).cast::<c_void>(), 8) };
        }
    }

    pub fn record_callback(&self) {
        self.callback_count.fetch_add(1, Ordering::Relaxed);
    }

    pub fn callback_count(&self) -> u64 {
        self.callback_count.load(Ordering::Relaxed)
    }
}

pub trait AudioBackend {
    /// Opens a new stream without starting it and returns the device sample rate.
    fn open_stream(&mut self, cb: &CallbackState) -> Result<u32, String>;
    fn start_stream(&mut self) -> Result<(), String>;
    fn stop_stream(&mut self) -> Result<(), String>;
    /// Stops if needed and closes the stream; guarantees callbacks have stopped before returning.
    fn close_stream(&mut self);
    fn is_open(&self) -> bool;
    fn is_healthy_running(&mut self) -> bool;
}

#[derive(Clone, Debug)]
pub struct RecoveryConfig {
    pub initial_retry_delay: Duration,
    pub max_retry_delay: Duration,
    pub watchdog_interval: Duration,
    pub stall_timeout: Duration,
}

impl Default for RecoveryConfig {
    fn default() -> Self {
        Self {
            initial_retry_delay: Duration::from_millis(100),
            max_retry_delay: Duration::from_millis(1000),
            watchdog_interval: Duration::from_millis(1000),
            stall_timeout: Duration::from_millis(2000),
        }
    }
}

pub struct StreamSession<B: AudioBackend> {
    pub backend: B,
    pub config: RecoveryConfig,
    configured: bool,
    needs_recovery: bool,
    next_retry_at: Option<Instant>,
    current_retry_delay: Duration,
    last_reopen_at: Option<Instant>,
    last_cb_count: u64,
    last_cb_progress: Instant,
}

impl<B: AudioBackend> StreamSession<B> {
    pub fn new(backend: B, config: RecoveryConfig) -> Self {
        let initial = config.initial_retry_delay;
        Self {
            backend,
            config,
            configured: false,
            needs_recovery: false,
            next_retry_at: None,
            current_retry_delay: initial,
            last_reopen_at: None,
            last_cb_count: 0,
            last_cb_progress: Instant::now(),
        }
    }

    fn reopen_stream(&mut self, cb: &CallbackState, now: Instant) -> Result<(), String> {
        self.last_reopen_at = Some(now);
        self.backend.close_stream();
        cb.clear_error_signal();
        let rate = self.backend.open_stream(cb)?;
        cb.device_sample_rate.store(rate.max(1), Ordering::Release);
        if cb.is_active() {
            if let Err(err) = self.backend.start_stream() {
                self.backend.close_stream();
                return Err(err);
            }
            self.last_cb_count = cb.callback_count();
            self.last_cb_progress = now;
            cb.kick_wake();
        }
        self.needs_recovery = false;
        self.next_retry_at = None;
        self.current_retry_delay = self.config.initial_retry_delay;
        Ok(())
    }

    fn schedule_retry(&mut self, now: Instant) {
        self.needs_recovery = true;
        self.next_retry_at = Some(now + self.current_retry_delay);
        self.current_retry_delay = (self.current_retry_delay * 2).min(self.config.max_retry_delay);
    }

    fn recover_now_or_backoff(
        &mut self,
        cb: &CallbackState,
        now: Instant,
        allow_immediate: bool,
    ) {
        if !self.configured || !cb.is_active() {
            self.backend.close_stream();
            cb.clear_error_signal();
            self.needs_recovery = true;
            self.next_retry_at = None;
            return;
        }
        if allow_immediate {
            self.current_retry_delay = self.config.initial_retry_delay;
            if let Err(err) = self.reopen_stream(cb, now) {
                eprintln!("aaudio_sink: recovery failed: {err}");
                self.schedule_retry(now);
            }
        } else {
            self.backend.close_stream();
            cb.clear_error_signal();
            self.schedule_retry(now);
        }
    }

    pub fn on_command(&mut self, cmd: u8, cb: &CallbackState, now: Instant) {
        if cmd == PW_AAUDIO_CMD_CONFIG {
            self.configured = true;
            self.current_retry_delay = self.config.initial_retry_delay;
            if let Err(err) = self.reopen_stream(cb, now) {
                eprintln!("aaudio_sink: {err}");
                self.needs_recovery = true;
                if cb.is_active() {
                    self.schedule_retry(now);
                }
            }
        } else if cmd == PW_AAUDIO_CMD_ACTIVE {
            if !self.configured {
                return;
            }
            if cb.is_active() {
                if self.needs_recovery || cb.is_broken() || !self.backend.is_open() {
                    self.recover_now_or_backoff(cb, now, true);
                } else {
                    match self.backend.start_stream() {
                        Ok(()) => {
                            self.last_cb_count = cb.callback_count();
                            self.last_cb_progress = now;
                            cb.kick_wake();
                        }
                        Err(err) => {
                            eprintln!("aaudio_sink: start failed: {err}; recovering");
                            self.recover_now_or_backoff(cb, now, true);
                        }
                    }
                }
            } else {
                self.next_retry_at = None;
                if self.needs_recovery || cb.is_broken() {
                    self.backend.close_stream();
                    cb.clear_error_signal();
                    self.needs_recovery = true;
                } else if self.backend.is_open()
                    && let Err(err) = self.backend.stop_stream()
                {
                    eprintln!("aaudio_sink: stop failed: {err}; closing stream");
                    self.backend.close_stream();
                    cb.clear_error_signal();
                    self.needs_recovery = true;
                }
            }
        }
    }

    pub fn on_error_signal(&mut self, cb: &CallbackState, now: Instant) {
        let err = cb.drain_error_signal();
        eprintln!("aaudio_sink: stream error ({err:?}); recovering");
        let allow_immediate = match self.last_reopen_at {
            None => true,
            Some(last) => {
                cb.callback_count() != self.last_cb_count
                    || now.duration_since(last) >= self.config.max_retry_delay
            }
        };
        self.recover_now_or_backoff(cb, now, allow_immediate);
    }

    pub fn on_tick(&mut self, cb: &CallbackState, now: Instant) {
        if cb.is_broken() {
            self.on_error_signal(cb, now);
            return;
        }
        if self.needs_recovery {
            if self.configured && cb.is_active() {
                if self.next_retry_at.is_none_or(|t| now >= t)
                    && let Err(err) = self.reopen_stream(cb, now)
                {
                    eprintln!("aaudio_sink: recovery retry failed: {err}");
                    self.schedule_retry(now);
                }
            } else {
                self.backend.close_stream();
                self.next_retry_at = None;
            }
            return;
        }
        if self.configured && self.backend.is_open() && cb.is_active() {
            if !self.backend.is_healthy_running() {
                eprintln!("aaudio_sink: stream reported unhealthy state; recovering");
                self.recover_now_or_backoff(cb, now, true);
                return;
            }
            let count = cb.callback_count();
            if count != self.last_cb_count {
                self.last_cb_count = count;
                self.last_cb_progress = now;
            } else if now.duration_since(self.last_cb_progress) >= self.config.stall_timeout {
                eprintln!("aaudio_sink: audio callback stalled; recovering");
                self.recover_now_or_backoff(cb, now, true);
            }
        }
    }

    pub fn poll_timeout_ms(&self, cb: &CallbackState, now: Instant) -> c_int {
        if cb.is_broken() {
            return 0;
        }
        if self.needs_recovery {
            if self.configured && cb.is_active() {
                return match self.next_retry_at {
                    None => 0,
                    Some(target) => target
                        .saturating_duration_since(now)
                        .as_millis()
                        .min(i32::MAX as u128) as c_int,
                };
            }
            return -1;
        }
        if self.configured && self.backend.is_open() && cb.is_active() {
            self.config
                .watchdog_interval
                .as_millis()
                .min(i32::MAX as u128) as c_int
        } else {
            -1
        }
    }

    pub fn on_client_disconnect(&mut self, cb: &CallbackState) {
        self.backend.close_stream();
        cb.clear_error_signal();
        self.configured = false;
        self.needs_recovery = false;
        self.next_retry_at = None;
        self.current_retry_delay = self.config.initial_retry_delay;
        self.last_reopen_at = None;
    }
}

pub fn handle_client<B: AudioBackend>(
    client_fd: c_int,
    shm_fd: c_int,
    cb: &CallbackState,
    session: &mut StreamSession<B>,
) {
    if !send_shm_fds(client_fd, shm_fd, cb.wake_efd) {
        // SAFETY: `client_fd` is valid and failed handshake.
        unsafe { close(client_fd) };
        return;
    }

    loop {
        let now = Instant::now();
        let timeout = session.poll_timeout_ms(cb, now);
        let mut fds = [
            PollFd {
                fd: client_fd,
                events: POLLIN,
                revents: 0,
            },
            PollFd {
                fd: cb.error_efd,
                events: POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: `fds` points to a valid 2-element `PollFd` array.
        let ret = unsafe { poll(fds.as_mut_ptr(), 2, timeout) };
        if ret < 0 {
            if std::io::Error::last_os_error().kind() == ErrorKind::Interrupted {
                continue;
            }
            break;
        }

        if (fds[0].revents & POLLIN) != 0 {
            let mut cmd = 0u8;
            // SAFETY: `client_fd` is valid and `&mut cmd` is a 1-byte buffer.
            let n = unsafe { recv(client_fd, (&mut cmd as *mut u8).cast::<c_void>(), 1, 0) };
            if n == 1 {
                if cmd == PW_AAUDIO_CMD_QUIT {
                    break;
                }
                session.on_command(cmd, cb, Instant::now());
            } else if n == 0 {
                break;
            } else if std::io::Error::last_os_error().kind() != ErrorKind::Interrupted {
                break;
            }
        } else if (fds[0].revents & (POLLHUP | POLLERR | POLLNVAL)) != 0 {
            break;
        }

        if (fds[1].revents & POLLIN) != 0 || cb.is_broken() {
            session.on_error_signal(cb, Instant::now());
        }

        session.on_tick(cb, Instant::now());
    }

    // SAFETY: `client_fd` is valid and owned by this function.
    unsafe { close(client_fd) };
    session.on_client_disconnect(cb);
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_aaudio_shm::{
        AF_UNIX, EFD_CLOEXEC, EFD_NONBLOCK, PW_AAUDIO_SHM_MAGIC, PW_AAUDIO_SHM_VERSION,
        PW_SHM_RING_BYTES, SOCK_CLOEXEC, SOCK_STREAM,
    };
    use std::collections::VecDeque;
    use std::mem::zeroed;
    use std::sync::{Arc, Mutex};
    use std::thread;

    unsafe extern "C" {
        fn eventfd(initval: u32, flags: c_int) -> c_int;
        fn socketpair(domain: c_int, ty: c_int, protocol: c_int, sv: *mut c_int) -> c_int;
        fn send(sockfd: c_int, buf: *const c_void, len: usize, flags: c_int) -> isize;
    }

    const AAUDIO_ERROR_DISCONNECTED: i32 = -899;
    const AAUDIO_ERROR_INTERNAL: i32 = -896;
    const AAUDIO_ERROR_TIMEOUT: i32 = -887;

    fn make_shm(active: bool) -> Box<PwAaudioShm> {
        // SAFETY: `PwAaudioShm` is a plain POD struct that is valid when zeroed.
        let mut shm = Box::new(unsafe { zeroed::<PwAaudioShm>() });
        shm.magic = PW_AAUDIO_SHM_MAGIC;
        shm.version = PW_AAUDIO_SHM_VERSION;
        shm.ring_bytes = PW_SHM_RING_BYTES as u32;
        shm.sample_rate = 48000;
        shm.channels = 2;
        shm.frame_size = 8;
        shm.active = u32::from(active);
        shm
    }

    fn make_eventfd() -> c_int {
        // SAFETY: Standard Linux `eventfd` creation with non-blocking and close-on-exec flags.
        let fd = unsafe { eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC) };
        assert!(fd >= 0);
        fd
    }

    fn drain_efd(fd: c_int) -> u64 {
        let mut total = 0u64;
        let mut val = 0u64;
        // SAFETY: `fd` is a valid non-blocking eventfd and `&mut val` is 8 bytes.
        while unsafe { read(fd, (&mut val as *mut u64).cast::<c_void>(), 8) } == 8 {
            total += val;
        }
        total
    }

    fn close_fd(fd: c_int) {
        if fd >= 0 {
            // SAFETY: `fd` is an open file descriptor owned by the test.
            unsafe { close(fd) };
        }
    }

    struct FakeAudioBackend {
        is_open: bool,
        is_started: bool,
        healthy: bool,
        open_results: VecDeque<Result<u32, String>>,
        start_results: VecDeque<Result<(), String>>,
        stop_results: VecDeque<Result<(), String>>,
        default_rate: u32,
        events: Vec<&'static str>,
        open_count: usize,
        start_count: usize,
        stop_count: usize,
        close_count: usize,
    }

    impl FakeAudioBackend {
        fn new(default_rate: u32) -> Self {
            Self {
                is_open: false,
                is_started: false,
                healthy: true,
                open_results: VecDeque::new(),
                start_results: VecDeque::new(),
                stop_results: VecDeque::new(),
                default_rate,
                events: Vec::new(),
                open_count: 0,
                start_count: 0,
                stop_count: 0,
                close_count: 0,
            }
        }
    }

    impl AudioBackend for FakeAudioBackend {
        fn open_stream(&mut self, _cb: &CallbackState) -> Result<u32, String> {
            self.open_count += 1;
            self.events.push("open");
            let res = self
                .open_results
                .pop_front()
                .unwrap_or(Ok(self.default_rate));
            if res.is_ok() {
                self.is_open = true;
                self.is_started = false;
                self.healthy = true;
            }
            res
        }

        fn start_stream(&mut self) -> Result<(), String> {
            self.start_count += 1;
            self.events.push("start");
            let res = self.start_results.pop_front().unwrap_or(Ok(()));
            if res.is_ok() {
                self.is_started = true;
            }
            res
        }

        fn stop_stream(&mut self) -> Result<(), String> {
            self.stop_count += 1;
            self.events.push("stop");
            let res = self.stop_results.pop_front().unwrap_or(Ok(()));
            if res.is_ok() {
                self.is_started = false;
            }
            res
        }

        fn close_stream(&mut self) {
            if self.is_open {
                self.close_count += 1;
                self.events.push("close");
                self.is_open = false;
                self.is_started = false;
            }
        }

        fn is_open(&self) -> bool {
            self.is_open
        }

        fn is_healthy_running(&mut self) -> bool {
            self.healthy
        }
    }

    fn set_active(shm: &mut PwAaudioShm, active: bool) {
        // SAFETY: `shm.active` is an aligned `u32` owned by the test.
        unsafe { AtomicU32::from_ptr(&mut shm.active) }
            .store(u32::from(active), Ordering::Release);
    }

    #[test]
    fn test_disconnect_error_recovers_stream_and_updates_sample_rate() {
        let mut shm = make_shm(true);
        let wake_efd = make_eventfd();
        let error_efd = make_eventfd();
        let cb = CallbackState::new(&mut *shm, wake_efd, error_efd);
        let mut backend = FakeAudioBackend::new(48000);
        backend.open_results.push_back(Ok(48000));
        backend.open_results.push_back(Ok(44100));
        let mut session = StreamSession::new(backend, RecoveryConfig::default());
        let t0 = Instant::now();

        session.on_command(PW_AAUDIO_CMD_CONFIG, &cb, t0);
        assert_eq!(cb.device_sample_rate.load(Ordering::Acquire), 48000);
        assert_eq!(session.backend.open_count, 1);
        assert_eq!(session.backend.start_count, 1);
        let _ = drain_efd(wake_efd);

        cb.record_callback();
        cb.signal_error(AAUDIO_ERROR_DISCONNECTED);
        session.on_error_signal(&cb, t0 + Duration::from_millis(50));

        assert_eq!(session.backend.close_count, 1);
        assert_eq!(session.backend.open_count, 2);
        assert_eq!(session.backend.start_count, 2);
        assert!(session.backend.is_open);
        assert!(session.backend.is_started);
        assert_eq!(cb.device_sample_rate.load(Ordering::Acquire), 44100);
        assert!(!cb.is_broken());
        assert!(drain_efd(wake_efd) >= 1);

        close_fd(wake_efd);
        close_fd(error_efd);
    }

    #[test]
    fn test_non_disconnect_errors_also_trigger_recovery() {
        let mut shm = make_shm(true);
        let wake_efd = make_eventfd();
        let error_efd = make_eventfd();
        let cb = CallbackState::new(&mut *shm, wake_efd, error_efd);
        let backend = FakeAudioBackend::new(48000);
        let mut session = StreamSession::new(backend, RecoveryConfig::default());
        let t0 = Instant::now();

        session.on_command(PW_AAUDIO_CMD_CONFIG, &cb, t0);
        assert_eq!(session.backend.open_count, 1);

        cb.record_callback();
        cb.signal_error(AAUDIO_ERROR_INTERNAL);
        session.on_error_signal(&cb, t0 + Duration::from_millis(10));
        assert_eq!(session.backend.open_count, 2);
        assert!(session.backend.is_started);

        cb.record_callback();
        cb.signal_error(AAUDIO_ERROR_TIMEOUT);
        session.on_error_signal(&cb, t0 + Duration::from_millis(20));
        assert_eq!(session.backend.open_count, 3);
        assert!(session.backend.is_started);

        close_fd(wake_efd);
        close_fd(error_efd);
    }

    #[test]
    fn test_transient_open_and_start_failures_retry_with_exponential_backoff() {
        let mut shm = make_shm(true);
        let wake_efd = make_eventfd();
        let error_efd = make_eventfd();
        let cb = CallbackState::new(&mut *shm, wake_efd, error_efd);
        let mut backend = FakeAudioBackend::new(48000);
        backend.open_results.push_back(Ok(48000));
        backend.open_results.push_back(Err("no device".into()));
        backend.open_results.push_back(Ok(48000));
        backend.start_results.push_back(Ok(()));
        backend.start_results.push_back(Err("start failed".into()));
        backend.start_results.push_back(Ok(()));
        let cfg = RecoveryConfig {
            initial_retry_delay: Duration::from_millis(100),
            max_retry_delay: Duration::from_millis(400),
            watchdog_interval: Duration::from_millis(1000),
            stall_timeout: Duration::from_millis(2000),
        };
        let mut session = StreamSession::new(backend, cfg);
        let t0 = Instant::now();

        session.on_command(PW_AAUDIO_CMD_CONFIG, &cb, t0);
        assert_eq!(session.backend.open_count, 1);

        cb.record_callback();
        cb.signal_error(AAUDIO_ERROR_DISCONNECTED);
        session.on_error_signal(&cb, t0);
        assert_eq!(session.backend.open_count, 2);
        assert!(!session.backend.is_open);
        assert_eq!(session.poll_timeout_ms(&cb, t0), 100);

        session.on_tick(&cb, t0 + Duration::from_millis(50));
        assert_eq!(session.backend.open_count, 2);

        let t1 = t0 + Duration::from_millis(100);
        session.on_tick(&cb, t1);
        assert_eq!(session.backend.open_count, 3);
        assert!(!session.backend.is_open);
        assert_eq!(session.poll_timeout_ms(&cb, t1), 200);

        session.on_tick(&cb, t1 + Duration::from_millis(100));
        assert_eq!(session.backend.open_count, 3);

        let t2 = t1 + Duration::from_millis(200);
        session.on_tick(&cb, t2);
        assert_eq!(session.backend.open_count, 4);
        assert!(session.backend.is_open);
        assert!(session.backend.is_started);

        close_fd(wake_efd);
        close_fd(error_efd);
    }

    #[test]
    fn test_rapid_flapping_errors_backoff_before_reopening() {
        let mut shm = make_shm(true);
        let wake_efd = make_eventfd();
        let error_efd = make_eventfd();
        let cb = CallbackState::new(&mut *shm, wake_efd, error_efd);
        let backend = FakeAudioBackend::new(48000);
        let cfg = RecoveryConfig {
            initial_retry_delay: Duration::from_millis(100),
            max_retry_delay: Duration::from_millis(1000),
            watchdog_interval: Duration::from_millis(1000),
            stall_timeout: Duration::from_millis(2000),
        };
        let mut session = StreamSession::new(backend, cfg);
        let t0 = Instant::now();

        session.on_command(PW_AAUDIO_CMD_CONFIG, &cb, t0);
        assert_eq!(session.backend.open_count, 1);

        cb.signal_error(AAUDIO_ERROR_DISCONNECTED);
        session.on_error_signal(&cb, t0 + Duration::from_millis(5));
        assert_eq!(session.backend.open_count, 1);
        assert!(!session.backend.is_open);
        assert_eq!(
            session.poll_timeout_ms(&cb, t0 + Duration::from_millis(5)),
            100
        );

        session.on_tick(&cb, t0 + Duration::from_millis(105));
        assert_eq!(session.backend.open_count, 2);
        assert!(session.backend.is_started);

        close_fd(wake_efd);
        close_fd(error_efd);
    }

    #[test]
    fn test_silent_callback_stall_triggers_watchdog_recovery() {
        let mut shm = make_shm(true);
        let wake_efd = make_eventfd();
        let error_efd = make_eventfd();
        let cb = CallbackState::new(&mut *shm, wake_efd, error_efd);
        let backend = FakeAudioBackend::new(48000);
        let cfg = RecoveryConfig {
            initial_retry_delay: Duration::from_millis(100),
            max_retry_delay: Duration::from_millis(1000),
            watchdog_interval: Duration::from_millis(500),
            stall_timeout: Duration::from_millis(1500),
        };
        let mut session = StreamSession::new(backend, cfg);
        let t0 = Instant::now();

        session.on_command(PW_AAUDIO_CMD_CONFIG, &cb, t0);
        assert_eq!(session.backend.open_count, 1);
        assert_eq!(session.poll_timeout_ms(&cb, t0), 500);

        cb.record_callback();
        session.on_tick(&cb, t0 + Duration::from_millis(1000));
        assert_eq!(session.backend.open_count, 1);

        session.on_tick(&cb, t0 + Duration::from_millis(2499));
        assert_eq!(session.backend.open_count, 1);

        session.on_tick(&cb, t0 + Duration::from_millis(2500));
        assert_eq!(session.backend.open_count, 2);
        assert!(session.backend.is_started);

        close_fd(wake_efd);
        close_fd(error_efd);
    }

    #[test]
    fn test_unhealthy_stream_state_triggers_recovery() {
        let mut shm = make_shm(true);
        let wake_efd = make_eventfd();
        let error_efd = make_eventfd();
        let cb = CallbackState::new(&mut *shm, wake_efd, error_efd);
        let backend = FakeAudioBackend::new(48000);
        let mut session = StreamSession::new(backend, RecoveryConfig::default());
        let t0 = Instant::now();

        session.on_command(PW_AAUDIO_CMD_CONFIG, &cb, t0);
        assert_eq!(session.backend.open_count, 1);

        session.backend.healthy = false;
        session.on_tick(&cb, t0 + Duration::from_millis(50));
        assert_eq!(session.backend.open_count, 2);
        assert!(session.backend.is_started);
        assert!(session.backend.healthy);

        close_fd(wake_efd);
        close_fd(error_efd);
    }

    #[test]
    fn test_error_while_paused_closes_stream_and_recovers_on_resume() {
        let mut shm = make_shm(false);
        let wake_efd = make_eventfd();
        let error_efd = make_eventfd();
        let cb = CallbackState::new(&mut *shm, wake_efd, error_efd);
        let backend = FakeAudioBackend::new(48000);
        let mut session = StreamSession::new(backend, RecoveryConfig::default());
        let t0 = Instant::now();

        session.on_command(PW_AAUDIO_CMD_CONFIG, &cb, t0);
        assert_eq!(session.backend.open_count, 1);
        assert!(!session.backend.is_started);

        cb.signal_error(AAUDIO_ERROR_DISCONNECTED);
        session.on_error_signal(&cb, t0 + Duration::from_millis(20));
        assert!(!session.backend.is_open);
        assert_eq!(session.backend.open_count, 1);
        assert_eq!(session.poll_timeout_ms(&cb, t0 + Duration::from_millis(20)), -1);

        set_active(&mut shm, true);
        session.on_command(PW_AAUDIO_CMD_ACTIVE, &cb, t0 + Duration::from_millis(100));
        assert_eq!(session.backend.open_count, 2);
        assert!(session.backend.is_open);
        assert!(session.backend.is_started);

        close_fd(wake_efd);
        close_fd(error_efd);
    }

    #[test]
    fn test_start_and_stop_failures_trigger_recovery() {
        let mut shm = make_shm(false);
        let wake_efd = make_eventfd();
        let error_efd = make_eventfd();
        let cb = CallbackState::new(&mut *shm, wake_efd, error_efd);
        let mut backend = FakeAudioBackend::new(48000);
        backend.start_results.push_back(Err("start boom".into()));
        backend.start_results.push_back(Ok(()));
        backend.stop_results.push_back(Err("stop boom".into()));
        let mut session = StreamSession::new(backend, RecoveryConfig::default());
        let t0 = Instant::now();

        session.on_command(PW_AAUDIO_CMD_CONFIG, &cb, t0);
        assert_eq!(session.backend.open_count, 1);

        set_active(&mut shm, true);
        session.on_command(PW_AAUDIO_CMD_ACTIVE, &cb, t0 + Duration::from_millis(10));
        assert_eq!(session.backend.open_count, 2);
        assert!(session.backend.is_open);
        assert!(session.backend.is_started);

        set_active(&mut shm, false);
        session.on_command(PW_AAUDIO_CMD_ACTIVE, &cb, t0 + Duration::from_millis(20));
        assert!(!session.backend.is_open);

        set_active(&mut shm, true);
        session.on_command(PW_AAUDIO_CMD_ACTIVE, &cb, t0 + Duration::from_millis(30));
        assert_eq!(session.backend.open_count, 3);
        assert!(session.backend.is_open);
        assert!(session.backend.is_started);

        close_fd(wake_efd);
        close_fd(error_efd);
    }

    #[test]
    fn test_handle_client_poll_wakes_on_async_error_and_recovers_then_quits() {
        struct SharedFakeBackend {
            state: Arc<Mutex<SharedState>>,
        }
        struct SharedState {
            is_open: bool,
            is_started: bool,
            open_count: usize,
            start_count: usize,
            close_count: usize,
            reopened: bool,
        }
        impl AudioBackend for SharedFakeBackend {
            fn open_stream(&mut self, _cb: &CallbackState) -> Result<u32, String> {
                let mut st = self.state.lock().unwrap();
                st.open_count += 1;
                st.is_open = true;
                st.is_started = false;
                if st.open_count >= 2 {
                    st.reopened = true;
                    Ok(44100)
                } else {
                    Ok(48000)
                }
            }
            fn start_stream(&mut self) -> Result<(), String> {
                let mut st = self.state.lock().unwrap();
                st.start_count += 1;
                st.is_started = true;
                Ok(())
            }
            fn stop_stream(&mut self) -> Result<(), String> {
                let mut st = self.state.lock().unwrap();
                st.is_started = false;
                Ok(())
            }
            fn close_stream(&mut self) {
                let mut st = self.state.lock().unwrap();
                if st.is_open {
                    st.close_count += 1;
                    st.is_open = false;
                    st.is_started = false;
                }
            }
            fn is_open(&self) -> bool {
                self.state.lock().unwrap().is_open
            }
            fn is_healthy_running(&mut self) -> bool {
                true
            }
        }

        let mut shm = make_shm(true);
        let wake_efd = make_eventfd();
        let error_efd = make_eventfd();
        let shm_fd = make_eventfd();
        let cb = Arc::new(CallbackState::new(&mut *shm, wake_efd, error_efd));
        let shared = Arc::new(Mutex::new(SharedState {
            is_open: false,
            is_started: false,
            open_count: 0,
            start_count: 0,
            close_count: 0,
            reopened: false,
        }));
        let mut sv = [-1 as c_int; 2];
        // SAFETY: `socketpair` writes two connected AF_UNIX socket fds into `sv`.
        assert_eq!(
            unsafe { socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, sv.as_mut_ptr()) },
            0
        );
        let server_fd = sv[0];
        let client_fd = sv[1];

        let cb_srv = Arc::clone(&cb);
        let shared_srv = Arc::clone(&shared);
        let server_thread = thread::spawn(move || {
            let mut session = StreamSession::new(
                SharedFakeBackend { state: shared_srv },
                RecoveryConfig::default(),
            );
            handle_client(server_fd, shm_fd, &cb_srv, &mut session);
        });

        let mut handshake = [0u8; 1];
        // SAFETY: `client_fd` is valid and `handshake` is a 1-byte writable buffer.
        assert_eq!(
            unsafe { recv(client_fd, handshake.as_mut_ptr().cast::<c_void>(), 1, 0) },
            1
        );
        assert_eq!(handshake[0], b'S');

        let cfg_cmd = PW_AAUDIO_CMD_CONFIG;
        // SAFETY: `client_fd` is valid and `&cfg_cmd` is 1 byte.
        assert_eq!(
            unsafe { send(client_fd, (&cfg_cmd as *const u8).cast::<c_void>(), 1, 0) },
            1
        );
        for _ in 0..100 {
            if shared.lock().unwrap().open_count == 1 {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(shared.lock().unwrap().open_count, 1);

        cb.record_callback();
        cb.signal_error(AAUDIO_ERROR_DISCONNECTED);

        for _ in 0..100 {
            if shared.lock().unwrap().reopened {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        {
            let st = shared.lock().unwrap();
            assert!(st.reopened);
            assert_eq!(st.open_count, 2);
            assert_eq!(st.start_count, 2);
            assert_eq!(st.close_count, 1);
            assert!(st.is_started);
        }
        assert_eq!(cb.device_sample_rate.load(Ordering::Acquire), 44100);

        let quit_cmd = PW_AAUDIO_CMD_QUIT;
        // SAFETY: `client_fd` is valid and `&quit_cmd` is 1 byte.
        assert_eq!(
            unsafe { send(client_fd, (&quit_cmd as *const u8).cast::<c_void>(), 1, 0) },
            1
        );
        server_thread.join().unwrap();
        assert!(!shared.lock().unwrap().is_open);

        close_fd(client_fd);
        close_fd(shm_fd);
        close_fd(wake_efd);
        close_fd(error_efd);
    }
}
