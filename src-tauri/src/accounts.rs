//! One WebView2 per WhatsApp account, each with its own data folder.

use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Url, Webview, WebviewUrl, Window,
    webview::{NewWindowResponse, PermissionKind, PermissionResponse, WebviewBuilder},
    window::Color,
};

use crate::{
    App, platform,
    rules::{self, Nav, Perm},
};

/// Where account webviews wait while not shown in a pane. Off the window,
/// but never hidden: a hidden WebView2 may throttle the WhatsApp connection.
pub const PARK: (f64, f64) = (-32_000.0, 0.0);

/// Turns on WhatsApp Web's own voice/video calling switches (only for
/// accounts with `force_calling`).
const FORCE_CALLING_JS: &str = include_str!("force_calling.js");

/// Debug builds only: the last navigation each account started (self-test).
#[cfg(debug_assertions)]
pub static LAST_NAV: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, String>>> = std::sync::LazyLock::new(Default::default);

pub fn label(id: &str) -> String {
    format!("acc-{id}")
}

pub fn get(app: &AppHandle, id: &str) -> Option<Webview> {
    app.get_webview(&label(id))
}

pub fn create(app: &AppHandle, window: &Window, id: &str) -> tauri::Result<Webview> {
    let state = app.state::<App>();
    // All accounts share one WebView2 data folder (one browser process tree);
    // each one is its own WebView2 profile, so cookies and storage stay apart.
    let key = rules::profile_key(id).ok_or_else(|| tauri::Error::AssetNotFound(id.into()))?;
    let dir = state.store.shared_dir();
    let (bg, force_calling) = {
        let cfg = state.cfg.lock().unwrap();
        (cfg.settings.theme.background, cfg.account(id).is_some_and(|a| a.force_calling))
    };
    let url: Url = format!("{}/", rules::WHATSAPP_ORIGIN).parse().expect("static url");

    let title_app = app.clone();
    let perm_app = app.clone();
    let title_id = id.to_string();
    let perm_id = id.to_string();
    let (nav_app, nav_id) = (app.clone(), id.to_string());
    let (win_app, win_id) = (app.clone(), id.to_string());

    let builder = WebviewBuilder::new(label(id), WebviewUrl::External(url))
        .data_directory(dir)
        .data_store_identifier(key)
        .background_color(Color(bg[0], bg[1], bg[2], 255))
        .devtools(cfg!(debug_assertions))
        .zoom_hotkeys_enabled(false)
        // Tauri's own drop handler swallows dropped files; let WhatsApp's
        // page get them so files can be dragged into a chat.
        .disable_drag_drop_handler()
        .on_navigation(move |url| {
            // Debug builds only run on test data; the self-test reads this.
            #[cfg(debug_assertions)]
            LAST_NAV.lock().unwrap().insert(nav_id.clone(), url.to_string());
            match rules::navigation(url) {
                Nav::Allow => true,
                Nav::External(link) => {
                    platform::open_in_browser(&link);
                    false
                }
                Nav::Chat(link) => {
                    crate::open_in_account(&nav_app, &nav_id, link);
                    false
                }
                Nav::Block => false,
            }
        })
        .on_new_window(move |url, _features| {
            // Never open a second window. WhatsApp links (wa.me…) open in
            // this account; other outside links go to the browser.
            match rules::navigation(&url) {
                Nav::External(link) => platform::open_in_browser(&link),
                Nav::Chat(link) => crate::open_in_account(&win_app, &win_id, link),
                Nav::Allow | Nav::Block => {}
            }
            NewWindowResponse::Deny
        })
        .on_document_title_changed(move |_wv, title| {
            // Debug builds only run on test data (WACH_DATA_DIR); used by tests.
            #[cfg(debug_assertions)]
            eprintln!("[wach] title {title_id}: {title}");
            crate::set_unread(&title_app, &title_id, rules::unread_from_title(&title));
        })
        .on_permission_request(move |_wv, kind| {
            let perm = match kind {
                PermissionKind::Notifications => Perm::Notifications,
                PermissionKind::Microphone => Perm::Microphone,
                PermissionKind::Camera => Perm::Camera,
                PermissionKind::ClipboardRead => Perm::ClipboardRead,
                _ => Perm::Other,
            };
            let st = perm_app.state::<App>();
            let (n, m) = st
                .cfg
                .lock()
                .unwrap()
                .account(&perm_id)
                .map(|a| (a.notifications, a.media))
                .unwrap_or((false, false));
            if rules::permission(perm, n, m) { PermissionResponse::Allow } else { PermissionResponse::Deny }
        });
    // Opt-in per account: the only script WACH ever puts into WhatsApp's page.
    let builder = if force_calling { builder.initialization_script(FORCE_CALLING_JS) } else { builder };
    // Downloads: no `on_download` here on purpose. hooks.rs handles WebView2's
    // DownloadStarting itself (Save-as window, then a "Saved" toast).

    let webview = window.add_child(builder, LogicalPosition::new(PARK.0, PARK.1), LogicalSize::new(800.0, 600.0))?;
    crate::hooks::attach(app, &webview, id);
    let zoom = state.cfg.lock().unwrap().account(id).map(|a| a.zoom).unwrap_or(1.0);
    if (zoom - 1.0).abs() > f64::EPSILON {
        let _ = webview.set_zoom(zoom);
    }
    // WebView2 start-up is slow; the UI may have laid out before we existed.
    let rect = state.placed.lock().unwrap().iter().find(|(pid, _)| pid == id).map(|(_, r)| *r);
    place(&webview, rect);
    let _ = app.emit_to("ui", "relayout", ());
    Ok(webview)
}

pub fn place(webview: &Webview, rect: Option<rules::Rect>) {
    match rect {
        Some(r) => {
            let _ = webview.set_position(LogicalPosition::new(r.x, r.y));
            let _ = webview.set_size(LogicalSize::new(r.w, r.h));
        }
        None => {
            let _ = webview.set_position(LogicalPosition::new(PARK.0, PARK.1));
        }
    }
}
