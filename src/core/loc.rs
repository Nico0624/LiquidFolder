//! Deutsch, Englisch oder Simplified Chinese; die Fassungen stehen dort, wo sie gebraucht werden.
//! 中文翻译表在 core/zh.rs，未收录的条目回退英文。
use std::sync::atomic::{AtomicU8, Ordering};
use windows::Win32::Globalization::GetUserDefaultUILanguage;

// 0 = Deutsch, 1 = English, 2 = 简体中文
static LANG: AtomicU8 = AtomicU8::new(0);

pub fn english() -> bool {
    LANG.load(Ordering::Relaxed) == 1
}
pub fn chinese() -> bool {
    LANG.load(Ordering::Relaxed) == 2
}
pub fn t(german: &str, english_text: &str) -> String {
    match LANG.load(Ordering::Relaxed) {
        1 => english_text.to_string(),
        2 => super::zh::lookup(english_text).unwrap_or(english_text).to_string(),
        _ => german.to_string(),
    }
}
pub fn tr_fmt(english_text: &str) -> Option<&'static str> {
    super::zh::lookup_fmt(english_text)
}
/// Ersetzt {} nacheinander durch die übergebenen Werte (für die chinesischen Vorlagen).
pub fn format_zh(template: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut it = args.iter();
    let mut rest = template;
    while let Some(pos) = rest.find("{}") {
        out.push_str(&rest[..pos]);
        if let Some(a) = it.next() {
            out.push_str(&a.to_string());
        }
        rest = &rest[pos + 2..];
    }
    out.push_str(rest);
    out
}
pub fn use_language(language: Option<&str>) {
    let lang = match language {
        Some("en") => 1,
        Some("de") => 0,
        Some("zh") => 2,
        _ => {
            let id = unsafe { GetUserDefaultUILanguage() & 0x3FF };
            if id == 0x04 { 2 } else if id != 0x07 { 1 } else { 0 }
        }
    };
    LANG.store(lang, Ordering::Relaxed);
}
