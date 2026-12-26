use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AppMode {
    /// Режим госника: все 31 закон / кодекс РМРП
    #[default]
    Gos,
    /// Режим админа: все гос-законы скрываются, показываются правила проекта
    Admin,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AppTheme {
    /// Спокойный сапфирово-синий (по умолчанию)
    #[default]
    Blue,
    /// Глубокий индиго
    Indigo,
    /// Ночной циан
    Cyan,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Bookmark {
    pub doc_id: String,
    pub item_header: String,
    #[serde(default)]
    pub item_number: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyBind {
    /// Virtual-Key code (Windows VK_*)
    pub vk: u32,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl KeyBind {
    pub fn display(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        let key_name = vk_to_name(self.vk);
        if parts.is_empty() {
            key_name
        } else {
            format!("{}+{}", parts.join("+"), key_name)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub mode: AppMode,
    pub theme: AppTheme,
    pub toggle_visible_key: KeyBind,
    pub toggle_passthrough_key: KeyBind,
    pub toggle_mode_key: KeyBind,
    /// Opacity of the overlay background (0.25 ..= 1.0)
    pub bg_opacity: f32,
    /// Font size in logical pixels (11.0 ..= 18.0)
    pub font_size: f32,
    /// Top-left position (x, y)
    pub pos_x: f32,
    pub pos_y: f32,
    /// Window dimensions
    pub width: f32,
    pub height: f32,
    /// Keep window always on top of games
    pub always_on_top: bool,
    /// Start hidden?
    pub start_hidden: bool,
    /// Check GitHub Releases automatically on launch
    pub auto_check_updates: bool,
    /// Saved bookmarks per mode
    pub bookmarks_gos: Vec<Bookmark>,
    pub bookmarks_admin: Vec<Bookmark>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mode: AppMode::Gos,
            theme: AppTheme::Blue,
            // F8 = 0x77 (show/hide), F9 = 0x78 (click-through), F10 = 0x79 (switch mode)
            toggle_visible_key: KeyBind {
                vk: 0x77,
                ctrl: false,
                alt: false,
                shift: false,
            },
            toggle_passthrough_key: KeyBind {
                vk: 0x78,
                ctrl: false,
                alt: false,
                shift: false,
            },
            toggle_mode_key: KeyBind {
                vk: 0x79,
                ctrl: false,
                alt: false,
                shift: false,
            },
            bg_opacity: 0.94,
            font_size: 13.0,
            pos_x: 16.0,
            pos_y: 16.0,
            width: 400.0,
            height: 520.0,
            always_on_top: true,
            start_hidden: false,
            auto_check_updates: true,
            bookmarks_gos: Vec::new(),
            bookmarks_admin: Vec::new(),
        }
    }
}

impl AppConfig {
    pub fn appdata_dir() -> Option<PathBuf> {
        std::env::var("APPDATA").ok().map(|a| {
            let dir = PathBuf::from(a).join("RMRP-Laws");
            let _ = std::fs::create_dir_all(&dir);
            dir
        })
    }

    pub fn config_path() -> PathBuf {
        // Keep the folder with the single EXE clean: store settings in %APPDATA%\RMRP-Laws\config.json
        // (unless the user explicitly drops a config.json right next to the EXE for portable mode).
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let portable = dir.join("config.json");
                if portable.exists() {
                    return portable;
                }
            }
        }
        if let Some(dir) = Self::appdata_dir() {
            return dir.join("config.json");
        }
        PathBuf::from("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = std::fs::read_to_string(&path) {
            let cleaned = raw.trim_start_matches('\u{feff}');
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(cleaned) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn bookmarks_for(&self, mode: AppMode) -> &[Bookmark] {
        match mode {
            AppMode::Gos => &self.bookmarks_gos,
            AppMode::Admin => &self.bookmarks_admin,
        }
    }

    pub fn is_bookmarked(&self, mode: AppMode, doc_id: &str, item_header: &str) -> bool {
        self.bookmarks_for(mode)
            .iter()
            .any(|b| b.doc_id == doc_id && b.item_header == item_header)
    }

    pub fn toggle_bookmark(&mut self, mode: AppMode, bm: Bookmark) -> bool {
        let list = match mode {
            AppMode::Gos => &mut self.bookmarks_gos,
            AppMode::Admin => &mut self.bookmarks_admin,
        };
        if let Some(pos) = list
            .iter()
            .position(|b| b.doc_id == bm.doc_id && b.item_header == bm.item_header)
        {
            list.remove(pos);
            self.save();
            false
        } else {
            list.push(bm);
            self.save();
            true
        }
    }
}

pub fn vk_to_name(vk: u32) -> String {
    match vk {
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x13 => "Pause".into(),
        0x14 => "CapsLock".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2C => "PrtSc".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x6A => "Num*".into(),
        0x6B => "Num+".into(),
        0x6D => "Num-".into(),
        0x6E => "Num.".into(),
        0x6F => "Num/".into(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x90 => "NumLock".into(),
        0x91 => "ScrollLock".into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        0x05 => "Mouse4".into(),
        0x06 => "Mouse5".into(),
        _ => format!("VK_{:02X}", vk),
    }
}
