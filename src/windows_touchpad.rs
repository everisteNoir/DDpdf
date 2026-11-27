//! Minimal Windows-only observer for Precision Touchpad pinch messages.
//!
//! Windows encodes a Precision Touchpad pinch as WM_MOUSEWHEEL with MK_CONTROL
//! in the high-level message flags. Winit 0.29.15 reads the wheel delta but
//! derives modifiers from physical keyboard state, so the synthetic Ctrl flag
//! can be lost before egui receives the event. This thread-specific
//! WH_CALLWNDPROC hook records only those messages and leaves normal message
//! dispatch untouched.

use std::ffi::c_void;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::OnceLock;

type HookHandle = *mut c_void;
type HookProc = unsafe extern "system" fn(i32, usize, isize) -> isize;

const WH_CALLWNDPROC: i32 = 4;
const WM_MOUSEWHEEL: u32 = 0x020A;
const MK_CONTROL: usize = 0x0008;

#[repr(C)]
struct CallWindowProcStruct {
    l_param: isize,
    w_param: usize,
    message: u32,
    hwnd: *mut c_void,
}

static HOOK_HANDLE: AtomicUsize = AtomicUsize::new(0);
static CTRL_WHEEL_DELTA: AtomicI32 = AtomicI32::new(0);
static INSTALL_RESULT: OnceLock<bool> = OnceLock::new();

#[link(name = "user32")]
extern "system" {
    #[link_name = "SetWindowsHookExW"]
    fn set_windows_hook_ex_w(
        id_hook: i32,
        lpfn: Option<HookProc>,
        hmod: *mut c_void,
        dw_thread_id: u32,
    ) -> HookHandle;
    #[link_name = "CallNextHookEx"]
    fn call_next_hook_ex(hook: HookHandle, code: i32, w_param: usize, l_param: isize) -> isize;
}

#[link(name = "kernel32")]
extern "system" {
    #[link_name = "GetCurrentThreadId"]
    fn get_current_thread_id() -> u32;
}

/// Install a hook for the current UI thread. Windows automatically removes a
/// thread-specific hook when that thread exits.
pub fn install() -> bool {
    *INSTALL_RESULT.get_or_init(|| {
        let thread_id = unsafe { get_current_thread_id() };
        let hook = unsafe {
            set_windows_hook_ex_w(
                WH_CALLWNDPROC,
                Some(call_window_proc_hook),
                std::ptr::null_mut(),
                thread_id,
            )
        };
        if hook.is_null() {
            false
        } else {
            HOOK_HANDLE.store(hook as usize, Ordering::Release);
            true
        }
    })
}

/// Take the accumulated synthetic Ctrl+wheel delta, in native WHEEL_DELTA
/// units (120 units per conventional wheel detent).
pub fn take_zoom_wheel_delta() -> i32 {
    CTRL_WHEEL_DELTA.swap(0, Ordering::AcqRel)
}

/// Convert a native Ctrl+wheel delta into the same exponential zoom curve used
/// by egui on native platforms (40 points per line * 1/200 zoom speed).
pub fn zoom_factor_from_delta(delta: i32) -> f32 {
    let detents = (delta as f32 / 120.0).clamp(-8.0, 8.0);
    (detents * 0.2).exp()
}

unsafe extern "system" fn call_window_proc_hook(
    code: i32,
    w_param: usize,
    l_param: isize,
) -> isize {
    if code >= 0 && l_param != 0 {
        // SAFETY: WH_CALLWNDPROC supplies a valid CWPSTRUCT pointer for the
        // duration of this callback when lParam is non-null.
        let message = unsafe { &*(l_param as *const CallWindowProcStruct) };
        if message.message == WM_MOUSEWHEEL {
            if let Some(delta) = ctrl_wheel_delta(message.w_param) {
                // Use a compare-exchange loop instead of fetch_update so the
                // implementation remains compatible with the declared Rust
                // 1.80 MSRV and newer compilers that deprecate fetch_update.
                let mut current = CTRL_WHEEL_DELTA.load(Ordering::Acquire);
                loop {
                    let next = current.saturating_add(delta);
                    match CTRL_WHEEL_DELTA.compare_exchange_weak(
                        current,
                        next,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    ) {
                        Ok(_) => break,
                        Err(observed) => current = observed,
                    }
                }
            }
        }
    }

    let hook = HOOK_HANDLE.load(Ordering::Acquire) as HookHandle;
    // SAFETY: Forwarding the original hook parameters is required by the
    // Windows hook contract; the hook does not modify or consume the message.
    unsafe { call_next_hook_ex(hook, code, w_param, l_param) }
}

/// Extract a signed wheel delta only for messages carrying MK_CONTROL.
fn ctrl_wheel_delta(w_param: usize) -> Option<i32> {
    if w_param & MK_CONTROL == 0 {
        return None;
    }
    Some(((w_param >> 16) as u16 as i16) as i32)
}

#[cfg(test)]
mod tests {
    use super::ctrl_wheel_delta;

    #[test]
    fn ctrl_wheel_delta_reads_positive_and_negative_native_deltas() {
        assert_eq!(ctrl_wheel_delta((120_usize << 16) | 0x0008), Some(120));
        let negative_delta = (u16::MAX as usize - 59) << 16;
        assert_eq!(ctrl_wheel_delta(negative_delta | 0x0008), Some(-60));
    }

    #[test]
    fn ordinary_wheel_is_not_marked_as_pinch() {
        assert_eq!(ctrl_wheel_delta(120_usize << 16), None);
    }

    #[test]
    fn positive_and_negative_deltas_zoom_in_opposite_directions() {
        use super::zoom_factor_from_delta;
        assert!(zoom_factor_from_delta(120) > 1.0);
        assert!(zoom_factor_from_delta(-120) < 1.0);
        let inverse_product = zoom_factor_from_delta(120) * zoom_factor_from_delta(-120);
        assert!((inverse_product - 1.0).abs() < 0.0001);
    }
}
