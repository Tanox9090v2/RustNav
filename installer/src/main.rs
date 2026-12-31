//! Installateur hors ligne de RustNav (Windows, par utilisateur, sans droits admin).
//!
//! Usage :
//!   rustnav-setup.exe                 interface graphique
//!   rustnav-setup.exe /S [--launch] [--no-desktop]   installation silencieuse
//!   uninstall.exe --uninstall [/S] [--purge]          desinstallation
#![windows_subsystem = "windows"]

mod webview2;

use std::cell::Cell;
use std::ffi::c_void;
use std::fs;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::{w, Interface, BOOL, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const VERSION: &str = env!("RUSTNAV_VERSION");
static PAYLOAD: &[u8] = include_bytes!(env!("RUSTNAV_PAYLOAD_PATH"));
#[cfg(universal)]
static PAYLOAD_ARM64: &[u8] = include_bytes!(env!("RUSTNAV_ARM64_PATH"));
#[cfg(universal)]
static PAYLOAD_X86: &[u8] = include_bytes!(env!("RUSTNAV_X86_PATH"));

/// Binaire à installer : celui de l'architecture réelle de la machine.
#[cfg(universal)]
fn payload() -> &'static [u8] {
    use windows::Win32::System::SystemInformation::{IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64};
    let (mut process, mut native) = (IMAGE_FILE_MACHINE(0), IMAGE_FILE_MACHINE(0));
    let _ = unsafe { IsWow64Process2(GetCurrentProcess(), &mut process, Some(&mut native)) };
    match native {
        IMAGE_FILE_MACHINE_ARM64 => PAYLOAD_ARM64,
        IMAGE_FILE_MACHINE_AMD64 => PAYLOAD,
        _ => PAYLOAD_X86,
    }
}

#[cfg(not(universal))]
fn payload() -> &'static [u8] {
    PAYLOAD
}

const APP: &str = "RustNav";
const EXE: &str = "rustnav.exe";
const UNINSTALLER: &str = "uninstall.exe";
const PUBLISHER: &str = "Tanox9090";
const URL: &str = "https://github.com/Tanox9090v2/RustNav";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\RustNav";

// ---------------------------------------------------------------- chemins

fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s.map(PathBuf::from)
    }
}

fn install_dir() -> PathBuf {
    let base = known_folder(&FOLDERID_LocalAppData)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .expect("LOCALAPPDATA introuvable");
    base.join("Programs").join(APP)
}

fn start_menu_link() -> Option<PathBuf> {
    known_folder(&FOLDERID_Programs).map(|p| p.join(format!("{APP}.lnk")))
}

fn desktop_link() -> Option<PathBuf> {
    known_folder(&FOLDERID_Desktop).map(|p| p.join(format!("{APP}.lnk")))
}

fn user_data_dir() -> Option<PathBuf> {
    known_folder(&FOLDERID_RoamingAppData).map(|p| p.join(APP))
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase().trim_start_matches(r"\\?\")
        == b.to_string_lossy().to_lowercase().trim_start_matches(r"\\?\")
}

fn log(line: &str) {
    let p = std::env::temp_dir().join("rustnav-setup.log");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{line}");
    }
}

// ---------------------------------------------------------------- processus

/// PIDs des processus dont l'image est `exe` (comparaison de chemin complet).
fn running_pids(exe: &Path) -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut pe).is_ok();
        while ok {
            let len = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
            let name = String::from_utf16_lossy(&pe.szExeFile[..len]);
            if name.eq_ignore_ascii_case(EXE) {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pe.th32ProcessID) {
                    let mut buf = [0u16; 1024];
                    let mut n = buf.len() as u32;
                    if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut n).is_ok() {
                        let path = PathBuf::from(String::from_utf16_lossy(&buf[..n as usize]));
                        if same_path(&path, exe) {
                            out.push(pe.th32ProcessID);
                        }
                    }
                    let _ = CloseHandle(h);
                }
            }
            ok = Process32NextW(snap, &mut pe).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

