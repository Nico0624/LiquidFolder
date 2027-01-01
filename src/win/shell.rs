//! Shell: Verknüpfungen lesen und anlegen, Symbole, Namen, Starten, installierte Apps, Dateidialoge.
use super::gfx::{Icon, Pixels};
use super::run;
use crate::core::loc::t;
use crate::core::targets;
use crate::core::text::{combine, directory, ends_ic, extension, from_wide, fully_qualified, starts_ic, stem, upper, wide};
use crate::core::{AppEntry, Fault, Kind, Res};
use crate::infra::{files, log};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, SIZE};
use windows::Win32::Graphics::Gdi::{BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW, HBITMAP};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_NORMAL, GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{GetProcessId, WaitForSingleObject};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, BringWindowToTop, DestroyIcon, EnumWindows, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, HWND_NOTOPMOST, HWND_TOPMOST, IsWindowVisible, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, SetForegroundWindow, SetWindowPos, ShowWindow};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, w};

/// Felder einer .lnk-Datei, gelesen ohne sie aufzulösen
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    pub target: String,
    pub arguments: String,
    pub folder: String,
    pub description: String,
}
pub fn read_link(path: &str) -> Res<Link> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?.Load(&HSTRING::from(path), STGM_READ)?;
        let mut b = vec![0u16; 32768];
        let mut text = |get: &dyn Fn(&mut [u16]) -> windows::core::Result<()>| {
            b[0] = 0;
            get(&mut b).map(|()| from_wide(&b)).unwrap_or_default()
        };
        let mut out = Link { target: text(&|b| link.GetPath(b, std::ptr::null_mut(), 0)), arguments: text(&|b| link.GetArguments(b)), folder: text(&|b| link.GetWorkingDirectory(b)), description: text(&|b| link.GetDescription(b)) };
        // GetPath kürzt auf 260 Zeichen; längere Ziele stehen in der Kennungsliste.
        if (out.target.is_empty() || out.target.encode_utf16().count() >= 259)
            && let Ok(id) = link.GetIDList()
        {
            if let Ok(name) = SHGetNameFromIDList(id, SIGDN_FILESYSPATH) {
                out.target = name.to_string().unwrap_or_default();
                CoTaskMemFree(Some(name.0.cast()));
            }
            CoTaskMemFree(Some(id.cast()));
        }
        Ok(out)
    }
}
/// Verknüpfung mit eigenen Argumenten, für Prüfläufe
pub fn create_link_with(target: &str, arguments: &str, destination: &str) -> Res<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target))?;
        link.SetArguments(&HSTRING::from(arguments))?;
        link.SetWorkingDirectory(&HSTRING::from(directory(target).unwrap_or("")))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(destination), true)?;
    }
    Ok(())
}
pub fn create_link(target: &str, destination: &str) -> Res<()> {
    if !targets::exists(target) {
        return Err(Fault::new(Kind::NotFound, t("Das Ziel fehlt; es wurde nichts herausgezogen.", "The target is missing; nothing was dragged out.")));
    }
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        if targets::is_store(target) {
            link.SetPath(&HSTRING::from(combine(&super::sys::folder(&FOLDERID_Windows), "explorer.exe")))?;
            link.SetArguments(&HSTRING::from(format!("\"{target}\"")))?;
        } else {
            link.SetPath(&HSTRING::from(target))?;
            link.SetWorkingDirectory(&HSTRING::from(if files::is_dir(target) { target } else { directory(target).unwrap_or("") }))?;
        }
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(destination), true)?;
    }
    Ok(())
}
/// Anker-Verknüpfung auf dem Desktop: zeigt auf dieses Programm, trägt aber ein unsichtbares Symbol,
/// damit Windows sie beim automatischen Anordnen mitnimmt, ohne dass ein zweites Icon sichtbar wird.
pub fn create_anchor(program: &str, destination: &str, icon: &str) -> Res<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(program))?;
        link.SetWorkingDirectory(&HSTRING::from(directory(program).unwrap_or("")))?;
        link.SetIconLocation(&HSTRING::from(icon), 0)?;
        let _ = link.SetDescription(&HSTRING::from("DesktopBubbles anchor"));
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(destination), true)?;
    }
    Ok(())
}
/// Adresse einer .url-Datei
pub fn read_url(path: &str) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let text = crate::infra::json::decode(&bytes);
    text.lines().map(str::trim).find(|l| starts_ic(l, "URL=")).map(|l| l[4..].to_string())
}

