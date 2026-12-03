//! Small pure rules, kept apart so they can be unit tested.

use tauri::Url;

use crate::plans::{PLANS, Plan};

pub const WHATSAPP_ORIGIN: &str = "https://web.whatsapp.com";

/// What to do with a navigation inside an account webview.
#[derive(Debug, PartialEq, Eq)]
pub enum Nav {
    /// Stay in the webview.
    Allow,
    /// Cancel, and open this URL in the default browser.
    External(String),
    /// Cancel, and open this WhatsApp link (wa.me, group invite…) in the
    /// same account instead of sending it out to the browser.
    Chat(ChatLink),
    /// Cancel and do nothing.
    Block,
}

/// Account webviews may only show WhatsApp Web (and the blank page WebView2
/// uses internally). WhatsApp links stay in the account; other safe http(s)
/// links go to the browser; everything else is dropped.
pub fn navigation(url: &Url) -> Nav {
    if is_whatsapp(url) || url.as_str() == "about:blank" {
        return Nav::Allow;
    }
    if let Some(link) = parse_link(url.as_str()) {
        return Nav::Chat(link);
    }
    match external_link(url) {
        Some(u) => Nav::External(u),
        None => Nav::Block,
    }
}

// ---------------------------------------------------------------- WhatsApp links and numbers

/// What a WhatsApp link asks for. Built only from checked parts (digits, an
/// invite code, cleaned text), never passed on as the original URL.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ChatLink {
    /// Open a chat with this number (digits, country code first), with
    /// `text` typed in, ready to send.
    Chat { phone: String, text: String },
    /// A message to share: WhatsApp asks which chat to send it to.
    Share { text: String },
    /// Join a group through its invite code.
    Join { code: String },
}

/// Longest message a link may type in (characters).
pub const MAX_LINK_TEXT: usize = 4000;

impl ChatLink {
    /// The WhatsApp Web page that does the same thing as the link.
    pub fn web_url(&self) -> Url {
        let mut url = Url::parse(WHATSAPP_ORIGIN).expect("static url");
        match self {
            ChatLink::Chat { phone, text } => {
                url.set_path("/send/");
                let mut q = url.query_pairs_mut();
                q.append_pair("phone", phone);
                if !text.is_empty() {
                    q.append_pair("text", text);
                }
            }
            ChatLink::Share { text } => {
                url.set_path("/send/");
                url.query_pairs_mut().append_pair("text", text);
            }
            ChatLink::Join { code } => {
                url.set_path("/accept");
                url.query_pairs_mut().append_pair("code", code);
            }
        }
        url
    }

    /// Replace the message (chats and shares only; an empty one is kept for
    /// a chat, ignored for a share).
    pub fn set_text(&mut self, new: &str) {
        let new = clean_text(new);
        match self {
            ChatLink::Chat { text, .. } => *text = new,
            ChatLink::Share { text } if !new.is_empty() => *text = new,
            _ => {}
        }
    }
}

/// Hosts whose links we understand when pasted without "https://".
const LINK_HOSTS: [&str; 6] = ["wa.me/", "www.wa.me/", "api.whatsapp.com/", "web.whatsapp.com/", "chat.whatsapp.com/", "whatsapp.com/"];

/// A WhatsApp link: `whatsapp://send/?phone=…&text=…` (what the browser hands
/// to a desktop app), `whatsapp://chat/?code=…`, or a wa.me, api.whatsapp.com,
/// web.whatsapp.com or chat.whatsapp.com link. `None` for anything else.
pub fn parse_link(s: &str) -> Option<ChatLink> {
    match raw_link(s)? {
        RawLink::Send { phone, text } => send_link(phone, text),
        RawLink::Join { code } => join_link(code),
    }
}

/// A WhatsApp link from outside WACH (the browser), with the number as the
/// link gave it, so the person sees what arrived before a chat opens.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Incoming {
    /// What the link asks for; `None` when its phone number isn't a valid
    /// full number (then the person can correct it).
    pub link: Option<ChatLink>,
    /// The phone number exactly as the link had it ("" for invites and
    /// shares): control characters dropped, at most 40 characters.
    pub number: String,
    /// The message, cleaned like any other.
    pub text: String,
}

/// Like `parse_link`, but a chat link with a wrong number is kept (with the
/// number as it came) instead of dropped.
pub fn incoming_link(s: &str) -> Option<Incoming> {
    match raw_link(s)? {
        RawLink::Send { phone: Some(p), text } if !p.trim().is_empty() => Some(Incoming {
            number: p.chars().filter(|c| !c.is_control()).take(40).collect::<String>().trim().to_string(),
            text: clean_text(text.as_deref().unwrap_or("")),
            link: send_link(Some(p), text),
        }),
        raw => {
            let link = match raw {
                RawLink::Send { text, .. } => send_link(None, text),
                RawLink::Join { code } => join_link(code),
            }?;
            let text = if let ChatLink::Share { text } = &link { text.clone() } else { String::new() };
            Some(Incoming { link: Some(link), number: String::new(), text })
        }
    }
}

/// What a WhatsApp link says, before any checks.
enum RawLink {
    Send { phone: Option<String>, text: Option<String> },
    Join { code: Option<String> },
}

fn raw_link(s: &str) -> Option<RawLink> {
    let s = s.trim();
    if s.is_empty() || s.len() > 20_000 {
        return None;
    }
    let url = match Url::parse(s) {
        Ok(u) => u,
        Err(_) => {
            let lower = s.to_ascii_lowercase();
            if !LINK_HOSTS.iter().any(|h| lower.starts_with(h)) {
                return None;
            }
            Url::parse(&format!("https://{s}")).ok()?
        }
    };
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let path = url.path().trim_end_matches('/');
    let param = |name: &str| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
    let web = matches!(url.scheme(), "http" | "https") && url.username().is_empty() && url.password().is_none();
    let send = |phone| Some(RawLink::Send { phone, text: param("text") });
    match (url.scheme(), host) {
        ("whatsapp", "send") => send(param("phone")),
        ("whatsapp", "chat") => Some(RawLink::Join { code: param("code") }),
        (_, "wa.me") if web => {
            // wa.me/<number>?text=… or wa.me/?text=…; wa.me/message/… and
            // other short links need WhatsApp's servers to resolve.
            let seg = percent_decode(path.trim_start_matches('/'));
            if seg.contains('/') { None } else { send(Some(seg)) }
        }
        (_, "api.whatsapp.com" | "web.whatsapp.com" | "whatsapp.com") if web && path == "/send" => send(param("phone")),
        (_, "web.whatsapp.com") if web && path == "/accept" => Some(RawLink::Join { code: param("code") }),
        (_, "chat.whatsapp.com") if web => {
            let seg = path.trim_start_matches('/');
            Some(RawLink::Join { code: Some(seg.strip_prefix("invite/").unwrap_or(seg).to_string()) })
        }
        _ => None,
    }
}