unsafe extern "system" fn close_enum(hwnd: HWND, lp: LPARAM) -> BOOL {
    let pids = &*(lp.0 as *const Vec<u32>);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pids.contains(&pid) && IsWindowVisible(hwnd).as_bool() {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    TRUE
}

/// Demande poliment (WM_CLOSE) aux fenetres des processus de fermer, puis attend.
fn close_gracefully(pids: &[u32], wait: Duration) -> bool {
    let v: Vec<u32> = pids.to_vec();
    unsafe {
        let _ = EnumWindows(Some(close_enum), LPARAM(&v as *const Vec<u32> as isize));
    }
    wait_exit(pids, wait)
}

fn wait_exit(pids: &[u32], wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    for &pid in pids {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                let left = deadline.saturating_duration_since(Instant::now()).as_millis() as u32;
                let r = WaitForSingleObject(h, left);
                let _ = CloseHandle(h);
                if r != WAIT_OBJECT_0 {
                    return false;
                }
            }
        }
    }
    true
}

fn kill(pids: &[u32]) {
    for &pid in pids {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
                let _ = TerminateProcess(h, 1);
                WaitForSingleObject(h, 5000);
                let _ = CloseHandle(h);
            }
        }
    }
}

/// S'assure que RustNav (installe) ne tourne pas. Retourne false si l'utilisateur abandonne.
fn ensure_not_running(owner: Option<HWND>, silent: bool) -> bool {
    let exe = install_dir().join(EXE);
    loop {
        let pids = running_pids(&exe);
        if pids.is_empty() {
            return true;
        }
        if silent {
            if !close_gracefully(&pids, Duration::from_secs(5)) {
                kill(&running_pids(&exe));
            }
            return running_pids(&exe).is_empty();
        }
        let r = msgbox(
            owner,
            "RustNav est actuellement ouvert.\n\nCliquez sur OK pour le fermer (les onglets seront restaurés au prochain lancement si la session est enregistrée), ou Annuler pour arrêter.",
            MB_OKCANCEL | MB_ICONWARNING,
        );
        if r != IDOK {
            return false;
        }
        if !close_gracefully(&pids, Duration::from_secs(6)) {
            let r = msgbox(
                owner,
                "RustNav ne s'est pas fermé.\n\nForcer sa fermeture ?",
                MB_YESNO | MB_ICONWARNING,
            );
            if r == IDYES {
                kill(&running_pids(&exe));
            }
        }
    }
}

fn msgbox(owner: Option<HWND>, text: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let title = HSTRING::from(format!("RustNav {VERSION}"));
    unsafe { MessageBoxW(owner, &HSTRING::from(text), &title, flags | MB_SETFOREGROUND) }
}

// ---------------------------------------------------------------- installation

const STEPS: [&str; 6] = [
    "Préparation…",
    "Copie de RustNav…",
    "Création des raccourcis…",
    "Inscription dans Windows…",
    "Terminé.",
    "Installation du composant Microsoft WebView2 (téléchargement)…",
];

fn create_shortcut(lnk: &Path, target: &Path, workdir: &Path) -> windows::core::Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target.as_os_str()))?;
        link.SetWorkingDirectory(&HSTRING::from(workdir.as_os_str()))?;
        link.SetDescription(w!("RustNav - navigateur web"))?;
        link.SetIconLocation(&HSTRING::from(target.as_os_str()), 0)?;
        let pf: IPersistFile = link.cast()?;
        pf.Save(&HSTRING::from(lnk.as_os_str()), true)?;
    }
    Ok(())
}

fn reg_sz(key: HKEY, name: &str, value: &str) -> Result<(), String> {
    let data: Vec<u8> = value.encode_utf16().chain(Some(0)).flat_map(|c| c.to_le_bytes()).collect();
    let r = unsafe { RegSetValueExW(key, &HSTRING::from(name), None, REG_SZ, Some(&data)) };
    if r.is_ok() { Ok(()) } else { Err(format!("registre ({name}) : erreur {}", r.0)) }
}

fn reg_dword(key: HKEY, name: &str, value: u32) -> Result<(), String> {
    let r = unsafe { RegSetValueExW(key, &HSTRING::from(name), None, REG_DWORD, Some(&value.to_le_bytes())) };
    if r.is_ok() { Ok(()) } else { Err(format!("registre ({name}) : erreur {}", r.0)) }
}

