//! Native Windows-Dateikontextmenü für Einträge im offenen Ordner.
//! Nutzt IShellItem::BindToHandler(BHID_SFUIObject) → IContextMenu(3),
//! damit alle Shell-Verben (Öffnen, Pfad kopieren, Administrator,属性 …) echt funktionieren.
use super::run;
use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    BHID_SFUIObject, CMF_CANRENAME, CMF_EXPLORE, CMF_EXTENDEDVERBS, CMF_ITEMMENU, CMIC_MASK_PTINVOKE,
    CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX, GCS_VERBA, IContextMenu,
    IContextMenu3, IShellItem, SHCreateItemFromParsingName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, PostMessageW, SW_SHOWNORMAL, TPM_LEFTALIGN, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR,
    WM_MENUSELECT, WM_NULL,
};
use windows::core::{HSTRING, Interface, PSTR, PCSTR, PCWSTR};

/// CMIC_MASK_UNICODE (nicht in windows-rs 0.62 benannt)
const CMIC_MASK_UNICODE: u32 = 0x0000_4000;

thread_local! {
    /// Während die native Menüschleife läuft, bekommt das Shell-Menü die
    /// Menü-Nachrichten (Untermenüs, eigene Zeichnung, Tastatur) zugestellt.
    static ACTIVE: RefCell<Option<IContextMenu3>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug)]
pub struct Choice {
    /// Kanonisches Shell-Verb, z. B. "open", "delete", "rename".
    pub verb: String,
    pub cmd: u32,
    /// Ob die Shell den Befehl ausgeführt hat.
    pub invoked: bool,
}

pub fn handle(_h: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    if !matches!(message, WM_MENUCHAR | WM_MENUSELECT | WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM) {
        return None;
    }
    ACTIVE.with(|a| {
        let cm = a.borrow();
        let cm = cm.as_ref()?;
        let mut result = LRESULT(0);
        unsafe {
            let _ = cm.HandleMenuMsg2(message, wp, lp, Some(&mut result));
        }
        Some(result)
    })
}

/// Führt das Shell-Verb „runas“ („Als Administrator ausführen“) für `path` aus – genau wie das echte Kontextmenü.
/// Gibt `true` zurück, wenn die Shell den Befehl angenommen hat.
pub fn runas(path: &str) -> bool {
    unsafe {
        let Ok(item): Result<IShellItem, _> = SHCreateItemFromParsingName(&HSTRING::from(path), None) else { return false };
        let Ok(cm) = item.BindToHandler::<_, IContextMenu>(None, &BHID_SFUIObject) else { return false };
        let Ok(menu) = CreatePopupMenu() else { return false };
        if cm.QueryContextMenu(menu, 0, 1, 0x7FFF, CMF_EXPLORE | CMF_ITEMMENU | CMF_EXTENDEDVERBS).is_err() {
            let _ = DestroyMenu(menu);
            return false;
        }
        let mut found = None;
        let mut buf = [0u8; 128];
        for i in 0..0x7FFEu32 {
            buf.fill(0);
            if cm.GetCommandString(i as usize, GCS_VERBA, None, PSTR(buf.as_mut_ptr()), buf.len() as u32).is_ok() {
                let len = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
                if &buf[..len] == b"runas" {
                    found = Some(i);
                    break;
                }
            }
        }
        let _ = DestroyMenu(menu);
        let Some(offset) = found else { return false };
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: CMIC_MASK_UNICODE,
            lpVerb: PCSTR(offset as *const u8),
            lpVerbW: PCWSTR(offset as *const u16),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        cm.InvokeCommand(&info as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO).is_ok()
    }
}

/// Zeigt das echte Shell-Kontextmenü für `path` bei den Bildschirmkoordinaten `(x, y)`.
/// Gibt das gewählte Verb zurück, damit der Aufrufer danach aktualisieren kann.
pub fn show(hwnd: HWND, path: &str, x: i32, y: i32) -> Option<Choice> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let cm3 = item.BindToHandler::<_, IContextMenu3>(None, &BHID_SFUIObject).ok();
        let cm: IContextMenu = match &cm3 {
            Some(cm3) => cm3.cast().ok()?,
            None => item.BindToHandler::<_, IContextMenu>(None, &BHID_SFUIObject).ok()?,
        };
        let menu = CreatePopupMenu().ok()?;
        let flags = CMF_EXPLORE | CMF_ITEMMENU | CMF_EXTENDEDVERBS | CMF_CANRENAME;
        // 1 ist die erste Befehls-ID; die Shell vergibt 1..=0x7FFF.
        if cm.QueryContextMenu(menu, 0, 1, 0x7FFF, flags).is_err() {
            let _ = DestroyMenu(menu);
            return None;
        }
        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
        ACTIVE.with(|a| *a.borrow_mut() = cm3.clone());
        // run::native hält die eigene Nachrichtenpumpe während der modalen Menüschleife am Laufen.
        let cmd = run::native(|| {
            TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_LEFTALIGN | TPM_RIGHTBUTTON).0, x, y, hwnd, None)
        }).0 as u32;
        ACTIVE.with(|a| *a.borrow_mut() = None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        if cmd <= 0 {
            let _ = DestroyMenu(menu);
            return None;
        }
        let offset = cmd - 1;
        let mut buf = [0u8; 128];
        let _ = cm.GetCommandString(offset as usize, GCS_VERBA, None, PSTR(buf.as_mut_ptr()), buf.len() as u32);
        let len = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
        let verb = String::from_utf8_lossy(&buf[..len]).into_owned();
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE,
            hwnd,
            lpVerb: PCSTR(offset as *const u8),
            lpVerbW: PCWSTR(offset as *const u16),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: POINT { x, y },
            ..Default::default()
        };
        let invoked = cm.InvokeCommand(&info as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO).is_ok();
        let _ = DestroyMenu(menu);
        Some(Choice { verb, cmd, invoked })
    }
}
