use super::*;
use windows_sys::Win32::UI::Input::*;

pub const MARK: usize = 0x46504b59;
#[derive(Default)]
pub struct Run {
    window: usize,
    count: usize,
    repeated: bool,
    modifiers: u8,
}
impl Run {
    fn press(&mut self, window: usize, key: u16, down: bool) {
        let bit = match key {
            VK_CONTROL | VK_LCONTROL | VK_RCONTROL => MOD_CONTROL as u8,
            VK_MENU | VK_LMENU | VK_RMENU => MOD_ALT as u8,
            VK_LWIN | VK_RWIN => 8,
            VK_SHIFT | VK_LSHIFT | VK_RSHIFT => MOD_SHIFT as u8,
            _ => 0,
        };
        if bit != 0 {
            if down {
                self.modifiers |= bit;
                if bit == 8 {
                    self.count = 0;
                }
            } else {
                self.modifiers &= !bit;
            }
            return;
        }
        if !down
            || matches!(
                key,
                VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_PAUSE | VK_CAPITAL | 255
            )
        {
            return;
        }
        if settings::active().contains(&settings::Hot(self.modifiers as u32, key)) {
            return;
        }
        if self.repeated || self.window != window {
            self.repeated = false;
            self.count = 0;
            self.window = window;
        }
        self.count = match key {
            _ if self.modifiers & !(MOD_SHIFT as u8) != 0 => 0,
            VK_BACK => self.count.saturating_sub(1),
            VK_SPACE
            | VK_0..=VK_9
            | VK_A..=VK_Z
            | VK_NUMPAD0..=VK_DIVIDE
            | VK_OEM_1..=VK_OEM_3
            | VK_OEM_4..=VK_OEM_8
            | VK_OEM_102 => self.count.saturating_add(1),
            _ => 0,
        };
    }
    fn take(&mut self, window: usize) -> usize {
        self.repeated = false;
        let n = std::mem::take(&mut self.count);
        if window == self.window {
            n
        } else {
            0
        }
    }
    fn remember(&mut self, window: usize, n: usize) {
        self.window = window;
        self.count = n;
        self.repeated = true;
    }
}
thread_local! {static RUN:std::cell::RefCell<Run>=Default::default();}
use windows_sys::Win32::UI::Accessibility::*;

unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    RUN.with(|r| r.borrow_mut().count = 0);
}
unsafe fn focus() -> usize {
    let mut info: GUITHREADINFO = zeroed();
    info.cbSize = size_of::<GUITHREADINFO>() as _;
    if GetGUIThreadInfo(0, &mut info) != 0 && !info.hwndFocus.is_null() {
        info.hwndFocus as usize
    } else {
        GetForegroundWindow() as usize
    }
}
pub unsafe fn remember(target: HWND, n: usize) {
    if GetForegroundWindow() == target {
        let window = focus();
        RUN.with(|r| r.borrow_mut().remember(window, n));
    }
}
pub unsafe fn register(hwnd: HWND) -> bool {
    if SetWinEventHook(
        EVENT_SYSTEM_FOREGROUND,
        EVENT_SYSTEM_FOREGROUND,
        null_mut(),
        Some(changed),
        0,
        0,
        WINEVENT_OUTOFCONTEXT,
    )
    .is_null()
    {
        return false;
    }
    let devices = [6, 2].map(|usage| RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: usage,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: hwnd,
    });
    RegisterRawInputDevices(devices.as_ptr(), 2, size_of::<RAWINPUTDEVICE>() as _) != 0
}
pub unsafe fn input(lp: isize) {
    let mut raw: RAWINPUT = zeroed();
    let mut size = size_of::<RAWINPUT>() as u32;
    if GetRawInputData(
        lp as _,
        RID_INPUT,
        (&mut raw as *mut RAWINPUT).cast(),
        &mut size,
        size_of::<RAWINPUTHEADER>() as _,
    ) == u32::MAX
    {
        return;
    }
    match raw.header.dwType {
        RIM_TYPEKEYBOARD => {
            let k = raw.data.keyboard;
            if k.ExtraInformation != MARK as u32 && k.Flags & 4 == 0 {
                let window = focus();
                RUN.with(|r| r.borrow_mut().press(window, k.VKey, k.Flags & 1 == 0));
            }
        }
        RIM_TYPEMOUSE if raw.data.mouse.Anonymous.Anonymous.usButtonFlags & 0x155 != 0 => {
            RUN.with(|r| r.borrow_mut().count = 0)
        }
        _ => {}
    }
}
pub unsafe fn take() -> usize {
    let window = focus();
    RUN.with(|r| r.borrow_mut().take(window))
}

#[test]
fn repeat_then_type() {
    let mut r = Run::default();
    for _ in 0..5 {
        r.remember(1, 10);
        r.press(1, VK_PAUSE, true);
        assert_eq!(r.take(1), 10);
    }
    r.remember(1, 10);
    r.press(1, VK_SHIFT, true);
    r.press(1, VK_A, true);
    r.press(1, VK_B, true);
    assert_eq!(r.take(1), 2);
    r.remember(1, 2);
    assert_eq!(r.take(2), 0);
    r.remember(1, 2);
    r.press(1, VK_BACK, true);
    assert_eq!(r.take(1), 0);
}
#[test]
fn continuous() {
    let mut r = Run::default();
    for k in [VK_A, VK_B, VK_SPACE, VK_C, VK_D, VK_BACK, VK_PAUSE] {
        r.press(1, k, true);
    }
    assert_eq!(r.take(1), 4);
    assert_eq!(r.take(1), 0);
    for k in [VK_LEFT, VK_RETURN, VK_TAB, VK_HOME, VK_DELETE, VK_ESCAPE] {
        r.press(1, VK_A, true);
        r.press(1, k, true);
        assert_eq!(r.take(1), 0);
    }
    r.press(1, VK_A, true);
    assert_eq!(r.take(2), 0);
    r.press(1, VK_CONTROL, true);
    r.press(1, VK_V, true);
    r.press(1, VK_CONTROL, false);
    assert_eq!(r.take(1), 0);
}