fn write_registry(dir: &Path, total_bytes: u64) -> Result<(), String> {
    let mut key = HKEY::default();
    let r = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(UNINSTALL_KEY),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    };
    if r.is_err() {
        return Err(format!("création de la clé de désinstallation : erreur {}", r.0));
    }
    let exe = dir.join(EXE);
    let un = dir.join(UNINSTALLER);
    let t = unsafe { GetLocalTime() };
    let res = (|| {
        reg_sz(key, "DisplayName", APP)?;
        reg_sz(key, "DisplayVersion", VERSION)?;
        reg_sz(key, "Publisher", PUBLISHER)?;
        reg_sz(key, "DisplayIcon", &format!("{},0", exe.display()))?;
        reg_sz(key, "InstallLocation", &dir.display().to_string())?;
        reg_sz(key, "UninstallString", &format!("\"{}\" --uninstall", un.display()))?;
        reg_sz(key, "QuietUninstallString", &format!("\"{}\" --uninstall /S", un.display()))?;
        reg_sz(key, "URLInfoAbout", URL)?;
        reg_sz(key, "HelpLink", URL)?;
        reg_sz(key, "InstallDate", &format!("{:04}{:02}{:02}", t.wYear, t.wMonth, t.wDay))?;
        reg_dword(key, "EstimatedSize", (total_bytes / 1024) as u32)?;
        reg_dword(key, "NoModify", 1)?;
        reg_dword(key, "NoRepair", 1)?;
        Ok(())
    })();
    unsafe {
        let _ = RegCloseKey(key);
    }
    res
}

/// Installation proprement dite (sans UI). `progress(pourcentage, etape)`.
fn do_install(desktop: bool, progress: &dyn Fn(u32, usize)) -> Result<PathBuf, String> {
    progress(2, 0);
    // RustNav ne démarre pas sans le runtime WebView2 : on l'installe s'il manque.
    if !webview2::installed() {
        progress(3, 5);
        webview2::install()?;
    }
    let dir = install_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("création de {} : {e}", dir.display()))?;

    // 1. Executable du navigateur (ecrit a cote puis remplace atomiquement).
    progress(5, 1);
    let exe = dir.join(EXE);
    let tmp = dir.join("rustnav.exe.new");
    {
        let mut f = fs::File::create(&tmp).map_err(|e| format!("écriture de {} : {e}", tmp.display()))?;
        let chunk = 256 * 1024;
        let payload = payload();
        let total = payload.len().max(1);
        for (i, part) in payload.chunks(chunk).enumerate() {
            f.write_all(part).map_err(|e| format!("écriture de {} : {e}", tmp.display()))?;
            let done = ((i + 1) * chunk).min(total);
            progress(5 + (done * 70 / total) as u32, 1);
        }
        f.sync_all().map_err(|e| e.to_string())?;
    }
    let mut moved = Err(String::new());
    for _ in 0..10 {
        moved = unsafe {
            MoveFileExW(&HSTRING::from(tmp.as_os_str()), &HSTRING::from(exe.as_os_str()), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)
        }
        .map_err(|e| format!("remplacement de {} : {}", exe.display(), e.message()));
        if moved.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    if let Err(e) = moved {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }

    // 2. Desinstalleur = copie de cet installateur.
    progress(80, 1);
    let un = dir.join(UNINSTALLER);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if !same_path(&me, &un) {
        fs::copy(&me, &un).map_err(|e| format!("copie du désinstalleur : {e}"))?;
    }

    // 3. Raccourcis.
    progress(86, 2);
    if let Some(l) = start_menu_link() {
        create_shortcut(&l, &exe, &dir).map_err(|e| format!("raccourci menu Démarrer : {}", e.message()))?;
    }
    if desktop {
        if let Some(l) = desktop_link() {
            create_shortcut(&l, &exe, &dir).map_err(|e| format!("raccourci bureau : {}", e.message()))?;
        }
    }

    // 4. Registre (Applications installees).
    progress(94, 3);
    let size = fs::metadata(&exe).map(|m| m.len()).unwrap_or(0) + fs::metadata(&un).map(|m| m.len()).unwrap_or(0);
    write_registry(&dir, size)?;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };

    progress(100, 4);
    Ok(dir)
}

fn launch(dir: &Path) {
    let _ = Command::new(dir.join(EXE)).current_dir(dir).spawn();
}

// ---------------------------------------------------------------- desinstallation

