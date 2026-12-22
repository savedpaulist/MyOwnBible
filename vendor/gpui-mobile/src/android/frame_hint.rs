//! Let Android schedule the native UI thread against the frame deadline.
//! The NDK API is optional. No global performance or display settings change.
use std::ffi::c_void;
use std::time::Duration;

type Manager = unsafe extern "C" fn() -> *mut c_void;
type Create = unsafe extern "C" fn(*mut c_void, *const i32, usize, i64) -> *mut c_void;
type Report = unsafe extern "C" fn(*mut c_void, i64) -> i32;
type Close = unsafe extern "C" fn(*mut c_void);

pub(super) struct FrameHint {
    session: *mut c_void,
    report: Report,
    close: Close,
}

impl FrameHint {
    pub(super) fn new() -> Option<Self> {
        if !super::window::HIGH_REFRESH_ENABLED.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        // API 33 symbols must not become link-time requirements on API 26.
        // The signatures match android/performance_hint.h. The session is
        // created, updated and dropped on the same NativeActivity thread.
        unsafe {
            macro_rules! symbol {
                ($name:expr, $ty:ty) => {{
                    let ptr = libc::dlsym(libc::RTLD_DEFAULT, $name.as_ptr());
                    if ptr.is_null() {
                        return None;
                    }
                    std::mem::transmute::<*mut c_void, $ty>(ptr)
                }};
            }
            let manager = symbol!(c"APerformanceHint_getManager", Manager)();
            if manager.is_null() {
                return None;
            }
            let create = symbol!(c"APerformanceHint_createSession", Create);
            let report = symbol!(c"APerformanceHint_reportActualWorkDuration", Report);
            let close = symbol!(c"APerformanceHint_closeSession", Close);
            // Leave time for input and compositor work within an 8.33 ms tick.
            let session = create(manager, &libc::gettid(), 1, 6_500_000);
            if session.is_null() {
                return None;
            }
            log::debug!("Android native frame hint session active");
            Some(Self { session, report, close })
        }
    }

    pub(super) fn report(&self, elapsed: Duration) {
        unsafe { (self.report)(self.session, elapsed.as_nanos() as i64) };
    }
}

impl Drop for FrameHint {
    fn drop(&mut self) {
        unsafe { (self.close)(self.session) };
    }
}