/// "%2B27%2082" → "+27 82" (a URL path keeps its escapes; queries are
/// decoded by `query_pairs`). Broken escapes are kept as they are.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn send_link(phone: Option<String>, text: Option<String>) -> Option<ChatLink> {
    let text = clean_text(&text.unwrap_or_default());
    match phone.filter(|p| !p.trim().is_empty()) {
        // Links carry full international numbers ("+" turns into a space
        // when the query is decoded, so spaces are fine too).
        Some(p) => {
            let raw = number_chars(&p)?;
            let digits = raw.strip_prefix('+').or_else(|| raw.strip_prefix("00")).unwrap_or(&raw);
            valid_phone(digits).then(|| ChatLink::Chat { phone: digits.to_string(), text })
        }
        None if !text.is_empty() => Some(ChatLink::Share { text }),
        None => None,
    }
}

fn join_link(code: Option<String>) -> Option<ChatLink> {
    let code = code?;
    let ok = (8..=64).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric());
    ok.then_some(ChatLink::Join { code })
}

/// Message text from a link or the New chat box: no control characters
/// except line breaks and tabs, at most `MAX_LINK_TEXT` characters.
pub fn clean_text(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\t').take(MAX_LINK_TEXT).collect::<String>().trim().to_string()
}

/// Digits with country code, as WhatsApp wants them: 7–15 digits, no leading 0.
pub fn valid_phone(digits: &str) -> bool {
    (7..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()) && !digits.starts_with('0')
}

/// A typed or copied number down to `+` and digits. Spaces, dashes, dots,
/// brackets, slashes and the invisible direction marks phones add when you
/// copy a number are dropped; anything else means it is not a number.
fn number_chars(s: &str) -> Option<String> {
    let mut out = String::new();
    for c in s.trim().chars() {
        match c {
            '0'..='9' => out.push(c),
            '+' if out.is_empty() => out.push(c),
            ' ' | '-' | '.' | '(' | ')' | '/' | '\u{a0}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
            _ => return None,
        }
    }
    Some(out)
}

/// A country calling code as digits ("+27", "27", " 27 " → "27"); 1–3 digits.
pub fn country_code_digits(s: &str) -> Option<String> {
    let d = s.trim().trim_start_matches('+').trim();
    let ok = (1..=3).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()) && !d.starts_with('0');
    ok.then(|| d.to_string())
}

/// What "New chat" makes of a typed or pasted number (or link): the country
/// for the flag (as soon as its calling code is there), what "Open chat" will
/// open or why it can't, and a doubt worth showing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub country: Option<Country>,
    pub result: Result<ChatLink, String>,
    pub warning: Option<String>,
    /// Shorter than the country's numbers: maybe still being typed.
    pub short: bool,
}

/// A country by its numbers: ISO code ("ZA") and calling code ("27").
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Country {
    pub iso: &'static str,
    pub code: &'static str,
}

/// What a full number (digits, calling code first) says about itself.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Judgement {
    pub country: Option<Country>,
    /// It can't be right (too few or too many digits for its country).
    pub error: Option<String>,
    /// It may be right, but is worth a second look.
    pub warning: Option<String>,
    pub short: bool,
}

/// One number, one box: a full number with its country code ("27821234567"),
/// or a local one starting with 0 ("0821234567", which gets `country_code`).
/// A pasted WhatsApp link works too. Spaces, dashes and a leading + are fine.
pub fn check_input(input: &str, country_code: &str) -> Checked {
    let link = match parse_link(input.trim()) {
        Some(link) => link,
        None => match typed_digits(input, country_code) {
            Ok(phone) => ChatLink::Chat { phone, text: String::new() },
            Err(e) => return Checked { country: None, result: Err(e.into()), warning: None, short: false },
        },
    };
    let ChatLink::Chat { phone, .. } = &link else {
        return Checked { country: None, result: Ok(link), warning: None, short: false };
    };
    let j = judge_phone(phone);
    let result = match j.error {
        Some(e) => Err(e),
        None => Ok(link),
    };
    Checked { country: j.country, result, warning: j.warning, short: j.short }
}

/// What "Open chat" opens for a typed number or pasted link (see `check_input`).
pub fn chat_from_input(input: &str, country_code: &str) -> Result<ChatLink, String> {
    check_input(input, country_code).result
}

/// A typed number as full digits: "+…" and "00…" carry their country code,
/// "0…" gets `country_code`, anything else is taken as starting with one.
fn typed_digits(input: &str, country_code: &str) -> Result<String, &'static str> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Type a phone number.");
    }
    // A "tel:" link copied from a web page or an email signature.
    let input = match input.get(..4) {
        Some(p) if p.eq_ignore_ascii_case("tel:") => &input[4..],
        _ => input,
    };
    // "+27 (0)82 123 4567": the (0) is only for dialling inside the country.
    let raw = number_chars(&input.replace("(0)", "")).ok_or("Use only digits.")?;
    Ok(if let Some(rest) = raw.strip_prefix('+') {
        rest.to_string()
    } else if let Some(rest) = raw.strip_prefix("00") {
        rest.to_string()
    } else if let Some(rest) = raw.strip_prefix('0') {
        let cc = country_code_digits(country_code)
            .ok_or("A number that starts with 0 needs your country code: set it in Settings, or type the number with its country code.")?;
        format!("{cc}{rest}")
    } else {
        raw
    })
}

/// Checks a full number against its country's number lengths.
pub fn judge_phone(phone: &str) -> Judgement {
    let mut j = Judgement::default();
    match plan_of(phone) {
        Some((p, rest)) if !p.lengths.is_empty() => {
            j.country = Some(Country { iso: p.iso, code: p.code });
            let n = rest.len();
            let usual = if p.usual.is_empty() { p.lengths } else { p.usual };
            let fits = |l: &[u8]| u8::try_from(n).is_ok_and(|n| l.contains(&n));
            j.short = n < usize::from(usual.iter().copied().min().unwrap_or(0));
            let (code, want) = (p.code, or_list(usual));
            if !fits(p.lengths) {
                let how = if n < usize::from(p.lengths[0]) {
                    "Too short"
                } else if n > usize::from(p.lengths[p.lengths.len() - 1]) {
                    "Too long"
                } else {
                    "Wrong length"
                };
                j.error = Some(format!("{how}: numbers with +{code} have {want} digits after the country code (or after the first 0). This one has {n}."));
            } else if !fits(usual) {
                j.warning = Some(format!("Check the number: numbers with +{code} usually have {want} digits after the country code (or after the first 0). This one has {n}."));
            }
        }
        Some((p, _)) => j.country = Some(Country { iso: p.iso, code: p.code }),
        None => {
            j.short = phone.len() < 7;
            j.warning = Some("Check the number: it doesn't start with a country code WACH knows.".into());
        }
    }
    if j.error.is_none() && !valid_phone(phone) {
        j.short |= phone.len() < 7;
        j.error = Some(
            if phone.len() < 7 {
                "That number is too short."
            } else if phone.len() > 15 {
                "That number is too long."
            } else {
                "That doesn't look like a phone number."
            }
            .into(),
        );
    }
    j
}

