//! Business lookup. WACH reads WhatsApp's public link page — the same
//! `api.whatsapp.com/send` page a wa.me link opens in a browser — to show a
//! business number's name, picture and type in "New chat" before the chat
//! opens. No WhatsApp account, nothing run inside WhatsApp Web. The page
//! carries this for business accounts only; personal numbers show nothing
//! there (WhatsApp's own choice), so this never reveals private data.
//!
//! Off by default (`Settings.business_lookup`): it sends the typed number to
//! WhatsApp. The number goes there anyway when the chat opens.

use std::time::Duration;

use crate::rules;

/// A plain desktop-browser identity: no WACH, user or machine details.
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
/// Don't read a page or picture bigger than this (the page is ~220 KB, the
/// picture ~16 KB; a sane cap guards against a surprise).
const PAGE_CAP: usize = 2 * 1024 * 1024;
const PIC_CAP: usize = 1024 * 1024;

/// A business number, ready for the UI: its name, whether it's verified, and
/// its picture as a `data:` URL (so it shows under the webview's strict CSP).
pub struct Business {
    pub name: String,
    pub official: bool,
    pub picture: Option<String>,
}

fn client() -> Option<reqwest::Client> {
    reqwest::Client::builder().user_agent(UA).timeout(Duration::from_secs(8)).build().ok()
}

/// Looks up one full number (digits, country code first). `None` for a
/// personal number, one not on WhatsApp, or any network/parse problem.
pub async fn business(phone: &str) -> Option<Business> {
    let client = client()?;
    let url = format!("https://api.whatsapp.com/send/?phone={phone}&text&type=phone_number&app_absent=0");
    let resp = client.get(&url).header("Accept-Language", "en-GB,en;q=0.9").send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = capped_text(resp, PAGE_CAP).await?;
    let info = rules::parse_business_page(&body)?;
    let picture = match &info.picture_url {
        Some(u) => fetch_picture(&client, u).await,
        None => None,
    };
    Some(Business { name: info.name, official: info.official, picture })
}

/// Fetches the profile picture and returns it as a `data:` URL, or `None`.
/// The URL was already checked to be WhatsApp's picture host.
async fn fetch_picture(client: &reqwest::Client, url: &str) -> Option<String> {
    if !rules::is_wa_picture(url) {
        return None;
    }
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let mime = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or("").trim().to_string())
        .filter(|m| m.starts_with("image/"))
        .unwrap_or_else(|| "image/jpeg".into());
    if resp.content_length().is_some_and(|n| n as usize > PIC_CAP) {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    if bytes.len() > PIC_CAP {
        return None;
    }
    Some(format!("data:{mime};base64,{}", rules::base64(&bytes)))
}

/// Reads a response body, giving up if it is longer than `cap` bytes.
async fn capped_text(resp: reqwest::Response, cap: usize) -> Option<String> {
    if resp.content_length().is_some_and(|n| n as usize > cap) {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    if bytes.len() > cap {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}
