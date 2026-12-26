use serde::Deserialize;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub const GITHUB_REPO: &str = "rmrp-tools-masters/rmrp-laws-overlay";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: String,
    #[allow(dead_code)]
    pub tag: String,
    pub html_url: String,
    pub notes: String,
    pub asset_name: String,
    pub download_url: String,
    pub is_installer: bool,
}

#[derive(Debug, Default)]
pub struct AppUpdateState {
    pub checking: bool,
    pub downloading: bool,
    pub status_text: String,
    pub available: Option<ReleaseInfo>,
    pub up_to_date: bool,
    pub error: Option<String>,
    pub dismissed_banner: bool,
    pub ready_to_exit: bool,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

pub fn is_installed_copy() -> bool {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("unins000.exe").exists();
        }
    }
    false
}

pub fn spawn_check(state: Arc<Mutex<AppUpdateState>>, ctx: eframe::egui::Context, silent: bool) {
    {
        let mut s = state.lock().unwrap();
        if s.checking || s.downloading {
            return;
        }
        s.checking = true;
        s.error = None;
        if !silent {
            s.up_to_date = false;
            s.status_text = "Проверка обновлений на GitHub…".into();
        }
    }
    ctx.request_repaint();

    std::thread::spawn(move || {
        let res = check_latest_release();
        {
            let mut s = state.lock().unwrap();
            s.checking = false;
            s.status_text.clear();
            match res {
                Ok(Some(info)) => {
                    s.available = Some(info);
                    s.up_to_date = false;
                    s.dismissed_banner = false;
                    s.error = None;
                }
                Ok(None) => {
                    s.available = None;
                    s.up_to_date = true;
                    s.error = None;
                }
                Err(e) => {
                    if !silent {
                        s.error = Some(e);
                    }
                }
            }
        }
        ctx.request_repaint();
    });
}