/// [9] → "9", [10, 11] → "10 or 11", [8, 10, 11] → "8, 10 or 11".
fn or_list(v: &[u8]) -> String {
    let s: Vec<String> = v.iter().map(u8::to_string).collect();
    match s.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => s.join(""),
    }
}

/// A pasted number down to its digits, for the number box: a WhatsApp link
/// gives its number; "(0)" and everything that isn't a digit (spaces, +,
/// dashes, brackets) is dropped. At most 20 digits.
pub fn clean_number(s: &str) -> String {
    if let Some(ChatLink::Chat { phone, .. }) = parse_link(s.trim()) {
        return phone;
    }
    s.replace("(0)", "").chars().filter(char::is_ascii_digit).take(20).collect()
}

/// The country a full number belongs to, and the rest after its calling
/// code (maybe empty: the flag shows as soon as the code is typed). Calling
/// codes never start with another one, so at most one can match; where
/// countries share one, the number's start picks.
pub fn plan_of(phone: &str) -> Option<(&'static Plan, &str)> {
    let n = (1..=3).find(|&n| phone.get(..n).is_some_and(|c| PLANS.iter().any(|p| p.code == c)))?;
    let (code, rest) = phone.split_at(n);
    let mut main = None;
    for p in PLANS.iter().filter(|p| p.code == code) {
        if p.starts.iter().any(|s| rest.starts_with(s)) {
            return Some((p, rest));
        }
        if p.main {
            main = Some(p);
        }
    }
    main.map(|p| (p, rest))
}

/// "+27 821234567": the country code split off when it is one WACH knows,
/// else "+<digits>".
pub fn show_number(phone: &str) -> String {
    match split_calling_code(phone) {
        Some((cc, rest)) => format!("+{cc} {rest}"),
        None => format!("+{phone}"),
    }
}

/// The known country calling code a full number starts with, and the rest
/// (at least 4 digits).
pub fn split_calling_code(phone: &str) -> Option<(&str, &str)> {
    plan_of(phone).filter(|(_, rest)| rest.len() >= 4).map(|(p, rest)| (p.code, rest))
}

/// Release notes (the "notes" in latest.json) as short lines for the What's
/// new box: one per bullet ("- New: …"); notes without bullets keep their
/// lines. Headings and blank lines dropped; at most 12 lines of 140 characters.
pub fn release_notes(body: &str) -> Vec<String> {
    let lines: Vec<&str> = body.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    fn bullet(l: &str) -> Option<&str> {
        ["- ", "* ", "• "].iter().find_map(|b| l.strip_prefix(b)).map(str::trim)
    }
    let picked: Vec<&str> = if lines.iter().any(|l| bullet(l).is_some()) { lines.iter().filter_map(|l| bullet(l)).collect() } else { lines };
    picked
        .into_iter()
        .map(|l| l.chars().filter(|c| !c.is_control()).take(140).collect::<String>())
        .filter(|l| !l.is_empty())
        .take(12)
        .collect()
}

/// What WhatsApp's public link page (api.whatsapp.com/send) says about a
/// number. The page carries this only for business accounts; a personal
/// number, or one not on WhatsApp, has none of it (WhatsApp's own choice).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessInfo {
    /// The business's display name (the page's `og:title`).
    pub name: String,
    /// The profile picture, a `pps.whatsapp.net` URL, if the page has one.
    pub picture_url: Option<String>,
    /// An "Official Business Account" (the verified green tick), not a plain one.
    pub official: bool,
}

/// Reads a WhatsApp public link page. `Some` only for a business account
/// (the page says "Business Account" and names it); `None` for a personal
/// number or one not on WhatsApp, which that page doesn't tell apart.
pub fn parse_business_page(html: &str) -> Option<BusinessInfo> {
    // Only the <head>: the preview tags there are stable and near the top.
    let head = &html[..html.find("</head>").unwrap_or(html.len().min(40_000))];
    let desc = meta_content(head, "description")?;
    // Personal and unknown numbers get the generic "WhatsApp: More than…".
    if !desc.contains("Business Account") {
        return None;
    }
    let name = meta_content(head, "og:title").filter(|n| !n.is_empty() && n != "Share on WhatsApp")?;
    let picture_url = meta_content(head, "og:image").filter(|u| is_wa_picture(u));
    Some(BusinessInfo { name, picture_url, official: desc.contains("Official") })
}

/// A profile-picture URL we'll fetch: WhatsApp's profile-picture host, https.
/// (The personal page's placeholder is `static.whatsapp.net`, not this one.)
pub fn is_wa_picture(url: &str) -> bool {
    Url::parse(url).ok().is_some_and(|u| u.scheme() == "https" && u.host_str() == Some("pps.whatsapp.net"))
}

/// The `content="…"` of the `<meta>` whose `name=` or `property=` is `key`.
/// HTML entities in the value are decoded.
fn meta_content(head: &str, key: &str) -> Option<String> {
    head.split("<meta").skip(1).find_map(|rest| {
        let tag = &rest[..rest.find('>').unwrap_or(rest.len())];
        let is_key = tag_attr(tag, "name").as_deref() == Some(key) || tag_attr(tag, "property").as_deref() == Some(key);
        is_key.then(|| tag_attr(tag, "content").map(|c| html_unescape(&c))).flatten()
    })
}

/// A double-quoted attribute's value inside one tag's text.
fn tag_attr(tag: &str, name: &str) -> Option<String> {
    let at = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let rest = &tag[at..];
    Some(rest[..rest.find('"')?].to_string())
}

/// The few HTML entities a name or URL may carry (`&amp;`, `&#39;`, `&#x2F;`…).
fn html_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|&e| e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            _ => ent
                .strip_prefix('#')
                .and_then(|n| n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Standard base64 (RFC 4648), for a small image in a `data:` URL.
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18 & 63) as usize] as char);
        out.push(T[(n >> 12 & 63) as usize] as char);
        out.push(if c.len() > 1 { T[(n >> 6 & 63) as usize] as char } else { '=' });
        out.push(if c.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// "ZA" → "27" (for local numbers, from Windows' region setting). `None`
/// for an unknown or malformed code.
pub fn calling_code(iso2: &str) -> Option<&'static str> {
    let iso = iso2.trim().to_ascii_uppercase();
    PLANS.iter().find(|p| p.iso == iso).map(|p| p.code)
}