fn run_uninstall(silent: bool, purge: bool) -> i32 {
    let dir = install_dir();
    // Garde-fou : on ne supprime recursivement que ...\Programs\RustNav.
    let tail_ok = dir.ends_with(Path::new("Programs").join(APP));
    let tmp = std::env::temp_dir();
    let _ = std::env::set_current_dir(&tmp);

    if !silent {
        let r = msgbox(None, "Voulez-vous désinstaller RustNav de cet ordinateur ?", MB_YESNO | MB_ICONQUESTION);
        if r != IDYES {
            return 2;
        }
    }
    if !ensure_not_running(None, silent) {
        return 3;
    }
    let keep_data = if silent {
        !purge
    } else {
        let r = msgbox(
            None,
            "Conserver vos données RustNav (favoris, historique, mots de passe, paramètres) ?\n\nOui : elles seront conservées pour une réinstallation future.\nNon : elles seront définitivement supprimées.",
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON1,
        );
        r != IDNO
    };

    if let Some(l) = start_menu_link() {
        let _ = fs::remove_file(l);
    }
    if let Some(l) = desktop_link() {
        let _ = fs::remove_file(l);
    }
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY));
    }
    let me = std::env::current_exe().ok();
    let self_inside = me.as_ref().map(|m| m.parent().map(|p| same_path(p, &dir)).unwrap_or(false)).unwrap_or(false);

    let mut failed = Vec::new();
    if dir.exists() && tail_ok {
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if me.as_ref().map(|m| same_path(m, &p)).unwrap_or(false) {
                    continue;
                }
                let r = if p.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
                if let Err(err) = r {
                    failed.push(format!("{} ({err})", p.display()));
                }
            }
        }
        if self_inside {
            // On ne peut pas supprimer l'exe en cours : cmd differe, invisible.
            let comspec = std::env::var("ComSpec").unwrap_or_else(|_| "cmd.exe".into());
            let line = format!("/d /c \"ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"\"", dir.display());
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let _ = Command::new(comspec).raw_arg(line).current_dir(&tmp).creation_flags(CREATE_NO_WINDOW).spawn();
        } else {
            let _ = fs::remove_dir_all(&dir);
        }
    }
    if !keep_data {
        if let Some(d) = user_data_dir() {
            if d.exists() {
                if let Err(err) = fs::remove_dir_all(&d) {
                    failed.push(format!("{} ({err})", d.display()));
                }
            }
        }
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };

    if !failed.is_empty() {
        log(&format!("désinstallation incomplète : {}", failed.join("; ")));
    }
    if !silent {
        if failed.is_empty() {
            msgbox(None, "RustNav a été désinstallé.", MB_OK | MB_ICONINFORMATION);
        } else {
            msgbox(None, &format!("RustNav a été désinstallé, mais certains éléments n'ont pas pu être supprimés :\n\n{}", failed.join("\n")), MB_OK | MB_ICONWARNING);
        }
    }
    if failed.is_empty() { 0 } else { 4 }
}

// ---------------------------------------------------------------- interface

const ID_INSTALL: i32 = 1; // IDOK
const ID_CANCEL: i32 = 2; // IDCANCEL
const ID_DESKTOP: i32 = 101;
const ID_LAUNCH: i32 = 102;
const WM_PROGRESS: u32 = WM_APP + 1;
const WM_DONE: u32 = WM_APP + 2;

const BASE_W: i32 = 540;
const BASE_H: i32 = 360;
const BAND_H: i32 = 58;

static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

#[derive(Default)]
struct Ui {
    dpi: Cell<u32>,
    font: Cell<HFONT>,
    font_title: Cell<HFONT>,
    icon: Cell<HICON>,
    white: Cell<HBRUSH>,
    band: Cell<HBRUSH>,
    lbl_dir: Cell<HWND>,
    edit_dir: Cell<HWND>,
    chk_desktop: Cell<HWND>,
    chk_launch: Cell<HWND>,
    status: Cell<HWND>,
    progress: Cell<HWND>,
    btn_ok: Cell<HWND>,
    btn_cancel: Cell<HWND>,
    busy: Cell<bool>,
    finished: Cell<bool>,
}

thread_local! {
    static UI: Ui = Ui::default();
}

fn sc(v: i32, dpi: u32) -> i32 {
    (v as i64 * dpi as i64 / 96) as i32
}

