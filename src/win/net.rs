//! Eine einzige Anfrage: die neueste Ausgabe auf GitHub, und das Laden des Aktualisierungspakets.
use crate::app::{REPOSITORY, VERSION};
use std::ffi::c_void;
use std::io::Write;
use windows::Win32::Networking::WinHttp::*;
use windows::core::{PCWSTR, w};

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}
fn open(h: *mut c_void) -> Option<Handle> {
    (!h.is_null()).then_some(Handle(h))
}
fn headers(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
fn get(host: PCWSTR, path: PCWSTR) -> Option<String> {
    unsafe {
        let session = open(WinHttpOpen(w!("LiquidFolder"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(session.0, 8000, 8000, 8000, 8000).ok()?;
        let connection = open(WinHttpConnect(session.0, host, INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = open(WinHttpOpenRequest(connection.0, w!("GET"), path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        let h = headers("User-Agent: LiquidFolder\r\nAccept: application/vnd.github+json\r\n");
        WinHttpSendRequest(request.0, Some(&h), None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some((&raw mut status).cast()), &mut size, std::ptr::null_mut()).ok()?;
        if !(200..300).contains(&status) {
            return None;
        }
        let mut body = vec![];
        let mut block = [0u8; 8192];
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, block.as_mut_ptr().cast(), block.len() as u32, &mut read).ok()?;
            if read == 0 || body.len() > 4 << 20 {
                break;
            }
            body.extend_from_slice(&block[..read as usize]);
        }
        String::from_utf8(body).ok()
    }
}
/// Lädt eine Datei per HTTPS (mit Umleitungen) auf die Platte, höchstens `limit` Bytes.
pub fn download(url: &str, dest: &str, limit: usize) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let Some((host, tail)) = rest.split_once('/') else { return false };
    if host.is_empty() {
        return false;
    }
    let (host_w, path_w) = (crate::core::text::wide(host), crate::core::text::wide(&format!("/{tail}")));
    let part = format!("{dest}.part");
    let ok = (|| -> Option<()> {
        unsafe {
            let session = open(WinHttpOpen(w!("LiquidFolder"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
            let _ = WinHttpSetTimeouts(session.0, 8000, 8000, 15000, 30000);
            let connection = open(WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
            let request = open(WinHttpOpenRequest(connection.0, w!("GET"), PCWSTR(path_w.as_ptr()), None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
            let _ = WinHttpSetOption(Some(request.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS.to_le_bytes()));
            let h = headers("User-Agent: LiquidFolder\r\n");
            WinHttpSendRequest(request.0, Some(&h), None, 0, 0, 0).ok()?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
            let (mut status, mut size) = (0u32, 4u32);
            WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some((&raw mut status).cast()), &mut size, std::ptr::null_mut()).ok()?;
            if status != 200 {
                return None;
            }
            let mut file = std::fs::File::create(&part).ok()?;
            let mut total = 0usize;
            let mut block = [0u8; 16384];
            loop {
                let mut read = 0;
                WinHttpReadData(request.0, block.as_mut_ptr().cast(), block.len() as u32, &mut read).ok()?;
                if read == 0 {
                    break;
                }
                total += read as usize;
                if total > limit {
                    return None;
                }
                file.write_all(&block[..read as usize]).ok()?;
            }
            file.flush().ok()?;
            Some(())
        }
    })().is_some();
    ok && std::fs::rename(&part, dest).is_ok()
}
/// Zahlen einer Version wie „26.12.05.3“; fehlende Stellen zählen als −1.
pub type Version = [i64; 4];
pub fn version(text: &str) -> Option<Version> {
    let parts: Vec<&str> = text.split('.').collect();
    if !(2..=4).contains(&parts.len()) {
        return None;
    }
    let mut v = [-1; 4];
    for (i, p) in parts.iter().enumerate() {
        v[i] = p.trim().parse::<u31>().ok()?.0;
    }
    Some(v)
}
#[allow(non_camel_case_types)]
struct u31(i64);
impl std::str::FromStr for u31 {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        let ok = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        s.parse::<i64>().ok().filter(|n| ok && *n <= i32::MAX as i64).map(u31).ok_or(())
    }
}
/// Ausgaben heißen nach dem Datum (26.12.01); die Nullen kommen zurück. Alte Nummern bleiben.
pub fn date_version(v: Version) -> String {
    if v[0] < 20 || v[2] < 0 {
        return v.iter().take_while(|n| **n >= 0).map(|n| n.to_string()).collect::<Vec<_>>().join(".");
    }
    format!("{}.{:02}.{:02}{}", v[0], v[1], v[2], if v[3] > 0 { format!(".{}", v[3]) } else { String::new() })
}
/// Neueste Ausgabe: Version, Seite und Tag; nur Seiten dieses Repositorys.
pub struct Release {
    pub version: Version,
    pub page: String,
    pub tag: String,
}
pub fn parse_release_full(text: &str) -> Option<Release> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let tag = json.get("tag_name")?.as_str()?.to_string();
    let latest = version(tag.trim_start_matches(['v', 'V']).split('-').next()?)?;
    let page = json.get("html_url")?.as_str()?;
    page.starts_with(&format!("{REPOSITORY}/")).then(|| Release { version: latest, page: page.to_string(), tag })
}
/// Version und Seite der neuesten Ausgabe; nur Seiten dieses Repositorys.
pub fn parse_release(text: &str) -> Option<(Version, String)> {
    parse_release_full(text).map(|r| (r.version, r.page))
}
pub fn latest_full() -> Option<Release> {
    parse_release_full(&get(w!("api.github.com"), w!("/repos/Nico0624/LiquidFolder/releases/latest"))?)
}
pub fn latest() -> Option<(Version, String)> {
    latest_full().map(|r| (r.version, r.page))
}
pub fn newer(latest: Version) -> bool {
    version(VERSION).is_some_and(|mine| latest > mine)
}