pub fn is_whatsapp(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("web.whatsapp.com")
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
}

/// A link we are willing to hand to the default browser.
pub fn external_link(url: &Url) -> Option<String> {
    let ok_scheme = matches!(url.scheme(), "http" | "https");
    let has_host = url.host_str().is_some_and(|h| !h.is_empty());
    let no_creds = url.username().is_empty() && url.password().is_none();
    (ok_scheme && has_host && no_creds).then(|| url.to_string())
}

/// WhatsApp puts the unread count in the title: "(12) WhatsApp".
pub fn unread_from_title(title: &str) -> u32 {
    let t = title.trim_start();
    let Some(rest) = t.strip_prefix('(') else { return 0 };
    let Some(end) = rest.find(')') else { return 0 };
    let digits = &rest[..end];
    if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    digits.parse::<u32>().map(|n| n.min(100_000)).unwrap_or(0)
}

/// Account ids double as folder names, so they are strict.
pub fn valid_id(id: &str) -> bool {
    id.len() == 12 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The 16-byte key Tauri's `data_store_identifier` takes: the id's bytes,
/// zero-padded. Our patched tauri-runtime-wry turns it into the WebView2
/// profile name (see `profile_name`).
pub fn profile_key(id: &str) -> Option<[u8; 16]> {
    if !valid_id(id) {
        return None;
    }
    let mut key = [0u8; 16];
    key[..id.len()].copy_from_slice(id.as_bytes());
    Some(key)
}

/// The WebView2 profile name the patch makes from `profile_key`: lowercase
/// base32 of the id (20 chars). Lowercase so ids that differ only in case
/// never share a folder; short because Chromium's cache paths come close to
/// Windows' 260-character limit. Must match the patch exactly.
pub fn profile_name(id: &str) -> Option<String> {
    profile_key(id)?;
    Some(base32(id.as_bytes()))
}

/// RFC 4648 base32, lowercase, no padding.
fn base32(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let (mut name, mut acc, mut bits) = (String::new(), 0u32, 0u32);
    for &b in bytes {
        acc = (acc << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            name.push(ALPHABET[((acc >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        name.push(ALPHABET[((acc << (5 - bits)) & 31) as usize] as char);
    }
    name
}

/// The hex profile name used before 0.2 (for moving old profile folders).
pub fn old_profile_name(id: &str) -> Option<String> {
    profile_key(id).map(|k| k.iter().map(|b| format!("{b:02x}")).collect())
}

/// "Mute all" choices from the tray and Settings → the `muted_until` value.
pub fn mute_until(choice: &str, now: u64) -> Option<u64> {
    match choice {
        "off" => Some(0),
        "hour" => Some(now + 3600),
        "forever" => Some(u64::MAX),
        _ => None,
    }
}

pub fn is_muted(muted_until: u64, now: u64) -> bool {
    muted_until > now
}

/// What Rust needs to know about a theme (the rest lives in ui/tokens.css).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeSpec {
    /// Solid window colour (shown before the UI paints and behind webviews).
    pub background: [u8; 3],
    /// Unread dot on the tray and taskbar icons.
    pub alert: [u8; 3],
    /// Wants Windows' Acrylic backdrop behind a see-through window.
    pub glass: bool,
}

/// Theme ids, in picker order. Keep in sync with ui/tokens.css and app.js.
pub const THEMES: [&str; 6] = ["night-signal", "glass", "daylight", "graphite", "ember", "contrast"];

pub fn theme_spec(name: &str) -> Option<ThemeSpec> {
    let (background, alert, glass) = match name {
        "night-signal" => ([0x0B, 0x12, 0x24], [0xFF, 0x6B, 0x81], false),
        "glass" => ([0x1C, 0x25, 0x50], [0xFF, 0x6F, 0x9B], true),
        "daylight" => ([0xEE, 0xF2, 0xF9], [0xD9, 0x2D, 0x4B], false),
        "graphite" => ([0x12, 0x13, 0x16], [0xF8, 0x71, 0x71], false),
        "ember" => ([0x15, 0x0D, 0x0C], [0xFF, 0x6B, 0x5E], false),
        "contrast" => ([0x00, 0x00, 0x00], [0xFF, 0xD4, 0x00], false),
        _ => return None,
    };
    Some(ThemeSpec { background, alert, glass })
}

pub fn new_id() -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).expect("system random generator");
    bytes.iter().map(|b| ALPHABET[(b & 63) as usize] as char).collect()
}

/// A rectangle (logical pixels) the UI asks us to place a webview in.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn is_sane(&self) -> bool {
        let fin = [self.x, self.y, self.w, self.h].iter().all(|v| v.is_finite());
        fin && self.x >= 0.0
            && self.y >= 0.0
            && self.w >= 1.0
            && self.h >= 1.0
            && self.x + self.w <= 20_000.0
            && self.y + self.h <= 20_000.0
    }
}

/// Account display names: trimmed, no control characters, 1–40 chars.
pub fn clean_name(name: &str) -> Option<String> {
    let s: String = name.chars().filter(|c| !c.is_control()).collect();
    let s = s.trim();
    let n = s.chars().count();
    (1..=40).contains(&n).then(|| s.to_string())
}

pub const ACCOUNT_COLORS: [&str; 6] = ["sky", "violet", "mint", "amber", "rose", "teal"];

pub fn valid_color(c: &str) -> bool {
    ACCOUNT_COLORS.contains(&c)
}

/// Saved window rectangle must overlap a monitor by a usable amount,
/// else we centre on the primary one. Rects are (x, y, w, h) in physical px.
pub fn visible_on_any(win: (i32, i32, u32, u32), monitors: &[(i32, i32, u32, u32)]) -> bool {
    const MIN: i64 = 120;
    let (wx, wy, ww, wh) = (win.0 as i64, win.1 as i64, win.2 as i64, win.3 as i64);
    monitors.iter().any(|&(mx, my, mw, mh)| {
        let (mx, my, mw, mh) = (mx as i64, my as i64, mw as i64, mh as i64);
        let ix = (wx + ww).min(mx + mw) - wx.max(mx);
        let iy = (wy + wh).min(my + mh) - wy.max(my);
        // The title bar strip (top 40 px) must be reachable.
        let top_ok = wy >= my - 8 && wy < my + mh - 40;
        ix >= MIN && iy >= 40 && top_ok
    })
}

/// The permission kinds we care about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Perm {
    Notifications,
    Microphone,
    Camera,
    ClipboardRead,
    Other,
}