fn make_font(pt: i32, weight: i32, dpi: u32) -> HFONT {
    let mut lf = LOGFONTW {
        lfHeight: -((pt as i64 * dpi as i64 + 36) / 72) as i32,
        lfWeight: weight,
        lfCharSet: DEFAULT_CHARSET,
        lfQuality: CLEARTYPE_QUALITY,
        ..Default::default()
    };
    for (i, c) in "Segoe UI".encode_utf16().enumerate() {
        lf.lfFaceName[i] = c;
    }
    unsafe { CreateFontIndirectW(&lf) }
}

fn load_icon(size: i32) -> HICON {
    unsafe {
        let hinst = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
        LoadImageW(hinst, PCWSTR(1 as *const u16), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

fn set_text(h: HWND, s: &str) {
    unsafe {
        let _ = SetWindowTextW(h, &HSTRING::from(s));
    }
}

fn apply_fonts_and_layout(hwnd: HWND, dpi: u32) {
    UI.with(|ui| unsafe {
        let old = (ui.font.get(), ui.font_title.get());
        ui.dpi.set(dpi);
        ui.font.set(make_font(9, 400, dpi));
        ui.font_title.set(make_font(15, 600, dpi));
        let oldi = ui.icon.get();
        ui.icon.set(load_icon(sc(48, dpi)));
        let f = ui.font.get();
        for h in [ui.lbl_dir.get(), ui.edit_dir.get(), ui.chk_desktop.get(), ui.chk_launch.get(), ui.status.get(), ui.btn_ok.get(), ui.btn_cancel.get()] {
            SendMessageW(h, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1)));
        }
        if !old.0.is_invalid() {
            let _ = DeleteObject(old.0.into());
            let _ = DeleteObject(old.1.into());
        }
        if !oldi.is_invalid() {
            let _ = DestroyIcon(oldi);
        }

        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let (w, h) = (rc.right, rc.bottom);
        let s = |v: i32| sc(v, dpi);
        let m = s(28);
        let cw = w - 2 * m;
        let _ = MoveWindow(ui.lbl_dir.get(), m, s(104), cw, s(20), true);
        let _ = MoveWindow(ui.edit_dir.get(), m, s(126), cw, s(26), true);
        let _ = MoveWindow(ui.chk_desktop.get(), m, s(170), cw, s(22), true);
        let _ = MoveWindow(ui.chk_launch.get(), m, s(196), cw, s(22), true);
        let _ = MoveWindow(ui.status.get(), m, s(234), cw, s(20), true);
        let _ = MoveWindow(ui.progress.get(), m, s(258), cw, s(14), true);
        let bw = s(104);
        let bh = s(30);
        let by = h - s(BAND_H) + (s(BAND_H) - bh) / 2;
        let _ = MoveWindow(ui.btn_cancel.get(), w - m - bw, by, bw, bh, true);
        let _ = MoveWindow(ui.btn_ok.get(), w - m - 2 * bw - s(10), by, bw, bh, true);
        let _ = InvalidateRect(Some(hwnd), None, true);
    });
}

fn paint(hwnd: HWND) {
    UI.with(|ui| unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let dpi = ui.dpi.get();
        let s = |v: i32| sc(v, dpi);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let band_top = rc.bottom - s(BAND_H);
        let top = RECT { bottom: band_top, ..rc };
        FillRect(hdc, &top, ui.white.get());
        let band = RECT { top: band_top, ..rc };
        FillRect(hdc, &band, ui.band.get());
        let pen = CreatePen(PS_SOLID, 1, COLORREF(0x00E3E3E3));
        let oldpen = SelectObject(hdc, pen.into());
        let _ = MoveToEx(hdc, 0, band_top, None);
        let _ = LineTo(hdc, rc.right, band_top);
        // Liseré orange sous l'en-tête.
        let accent = CreateSolidBrush(COLORREF(0x001673F9)); // #f97316 (BGR)
        let line = RECT { left: s(28), top: s(86), right: s(28) + s(40), bottom: s(86) + s(3).max(2) };
        FillRect(hdc, &line, accent);
        let _ = DeleteObject(accent.into());
        SelectObject(hdc, oldpen);
        let _ = DeleteObject(pen.into());

        let icon = ui.icon.get();
        if !icon.is_invalid() {
            let _ = DrawIconEx(hdc, s(28), s(22), icon, s(48), s(48), 0, None, DI_NORMAL);
        }
        SetBkMode(hdc, TRANSPARENT);
        let (title, sub) = if ui.finished.get() {
            ("Installation terminée".to_string(), format!("RustNav {VERSION} est prêt à l'emploi."))
        } else {
            (format!("Installer RustNav {VERSION}"), "Navigateur web rapide et léger, par Tanox9090.".to_string())
        };
        let old = SelectObject(hdc, ui.font_title.get().into());
        SetTextColor(hdc, COLORREF(0x00201A17));
        let mut r = RECT { left: s(92), top: s(20), right: rc.right - s(20), bottom: s(52) };
        let mut t: Vec<u16> = title.encode_utf16().collect();
        DrawTextW(hdc, &mut t, &mut r, DT_SINGLELINE | DT_LEFT | DT_NOPREFIX | DT_END_ELLIPSIS);
        SelectObject(hdc, ui.font.get().into());
        SetTextColor(hdc, COLORREF(0x00666666));
        let mut r = RECT { left: s(92), top: s(52), right: rc.right - s(20), bottom: s(74) };
        let mut t: Vec<u16> = sub.encode_utf16().collect();
        DrawTextW(hdc, &mut t, &mut r, DT_SINGLELINE | DT_LEFT | DT_NOPREFIX | DT_END_ELLIPSIS);
        SelectObject(hdc, old);
        let _ = EndPaint(hwnd, &ps);
    });
}

