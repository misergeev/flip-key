use super::*;
use windows_sys::Win32::System::{DataExchange::*, Memory::*};
const TEXT: u32 = 13;
struct Open;
impl Open {
    unsafe fn acquire(hwnd: HWND) -> Option<Self> {
        for _ in 0..15 {
            if OpenClipboard(hwnd) != 0 {
                return Some(Self);
            }
            wait_ms(5);
        }
        None
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

unsafe fn read(format: u32) -> Option<Vec<u8>> {
    let h = GetClipboardData(format);
    if h.is_null() {
        return None;
    }
    let n = GlobalSize(h);
    if n == 0 || n > 32 * 1024 * 1024 {
        return None;
    }
    let ptr = GlobalLock(h);
    if ptr.is_null() {
        return None;
    }
    let data = std::slice::from_raw_parts(ptr.cast::<u8>(), n).to_vec();
    GlobalUnlock(h);
    Some(data)
}
unsafe fn put(format: u32, data: &[u8], clear: bool) -> bool {
    let h = GlobalAlloc(GMEM_MOVEABLE, data.len());
    if h.is_null() {
        return false;
    }
    let ptr = GlobalLock(h);
    if !ptr.is_null() {
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast(), data.len());
        GlobalUnlock(h);
        if (!clear || EmptyClipboard() != 0) && !SetClipboardData(format, h).is_null() {
            return true;
        }
    }
    GlobalFree(h);
    false
}

pub struct Backup {
    hwnd: HWND,
    data: Vec<(u32, Vec<u8>)>,
    pub seq: u32,
    dirty: bool,
}
impl Backup {
    pub unsafe fn save(hwnd: HWND) -> Option<Self> {
        let _open = Open::acquire(hwnd)?;
        let mut data = Vec::new();
        let mut f = EnumClipboardFormats(0);
        let mut total = 0;
        while f != 0 {
            match f {
                1 | 7 | 16 => {} // Windows can regenerate ANSI, OEM and locale from Unicode
                8 | 13 | 15 | 17 | 0xc000..=0xffff => {
                    if let Some(bytes) = read(f) {
                        total += bytes.len();
                        if total > 64 * 1024 * 1024 {
                            return None;
                        }
                        data.push((f, bytes));
                    } else if f < 0xc000 {
                        return None;
                    }
                }
                _ => {}
            }
            f = EnumClipboardFormats(f);
        }
        if IsClipboardFormatAvailable(TEXT) != 0 && !data.iter().any(|d| d.0 == TEXT) {
            data.push((TEXT, read(TEXT)?));
        }
        if CountClipboardFormats() > 0 && data.is_empty() {
            return None;
        }
        Some(Self {
            hwnd,
            data,
            dirty: false,
            seq: GetClipboardSequenceNumber(),
        })
    }
    pub unsafe fn copied(&mut self, target: HWND) -> Option<String> {
        let _open = Open::acquire(self.hwnd)?;
        if GetWindowThreadProcessId(GetClipboardOwner(), null_mut())
            != GetWindowThreadProcessId(target, null_mut())
        {
            let mut a = 0;
            let mut b = 0;
            GetWindowThreadProcessId(GetClipboardOwner(), &mut a);
            GetWindowThreadProcessId(target, &mut b);
            if a != b {
                return None;
            }
        }
        self.dirty = true;
        let bytes = read(TEXT);
        self.seq = GetClipboardSequenceNumber();
        let bytes = bytes?;
        let units: Vec<_> = bytes
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .take_while(|&x| x != 0)
            .collect();
        String::from_utf16(&units).ok()
    }
    pub unsafe fn replace(&mut self, s: &str) -> bool {
        let Some(_open) = Open::acquire(self.hwnd) else {
            return false;
        };
        if self.seq != GetClipboardSequenceNumber() {
            return false;
        }
        let bytes: Vec<_> = s
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        let ok = put(TEXT, &bytes, true);
        drop(_open);
        if GetClipboardOwner() != self.hwnd {
            return false;
        }
        self.seq = GetClipboardSequenceNumber();
        ok
    }
}
impl Drop for Backup {
    fn drop(&mut self) {
        unsafe {
            if !self.dirty {
                return;
            }
            if let Some(_open) = Open::acquire(self.hwnd) {
                if self.seq == GetClipboardSequenceNumber() && EmptyClipboard() != 0 {
                    for (f, data) in &self.data {
                        put(*f, data, false);
                    }
                }
            }
        }
    }
}
