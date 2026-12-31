/// Text in der eingestellten Sprache mit eingesetzten Werten.
#[macro_export]
macro_rules! tr {
    ($de:literal, $en:literal $(, $arg:expr)* $(,)?) => {{
        if $crate::core::loc::chinese() {
            match $crate::core::loc::tr_fmt($en) {
                Some(zh) => $crate::core::loc::format_zh(zh, &[$( &$arg as &dyn std::fmt::Display ),*]),
                None => format!($en $(, $arg)*),
            }
        } else if $crate::core::loc::english() {
            format!($en $(, $arg)*)
        } else {
            format!($de $(, $arg)*)
        }
    }};
}
pub mod core;
pub mod infra;
pub mod win;
pub mod app;
pub mod diagnostics;
pub mod duplicates;
pub mod start;
pub mod ui;
pub mod smoke;