fn is_checked(h: HWND) -> bool {
    unsafe { SendMessageW(h, BM_GETCHECK, None, None).0 == BST_CHECKED.0 as isize }
}

fn start_install(hwnd: HWND) {
    if !ensure_not_running(Some(hwnd), false) {
        return;
    }
    let desktop = UI.with(|ui| {
        ui.busy.set(true);
        unsafe {
            let _ = EnableWindow(ui.btn_ok.get(), false);
            let _ = EnableWindow(ui.btn_cancel.get(), false);
            let _ = EnableWindow(ui.chk_desktop.get(), false);
            let _ = ShowWindow(ui.progress.get(), SW_SHOW);
            SendMessageW(ui.progress.get(), PBM_SETRANGE32, Some(WPARAM(0)), Some(LPARAM(100)));
        }
        is_checked(ui.chk_desktop.get())
    });
    let h = hwnd.0 as isize;
    std::thread::spawn(move || {
        let hwnd = HWND(h as *mut c_void);
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let post = |pct: u32, step: usize| unsafe {
            let _ = PostMessageW(Some(hwnd), WM_PROGRESS, WPARAM(pct as usize), LPARAM(step as isize));
        };
        let res = do_install(desktop, &post);
        let ok = match res {
            Ok(_) => 1,
            Err(e) => {
                log(&format!("échec : {e}"));
                *LAST_ERROR.lock().unwrap() = e;
                0
            }
        };
        unsafe {
            CoUninitialize();
            let _ = PostMessageW(Some(hwnd), WM_DONE, WPARAM(ok), LPARAM(0));
        }
    });
}

