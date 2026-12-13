use super::*;

// Load the same shared application icon used by Explorer and Task Manager.
pub unsafe fn get() -> HICON {
    LoadIconW(GetModuleHandleW(null()), 1usize as _)
}