/// Navigation is locked to WhatsApp Web, and cross-origin frames cannot ask
/// for mic/camera unless WhatsApp delegates it, so the origin is implied.
/// Everything not listed is refused; WebView2's own prompt is never shown.
pub fn permission(kind: Perm, notifications_on: bool, media_on: bool) -> bool {
    match kind {
        Perm::Notifications => notifications_on,
        Perm::Microphone | Perm::Camera => media_on,
        // WhatsApp reads the clipboard to paste images.
        Perm::ClipboardRead => true,
        Perm::Other => false,
    }
}

/// Crash reload limit: at most `max` reloads within `window_secs`.
pub fn may_reload(history: &mut Vec<u64>, now: u64, max: usize, window_secs: u64) -> bool {
    history.retain(|&t| now.saturating_sub(t) < window_secs);
    if history.len() >= max {
        return false;
    }
    history.push(now);
    true
}

#[cfg(test)]
mod theme_tests {
    use super::*;

    #[test]
    fn every_theme_has_a_spec() {
        for t in THEMES {
            assert!(theme_spec(t).is_some(), "{t}");
        }
        assert!(theme_spec("nope").is_none());
        assert!(theme_spec("").is_none());
        assert_eq!(THEMES.iter().filter(|t| theme_spec(t).unwrap().glass).count(), 1);
    }

