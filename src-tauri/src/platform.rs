//! Small Windows helpers.

use windows::{
    Win32::{
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_ROUTINE_FLAGS, REG_SZ, RRF_NOEXPAND,
            RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
        },
        UI::{Shell::{SetCurrentProcessExplicitAppUserModelID, ShellExecuteW}, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, PCWSTR, w},
};

use crate::rules;

pub const AUMID: &str = "app.wach.desktop";

/// Open a link in the default browser. Only plain http(s) links get here.
pub fn open_in_browser(url: &str) {
    let Ok(parsed) = tauri::Url::parse(url) else { return };
    let Some(safe) = rules::external_link(&parsed) else { return };
    let target = HSTRING::from(safe);
    unsafe {
        ShellExecuteW(None, w!("open"), &target, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Give the process our AppUserModelID and register it under HKCU so Windows
/// shows our toasts (name + icon) even before the installer adds a shortcut.
pub fn register_app_id(icon_png: Option<&std::path::Path>) {
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(AUMID));
    }
    let key_path = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{AUMID}"));
    let mut key = HKEY::default();
    let created = unsafe {
        RegCreateKeyExW(HKEY_CURRENT_USER, &key_path, None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None)
    };
    if created.is_err() {
        return;
    }
    set_string(key, "DisplayName", "WACH");
    if let Some(icon) = icon_png {
        set_string(key, "IconUri", &icon.to_string_lossy());
    }
    unsafe {
        let _ = RegCloseKey(key);
    }
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "WACH";
/// Command-line flag: start hidden in the tray (used by the Run entry).
pub const HIDDEN_FLAG: &str = "--hidden";

/// The command line Windows runs at sign-in for this exe.
fn autostart_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" {HIDDEN_FLAG}", exe.display()))
}

/// What the Run entry says now, if there is one.
fn autostart_value() -> Option<String> {
    reg_string(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE)
}

fn reg_string(root: HKEY, key: &str, value: &str) -> Option<String> {
    reg_read(root, key, value, RRF_RT_REG_SZ)
}

/// A string value as stored, REG_SZ or REG_EXPAND_SZ (link commands can be
/// either; "" = the key's default value).
fn reg_text(root: HKEY, key: &str, value: &str) -> Option<String> {
    reg_read(root, key, value, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND)
}

fn reg_read(root: HKEY, key: &str, value: &str, flags: REG_ROUTINE_FLAGS) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(root, &HSTRING::from(key), &HSTRING::from(value), flags, None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
    };
    if ok.is_err() {
        return None;
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Windows 11 (build 22000+) draws the Acrylic backdrop smoothly; on Windows
/// 10 it lags when the window moves, so the Glass theme stays solid there.
pub fn glass_supported() -> bool {
    reg_string(HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "CurrentBuildNumber")
        .and_then(|b| b.trim().parse::<u32>().ok())
        .is_some_and(|b| b >= 22000)
}

/// On only when the Run entry points at this very exe (a debug build or an
/// old install folder does not count).
pub fn autostart_enabled() -> bool {
    autostart_value().is_some_and(|v| Some(v) == autostart_command())
}

/// A start-up entry that belongs to another WACH copy (e.g. the installed
/// one while a test build runs).
#[cfg(debug_assertions)]
pub fn autostart_foreign() -> bool {
    autostart_value().is_some_and(|v| Some(v) != autostart_command())
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    #[cfg(debug_assertions)]
    if autostart_foreign() {
        return Err("A test build leaves the installed WACH's start-up entry alone.".into());
    }
    if on {
        let cmd = autostart_command().ok_or("Can't find WACH's own path.")?;
        let mut key = HKEY::default();
        unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(RUN_KEY), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE | KEY_READ, None, &mut key, None) }
            .ok()
            .map_err(|e| e.to_string())?;
        set_string(key, RUN_VALUE, &cmd);
        unsafe {
            let _ = RegCloseKey(key);
        }
        if !autostart_enabled() {
            return Err("Windows did not save the start-up entry.".into());
        }
    } else if autostart_enabled() {
        // Only remove our own entry, never one another WACH copy wrote.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN_KEY), &HSTRING::from(RUN_VALUE)) }
            .ok()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ---------------------------------------------------------------- whatsapp: links

/// The link type browsers hand to a WhatsApp desktop app: wa.me and
/// api.whatsapp.com pages call `whatsapp://send/?phone=…`.
pub const LINK_SCHEME: &str = "whatsapp";
/// A throwaway link type for the self-test's register/unregister check.
pub const TEST_SCHEME: &str = "wach-selftest";
/// Our own key (not `Software\wach`: the installer keeps its install path there).
const APP_KEY: &str = "Software\\app.wach.desktop";
const CAPS_KEY: &str = "Software\\app.wach.desktop\\Capabilities";
const REG_APPS_KEY: &str = "Software\\RegisteredApplications";
/// Our name in Windows' Default apps (`ms-settings:defaultapps?registeredAppUser=`).
const REG_APP_NAME: &str = "WACH";

fn prog_id(scheme: &str) -> String {
    format!("WACH.Url.{scheme}")
}

/// What Windows runs for a link: this exe with the link as its argument
/// (the same form Tauri's installer uses for deep links).
fn link_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" \"%1\"", exe.display()))
}

