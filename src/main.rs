#![windows_subsystem = "windows"]
mod clipboard;
mod layout;
mod logo;
mod settings;
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    time::Duration,
};
use windows_sys::{
    w,
    Win32::{
        Foundation::*,
        System::{DataExchange::GetClipboardSequenceNumber, LibraryLoader::GetModuleHandleW},
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

// A clipboard owner receives synchronous WM_DESTROYCLIPBOARD on the next
// copy. Keep servicing sent messages while the foreground editor is busy.
// Leave posted hotkeys queued so corrections never run recursively.
unsafe fn wait_ms(ms: u64) {
    let until = std::time::Instant::now() + Duration::from_millis(ms);
    loop {
        let mut msg = zeroed();
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
        let remaining = until.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        MsgWaitForMultipleObjectsEx(
            0,
            null(),
            remaining.as_millis().max(1) as u32,
            QS_SENDMESSAGE,
            MWMO_INPUTAVAILABLE,
        );
    }
}

// Listen only during a correction. The sequence number is authoritative:
// old notifications may already be queued when we begin waiting.
struct CopyWait(HWND);
impl CopyWait {
    unsafe fn start(hwnd: HWND) -> Self {
        use windows_sys::Win32::System::DataExchange::AddClipboardFormatListener;
        Self(if AddClipboardFormatListener(hwnd) != 0 {
            hwnd
        } else {
            null_mut()
        })
    }
    unsafe fn changed(&self, seq: u32, timeout: u64) -> bool {
        let end = std::time::Instant::now() + Duration::from_millis(timeout);
        loop {
            let mut msg = zeroed();
            if !self.0.is_null() {
                PeekMessageW(
                    &mut msg,
                    self.0,
                    WM_CLIPBOARDUPDATE,
                    WM_CLIPBOARDUPDATE,
                    PM_REMOVE,
                );
            }
            if GetClipboardSequenceNumber() != seq {
                return true;
            }
            let left = end.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return false;
            }
            if self.0.is_null() {
                wait_ms(5);
                continue;
            }
            // Keep servicing synchronous ownership notifications. Do not
            // dispatch another hotkey while this correction owns the clipboard.
            MsgWaitForMultipleObjectsEx(
                0,
                null(),
                left.as_millis().clamp(1, 25) as u32,
                QS_POSTMESSAGE | QS_SENDMESSAGE,
                0,
            );
        }
    }
}
impl Drop for CopyWait {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::System::DataExchange::RemoveClipboardFormatListener(self.0);
            }
        }
    }
}
mod run;

unsafe fn event(key: u16, up: bool) -> INPUT {
    let mut e: INPUT = zeroed();
    e.r#type = INPUT_KEYBOARD;
    e.Anonymous.ki.wVk = key;
    e.Anonymous.ki.dwExtraInfo = run::MARK;
    e.Anonymous.ki.dwFlags = if up { KEYEVENTF_KEYUP } else { 0 }
        | if matches!(key, VK_LEFT | VK_INSERT | VK_RIGHT | VK_RCONTROL | VK_RMENU) {
            KEYEVENTF_EXTENDEDKEY
        } else {
            0
        };
    e
}
unsafe fn send(target: HWND, events: &[INPUT]) -> bool {
    GetForegroundWindow() == target
        && SendInput(events.len() as _, events.as_ptr(), size_of::<INPUT>() as _)
            == events.len() as u32
}
unsafe fn keys(target: HWND, keys: &[u16]) -> bool {
    chord(target, keys, 0)
}
unsafe fn chord(target: HWND, keys: &[u16], select: usize) -> bool {
    // Keep each modifier change and its restoration in one SendInput batch.
    let mut events = Vec::new();
    let held = [
        VK_LSHIFT,
        VK_RSHIFT,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_LMENU,
        VK_RMENU,
    ]
    .into_iter()
    .filter(|k| GetAsyncKeyState(*k as _) < 0)
    .collect::<Vec<_>>();
    for &k in &held {
        events.push(event(k, true));
    }
    for &k in keys {
        events.push(event(k, false));
    }
    for &k in keys.iter().rev() {
        events.push(event(k, true));
    }
    if select > 0 {
        events.push(event(VK_SHIFT, false));
        for _ in 0..select {
            events.push(event(VK_LEFT, false));
            events.push(event(VK_LEFT, true));
        }
        events.push(event(VK_SHIFT, true));
    }
    for k in held {
        events.push(event(k, false));
    }
    send(target, &events)
}
fn selection_len(s: &str) -> usize {
    use unicode_segmentation::UnicodeSegmentation;
    s.graphemes(true).count()
}
#[test]
fn caret_steps() {
    assert_eq!(selection_len("А\r\nе\u{301}👋🏻"), 4);
}
unsafe fn correct(hwnd: HWND, word: bool) -> Option<()> {
    let target = GetForegroundWindow();
    if target.is_null() {
        return None;
    }
    let thread = GetWindowThreadProcessId(target, null_mut());
    let current = GetKeyboardLayout(thread);
    let n = run::take();
    if word && (n == 0 || n > 4096) {
        return Some(());
    }
    if [VK_LWIN, VK_RWIN]
        .iter()
        .any(|k| GetAsyncKeyState(*k as _) < 0)
    {
        return None;
    }
    let mut clip = clipboard::Backup::save(hwnd)?;
    let copy_wait = CopyWait::start(hwnd);
    if word {
        // Shift+Left extends an existing selection from its active end.
        // Probe before moving the caret. Never paste the probe's contents.
        if !keys(target, &[VK_CONTROL, VK_C]) {
            return None;
        }
        if copy_wait.changed(clip.seq, 30) {
            clip.copied(target)?;
            return Some(());
        }
        if !chord(target, &[], n) {
            return None;
        }

        if GetClipboardSequenceNumber() != clip.seq {
            clip.copied(target)?;
            return None;
        }
    }
    if !keys(target, &[VK_CONTROL, VK_C]) {
        return None;
    }
    if !copy_wait.changed(clip.seq, 500) {
        if word || !keys(target, &[VK_CONTROL, VK_INSERT]) || !copy_wait.changed(clip.seq, 500) {
            return None;
        }
    }
    drop(copy_wait);
    let s = clip.copied(target)?;
    if s.is_empty() || (word && (s.contains(['\n', '\r']) || s.chars().count() != n)) {
        return None;
    }
    let (result, ru) = layout::convert(&s, current as usize & 1023 == 25);
    if result == s {
        return None;
    }
    if GetForegroundWindow() != target || !clip.replace(&result) {
        return None;
    }
    let select = if word { 0 } else { selection_len(&result) };
    if select > 16384 {
        return None;
    }
    if clip.seq != GetClipboardSequenceNumber() || !chord(target, &[VK_CONTROL, VK_V], select) {
        return None;
    }
    if word {
        run::remember(target, n);
    }

    let mut layouts = [null_mut(); 64];
    let count = GetKeyboardLayoutList(64, layouts.as_mut_ptr());
    if let Some(hkl) = layouts[..count.max(0) as usize]
        .iter()
        .find(|h| **h as usize & 1023 == if ru { 25 } else { 9 })
    {
        if GetForegroundWindow() == target {
            PostMessageW(target, WM_INPUTLANGCHANGEREQUEST, 0, *hkl as _);
        }
    }
    wait_ms(65);
    Some(())
}