    #[test]
    fn themes_match_tokens_css() {
        let css = include_str!("../../ui/tokens.css");
        for t in THEMES.iter().skip(1) {
            assert!(css.contains(&format!(":root[data-theme=\"{t}\"], [data-theme-preview=\"{t}\"]")), "tokens.css misses theme {t}");
        }
        assert!(css.contains("[data-theme-preview=\"night-signal\"]"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muting() {
        let now = 1_000_000;
        assert!(!is_muted(0, now));
        assert!(is_muted(mute_until("hour", now).unwrap(), now + 3599));
        assert!(!is_muted(mute_until("hour", now).unwrap(), now + 3600));
        assert!(is_muted(mute_until("forever", now).unwrap(), u64::MAX - 1));
        assert_eq!(mute_until("off", now), Some(0));
        assert_eq!(mute_until("bogus", now), None);
    }

    #[test]
    fn profile_keys() {
        let k = profile_key("Ab3_-xyz0123").unwrap();
        assert_eq!(&k[..12], b"Ab3_-xyz0123");
        assert_eq!(&k[12..], &[0, 0, 0, 0]);
        assert!(profile_key("../../evil00").is_none());
        assert!(profile_key("short").is_none());
        assert_ne!(profile_name("abcdefghijkl"), profile_name("ABCDEFGHIJKL"));
        // RFC 4648 test vectors (lowercase, unpadded).
        assert_eq!(base32(b"f"), "my");
        assert_eq!(base32(b"foob"), "mzxw6yq");
        assert_eq!(base32(b"foobar"), "mzxw6ytboi");
        assert_eq!(profile_name("Ab3_-xyz0123").unwrap().len(), 20);
        assert_eq!(old_profile_name("AAAAAAAAAAAA").unwrap(), format!("{}{}", "41".repeat(12), "00".repeat(4)));
    }

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn navigation_rules() {
        assert_eq!(navigation(&u("https://web.whatsapp.com/")), Nav::Allow);
        assert_eq!(navigation(&u("https://web.whatsapp.com:443/x?y")), Nav::Allow);
        assert_eq!(navigation(&u("about:blank")), Nav::Allow);
        assert_eq!(navigation(&u("https://web.whatsapp.com:8443/")), Nav::External("https://web.whatsapp.com:8443/".into()));
        assert_eq!(navigation(&u("http://web.whatsapp.com/")), Nav::External("http://web.whatsapp.com/".into()));
        assert_eq!(navigation(&u("https://evil.com/")), Nav::External("https://evil.com/".into()));
        assert_eq!(navigation(&u("https://web.whatsapp.com.evil.com/")), Nav::External("https://web.whatsapp.com.evil.com/".into()));
        assert_eq!(navigation(&u("https://user:pw@web.whatsapp.com/")), Nav::Block);
        assert_eq!(navigation(&u("https://user@example.com/")), Nav::Block);
        assert_eq!(navigation(&u("file:///C:/Windows/")), Nav::Block);
        assert_eq!(navigation(&u("javascript:alert(1)")), Nav::Block);
        assert_eq!(navigation(&u("ms-settings:privacy")), Nav::Block);
        assert_eq!(navigation(&u("data:text/html,hi")), Nav::Block);
    }

    fn chat(phone: &str, text: &str) -> Option<ChatLink> {
        Some(ChatLink::Chat { phone: phone.into(), text: text.into() })
    }

    #[test]
    fn whatsapp_links() {
        // What api.whatsapp.com hands to a desktop app (seen 2026-12-03).
        assert_eq!(parse_link("whatsapp://send/?phone=15555550123&text=hello+there&type=phone_number&app_absent=0"), chat("15555550123", "hello there"));
        assert_eq!(parse_link("whatsapp://send?phone=27821234567"), chat("27821234567", ""));
        assert_eq!(parse_link("WhatsApp://SEND/?phone=%2B27%2082%20123%204567"), chat("27821234567", ""));
        assert_eq!(parse_link("whatsapp://send/?text=Look%20at%20this"), Some(ChatLink::Share { text: "Look at this".into() }));
        assert_eq!(parse_link("whatsapp://send/?phone=&text="), None);
        assert_eq!(parse_link("whatsapp://chat/?code=AbCdEfGhIjKlMnOpQrStUv&source=wa_chat_v2"), Some(ChatLink::Join { code: "AbCdEfGhIjKlMnOpQrStUv".into() }));
        assert_eq!(parse_link("whatsapp://chat/?code=../../x"), None);
        assert_eq!(parse_link("whatsapp://call?phone=123"), None);
        // Web links.
        assert_eq!(parse_link("https://wa.me/15555550123?text=I%27m%20interested"), chat("15555550123", "I'm interested"));
        assert_eq!(parse_link("https://wa.me/+27 82 123 4567"), chat("27821234567", ""));
        assert_eq!(parse_link("http://www.wa.me/0027821234567/"), chat("27821234567", ""));
        assert_eq!(parse_link("wa.me/27821234567"), chat("27821234567", ""));
        assert_eq!(parse_link("https://wa.me/?text=hi"), Some(ChatLink::Share { text: "hi".into() }));
        assert_eq!(parse_link("https://wa.me/message/ABCDEF123"), None);
        assert_eq!(parse_link("https://api.whatsapp.com/send?phone=15555550123&text=a%0Ab"), chat("15555550123", "a\nb"));
        assert_eq!(parse_link("https://web.whatsapp.com/send/?phone=15555550123"), chat("15555550123", ""));
        assert_eq!(parse_link("https://web.whatsapp.com/accept?code=AbCdEfGhIjKl"), Some(ChatLink::Join { code: "AbCdEfGhIjKl".into() }));
        assert_eq!(parse_link("https://chat.whatsapp.com/AbCdEfGhIjKlMnOpQrStUv"), Some(ChatLink::Join { code: "AbCdEfGhIjKlMnOpQrStUv".into() }));
        assert_eq!(parse_link("https://chat.whatsapp.com/invite/AbCdEfGhIjKl"), Some(ChatLink::Join { code: "AbCdEfGhIjKl".into() }));
        // Not ours, or not safe.
        assert_eq!(parse_link("https://wa.me.evil.com/15555550123"), None);
        assert_eq!(parse_link("https://user:pw@wa.me/15555550123"), None);
        assert_eq!(parse_link("https://evil.com/send?phone=15555550123"), None);
        assert_eq!(parse_link("https://wa.me/12345"), None);
        assert_eq!(parse_link("https://wa.me/0821234567"), None);
        assert_eq!(parse_link("https://wa.me/1555555012x"), None);
        assert_eq!(parse_link("C:\\Users\\me\\AppData\\Local\\WACH\\wach.exe"), None);
        assert_eq!(parse_link("--hidden"), None);
        assert_eq!(parse_link(""), None);
    }

    #[test]
    fn link_text_is_cleaned_and_capped() {
        assert_eq!(parse_link("whatsapp://send?phone=15555550123&text=%00hi%07%0A"), chat("15555550123", "hi"));
        let long = "x".repeat(MAX_LINK_TEXT + 50);
        let Some(ChatLink::Chat { text, .. }) = parse_link(&format!("https://wa.me/15555550123?text={long}")) else { panic!() };
        assert_eq!(text.chars().count(), MAX_LINK_TEXT);
        let mut l = chat("15555550123", "a").unwrap();
        l.set_text("  new\u{0}  ");
        assert_eq!(l, chat("15555550123", "new").unwrap());
        let mut s = ChatLink::Share { text: "keep".into() };
        s.set_text("");
        assert_eq!(s, ChatLink::Share { text: "keep".into() });
    }

    #[test]
    fn links_become_whatsapp_web_pages() {
        assert_eq!(chat("15555550123", "hello there & more").unwrap().web_url().as_str(), "https://web.whatsapp.com/send/?phone=15555550123&text=hello+there+%26+more");
        assert_eq!(chat("15555550123", "").unwrap().web_url().as_str(), "https://web.whatsapp.com/send/?phone=15555550123");
        assert_eq!(ChatLink::Share { text: "hi".into() }.web_url().as_str(), "https://web.whatsapp.com/send/?text=hi");
        assert_eq!(ChatLink::Join { code: "AbCdEfGhIjKl".into() }.web_url().as_str(), "https://web.whatsapp.com/accept?code=AbCdEfGhIjKl");
        // The page we open is allowed by the account's navigation lock, and
        // parses back to the same link (the chooser hands it back this way).
        for l in [chat("15555550123", "a b").unwrap(), ChatLink::Share { text: "x".into() }, ChatLink::Join { code: "AbCdEfGhIjKl".into() }] {
            assert_eq!(navigation(&l.web_url()), Nav::Allow);
            assert_eq!(parse_link(l.web_url().as_str()), Some(l));
        }
        // A wa.me link clicked inside WhatsApp stays in the account.
        assert_eq!(navigation(&u("https://wa.me/15555550123")), Nav::Chat(chat("15555550123", "").unwrap()));
    }

    #[test]
    fn typed_numbers() {
        let ok = |input: &str, cc: &str| match chat_from_input(input, cc) {
            Ok(ChatLink::Chat { phone, .. }) => phone,
            other => panic!("{input}: {other:?}"),
        };
        assert_eq!(ok("082 123 4567", "+27"), "27821234567");
        assert_eq!(ok("(082) 123-4567", "27"), "27821234567");
        assert_eq!(ok("0821234567", "27"), "27821234567");
        assert_eq!(ok("27821234567", "27"), "27821234567");
        assert_eq!(ok("+44 20 7946 0958", "27"), "442079460958");
        assert_eq!(ok("0044 20 7946 0958", "27"), "442079460958");
        assert_eq!(ok("+27 (0)82 123 4567", ""), "27821234567");
        assert_eq!(ok("\u{202a}+27 82 123 4567\u{202c}", ""), "27821234567");
        assert_eq!(ok("15555550123", ""), "15555550123");
        assert_eq!(ok("tel:+27-82-123-4567", ""), "27821234567");
        assert_eq!(percent_decode("%2B27%2082%zz%2"), "+27 82%zz%2");
        assert_eq!(chat_from_input("https://wa.me/15555550123?text=Hi", "27"), Ok(chat("15555550123", "Hi").unwrap()));
        assert!(chat_from_input("", "27").is_err());
        assert!(chat_from_input("082 123 4567", "").is_err());
        assert!(chat_from_input("082 123 4567", "+0").is_err());
        assert!(chat_from_input("call me", "27").is_err());
        assert!(chat_from_input("+27 82 123 4567 ext 5", "27").is_err());
        assert!(chat_from_input("27+821234567", "27").is_err());
        assert!(chat_from_input("+123", "27").is_err());
        assert!(chat_from_input("+1234567890123456", "27").is_err());
        assert_eq!(show_number("27821234567"), "+27 821234567");
        assert_eq!(show_number("15555550123"), "+1 5555550123");
        assert_eq!(show_number("442079460958"), "+44 2079460958");
        assert_eq!(show_number("3726123456"), "+372 6123456");
        assert_eq!(show_number("4212345678"), "+421 2345678");
        // 42 alone isn't a country code (420 and 421 are).
        assert_eq!(show_number("4291234567"), "+4291234567");
    }

    #[test]
    fn numbers_get_a_country_and_a_length_check() {
        let c = |input: &str| check_input(input, "27");
        let iso = |input: &str| c(input).country.map(|k| k.iso);
        // The flag shows as soon as the calling code is there.
        assert_eq!(iso("27"), Some("ZA"));
        assert_eq!(iso("0"), Some("ZA"));
        assert_eq!(iso("2"), None);
        assert_eq!(iso("44"), Some("GB"));
        // Countries sharing a calling code: the number's start picks.
        assert_eq!(iso("18765551234"), Some("JM"));
        assert_eq!(iso("14165551234"), Some("CA"));
        assert_eq!(iso("12125551234"), Some("US"));
        assert_eq!(iso("441481123456"), Some("GG"));
        assert_eq!(iso("447400123456"), Some("GB"));
        assert_eq!(iso("77012345678"), Some("KZ"));
        assert_eq!(iso("79123456789"), Some("RU"));
        // South Africa: 9 digits after +27 (or after the 0).
        let good = c("0821234567");
        assert_eq!((good.result.is_ok(), good.warning, good.short), (true, None, false));
        assert!(c("27821234567").result.is_ok());
        let eight = c("082123456");
        assert!(eight.result.is_ok(), "{eight:?}"); // libphonenumber allows short 8x numbers
        assert!(eight.warning.as_deref().is_some_and(|w| w.contains("usually have 9 digits") && w.contains("This one has 8.")), "{eight:?}");
        assert!(eight.short);
        let long = c("08212345678");
        assert_eq!(long.result, Err("Too long: numbers with +27 have 9 digits after the country code (or after the first 0). This one has 10.".into()));
        assert!(!long.short);
        let typing = c("2782");
        assert!(typing.result.is_err() && typing.short, "{typing:?}");
        // A number without 0 or +: its first digits are the country code.
        assert_eq!(iso("821234567"), Some("KR"));
        assert_eq!(iso("2125551234"), Some("MA"));
        assert!(c("2125551234").result.is_err());
        // Other countries have their own lengths.
        assert!(c("447400123456").result.is_ok());
        assert!(c("4474001234567").result.is_err());
        assert!(c("4915112345678").result.is_ok() && c("491511234567").result.is_ok());
        // Unknown country code: allowed, with a warning.
        let odd = c("4291234567");
        assert!(odd.result.is_ok() && odd.country.is_none() && odd.warning.is_some());
        // Invites and shares have no number to check.
        assert_eq!(c("https://chat.whatsapp.com/AbCdEfGhIjKl").country, None);
        assert_eq!(or_list(&[9]), "9");
        assert_eq!(or_list(&[10, 11]), "10 or 11");
        assert_eq!(or_list(&[8, 10, 11]), "8, 10 or 11");
    }

    #[test]
    fn pasted_numbers_are_cleaned() {
        assert_eq!(clean_number("+27 82 123 4567"), "27821234567");
        assert_eq!(clean_number("082-123-4567"), "0821234567");
        assert_eq!(clean_number("+27 (0)82 123 4567"), "27821234567");
        assert_eq!(clean_number("(082) 123.4567 "), "0821234567");
        assert_eq!(clean_number("https://wa.me/27821234567?text=Call%20me%20at%205"), "27821234567");
        assert_eq!(clean_number("tel:+1-212-555-1234"), "12125551234");
        assert_eq!(clean_number(&"9".repeat(40)).len(), 20);
        assert_eq!(clean_number("call me"), "");
    }

    #[test]
    fn number_plans_are_sound() {
        assert!(PLANS.len() > 240);
        let mut isos: Vec<&str> = PLANS.iter().map(|p| p.iso).collect();
        isos.sort_unstable();
        isos.dedup();
        assert_eq!(isos.len(), PLANS.len(), "a country is listed twice");
        for p in PLANS {
            assert!(p.iso.len() == 2 && p.iso.bytes().all(|b| b.is_ascii_uppercase()), "{}", p.iso);
            assert!(country_code_digits(p.code).is_some(), "{}", p.iso);
            assert!(!p.lengths.is_empty() && p.lengths.windows(2).all(|w| w[0] < w[1]), "{}", p.iso);
            assert!(p.usual.iter().all(|u| p.lengths.contains(u)), "{}", p.iso);
            assert!(p.starts.iter().all(|s| s.bytes().all(|b| b.is_ascii_digit())), "{}", p.iso);
        }
        // Each calling code has exactly one main country.
        for p in PLANS {
            assert_eq!(PLANS.iter().filter(|q| q.code == p.code && q.main).count(), 1, "+{}", p.code);
        }
        // No code starts with another one (plan_of relies on it).
        for a in PLANS {
            for b in PLANS {
                assert!(a.code == b.code || !b.code.starts_with(a.code), "{} is the start of {}", a.code, b.code);
            }
        }
    }

    #[test]
    fn release_notes_become_short_lines() {
        assert_eq!(release_notes("- New: Links open in WACH.\r\n- Fixed: Chats from links open.\n\n"), ["New: Links open in WACH.", "Fixed: Chats from links open."]);
        assert_eq!(release_notes("## 2026-12-03 18:00\n* One\n• Two\nloose text\n-not a bullet"), ["One", "Two"]);
        // Older releases: one paragraph, kept as one line.
        assert_eq!(release_notes("WhatsApp links now open in WACH."), ["WhatsApp links now open in WACH."]);
        assert!(release_notes("").is_empty());
        assert_eq!(release_notes(&"- x\n".repeat(30)).len(), 12);
        assert_eq!(release_notes(&format!("- {}\u{7}", "y".repeat(300)))[0].len(), 140);
    }

    #[test]
    fn links_from_outside_keep_the_number_as_it_came() {
        let inc = |s: &str| incoming_link(s).expect(s);
        // A good link: checked link plus the number as the link had it.
        let i = inc("whatsapp://send/?phone=27821234567&text=hi&type=phone_number&app_absent=0");
        assert_eq!((i.link, i.number.as_str(), i.text.as_str()), (chat("27821234567", "hi"), "27821234567", "hi"));
        assert_eq!(inc("https://wa.me/+27%2082%20123%204567").number, "+27 82 123 4567");
        // A web designer's mistake: a local number, or letters. Kept so the
        // person sees it and can fix it, instead of the link doing nothing.
        let i = inc("https://wa.me/0821234567?text=Hello");
        assert_eq!((i.link, i.number.as_str(), i.text.as_str()), (None, "0821234567", "Hello"));
        let i = inc("whatsapp://send?phone=082-CALL-NOW%00");
        assert_eq!((i.link, i.number.as_str()), (None, "082-CALL-NOW"));
        assert_eq!(inc(&format!("whatsapp://send?phone={}", "9".repeat(80))).number.len(), 40);
        // Invites and shares carry no number.
        let i = inc("https://chat.whatsapp.com/AbCdEfGhIjKl");
        assert_eq!((i.link, i.number.as_str()), (Some(ChatLink::Join { code: "AbCdEfGhIjKl".into() }), ""));
        let i = inc("https://wa.me/?text=Look");
        assert_eq!((i.link, i.text.as_str()), (Some(ChatLink::Share { text: "Look".into() }), "Look"));
        // Still nothing for what isn't a WhatsApp link, or a broken invite.
        for s in ["--hidden", "https://evil.com/send?phone=27821234567", "https://chat.whatsapp.com/x", "whatsapp://send?phone=&text=", "https://wa.me/message/ABC123"] {
            assert_eq!(incoming_link(s), None, "{s}");
        }
    }

    #[test]
    fn country_codes() {
        assert_eq!(calling_code("ZA"), Some("27"));
        assert_eq!(calling_code("za"), Some("27"));
        assert_eq!(calling_code("US"), Some("1"));
        assert_eq!(calling_code("GB"), Some("44"));
        assert_eq!(calling_code("IN"), Some("91"));
        assert_eq!(calling_code("XX"), None);
        assert_eq!(calling_code("Z"), None);
        assert_eq!(calling_code("ZAF"), None);
        assert_eq!(country_code_digits(" +27 "), Some("27".into()));
        assert_eq!(country_code_digits("+1234"), None);
        assert_eq!(country_code_digits(""), None);
    }

    fn page(desc: &str, title: &str, image: &str) -> String {
        let img = if image.is_empty() { String::new() } else { format!(r#"<meta property="og:image" content="{image}" />"#) };
        format!(
            r#"<html><head><meta charset="utf-8" /><meta name="description" content="{desc}" /><meta property="og:title" content="{title}" />{img}<meta property="og:site_name" content="WhatsApp.com" /></head><body>…</body></html>"#
        )
    }

    #[test]
    fn business_page_reading() {
        let pic = "https://pps.whatsapp.net/v/t61/123_n.jpg?ccb=11-4&oe=6B15CD81";
        // A plain business account: name, picture, not official.
        let b = parse_business_page(&page("Business Account", "Controll", pic)).expect("business");
        assert_eq!((b.name.as_str(), b.official), ("Controll", false));
        assert_eq!(b.picture_url.as_deref(), Some(pic));
        // Official (verified) business.
        let b = parse_business_page(&page("Official Business Account", "Contact NDoH", pic)).expect("official");
        assert!(b.official && b.name == "Contact NDoH");
        // A name with an entity in it is decoded.
        let b = parse_business_page(&page("Business Account", "Ben &amp; Jerry&#39;s", pic)).unwrap();
        assert_eq!(b.name, "Ben & Jerry's");
        // Personal / not-on-WhatsApp: the generic description, so nothing.
        assert_eq!(parse_business_page(&page("WhatsApp: More than 2 billion people use WhatsApp", "Share on WhatsApp", "")), None);
        // Business label but no real name: nothing.
        assert_eq!(parse_business_page(&page("Business Account", "Share on WhatsApp", pic)), None);
        // A picture that isn't WhatsApp's host is dropped, name still shown.
        let b = parse_business_page(&page("Business Account", "Elsewhere", "https://evil.example.com/x.jpg")).unwrap();
        assert_eq!(b.picture_url, None);
        // A static.whatsapp.net placeholder (the personal page's og:image) isn't a profile picture.
        assert!(!is_wa_picture("https://static.whatsapp.net/rsrc.php/v4/yO/r/x.png"));
        assert!(is_wa_picture(pic));
        assert!(!is_wa_picture("http://pps.whatsapp.net/x.jpg")); // not https
    }

    #[test]
    fn base64_matches_rfc4648() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foob"), "Zm9vYg==");
        assert_eq!(base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
        assert_eq!(html_unescape("a &amp; b &lt;c&gt; &quot;d&quot; &#64; &#x2F; &nope; end"), "a & b <c> \"d\" @ / &nope; end");
    }

    #[test]
    fn unread_parsing() {
        assert_eq!(unread_from_title("WhatsApp"), 0);
        assert_eq!(unread_from_title("(3) WhatsApp"), 3);
        assert_eq!(unread_from_title("(120) WhatsApp"), 120);
        assert_eq!(unread_from_title("(999999) WhatsApp"), 100_000);
        assert_eq!(unread_from_title("(1234567) WhatsApp"), 0);
        assert_eq!(unread_from_title("(abc) WhatsApp"), 0);
        assert_eq!(unread_from_title("() WhatsApp"), 0);
        assert_eq!(unread_from_title("(-1) WhatsApp"), 0);
        assert_eq!(unread_from_title("WhatsApp (3)"), 0);
    }

    #[test]
    fn ids() {
        let id = new_id();
        assert!(valid_id(&id), "{id}");
        assert_ne!(new_id(), new_id());
        assert!(!valid_id("short"));
        assert!(!valid_id("../../etc/pw"));
        assert!(!valid_id("abcdefghij.."));
        assert!(!valid_id("abcdefghijk\\"));
        assert!(valid_id("Ab3_-xYz0123"));
    }

    #[test]
    fn rects() {
        assert!(Rect { x: 80.0, y: 92.0, w: 600.0, h: 700.0 }.is_sane());
        assert!(!Rect { x: -1.0, y: 0.0, w: 10.0, h: 10.0 }.is_sane());
        assert!(!Rect { x: 0.0, y: 0.0, w: 0.0, h: 10.0 }.is_sane());
        assert!(!Rect { x: f64::NAN, y: 0.0, w: 10.0, h: 10.0 }.is_sane());
        assert!(!Rect { x: 0.0, y: 0.0, w: 30_000.0, h: 10.0 }.is_sane());
    }

    #[test]
    fn names_and_colors() {
        assert_eq!(clean_name("  Work  ").as_deref(), Some("Work"));
        assert_eq!(clean_name("Wo\u{0}rk\n").as_deref(), Some("Work"));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(&"x".repeat(41)), None);
        assert!(valid_color("sky"));
        assert!(!valid_color("#ff0000"));
    }

    #[test]
    fn monitor_visibility() {
        let mons = [(0, 0, 1920, 1080), (1920, 0, 2560, 1440)];
        assert!(visible_on_any((100, 100, 1100, 760), &mons));
        assert!(visible_on_any((2000, 50, 1100, 760), &mons));
        assert!(!visible_on_any((5000, 100, 1100, 760), &mons));
        assert!(!visible_on_any((100, -700, 1100, 760), &mons));
        assert!(!visible_on_any((-1050, 100, 1100, 760), &mons));
        assert!(!visible_on_any((100, 100, 1100, 760), &[]));
    }

    #[test]
    fn permissions() {
        assert!(permission(Perm::Notifications, true, false));
        assert!(!permission(Perm::Notifications, false, true));
        assert!(permission(Perm::Microphone, false, true));
        assert!(!permission(Perm::Camera, true, false));
        assert!(!permission(Perm::Other, true, true));
    }

    #[test]
    fn reload_limit() {
        let mut h = Vec::new();
        assert!(may_reload(&mut h, 100, 3, 60));
        assert!(may_reload(&mut h, 101, 3, 60));
        assert!(may_reload(&mut h, 102, 3, 60));
        assert!(!may_reload(&mut h, 103, 3, 60));
        assert!(may_reload(&mut h, 170, 3, 60));
    }
}