/// Who opens `scheme:` links now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LinkOwner {
    /// This WACH.
    Wach,
    /// Another program (or another WACH copy that Windows Settings picked).
    Other,
    /// Nobody: the browser shows its "get an app" message.
    Nobody,
}

pub fn link_owner(scheme: &str) -> LinkOwner {
    let ours = link_command();
    // A choice made in Windows Settings (or "Always use this app") wins
    // over the plain handler below. Newer Windows 11 builds keep it in
    // UserChoiceLatest.
    let assoc = format!("Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\{scheme}");
    let choice = reg_string(HKEY_CURRENT_USER, &format!("{assoc}\\UserChoiceLatest"), "ProgId")
        .or_else(|| reg_string(HKEY_CURRENT_USER, &format!("{assoc}\\UserChoice"), "ProgId"));
    if let Some(pid) = choice {
        if pid.eq_ignore_ascii_case(&prog_id(scheme)) {
            let cmd = reg_text(HKEY_CURRENT_USER, &format!("Software\\Classes\\{}\\shell\\open\\command", prog_id(scheme)), "");
            return if cmd.is_some() && cmd == ours { LinkOwner::Wach } else { LinkOwner::Other };
        }
        if !pid.eq_ignore_ascii_case(scheme) {
            return LinkOwner::Other;
        }
    }
    let path = format!("Software\\Classes\\{scheme}\\shell\\open\\command");
    let cmd = reg_text(HKEY_CURRENT_USER, &path, "").or_else(|| reg_text(HKEY_LOCAL_MACHINE, &path, ""));
    match cmd {
        Some(c) if Some(&c) == ours.as_ref() => LinkOwner::Wach,
        Some(c) if !c.trim().is_empty() => LinkOwner::Other,
        _ => LinkOwner::Nobody,
    }
}

/// Some WACH (maybe an older install folder or a test build).
fn is_wach_command(cmd: &str) -> bool {
    cmd.to_ascii_lowercase().contains("\\wach.exe\"")
}

