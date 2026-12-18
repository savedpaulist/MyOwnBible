//! Native callbacks only signal a transition. All journal and Drive work
//! stays on the existing serialized sync path.
use std::sync::Mutex;

#[derive(Default)]
struct State {
    online: Option<bool>,
    sender: Option<async_channel::Sender<()>>,
}

impl State {
    fn update(&mut self, online: bool) {
        if self.online.replace(online) == Some(false)
            && online
            && let Some(sender) = &self.sender
        {
            let _ = sender.try_send(());
        }
    }
}

// Android may report the initial state before GPUI creates the app.
static STATE: Mutex<State> = Mutex::new(State {
    online: None,
    sender: None,
});

fn update(online: bool) {
    if let Ok(mut state) = STATE.lock() {
        state.update(online);
    }
}

pub(super) fn offline() -> bool {
    STATE.lock().is_ok_and(|state| state.online == Some(false))
}

pub(super) struct Monitor {
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(target_os = "macos")]
    reachability: Option<system_configuration::network_reachability::SCNetworkReachability>,
}

pub(super) fn watch() -> (Monitor, async_channel::Receiver<()>) {
    let (sender, receiver) = async_channel::bounded(1);
    STATE.lock().unwrap().sender = Some(sender);
    let monitor = Monitor {
        #[cfg(windows)]
        handle: windows_watch(),
        #[cfg(target_os = "macos")]
        reachability: mac_watch(),
    };
    (monitor, receiver)
}

impl Drop for Monitor {
    fn drop(&mut self) {
        STATE.lock().unwrap().sender = None;
        #[cfg(windows)]
        if !self.handle.is_null() {
            // SAFETY: this registration belongs to the UI, never the callback.
            unsafe {
                windows_sys::Win32::NetworkManagement::IpHelper::CancelMibChangeNotify2(
                    self.handle,
                );
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(reachability) = &self.reachability {
            use core_foundation::runloop::{CFRunLoop, kCFRunLoopCommonModes};
            // SAFETY: the same main loop and mode were used in mac_watch.
            let _ = unsafe {
                reachability.unschedule_from_runloop(&CFRunLoop::get_main(), kCFRunLoopCommonModes)
            };
        }
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_gpui_mobile_GpuiInputActivity_nativeInternetChanged(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    online: u8,
) {
    update(online != 0);
}

#[cfg(windows)]
fn windows_watch() -> windows_sys::Win32::Foundation::HANDLE {
    use windows_sys::Win32::{
        NetworkManagement::IpHelper::NotifyNetworkConnectivityHintChange,
        Networking::WinSock::{
            NL_NETWORK_CONNECTIVITY_HINT, NetworkConnectivityLevelHintInternetAccess,
        },
    };
    unsafe extern "system" fn changed(
        _: *const std::ffi::c_void,
        hint: NL_NETWORK_CONNECTIVITY_HINT,
    ) {
        update(hint.ConnectivityLevel == NetworkConnectivityLevelHintInternetAccess);
    }
    let mut handle = std::ptr::null_mut();
    // SAFETY: the callback is static and needs no caller-owned context.
    let error = unsafe {
        NotifyNetworkConnectivityHintChange(Some(changed), std::ptr::null(), true, &mut handle)
    };
    if error != 0 {
        log::warn!("Cannot subscribe to Windows network changes: {error}");
        return std::ptr::null_mut();
    }
    handle
}

#[cfg(target_os = "macos")]
fn mac_watch() -> Option<system_configuration::network_reachability::SCNetworkReachability> {
    use core_foundation::runloop::{CFRunLoop, kCFRunLoopCommonModes};
    use system_configuration::network_reachability::{ReachabilityFlags, SCNetworkReachability};
    fn changed(flags: ReachabilityFlags) {
        update(
            flags.contains(ReachabilityFlags::REACHABLE)
                && !flags.contains(ReachabilityFlags::CONNECTION_REQUIRED),
        );
    }
    let mut route = SCNetworkReachability::from(std::net::SocketAddr::from(([0, 0, 0, 0], 0)));
    route.set_callback(changed).ok()?;
    // SAFETY: the app owns the monitor for the lifetime of the main loop.
    unsafe { route.schedule_with_runloop(&CFRunLoop::get_main(), kCFRunLoopCommonModes) }.ok()?;
    if let Ok(flags) = route.reachability() {
        changed(flags);
    }
    Some(route)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_registers_and_releases_native_callback() {
        let (monitor, receiver) = watch();
        assert!(!monitor.handle.is_null());
        drop(monitor);
        assert!(receiver.is_closed());
    }

    #[test]
    fn only_a_reconnection_wakes_sync() {
        let (sender, receiver) = async_channel::bounded(1);
        let mut state = State {
            sender: Some(sender),
            ..Default::default()
        };
        state.update(true);
        state.update(true);
        state.update(false);
        state.update(false);
        assert!(receiver.is_empty());
        state.update(true);
        assert!(receiver.try_recv().is_ok());
        state.update(true);
        assert!(receiver.is_empty());
        state.update(false);
        state.update(true);
        assert!(receiver.try_recv().is_ok());
    }
}