fn check_latest_release() -> Result<Option<ReleaseInfo>, String> {
    let url = format!(
        "https://api.github.com/repos/{}/releases/latest",
        GITHUB_REPO
    );
    let mut cmd = Command::new("curl.exe");
    cmd.args([
        "-sSL",
        "--ssl-no-revoke",
        "--max-time",
        "15",
        "-H",
        "Accept: application/vnd.github+json",
        "-A",
        "RMRP-Laws-Overlay-Updater/1.0",
        &url,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd
        .output()
        .map_err(|e| format!("Не удалось запустить curl.exe: {}", e))?;
    if !out.status.success() {
        return Err("Не удалось подключиться к GitHub".into());
    }
    let body = String::from_utf8_lossy(&out.stdout).to_string();
    if body.contains("\"Not Found\"") {
        return Err("Релизы в репозитории ещё не опубликованы".into());
    }
    let rel: GhRelease = serde_json::from_str(&body)
        .map_err(|_| "Не удалось разобрать ответ GitHub API".to_string())?;

    let latest_ver = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    if !is_newer_version(&latest_ver, CURRENT_VERSION) {
        return Ok(None);
    }

    let installed = is_installed_copy();
    let preferred_setup = rel
        .assets
        .iter()
        .find(|a| a.name.to_lowercase().contains("setup") && a.name.to_lowercase().ends_with(".exe"));
    let preferred_portable = rel
        .assets
        .iter()
        .find(|a| !a.name.to_lowercase().contains("setup") && a.name.to_lowercase().ends_with(".exe"));

    let chosen = if installed {
        preferred_setup.or(preferred_portable)
    } else {
        preferred_portable.or(preferred_setup)
    };

    let (asset_name, download_url, is_installer) = match chosen {
        Some(a) => {
            let is_inst = a.name.to_lowercase().contains("setup");
            (a.name.clone(), a.browser_download_url.clone(), is_inst)
        }
        None => (String::new(), String::new(), false),
    };

    let notes_trimmed = rel
        .body
        .lines()
        .take(12)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string();

    Ok(Some(ReleaseInfo {
        version: latest_ver,
        tag: rel.tag_name,
        html_url: rel.html_url,
        notes: notes_trimmed,
        asset_name,
        download_url,
        is_installer,
    }))
}

pub fn spawn_download_and_install(
    state: Arc<Mutex<AppUpdateState>>,
    info: ReleaseInfo,
    ctx: eframe::egui::Context,
) {
    if info.download_url.is_empty() {
        crate::win32::platform::open_url(&info.html_url);
        return;
    }
    {
        let mut s = state.lock().unwrap();
        if s.downloading {
            return;
        }
        s.downloading = true;
        s.error = None;
        s.status_text = format!("Скачиваю {}…", info.asset_name);
    }
    ctx.request_repaint();

    std::thread::spawn(move || {
        let res = download_and_launch(&info);
        {
            let mut s = state.lock().unwrap();
            s.downloading = false;
            match res {
                Ok(()) => {
                    s.status_text = "Перезапуск для установки обновления…".into();
                    s.ready_to_exit = true;
                }
                Err(e) => {
                    s.status_text.clear();
                    s.error = Some(e);
                }
            }
        }
        ctx.request_repaint();
    });
}

fn download_and_launch(info: &ReleaseInfo) -> Result<(), String> {
    let temp_dir = std::env::temp_dir().join("RMRP-Laws-update");
    std::fs::create_dir_all(&temp_dir)
        .map_err(|e| format!("Не удалось создать временную папку: {}", e))?;

    let target_file = temp_dir.join(&info.asset_name);
    let mut cmd = Command::new("curl.exe");
    cmd.args([
        "-sSL",
        "--ssl-no-revoke",
        "--max-time",
        "120",
        "--retry",
        "2",
        "-A",
        "RMRP-Laws-Overlay-Updater/1.0",
        "-o",
        &target_file.to_string_lossy(),
        &info.download_url,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd
        .output()
        .map_err(|e| format!("Ошибка запуска curl.exe: {}", e))?;
    if !out.status.success() || !target_file.exists() {
        return Err("Не удалось скачать файл обновления".into());
    }
    let size = std::fs::metadata(&target_file).map(|m| m.len()).unwrap_or(0);
    if size < 100_000 {
        return Err("Скачанный файл повреждён или слишком мал".into());
    }

    let current_exe: PathBuf = std::env::current_exe()
        .map_err(|e| format!("Не удалось определить путь к exe: {}", e))?;
    let current_dir = current_exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let helper = temp_dir.join("apply_update.cmd");

    let script = if info.is_installer {
        format!(
            "@echo off\r\nchcp 65001 >nul\r\ntimeout /t 2 /nobreak >nul\r\n\"{}\" /SILENT /CLOSEAPPLICATIONS /DIR=\"{}\"\r\nstart \"\" \"{}\"\r\ndel \"%~f0\" >nul 2>&1\r\n",
            target_file.to_string_lossy(),
            current_dir.to_string_lossy(),
            current_exe.to_string_lossy()
        )
    } else {
        format!(
            "@echo off\r\nchcp 65001 >nul\r\ntimeout /t 2 /nobreak >nul\r\n:retry\r\ncopy /Y \"{}\" \"{}\" >nul 2>&1\r\nif errorlevel 1 (\r\n  timeout /t 1 /nobreak >nul\r\n  goto retry\r\n)\r\nstart \"\" \"{}\"\r\ndel /Q \"{}\" >nul 2>&1\r\ndel \"%~f0\" >nul 2>&1\r\n",
            target_file.to_string_lossy(),
            current_exe.to_string_lossy(),
            current_exe.to_string_lossy(),
            target_file.to_string_lossy()
        )
    };
    std::fs::write(&helper, script.as_bytes())
        .map_err(|e| format!("Не удалось создать скрипт обновления: {}", e))?;

    let mut run = Command::new("cmd");
    run.args(["/C", &helper.to_string_lossy()]);
    #[cfg(windows)]
    run.creation_flags(CREATE_NO_WINDOW);
    run.spawn()
        .map_err(|e| format!("Не удалось запустить установщик обновления: {}", e))?;
    Ok(())
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim()
            .trim_start_matches(['v', 'V'])
            .split(|c: char| c == '.' || c == '-')
            .take(3)
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let mut a = parse(latest);
    let mut b = parse(current);
    while a.len() < 3 {
        a.push(0);
    }
    while b.len() < 3 {
        b.push(0);
    }
    a > b
}