/// Make WACH the program for `scheme:` links. Also lists WACH in Windows'
/// Default apps, so it can be picked there when another app holds the
/// links. `force` replaces another program's handler; without it (at
/// start-up) only an empty one or one of a WACH copy is replaced.
pub fn register_links(scheme: &str, force: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|_| "Can't find WACH's own path.")?;
    let cmd = format!("\"{}\" \"%1\"", exe.display());
    let icon = format!("\"{}\",0", exe.display());
    let pid = prog_id(scheme);
    let ok = [
        set_value(&format!("Software\\Classes\\{pid}"), "", "WhatsApp link (WACH)"),
        set_value(&format!("Software\\Classes\\{pid}\\DefaultIcon"), "", &icon),
        set_value(&format!("Software\\Classes\\{pid}\\shell\\open\\command"), "", &cmd),
        set_value(CAPS_KEY, "ApplicationName", "WACH"),
        set_value(CAPS_KEY, "ApplicationDescription", "Several WhatsApp accounts side by side."),
        set_value(&format!("{CAPS_KEY}\\URLAssociations"), scheme, &pid),
        set_value(REG_APPS_KEY, REG_APP_NAME, CAPS_KEY),
    ]
    .iter()
    .all(|ok| *ok);
    if !ok {
        return Err("Windows did not save the link settings.".into());
    }
    // The plain handler, used when nothing was picked in Windows Settings.
    let key = format!("Software\\Classes\\{scheme}");
    let current = reg_text(HKEY_CURRENT_USER, &format!("{key}\\shell\\open\\command"), "");
    let replace = force || current.as_deref().is_none_or(|c| c.trim().is_empty() || is_wach_command(c));
    if replace {
        let ok = set_value(&key, "", "URL:WhatsApp link")
            && set_value(&key, "URL Protocol", "")
            && set_value(&format!("{key}\\DefaultIcon"), "", &icon)
            && set_value(&format!("{key}\\shell\\open\\command"), "", &cmd);
        if !ok {
            return Err("Windows did not save the link settings.".into());
        }
    }
    Ok(())
}

/// Undo `register_links`, removing only what points at this WACH.
pub fn unregister_links(scheme: &str) -> Result<(), String> {
    let key = format!("Software\\Classes\\{scheme}");
    if reg_text(HKEY_CURRENT_USER, &format!("{key}\\shell\\open\\command"), "").is_some_and(|c| Some(c) == link_command()) {
        delete_tree(&key)?;
    }
    delete_tree(&format!("Software\\Classes\\{}", prog_id(scheme)))?;
    let assoc = format!("{CAPS_KEY}\\URLAssociations");
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(assoc.as_str()), &HSTRING::from(scheme));
    }
    // Last link type gone: take WACH out of Default apps too.
    if [LINK_SCHEME, TEST_SCHEME].iter().all(|s| reg_string(HKEY_CURRENT_USER, &assoc, s).is_none()) {
        delete_tree(APP_KEY)?;
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(REG_APPS_KEY), &HSTRING::from(REG_APP_NAME));
        }
    }
    Ok(())
}

/// Windows Settings → Default apps → WACH, where WhatsApp links can be
/// given to WACH when another app holds them.
pub fn open_default_apps() {
    let target = HSTRING::from(format!("ms-settings:defaultapps?registeredAppUser={REG_APP_NAME}"));
    unsafe {
        ShellExecuteW(None, w!("open"), &target, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// The calling code of Windows' region setting ("27" for South Africa).
pub fn region_calling_code() -> Option<&'static str> {
    reg_string(HKEY_CURRENT_USER, "Control Panel\\International\\Geo", "Name").and_then(|iso| rules::calling_code(&iso))
}

fn delete_tree(path: &str) -> Result<(), String> {
    let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(path)) };
    // Already gone is fine.
    if r.is_ok() || r == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(format!("Windows did not remove {path}.")) }
}

/// Create `path` under HKCU if needed and set one string value ("" = default).
fn set_value(path: &str, name: &str, value: &str) -> bool {
    let mut key = HKEY::default();
    let created = unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None) };
    if created.is_err() {
        return false;
    }
    let wide: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
    // An empty name sets the key's default value.
    let r = unsafe { RegSetValueExW(key, &HSTRING::from(name), None, REG_SZ, Some(bytes)) };
    unsafe {
        let _ = RegCloseKey(key);
    }
    r.is_ok()
}

fn set_string(key: HKEY, name: &str, value: &str) {
    let wide: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
    unsafe {
        let _ = RegSetValueExW(key, &HSTRING::from(name), None, REG_SZ, Some(bytes));
    }
}
