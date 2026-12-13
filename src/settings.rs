use super::*;
use std::{cell::Cell, fs, path::PathBuf};
use windows_sys::Win32::Graphics::Gdi::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hot(pub u32, pub u16);
type Pair = [Hot; 2];
const DEFAULT: Pair = [Hot(0, VK_PAUSE), Hot(MOD_SHIFT, VK_PAUSE)];
const MODS: [&str; 8] = [
    "Без модификатора",
    "Alt",
    "Ctrl",
    "Ctrl + Alt",
    "Shift",
    "Alt + Shift",
    "Ctrl + Shift",
    "Ctrl + Alt + Shift",
];
fn choices() -> Vec<u16> {
    [
        VK_PAUSE, VK_INSERT, VK_SCROLL, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_SPACE,
    ]
    .into_iter()
    .chain(VK_F1..=VK_F11)
    .chain(VK_F13..=VK_F24)
    .chain(VK_A..=VK_Z)
    .chain(VK_0..=VK_9)
    .collect()
}
fn key_name(k: u16) -> String {
    match k {
        VK_PAUSE => "Pause".into(),
        VK_INSERT => "Insert".into(),
        VK_SCROLL => "Scroll Lock".into(),
        VK_HOME => "Home".into(),
        VK_END => "End".into(),
        VK_PRIOR => "Page Up".into(),
        VK_NEXT => "Page Down".into(),
        VK_SPACE => "Пробел".into(),
        VK_F1..=VK_F24 => format!("F{}", k - VK_F1 + 1),
        _ => char::from_u32(k as u32).unwrap_or('?').to_string(),
    }
}
impl Hot {
    pub fn id(self) -> i32 {
        (self.0 * 256 + self.1 as u32) as i32
    }
    pub fn name(self) -> String {
        let key = key_name(self.1);
        if self.0 == 0 {
            key
        } else {
            format!("{} + {key}", MODS[self.0 as usize])
        }
    }
}
fn validate(pair: Pair) -> Result<(), &'static str> {
    if pair[0] == pair[1] {
        return Err("Выберите разные сочетания для двух команд.");
    }
    for Hot(m, k) in pair {
        if m > 7 || !choices().contains(&k) {
            return Err("Неизвестная клавиша.");
        }
        if matches!(k,VK_A..=VK_Z|VK_0..=VK_9|VK_SPACE|VK_HOME|VK_END|VK_PRIOR|VK_NEXT)
            && m & (MOD_CONTROL | MOD_ALT) == 0
        {
            return Err(
                "Для этой клавиши добавьте Ctrl или Alt, чтобы сохранить обычный ввод и навигацию.",
            );
        }
        if (k == VK_PAUSE && m & MOD_CONTROL != 0)
            || (m == MOD_CONTROL && matches!(k, VK_C | VK_V | VK_X | VK_Z | VK_INSERT))
            || (m == MOD_SHIFT && k == VK_INSERT)
            || (m == MOD_ALT && k == VK_F4)
        {
            return Err("Это сочетание используется для системных команд или редактирования. Выберите другое.");
        }
    }
    Ok(())
}
thread_local! {
    static ACTIVE:Cell<Pair>=const{Cell::new(DEFAULT)};
    static PANEL:Cell<HWND>=const{Cell::new(null_mut())};
}
pub fn active() -> Pair {
    ACTIVE.with(Cell::get)
}
pub fn panel() -> HWND {
    PANEL.with(Cell::get)
}
fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("FlipKey")
            .join("hotkeys.ini"),
    )
}
fn encode([a, b]: Pair) -> String {
    format!("typing={} {}\nselection={} {}\n", a.0, a.1, b.0, b.1)
}
fn parse(s: &str) -> Option<Pair> {
    let mut lines = s.lines();
    let mut read = |prefix: &str| {
        let (m, k) = lines.next()?.strip_prefix(prefix)?.split_once(' ')?;
        Some(Hot(m.parse().ok()?, k.parse().ok()?))
    };
    let p = [read("typing=")?, read("selection=")?];
    validate(p).ok()?;
    Some(p)
}
fn save(p: Pair) -> std::io::Result<()> {
    let path = path().ok_or_else(|| std::io::Error::other("LOCALAPPDATA"))?;
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, encode(p))?;
    fs::rename(tmp, path)
}
unsafe fn apply(hwnd: HWND, old: &[Hot], new: Pair, persist: bool) -> Result<(), &'static str> {
    validate(new)?;
    // Reserve all new shortcuts before releasing any old ones. IDs follow the
    // combination, allowing both commands to swap without a registration gap.
    let mut added = Vec::new();
    let result = (|| {
        for hot in new {
            if old.contains(&hot) {
                continue;
            }
            if RegisterHotKey(hwnd, hot.id(), MOD_NOREPEAT | hot.0, hot.1 as _) == 0 {
                return Err(
                    "Не удалось назначить сочетание. Возможно, оно занято другой программой.",
                );
            }
            added.push(hot)
        }
        if persist {
            save(new).map_err(|_| "Не удалось сохранить настройки в LocalAppData.")?;
        }
        Ok(())
    })();
    if result.is_err() {
        for hot in added {
            UnregisterHotKey(hwnd, hot.id());
        }
        return result;
    }
    ACTIVE.with(|a| a.set(new));
    for hot in old {
        if !new.contains(hot) {
            UnregisterHotKey(hwnd, hot.id());
        }
    }
    Ok(())
}
pub unsafe fn init(hwnd: HWND) -> bool {
    let config = path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| parse(&s))
        .unwrap_or(DEFAULT);
    if apply(hwnd, &[], config, false).is_ok() {
        return true;
    }
    if config != DEFAULT && apply(hwnd, &[], DEFAULT, false).is_ok() {
        MessageBoxW(
            hwnd,
            w!("Сохранённое сочетание занято. Временно включены Pause и Shift+Pause."),
            w!("FlipKey"),
            MB_ICONWARNING,
        );
        return true;
    }
    false
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn child(
    parent: HWND,
    class: *const u16,
    text: &str,
    id: usize,
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> HWND {
    let h = CreateWindowExW(
        0,
        class,
        wide(text).as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        x,
        y,
        width,
        height,
        parent,
        id as _,
        GetModuleHandleW(null()),
        null_mut(),
    );
    SendMessageW(h, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as _, 1);
    h
}
unsafe fn fill(h: HWND, p: Pair) {
    for (i, hot) in p.into_iter().enumerate() {
        let id = 10 + 2 * i as i32;
        SendDlgItemMessageW(h, id, CB_SETCURSEL, hot.0 as _, 0);
        SendDlgItemMessageW(
            h,
            id + 1,
            CB_SETCURSEL,
            choices().iter().position(|k| *k == hot.1).unwrap() as _,
            0,
        );
    }
}
unsafe extern "system" fn window(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_COMMAND => match wp & 65535 {
            1 => {
                let mut p = DEFAULT;
                for (i, hot) in p.iter_mut().enumerate() {
                    let id = 10 + 2 * i as i32;
                    let idx = SendDlgItemMessageW(h, id + 1, CB_GETCURSEL, 0, 0);
                    let Some(&key) = choices().get(idx as usize) else {
                        return 0;
                    };
                    *hot = Hot(SendDlgItemMessageW(h, id, CB_GETCURSEL, 0, 0) as _, key);
                }
                let owner = GetWindow(h, GW_OWNER);
                if let Err(e) = apply(owner, &active(), p, true) {
                    MessageBoxW(h, wide(e).as_ptr(), w!("FlipKey"), MB_ICONWARNING);
                } else {
                    icon(owner, NIM_MODIFY);
                    DestroyWindow(h);
                }
                0
            }
            2 => {
                DestroyWindow(h);
                0
            }
            3 => {
                fill(h, DEFAULT);
                0
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        },
        WM_DESTROY => {
            PANEL.with(|p| p.set(null_mut()));
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
pub unsafe fn show(owner: HWND) {
    if !panel().is_null() {
        SetForegroundWindow(panel());
        return;
    }
    let mut wc: WNDCLASSW = zeroed();
    wc.hInstance = GetModuleHandleW(null());
    wc.lpfnWndProc = Some(window);
    wc.lpszClassName = w!("FlipKeySettings");
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    wc.hbrBackground = (COLOR_BTNFACE + 1) as _;
    wc.hIcon = crate::logo::get();
    RegisterClassW(&wc);
    let style = WS_CAPTION | WS_SYSMENU;
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 490,
        bottom: 232,
    };
    AdjustWindowRect(&mut r, style, 0);
    let (width, height) = (r.right - r.left, r.bottom - r.top);
    let h = CreateWindowExW(
        WS_EX_CONTROLPARENT,
        wc.lpszClassName,
        w!("FlipKey — Горячие клавиши"),
        style,
        (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
        (GetSystemMetrics(SM_CYSCREEN) - height) / 2,
        width,
        height,
        owner,
        null_mut(),
        wc.hInstance,
        null_mut(),
    );
    if h.is_null() {
        return;
    }
    PANEL.with(|p| p.set(h));
    for (i, label) in ["Непрерывный набор", "Выделенный текст"]
        .into_iter()
        .enumerate()
    {
        let y = 18 + i as i32 * 69;
        child(h, w!("STATIC"), label, 0, 0, 22, y, 400, 19);
        for j in 0..2 {
            let c = child(
                h,
                w!("COMBOBOX"),
                "",
                10 + i * 2 + j,
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                if j == 0 { 22 } else { 268 },
                y + 21,
                if j == 0 { 220 } else { 200 },
                270,
            );
            let labels = if j == 0 {
                MODS.iter().map(|s| s.to_string()).collect::<Vec<_>>()
            } else {
                choices().into_iter().map(key_name).collect()
            };
            for label in labels {
                SendMessageW(c, CB_ADDSTRING, 0, wide(&label).as_ptr() as _);
            }
        }
        child(h, w!("STATIC"), "+", 0, 0, 251, y + 24, 14, 18);
    }
    child(
        h,
        w!("STATIC"),
        "Команды действуют во всех приложениях.",
        0,
        0,
        22,
        154,
        440,
        20,
    );
    child(
        h,
        w!("BUTTON"),
        "По умолчанию",
        3,
        WS_TABSTOP,
        22,
        184,
        140,
        30,
    );
    child(
        h,
        w!("BUTTON"),
        "Сохранить",
        1,
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        245,
        184,
        110,
        30,
    );
    child(h, w!("BUTTON"), "Отмена", 2, WS_TABSTOP, 365, 184, 103, 30);
    fill(h, active());
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
    SetFocus(GetDlgItem(h, 10));
}
#[test]
fn config() {
    assert_eq!(parse(&encode(DEFAULT)), Some(DEFAULT));
    assert!(parse("typing=8 19\nselection=4 19").is_none());
    assert!(validate([DEFAULT[0]; 2]).is_err());
    assert!(validate([Hot(MOD_CONTROL, VK_V), DEFAULT[1]]).is_err());
    assert!(validate([Hot(0, VK_F7), Hot(MOD_CONTROL, VK_F7)]).is_ok());
}

#[test]
#[ignore = "opens a native test panel and registers temporary shortcuts"]
fn native_settings() {
    // Never touch the real profile from this test.
    let dir = std::env::current_dir()
        .unwrap()
        .join("target")
        .join("settings-test");
    assert_eq!(std::env::var_os("LOCALAPPDATA"), Some(dir.into_os_string()));
    unsafe {
        let owner = CreateWindowExW(
            0,
            w!("STATIC"),
            null(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null_mut(),
        );
        assert!(!owner.is_null());
        let keys = [Hot(0, VK_F21), Hot(MOD_CONTROL, VK_F22)];
        let pair = [Hot(MOD_SHIFT, VK_F23), Hot(MOD_ALT, VK_F24)];
        apply(owner, &[], keys, false).unwrap();
        show(owner);
        let h = panel();
        assert!(!h.is_null());
        assert_eq!(GetWindow(h, GW_OWNER), owner);
        assert_eq!(SendDlgItemMessageW(h, 10, CB_GETCURSEL, 0, 0), 0);
        assert_eq!(
            SendDlgItemMessageW(h, 12, CB_GETCURSEL, 0, 0),
            MOD_CONTROL as isize
        );
        SendMessageW(h, WM_COMMAND, 3, 0);
        assert_eq!(
            SendDlgItemMessageW(h, 12, CB_GETCURSEL, 0, 0),
            MOD_SHIFT as isize
        );
        SendMessageW(h, WM_COMMAND, 2, 0);
        assert_eq!(active(), keys);
        assert!(RegisterHotKey(owner, 4000, pair[1].0, pair[1].1 as _) != 0);
        assert!(apply(owner, &keys, pair, false).is_err());
        assert_eq!(active(), keys);
        UnregisterHotKey(owner, 4000);
        show(owner);
        fill(panel(), pair);
        SendMessageW(panel(), WM_COMMAND, 1, 0);
        assert!(panel().is_null());
        assert_eq!(active(), pair);
        apply(owner, &pair, [pair[1], pair[0]], false).unwrap();
        for hot in pair {
            assert_ne!(UnregisterHotKey(owner, hot.id()), 0);
        }
        assert!(init(owner));
        assert_eq!(active(), pair);
        assert_ne!(logo::get(), LoadIconW(null_mut(), IDI_APPLICATION));
        DestroyWindow(owner);
    }
}
