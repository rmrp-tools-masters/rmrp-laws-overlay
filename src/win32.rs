use crate::config::KeyBind;

#[cfg(windows)]
pub mod platform {
    use super::KeyBind;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetLayeredWindowAttributes, SetWindowLongW, SetWindowPos, ShowWindow,
        GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST, LWA_ALPHA, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNA, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    pub fn is_combo_down(bind: &KeyBind) -> bool {
        if bind.vk == 0 {
            return false;
        }
        unsafe {
            let key_down = (GetAsyncKeyState(bind.vk as i32) as u16 & 0x8000) != 0;
            if !key_down {
                return false;
            }
            let ctrl_down = (GetAsyncKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
            let alt_down = (GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000) != 0;
            let shift_down = (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
            ctrl_down == bind.ctrl && alt_down == bind.alt && shift_down == bind.shift
        }
    }

    /// Scans keyboard + Mouse4/5 for capturing a new keybind inside Settings.
    pub fn poll_any_key_pressed() -> Option<KeyBind> {
        unsafe {
            let ctrl = (GetAsyncKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
            let alt = (GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000) != 0;
            let shift = (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;

            let candidates: &[(u32, u32)] = &[
                (0x05, 0x06), // Mouse4, Mouse5
                (0x08, 0x09), // Backspace, Tab
                (0x13, 0x14), // Pause, CapsLock
                (0x20, 0x28), // Space..Down
                (0x2C, 0x2E), // PrtSc, Insert, Delete
                (0x30, 0x39), // 0..9
                (0x41, 0x5A), // A..Z
                (0x60, 0x6F), // Numpad
                (0x70, 0x87), // F1..F24
                (0x90, 0x91), // NumLock, ScrollLock
                (0xBA, 0xC0), // OEM punctuation
                (0xDB, 0xDE), // OEM brackets/quotes
            ];
            for &(start, end) in candidates {
                for vk in start..=end {
                    let down = (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0;
                    if down {
                        return Some(KeyBind {
                            vk,
                            ctrl,
                            alt,
                            shift,
                        });
                    }
                }
            }
            None
        }
    }

    pub fn is_escape_down() -> bool {
        unsafe { (GetAsyncKeyState(0x1B) as u16 & 0x8000) != 0 }
    }

    /// Apply tool-window / topmost styles cleanly without stealing focus.
    pub fn init_overlay_style(hwnd_raw: isize, always_on_top: bool) {
        let hwnd = hwnd_raw as HWND;
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let new_ex = ex | (WS_EX_TOOLWINDOW as i32) | (WS_EX_LAYERED as i32);
            SetWindowLongW(hwnd, GWL_EXSTYLE, new_ex);
            // Keep per-window alpha at 255 so egui's own rounded RGBA alpha controls transparency cleanly
            SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
            let z = if always_on_top {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            SetWindowPos(
                hwnd,
                z,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    /// Enable or disable OS-level mouse click-through (`WS_EX_TRANSPARENT`).
    pub fn set_click_through(hwnd_raw: isize, passthrough: bool, always_on_top: bool) {
        let hwnd = hwnd_raw as HWND;
        unsafe {
            let mut ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            ex |= WS_EX_LAYERED as i32;
            if passthrough {
                ex |= (WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) as i32;
            } else {
                ex &= !((WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) as i32);
            }
            SetWindowLongW(hwnd, GWL_EXSTYLE, ex);
            SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
            let z = if always_on_top {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            SetWindowPos(
                hwnd,
                z,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    /// Show or hide the overlay without stealing focus from the running game.
    pub fn set_visible(hwnd_raw: isize, visible: bool, always_on_top: bool) {
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if visible {
                ShowWindow(hwnd, SW_SHOWNA);
                let z = if always_on_top {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                };
                SetWindowPos(
                    hwnd,
                    z,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    pub fn set_always_on_top(hwnd_raw: isize, always_on_top: bool) {
        let hwnd = hwnd_raw as HWND;
        unsafe {
            let z = if always_on_top {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            SetWindowPos(hwnd, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    pub fn move_resize(hwnd_raw: isize, x: i32, y: i32, w: i32, h: i32, always_on_top: bool) {
        let hwnd = hwnd_raw as HWND;
        unsafe {
            let z = if always_on_top {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            SetWindowPos(hwnd, z, x, y, w, h, SWP_NOACTIVATE);
        }
    }

    pub fn open_url(url: &str) {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
}

#[cfg(not(windows))]
pub mod platform {
    use super::KeyBind;
    pub fn is_combo_down(_bind: &KeyBind) -> bool { false }
    pub fn poll_any_key_pressed() -> Option<KeyBind> { None }
    pub fn is_escape_down() -> bool { false }
    pub fn init_overlay_style(_hwnd_raw: isize, _always_on_top: bool) {}
    pub fn set_click_through(_hwnd_raw: isize, _passthrough: bool, _always_on_top: bool) {}
    pub fn set_visible(_hwnd_raw: isize, _visible: bool, _always_on_top: bool) {}
    pub fn set_always_on_top(_hwnd_raw: isize, _always_on_top: bool) {}
    pub fn move_resize(_hwnd_raw: isize, _x: i32, _y: i32, _w: i32, _h: i32, _always_on_top: bool) {}
    pub fn open_url(_url: &str) {}
}