fn on_done(hwnd: HWND, ok: bool) {
    UI.with(|ui| unsafe {
        ui.busy.set(false);
        if ok {
            ui.finished.set(true);
            for h in [ui.lbl_dir.get(), ui.edit_dir.get(), ui.chk_desktop.get(), ui.progress.get(), ui.btn_cancel.get()] {
                let _ = ShowWindow(h, SW_HIDE);
            }
            set_text(ui.status.get(), &format!("RustNav a été installé dans :\n{}", install_dir().display()));
            let dpi = ui.dpi.get();
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let m = sc(28, dpi);
            let _ = MoveWindow(ui.status.get(), m, sc(108, dpi), rc.right - 2 * m, sc(44, dpi), true);
            let _ = MoveWindow(ui.chk_launch.get(), m, sc(166, dpi), rc.right - 2 * m, sc(22, dpi), true);
            // Le bouton principal devient « Terminer », a la place d'« Annuler ».
            let mut r = RECT::default();
            let _ = GetWindowRect(ui.btn_cancel.get(), &mut r);
            let mut pt = [POINT { x: r.left, y: r.top }];
            MapWindowPoints(None, Some(hwnd), &mut pt);
            let _ = SetWindowPos(ui.btn_ok.get(), None, pt[0].x, pt[0].y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
            set_text(ui.btn_ok.get(), "Terminer");
            set_text(ui.chk_launch.get(), "Lancer RustNav maintenant");
            let _ = EnableWindow(ui.btn_ok.get(), true);
            let _ = SetFocus(Some(ui.btn_ok.get()));
            let _ = InvalidateRect(Some(hwnd), None, true);
        } else {
            let err = LAST_ERROR.lock().unwrap().clone();
            set_text(ui.status.get(), "L'installation a échoué.");
            let _ = ShowWindow(ui.progress.get(), SW_HIDE);
            let _ = EnableWindow(ui.btn_ok.get(), true);
            let _ = EnableWindow(ui.btn_cancel.get(), true);
            let _ = EnableWindow(ui.chk_desktop.get(), true);
            set_text(ui.btn_ok.get(), "Réessayer");
            msgbox(Some(hwnd), &format!("L'installation a échoué :\n\n{err}"), MB_OK | MB_ICONERROR);
        }
    });
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CREATE => {
                create_controls(hwnd);
                apply_fonts_and_layout(hwnd, GetDpiForWindow(hwnd).max(96));
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                apply_fonts_and_layout(hwnd, ((wp.0 >> 16) & 0xFFFF) as u32);
                if UI.with(|ui| ui.finished.get()) {
                    on_done(hwnd, true);
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                paint(hwnd);
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC => {
                let hdc = HDC(wp.0 as *mut c_void);
                let ctl = HWND(lp.0 as *mut c_void);
                UI.with(|ui| {
                    SetBkMode(hdc, TRANSPARENT);
                    SetBkColor(hdc, COLORREF(0x00FFFFFF));
                    let grey = ctl == ui.status.get() || ctl == ui.lbl_dir.get();
                    SetTextColor(hdc, COLORREF(if grey { 0x00555555 } else { 0x00201A17 }));
                    LRESULT(ui.white.get().0 as isize)
                })
            }
            WM_CTLCOLORBTN => UI.with(|ui| LRESULT(ui.band.get().0 as isize)),
            WM_COMMAND => {
                let id = (wp.0 & 0xFFFF) as i32;
                let code = ((wp.0 >> 16) & 0xFFFF) as u32;
                if code == BN_CLICKED as u32 || lp.0 == 0 {
                    match id {
                        ID_INSTALL => {
                            let (busy, finished) = UI.with(|ui| (ui.busy.get(), ui.finished.get()));
                            if finished {
                                if UI.with(|ui| is_checked(ui.chk_launch.get())) {
                                    launch(&install_dir());
                                }
                                let _ = DestroyWindow(hwnd);
                            } else if !busy {
                                start_install(hwnd);
                            }
                        }
                        ID_CANCEL => {
                            let _ = SendMessageW(hwnd, WM_CLOSE, None, None);
                        }
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_PROGRESS => {
                UI.with(|ui| {
                    SendMessageW(ui.progress.get(), PBM_SETPOS, Some(WPARAM(wp.0)), None);
                    set_text(ui.status.get(), STEPS[(lp.0 as usize).min(STEPS.len() - 1)]);
                });
                LRESULT(0)
            }
            WM_DONE => {
                on_done(hwnd, wp.0 == 1);
                LRESULT(0)
            }
            WM_CLOSE => {
                if !UI.with(|ui| ui.busy.get()) {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

unsafe fn child(parent: HWND, class: PCWSTR, text: &str, style: WINDOW_STYLE, ex: WINDOW_EX_STYLE, id: i32) -> HWND {
    let hinst = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
    CreateWindowExW(
        ex,
        class,
        &HSTRING::from(text),
        WS_CHILD | WS_VISIBLE | style,
        0,
        0,
        10,
        10,
        Some(parent),
        Some(HMENU(id as isize as *mut c_void)),
        hinst,
        None,
    )
    .unwrap_or_default()
}

unsafe fn create_controls(hwnd: HWND) {
    UI.with(|ui| {
        ui.white.set(CreateSolidBrush(COLORREF(0x00FFFFFF)));
        ui.band.set(CreateSolidBrush(COLORREF(0x00F3F3F3)));
        ui.lbl_dir.set(child(hwnd, w!("STATIC"), "Dossier d'installation :", WINDOW_STYLE(0), WINDOW_EX_STYLE(0), -1));
        ui.edit_dir.set(child(
            hwnd,
            w!("EDIT"),
            &install_dir().display().to_string(),
            WS_TABSTOP | WINDOW_STYLE((ES_READONLY | ES_AUTOHSCROLL) as u32),
            WS_EX_CLIENTEDGE,
            100,
        ));
        ui.chk_desktop.set(child(hwnd, w!("BUTTON"), "Créer un raccourci sur le bureau", WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32), WINDOW_EX_STYLE(0), ID_DESKTOP));
        ui.chk_launch.set(child(hwnd, w!("BUTTON"), "Lancer RustNav à la fin", WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32), WINDOW_EX_STYLE(0), ID_LAUNCH));
        ui.status.set(child(hwnd, w!("STATIC"), "Cliquez sur « Installer » pour commencer. Aucun droit administrateur n'est nécessaire.", WINDOW_STYLE(0x80) /* SS_NOPREFIX */, WINDOW_EX_STYLE(0), -1));
        ui.progress.set(child(hwnd, PROGRESS_CLASSW, "", WINDOW_STYLE(0), WINDOW_EX_STYLE(0), -1));
        let _ = ShowWindow(ui.progress.get(), SW_HIDE);
        ui.btn_ok.set(child(hwnd, w!("BUTTON"), "Installer", WS_TABSTOP | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32), WINDOW_EX_STYLE(0), ID_INSTALL));
        ui.btn_cancel.set(child(hwnd, w!("BUTTON"), "Annuler", WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32), WINDOW_EX_STYLE(0), ID_CANCEL));
        SendMessageW(ui.chk_desktop.get(), BM_SETCHECK, Some(WPARAM(BST_CHECKED.0 as usize)), None);
        SendMessageW(ui.chk_launch.get(), BM_SETCHECK, Some(WPARAM(BST_CHECKED.0 as usize)), None);
    });
}

fn run_gui() -> i32 {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_STANDARD_CLASSES | ICC_PROGRESS_CLASS };
        let _ = InitCommonControlsEx(&icc);
        let hinst = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0)).unwrap_or_default();
        let class = w!("RustNavSetupWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hIcon: load_icon(GetSystemMetrics(SM_CXICON)),
            hIconSm: load_icon(GetSystemMetrics(SM_CXSMICON)),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let dpi = GetDpiForSystem().max(96);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let ex = WS_EX_CONTROLPARENT;
        let mut rc = RECT { left: 0, top: 0, right: sc(BASE_W, dpi), bottom: sc(BASE_H, dpi) };
        let _ = AdjustWindowRectExForDpi(&mut rc, style, false, ex, dpi);
        let (ww, wh) = (rc.right - rc.left, rc.bottom - rc.top);
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut work as *mut RECT as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let x = work.left + ((work.right - work.left) - ww) / 2;
        let y = work.top + ((work.bottom - work.top) - wh) / 2;
        let title = HSTRING::from(format!("Installer RustNav {VERSION}"));
        let Ok(hwnd) = CreateWindowExW(ex, class, &title, style, x, y, ww, wh, None, None, Some(hinst), None) else {
            return 1;
        };
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = UpdateWindow(hwnd);
        let _ = SetForegroundWindow(hwnd);
        UI.with(|ui| {
            let _ = SetFocus(Some(ui.btn_ok.get()));
        });

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if !IsDialogMessageW(hwnd, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        CoUninitialize();
    }
    0
}

fn run_silent(desktop: bool, launch_after: bool) -> i32 {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    if !ensure_not_running(None, true) {
        log("échec : RustNav est en cours d'exécution");
        return 3;
    }
    let code = match do_install(desktop, &|_, _| {}) {
        Ok(dir) => {
            if launch_after {
                launch(&dir);
            }
            0
        }
        Err(e) => {
            log(&format!("échec : {e}"));
            1
        }
    };
    unsafe { CoUninitialize() };
    code
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).map(|a| a.to_lowercase()).collect();
    let has = |names: &[&str]| args.iter().any(|a| names.contains(&a.as_str()));
    let silent = has(&["/s", "-s", "--silent", "/silent"]);
    let code = if has(&["--uninstall", "/uninstall", "-uninstall"]) {
        run_uninstall(silent, has(&["--purge", "/purge"]))
    } else if silent {
        run_silent(!has(&["--no-desktop", "/nodesktop"]), has(&["--launch", "/launch"]))
    } else {
        run_gui()
    };
    std::process::exit(code);
}