fn execute(file: &str, parameters: Option<&str>, verb: Option<&str>, hidden: bool, wait: Option<u32>) -> Res<()> {
    let (file_w, par, verb_w) = (wide(file), parameters.map(wide), verb.map(wide));
    let ptr = |v: &Option<Vec<u16>>| v.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_DDEWAIT | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: ptr(&par),
        lpVerb: ptr(&verb_w),
        nShow: if hidden { SW_HIDE.0 } else { SW_SHOWNORMAL.0 },
        ..Default::default()
    };
    let result = run::native(|| unsafe { ShellExecuteExW(&mut info) });
    if !info.hProcess.is_invalid() {
        unsafe {
            if let Some(ms) = wait {
                windows::Win32::System::Threading::WaitForSingleObject(info.hProcess, ms);
            }
            let _ = windows::Win32::Foundation::CloseHandle(info.hProcess);
        }
    }
    result.map_err(|e| {
        let f = Fault::from(e);
        Fault::new(f.kind, tr_start(file, &f.message))
    })
}
fn tr_start(file: &str, reason: &str) -> String {
    crate::tr!("„{}“ konnte nicht gestartet werden.\n{}", "“{}” could not be started.\n{}", file, reason)
}
pub fn open(target: &str) -> Res<()> {
    execute(target, None, None, false, None)
}
pub fn run_elevated(file: &str, parameters: &str) -> Res<()> {
    execute(file, Some(parameters), Some("runas"), true, Some(30000))
}
pub fn launch(target: &str) -> Res<()> {
    if !targets::is_allowed(target) {
        return Err(Fault::operation(t("Ungültiges Ziel.", "Invalid target.")));
    }
    if !targets::exists(target) {
        return Err(Fault::new(Kind::NotFound, t("Das Ziel wurde verschoben oder gelöscht. Bitte den Eintrag neu hinzufügen.", "The target was moved or deleted. Please add the entry again.")));
    }
    if targets::is_store(target) { execute("explorer.exe", Some(target), None, false, None) } else { open(target) }
}
#[derive(Clone)]
struct Launch {
    file: String,
    args: Option<String>,
    dir: Option<String>,
}
fn launches() -> &'static std::sync::Mutex<HashMap<String, Launch>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<HashMap<String, Launch>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}
fn resolve_launch(target: &str) -> Launch {
    let key = upper(target);
    if let Some(found) = launches().lock().unwrap().get(&key) {
        return found.clone();
    }
    let plan = compute_launch(target);
    let mut map = launches().lock().unwrap();
    if map.len() >= 256 {
        map.clear();
    }
    map.insert(key, plan.clone());
    plan
}
fn compute_launch(target: &str) -> Launch {
    if ends_ic(target, ".lnk") {
        let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        let link = read_link(target);
        if ready {
            unsafe { CoUninitialize() };
        }
        if let Ok(link) = link {
            let goal = link.target.trim();
            if !goal.is_empty() && std::path::Path::new(goal).exists() {
                let folder = link.folder.trim();
                let dir = if !folder.is_empty() && std::path::Path::new(folder).exists() { Some(folder.to_string()) } else { directory(goal).map(str::to_string) };
                let args = link.arguments.trim();
                return Launch { file: goal.to_string(), args: (!args.is_empty()).then(|| args.to_string()), dir };
            }
        }
        return Launch { file: target.to_string(), args: None, dir: None };
    }
    if ends_ic(target, ".url") {
        if let Some(url) = read_url(target) {
            let url = url.trim();
            if !url.is_empty() {
                return Launch { file: url.to_string(), args: None, dir: None };
            }
        }
    }
    Launch { file: target.to_string(), args: None, dir: None }
}
/// Löst eine Verknüpfung schon im Hintergrund auf, damit ein Klick im Ordner sofort starten kann.
pub fn prefetch_launch(target: &str) {
    static WORKER: std::sync::Mutex<Option<Sender<String>>> = std::sync::Mutex::new(None);
    let mut worker = WORKER.lock().unwrap();
    if worker.is_none() {
        let (tx, rx) = channel::<String>();
        let started = std::thread::Builder::new().name("Startvorbereitung".into()).stack_size(256 * 1024).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            while let Ok(target) = rx.recv() {
                let _ = resolve_launch(&target);
            }
        });
        if started.is_ok() {
            *worker = Some(tx);
        }
    }
    if let Some(tx) = worker.as_ref() {
        let _ = tx.send(target.to_string());
    }
}
/// Startet ein Ziel aus einem anderen Faden, ohne die Oberfläche zu blockieren. Verknüpfungen werden
/// vorher aufgelöst und direkt gestartet; das ist schneller als die Shell die Verknüpfung auflösen zu lassen.
pub fn launch_async(target: &str, run_as_admin: bool) -> Res<()> {
    if !targets::is_allowed(target) {
        return Err(Fault::operation(t("Ungültiges Ziel.", "Invalid target.")));
    }
    if !targets::exists(target) {
        return Err(Fault::new(Kind::NotFound, t("Das Ziel wurde verschoben oder gelöscht. Bitte den Eintrag neu hinzufügen.", "The target was moved or deleted. Please add the entry again.")));
    }
    if targets::is_store(target) {
        return execute_raw("explorer.exe", Some(target), None, None, false).map(|_| ());
    }
    let plan = resolve_launch(target);
    let link = if ends_ic(target, ".lnk") { target } else { plan.file.as_str() };
    let admin = run_as_admin && std::path::Path::new(&plan.file).is_absolute();
    if admin {
        // Erhöhung wie im Windows-Menü „Als Administrator ausführen“: über die Verknüpfung, nicht über die exe.
        let handle = execute_raw(link, None, None, Some("runas"), true)?;
        let pid = handle.map(|h| unsafe { GetProcessId(h) });
        if let Some(h) = handle {
            unsafe { let _ = CloseHandle(h); }
        }
        let shown = pid.filter(|p| *p != 0).and_then(|p| wait_window(p, None, 15000).0);
        log::write(&format!("Launch elevated: {} (from {}) front={:?}", link, target, shown));
        return Ok(());
    }
    let handle = match execute_raw(&plan.file, plan.args.as_deref(), plan.dir.as_deref(), None, true) {
        Ok(h) => h,
        Err(first) => {
            if plan.file != target && execute_raw(target, None, None, None, false).is_ok() {
                return Ok(());
            }
            return Err(first);
        }
    };
    let pid = handle.map(|h| unsafe { GetProcessId(h) });
    let (shown, exited) = match pid.filter(|p| *p != 0) {
        Some(p) => wait_window(p, handle, 15000),
        None => (None, false),
    };
    if let Some(h) = handle {
        unsafe { let _ = CloseHandle(h); }
    }
    log::write(&format!("Launch: {} (from {}) front={:?} exited={exited}", plan.file, target, shown));
    // Kein Fenster und der Starter ist beendet: wie „Als Administrator ausführen“ über die Verknüpfung erneut versuchen.
    if shown.is_none() && exited {
        match execute_raw(link, None, None, Some("runas"), true) {
            Ok(h) => {
                let pid = h.map(|h| unsafe { GetProcessId(h) });
                if let Some(h) = h {
                    unsafe { let _ = CloseHandle(h); }
                }
                if let Some(p) = pid.filter(|p| *p != 0) {
                    wait_window(p, None, 15000);
                }
                log::write(&format!("Launch elevated: {}", link));
                Ok(())
            }
            Err(e) => Err(e),
        }
    } else {
        // Fenster gefunden, kam aber nicht nach vorn (z. B. Spiel im Vordergrund): erhöht erneut versuchen.
        if shown == Some(false) && std::path::Path::new(&plan.file).exists() {
            if let Ok(Some(h)) = execute_raw(link, None, None, Some("runas"), true) {
                let pid = unsafe { GetProcessId(h) };
                unsafe { let _ = CloseHandle(h); }
                if pid != 0 {
                    wait_window(pid, None, 15000);
                }
                log::write(&format!("Launch elevated: {}", link));
            }
        }
        Ok(())
    }
}
struct Search {
    pids: Vec<u32>,
    found: HWND,
}
unsafe extern "system" fn find_main_window(hwnd: HWND, lp: LPARAM) -> BOOL {
    let s = unsafe { &mut *(lp.0 as *mut Search) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if s.pids.contains(&pid) && unsafe { IsWindowVisible(hwnd).as_bool() } {
        let mut title = [0u16; 2];
        if unsafe { GetWindowTextW(hwnd, &mut title) } > 0 {
            s.found = hwnd;
            return false.into();
        }
    }
    true.into()
}
/// Holt ein Fenster nach vorn. `true`: steht vorn; `false`: Fenster da, kam aber nicht nach vorn.
fn front_window(hwnd: HWND) -> bool {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = ShowWindow(hwnd, SW_RESTORE);
        if SetForegroundWindow(hwnd).as_bool() || GetForegroundWindow() == hwnd {
            return true;
        }
        let _ = BringWindowToTop(hwnd);
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
        let _ = SetForegroundWindow(hwnd);
        GetForegroundWindow() == hwnd
    }
}
/// Der gestartete Prozess und alle seine Kindprozesse (WPS & Co. reichen den Start an ein Kind weiter).
fn descendants(root: u32) -> Vec<u32> {
    let mut list = vec![root];
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return list };
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    unsafe {
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                pairs.push((entry.th32ProcessID, entry.th32ParentProcessID));
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    let mut i = 0;
    while i < list.len() {
        let parent = list[i];
        for &(child, ppid) in &pairs {
            if ppid == parent && !list.contains(&child) {
                list.push(child);
            }
        }
        i += 1;
    }
    list
}
/// Wartet auf das Hauptfenster des gestarteten Programms.
/// `(None, true)`: Prozess beendet, kein Fenster; `(None, false)`: Zeit abgelaufen; `(Some(_), _)`: Fenster gefunden.
fn wait_window(pid: u32, process: Option<HANDLE>, timeout_ms: u64) -> (Option<bool>, bool) {
    let start = std::time::Instant::now();
    let (mut pids, mut last_tree) = (vec![pid], 0u64);
    while start.elapsed().as_millis() < timeout_ms as u128 {
        let elapsed = start.elapsed().as_millis() as u64;
        if elapsed - last_tree >= 150 {
            pids = descendants(pid);
            last_tree = elapsed;
        }
        let mut search = Search { pids: pids.clone(), found: HWND::default() };
        unsafe {
            let _ = EnumWindows(Some(find_main_window), LPARAM(&mut search as *mut Search as isize));
        }
        if !search.found.is_invalid() {
            return (Some(front_window(search.found)), false);
        }
        if let Some(h) = process {
            if elapsed > 600 && unsafe { WaitForSingleObject(h, 0) }.0 == 0 {
                return (None, true);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    (None, false)
}
fn execute_raw(file: &str, parameters: Option<&str>, folder: Option<&str>, verb: Option<&str>, track: bool) -> Res<Option<HANDLE>> {
    let (file_w, par, dir_w, verb_w) = (wide(file), parameters.map(wide), folder.map(wide), verb.map(wide));
    let ptr = |v: &Option<Vec<u16>>| v.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    let mut mask = SEE_MASK_FLAG_NO_UI;
    if track {
        mask |= SEE_MASK_NOCLOSEPROCESS;
    }
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: mask,
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: ptr(&par),
        lpDirectory: ptr(&dir_w),
        lpVerb: ptr(&verb_w),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // Das gestartete Programm darf den Vordergrund übernehmen, auch wenn unser Fenster gerade schließt.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    unsafe { ShellExecuteExW(&mut info) }
        .map(|()| (track && !info.hProcess.is_invalid()).then_some(info.hProcess))
        .map_err(|e| {
            let f = Fault::from(e);
            Fault::new(f.kind, tr_start(file, &f.message))
        })
}
/// Nur für den vollen Selbsttest: holt die Fenster nach „Alle minimieren“ zurück.
pub fn undo_minimize_all() -> Res<()> {
    unsafe {
        let shell: IShellDispatch = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)?;
        shell.UndoMinimizeALL()?;
    }
    Ok(())
}
pub fn minimize_all() -> Res<()> {
    unsafe {
        let shell: IShellDispatch = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)?;
        shell.MinimizeAll()?;
    }
    Ok(())
}

// ---------------------------------------------------------------- Namen
fn version_text(path: &str) -> Option<String> {
    unsafe {
        let file = HSTRING::from(path);
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |name: &str| -> Option<(*mut core::ffi::c_void, u32)> {
            let (mut p, mut n) = (std::ptr::null_mut(), 0);
            (VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(name), &mut p, &mut n).as_bool() && !p.is_null() && n > 0).then_some((p, n))
        };
        let own = query("\\VarFileInfo\\Translation").filter(|(_, n)| *n >= 4).map(|(p, _)| {
            let p = p.cast::<u16>();
            format!("{:04X}{:04X}", *p, *p.add(1))
        });
        for code in own.into_iter().chain(["040904B0", "040904E4", "04090000"].map(String::from)) {
            let read = |field: &str| {
                let (p, n) = query(&format!("\\StringFileInfo\\{code}\\{field}"))?;
                let text = from_wide(std::slice::from_raw_parts(p.cast::<u16>(), n as usize)).trim().to_string();
                (!text.is_empty()).then_some(text)
            };
            if let Some(name) = read("FileDescription").or_else(|| read("ProductName")) {
                return Some(name);
            }
        }
        None
    }
}
/// Anzeigename eines Eintrags aus Programmdatei, Beschreibung oder Dateiname
pub fn friendly_name(original: &str) -> Option<String> {
    let (mut target, mut description) = (original.to_string(), String::new());
    if ends_ic(original, ".lnk") {
        let link = read_link(original).unwrap_or_default();
        target = link.target;
        description = link.description;
    }
    if ends_ic(&target, ".exe")
        && files::is_file(&target)
        && let Some(name) = version_text(&target)
    {
        return Some(name);
    }
    let description = description.trim();
    if !description.is_empty() {
        if starts_ic(description, "Den ") && ends_ic(description, " starten") && description.len() >= 12 {
            return Some(description[4..description.len() - 8].to_string());
        }
        return Some(description.to_string());
    }
    let s = stem(&target);
    (!s.trim().is_empty()).then(|| s.to_string())
}