const TRAY: u32 = WM_APP + 1;
unsafe fn icon(hwnd: HWND, action: u32) {
    let mut n: NOTIFYICONDATAW = zeroed();
    n.cbSize = size_of::<NOTIFYICONDATAW>() as _;
    n.hWnd = hwnd;
    n.uID = 1;
    n.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
    n.uCallbackMessage = TRAY;
    n.hIcon = logo::get();
    let [a, b] = settings::active();
    for (dst, c) in n
        .szTip
        .iter_mut()
        .zip(format!("FlipKey • {} — набор • {} — выделение", a.name(), b.name()).encode_utf16())
    {
        *dst = c
    }
    Shell_NotifyIconW(action, &n);
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        TRAY if matches!(lp as u32, WM_RBUTTONUP | WM_LBUTTONUP) => {
            let menu = CreatePopupMenu();
            AppendMenuW(menu, MF_STRING, 2, w!("Настройки клавиш…"));
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            for (hot, label) in settings::active()
                .into_iter()
                .zip(["Непрерывный набор", "Выделенный текст"])
            {
                let line = settings::wide(&format!("{label}\t{}", hot.name()));
                AppendMenuW(menu, MF_GRAYED, 0, line.as_ptr());
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, 1, w!("Выйти из FlipKey"));
            let mut p = zeroed();
            GetCursorPos(&mut p);
            SetForegroundWindow(hwnd);
            let action = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                hwnd,
                null(),
            );
            DestroyMenu(menu);
            match action {
                1 => {
                    DestroyWindow(hwnd);
                }
                2 => settings::show(hwnd),
                _ => {}
            }
            0
        }
        WM_INPUT => {
            run::input(lp);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_DESTROY => {
            icon(hwnd, NIM_DELETE);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
fn main() {
    unsafe {
        if !FindWindowW(w!("FlipKeyWindow"), w!("FlipKey")).is_null() {
            MessageBoxW(
                null_mut(),
                w!("FlipKey уже запущен. Настройки доступны в трее."),
                w!("FlipKey"),
                MB_ICONINFORMATION,
            );
            return;
        }
        let mut wc: WNDCLASSW = zeroed();
        wc.hInstance = GetModuleHandleW(null());
        wc.lpfnWndProc = Some(proc);
        wc.hIcon = logo::get();
        wc.lpszClassName = w!("FlipKeyWindow");
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            wc.lpszClassName,
            w!("FlipKey"),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            wc.hInstance,
            null(),
        );
        if hwnd.is_null() || !run::register(hwnd) || !settings::init(hwnd) {
            MessageBoxW(
                null_mut(),
                w!("Не удалось назначить клавиши. Возможно, FlipKey уже запущен."),
                w!("FlipKey"),
                MB_ICONERROR,
            );
            return;
        }
        let restart = RegisterWindowMessageW(w!("TaskbarCreated"));
        icon(hwnd, NIM_ADD);
        let mut m = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if m.message == WM_HOTKEY {
                let pair = settings::active();
                let Some(i) = pair.iter().position(|k| k.id() == m.wParam as i32) else {
                    continue;
                };
                let word = i == 0;
                if !settings::panel().is_null() && GetForegroundWindow() == settings::panel() {
                    continue;
                }

                let result = correct(hwnd, word);
                if result.is_none() {
                    windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0);
                }
            } else if m.message == restart {
                icon(hwnd, NIM_ADD);
            } else {
                if settings::panel().is_null() || IsDialogMessageW(settings::panel(), &m) == 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
        }
    }
}