// ---------------------------------------------------------------- Symbole
fn premultiply(data: &mut [u8]) {
    for p in data.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
}
fn from_bitmap(bitmap: HBITMAP) -> Option<Pixels> {
    unsafe {
        let mut b = BITMAP::default();
        GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut b).cast()));
        if b.bmWidth <= 0 || b.bmHeight == 0 {
            return None;
        }
        let mut p = Pixels::new(b.bmWidth as usize, b.bmHeight.unsigned_abs() as usize);
        let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: b.bmWidth, biHeight: -b.bmHeight.abs(), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, bitmap, 0, p.height as u32, Some(p.data.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        if lines == 0 {
            return None;
        }
        if p.data.chunks_exact(4).all(|c| c[3] == 0) {
            p.data.chunks_exact_mut(4).for_each(|c| c[3] = 255);
        }
        // Das Original liest die Bilder der Shell als nicht vormultipliziert; so bleiben die Ränder gleich.
        premultiply(&mut p.data);
        Some(p)
    }
}
fn from_source(factory: &IWICImagingFactory, source: &IWICBitmapSource) -> windows::core::Result<Pixels> {
    unsafe {
        let c = factory.CreateFormatConverter()?;
        c.Initialize(source, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        let (mut width, mut height) = (0, 0);
        c.GetSize(&mut width, &mut height)?;
        let mut p = Pixels::new(width as usize, height as usize);
        c.CopyPixels(std::ptr::null(), width * 4, &mut p.data)?;
        Ok(p)
    }
}
pub fn load_image(path: &str, width: Option<u32>) -> Res<Pixels> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let d = f.CreateDecoderFromFilename(&HSTRING::from(path), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let frame: IWICBitmapSource = d.GetFrame(0)?.cast()?;
        let Some(width) = width else { return Ok(from_source(&f, &frame)?) };
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let s = f.CreateBitmapScaler()?;
        s.Initialize(&frame, width, ((h as f64 * width as f64 / w.max(1) as f64).round() as u32).max(1), WICBitmapInterpolationModeFant)?;
        Ok(from_source(&f, &s.cast()?)?)
    }
}
/// Eingebettetes Bild (PNG)
pub fn decode_image(bytes: &'static [u8]) -> Res<Pixels> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = f.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let d = f.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        Ok(from_source(&f, &d.GetFrame(0)?.cast()?)?)
    }
}
pub fn save_png(p: &Pixels, path: &str) -> Res<()> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = f.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path), windows::Win32::Foundation::GENERIC_WRITE.0)?;
        let e = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        e.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        e.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(|| Fault::io("PNG"))?;
        frame.Initialize(None)?;
        let b = f.CreateBitmapFromMemory(p.width as u32, p.height as u32, &GUID_WICPixelFormat32bppPBGRA, p.width as u32 * 4, &p.data)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&b, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        frame.WriteSource(&c, std::ptr::null())?;
        frame.Commit()?;
        e.Commit()?;
        Ok(())
    }
}
/// Vorlagen für Symbole: Die große braucht nur, wer mehr Bildpunkte zeichnet, als die übliche hat.
const EDGES: (i32, i32) = (128, 256);
/// Kante der Vorlage für ein Symbol, das `width` Bildpunkte breit erscheint
pub fn icon_edge(width: f64) -> i32 {
    if width > EDGES.0 as f64 { EDGES.1 } else { EDGES.0 }
}
/// Hat ein Programm nur ein kleines Symbol, setzt Windows es unvergrößert in die Mitte: In der großen Vorlage wäre
/// es dann halb so groß wie in der üblichen.
fn only_small(usual: &Pixels, large: &Pixels) -> bool {
    const CORE: usize = 48;
    let core = |p: &Pixels| -> Option<Vec<u8>> {
        let (x, y) = (p.width.checked_sub(CORE)? / 2, p.height.checked_sub(CORE)? / 2);
        Some((y..y + CORE).flat_map(|row| p.row(row)[x * 4..(x + CORE) * 4].to_vec()).collect())
    };
    core(usual).is_some_and(|c| c.chunks_exact(4).any(|v| v != &c[..4]) && core(large).as_ref() == Some(&c))
}
fn extract(target: &str, edge: i32) -> Option<Pixels> {
    let found = extract_at(target, edge);
    if edge > EDGES.0
        && let Some(large) = &found
        && let Some(usual) = extract_at(target, EDGES.0).filter(|u| only_small(u, large))
    {
        return Some(usual);
    }
    found
}
fn extract_at(target: &str, edge: i32) -> Option<Pixels> {
    let ext = extension(target).to_lowercase();
    if [".png", ".jpg", ".jpeg", ".ico", ".bmp"].contains(&ext.as_str()) && files::is_file(target) {
        return load_image(target, Some(edge as u32)).map_err(|e| log::write(&format!("Icon: {e}"))).ok();
    }
    let name = HSTRING::from(if targets::is_web(target) { ".url" } else { target });
    unsafe {
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(&name, None)
            && let Ok(bitmap) = item.GetImage(SIZE { cx: edge, cy: edge }, SIIGBF_ICONONLY)
        {
            let p = from_bitmap(bitmap);
            let _ = DeleteObject(bitmap.into());
            if p.is_some() {
                return p;
            }
        }
        let mut info = SHFILEINFOW::default();
        if SHGetFileInfoW(&name, FILE_ATTRIBUTE_NORMAL, Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_USEFILEATTRIBUTES) == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let picture = CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).and_then(|f| from_source(&f, &f.CreateBitmapFromHICON(info.hIcon)?.cast()?));
        let _ = DestroyIcon(info.hIcon);
        picture.ok()
    }
}
/// Alle Apps aus dem Startmenü, nach Namen sortiert
pub fn store_apps() -> Res<Vec<AppEntry>> {
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
        let list: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut out = vec![];
        loop {
            let mut one = [None];
            if list.Next(&mut one, None).is_err() {
                break;
            }
            let Some(item) = one[0].take() else { break };
            let text = |kind| -> String {
                item.GetDisplayName(kind).map_or(String::new(), |p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0.cast()));
                    s
                })
            };
            let (name, path) = (text(SIGDN_NORMALDISPLAY), text(SIGDN_PARENTRELATIVEPARSING));
            if path.trim().is_empty() {
                continue;
            }
            let target = if fully_qualified(&path) || targets::is_store(&path) { path } else { format!("{}{path}", targets::APPS_PREFIX) };
            if let Ok(entry) = targets::create(&target, Some(&name)) {
                out.push(entry);
            }
        }
        out.sort_by(|a, b| compare(&a.name, &b.name));
        Ok(out)
    }
}
/// Sprachliche Reihenfolge ohne Groß- und Kleinschreibung
pub fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    use windows::Win32::Globalization::{COMPARE_STRING_FLAGS, CompareStringEx, LINGUISTIC_IGNORECASE};
    let (x, y): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
    let r = unsafe { CompareStringEx(PCWSTR::null(), COMPARE_STRING_FLAGS(LINGUISTIC_IGNORECASE.0), &x, &y, None, None, None) };
    match r.0 {
        1 => std::cmp::Ordering::Less,
        2 => std::cmp::Ordering::Equal,
        3 => std::cmp::Ordering::Greater,
        _ => a.cmp(b),
    }
}

type Job = Box<dyn FnOnce() + Send>;
type Waiting = Vec<Box<dyn FnOnce(Option<Rc<Icon>>)>>;
/// Symbole im Hintergrund; der Speicher gehört dem Oberflächenfaden.
#[derive(Default)]
pub struct Icons {
    worker: RefCell<Option<Sender<Job>>>,
    cache: RefCell<HashMap<String, Option<Rc<Icon>>>>,
    order: RefCell<VecDeque<String>>,
    waiting: RefCell<HashMap<String, Waiting>>,
}
thread_local! {
    static ICONS: Icons = Icons::default();
}
fn work(jobs: Receiver<Job>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    for job in jobs {
        job();
    }
}
fn queue(job: Job) {
    ICONS.with(|i| {
        let mut worker = i.worker.borrow_mut();
        let sender = worker.get_or_insert_with(|| {
            let (s, r) = channel();
            let _ = std::thread::Builder::new().name("Symbole".into()).stack_size(512 * 1024).spawn(move || work(r));
            s
        });
        let _ = sender.send(job);
    });
}
pub fn cached_icons() -> usize {
    ICONS.with(|i| i.cache.borrow().len())
}
/// Liefert das Symbol sofort aus dem Speicher oder später über `ready`. `width` ist die gezeichnete Breite in
/// Bildpunkten. Fehlt die große Vorlage noch, kommt bis dahin die übliche.
pub fn icon(target: &str, width: f64, ready: impl FnOnce(Option<Rc<Icon>>) + 'static) -> Option<Rc<Icon>> {
    let (edge, usual) = (icon_edge(width), upper(target));
    let key = if edge == EDGES.0 { usual.clone() } else { format!("{usual}|{edge}") };
    let small = move || ICONS.with(|i| i.cache.borrow().get(&usual).cloned().flatten());
    let meanwhile = small();
    let found = ICONS.with(|i| i.cache.borrow().get(&key).cloned());
    if let Some(found) = found {
        return found;
    }
    let first = ICONS.with(|i| {
        let mut w = i.waiting.borrow_mut();
        let list = w.entry(key.clone()).or_default();
        list.push(Box::new(ready));
        list.len() == 1
    });
    if first {
        let target = target.to_string();
        queue(Box::new(move || {
            let pixels = extract(&target, edge);
            run::remote(move || {
                let icon = pixels.map(|p| Rc::new(Icon::new(p))).or_else(small);
                let waiting = ICONS.with(|i| {
                    i.order.borrow_mut().push_back(key.clone());
                    i.cache.borrow_mut().insert(key.clone(), icon.clone());
                    while i.order.borrow().len() > 384 {
                        let old = i.order.borrow_mut().pop_front();
                        i.cache.borrow_mut().remove(&old.unwrap_or_default());
                    }
                    i.waiting.borrow_mut().remove(&key).unwrap_or_default()
                });
                for ready in waiting {
                    ready(icon.clone());
                }
            });
        }));
    }
    meanwhile
}
fn ask<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, ready: impl FnOnce(T) + 'static) {
    thread_local! {
        static ANSWERS: RefCell<HashMap<u64, Box<dyn FnOnce(Box<dyn std::any::Any>)>>> = RefCell::default();
        static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }
    let id = NEXT.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    ANSWERS.with(|a| {
        a.borrow_mut().insert(id, Box::new(move |v| if let Ok(v) = v.downcast::<T>() { ready(*v) }))
    });
    queue(Box::new(move || {
        let value = work();
        run::remote(move || {
            if let Some(f) = ANSWERS.with(|a| a.borrow_mut().remove(&id)) {
                f(Box::new(value));
            }
        });
    }));
}
pub fn ask_name(target: String, ready: impl FnOnce(Option<String>) + 'static) {
    ask(move || friendly_name(&target), ready);
}
pub fn ask_store_apps(ready: impl FnOnce(Res<Vec<AppEntry>>) + 'static) {
    ask(store_apps, ready);
}

// ---------------------------------------------------------------- Dateidialoge
pub struct Dialog<'a> {
    pub title: String,
    /// Paare aus Bezeichnung und Muster
    pub filters: &'a [(String, &'a str)],
    pub many: bool,
    pub folders: bool,
    pub save_as: Option<String>,
}
pub fn choose(owner: Option<HWND>, d: Dialog) -> Vec<String> {
    let work = || -> windows::core::Result<Vec<String>> {
        unsafe {
            let dialog: IFileDialog = if d.save_as.is_some() { CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?.cast()? } else { CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?.cast()? };
            dialog.SetTitle(&HSTRING::from(d.title.as_str()))?;
            let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
            if d.many {
                options |= FOS_ALLOWMULTISELECT;
            }
            if d.folders {
                options |= FOS_PICKFOLDERS | FOS_PATHMUSTEXIST;
            } else {
                options |= FOS_PATHMUSTEXIST | if d.save_as.is_some() { FOS_OVERWRITEPROMPT } else { FOS_FILEMUSTEXIST };
            }
            dialog.SetOptions(options)?;
            let names: Vec<(HSTRING, HSTRING)> = d.filters.iter().map(|(n, p)| (HSTRING::from(n.as_str()), HSTRING::from(*p))).collect();
            let specs: Vec<COMDLG_FILTERSPEC> = names.iter().map(|(n, p)| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(p.as_ptr()) }).collect();
            if !specs.is_empty() {
                dialog.SetFileTypes(&specs)?;
            }
            if let Some(name) = &d.save_as {
                dialog.SetFileName(&HSTRING::from(name.as_str()))?;
                dialog.SetDefaultExtension(&HSTRING::from(extension(name).trim_start_matches('.')))?;
            }
            dialog.Show(owner)?;
            let path = |item: IShellItem| -> windows::core::Result<String> {
                let p = item.GetDisplayName(SIGDN_FILESYSPATH)?;
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0.cast()));
                Ok(s)
            };
            if let Ok(open) = dialog.cast::<IFileOpenDialog>() {
                let list = open.GetResults()?;
                return (0..list.GetCount()?).map(|i| path(list.GetItemAt(i)?)).collect();
            }
            Ok(vec![path(dialog.GetResult()?)?])
        }
    };
    run::native(work).unwrap_or_default()
}
