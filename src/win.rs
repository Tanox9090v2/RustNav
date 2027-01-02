//! Fonctions spécifiques Windows / WebView2 : capture d'écran, extensions Chrome et sélecteur de fichiers natif.
use webview2_com::{
  take_pwstr, BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
  CapturePreviewCompletedHandler, DownloadStartingEventHandler, NewWindowRequestedEventHandler, WindowCloseRequestedEventHandler, Microsoft::Web::WebView2::Win32::*,
  ProfileAddBrowserExtensionCompletedHandler, ProfileGetBrowserExtensionsCompletedHandler,
};
use windows::core::{Interface, BOOL, HRESULT, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
  CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IStream,
  StructuredStorage::CreateStreamOnHGlobal, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
  COINIT_DISABLE_OLE1DDE, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
};
use windows::Win32::UI::Controls::Dialogs::{
  CommDlgExtendedError, GetOpenFileNameW, OPENFILENAMEW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
  OFN_PATHMUSTEXIST,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
  FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, FOS_FILEMUSTEXIST,
  FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use wry::{WebView, WebViewExtWindows};

fn read_stream(stream: &IStream) -> Vec<u8> {
  unsafe {
    let mut st = STATSTG::default();
    if stream.Stat(&mut st, STATFLAG_NONAME).is_err() {
      return vec![];
    }
    let size = st.cbSize as usize;
    let _ = stream.Seek(0, STREAM_SEEK_SET, None);
    let mut buf = vec![0u8; size];
    let mut read = 0u32;
    let _ = stream.Read(buf.as_mut_ptr() as _, size as u32, Some(&mut read));
    buf.truncate(read as usize);
    buf
  }
}

/// Téléchargements en cours (objets COM : thread de l'interface uniquement).
struct Dl {
  path: String,
  op: ICoreWebView2DownloadOperation,
}
thread_local! {
  static DOWNLOADS: std::cell::RefCell<(u64, std::collections::HashMap<u64, Dl>)> = Default::default();
}

/// À appeler après la construction de la WebView : le chemin final est déjà choisi par wry.
pub fn on_download(wv: &WebView, mut cb: impl FnMut(u64, String, std::path::PathBuf) + 'static) {
  let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
    let Some(args) = args else { return Ok(()) };
    unsafe {
      let mut cancel = BOOL(0);
      args.Cancel(&mut cancel)?;
      if cancel.as_bool() {
        return Ok(());
      }
      let op = args.DownloadOperation()?;
      let mut uri = PWSTR::null();
      op.Uri(&mut uri)?;
      let mut p = PWSTR::null();
      args.ResultFilePath(&mut p)?;
      let first = std::path::PathBuf::from(take_pwstr(p));
      // Deux téléchargements simultanés du même nom : le premier fichier n'existe pas encore.
      let taken = |p: &std::path::Path| DOWNLOADS.with(|d| d.borrow().1.values().any(|x| std::path::Path::new(&x.path) == p));
      let mut path = first.clone();
      let mut n = 1;
      while taken(&path) || (n > 1 && path.exists()) {
        let stem = first.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let ext = first.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        path = first.with_file_name(format!("{stem} ({n}){ext}"));
        n += 1;
      }
      if path != first {
        args.SetResultFilePath(&HSTRING::from(path.as_os_str()))?;
      }
      let key = DOWNLOADS.with(|d| {
        let mut d = d.borrow_mut();
        d.0 += 1;
        let key = d.0;
        d.1.insert(key, Dl { path: path.to_string_lossy().to_string(), op });
        key
      });
      cb(key, take_pwstr(uri), path);
    }
    Ok(())
  }));
  unsafe {
    if let Ok(w) = wv.webview().cast::<ICoreWebView2_4>() {
      let mut token = Default::default();
      let _ = w.add_DownloadStarting(&handler, &mut token);
    }
  }
}

fn download_op(key: u64) -> Option<ICoreWebView2DownloadOperation> {
  DOWNLOADS.with(|d| d.borrow().1.get(&key).map(|x| x.op.clone()))
}

/// (état, octets reçus, taille totale ou 0 si inconnue)
pub fn download_info(key: u64) -> Option<(&'static str, u64, u64)> {
  let op = download_op(key)?;
  unsafe {
    let (mut got, mut total) = (0i64, 0i64);
    let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
    op.BytesReceived(&mut got).ok()?;
    let _ = op.TotalBytesToReceive(&mut total);
    op.State(&mut state).ok()?;
    let state = if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
      "done"
    } else if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
      "progress"
    } else {
      let mut why = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
      let _ = op.InterruptReason(&mut why);
      if why == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED {
        "paused"
      } else if why == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED {
        "canceled"
      } else {
        "failed"
      }
    };
    Some((state, got.max(0) as u64, total.max(0) as u64))
  }
}

pub fn download_control(key: u64, action: &str) {
  let Some(op) = download_op(key) else { return };
  unsafe {
    let _ = match action {
      "pause" => op.Pause(),
      "resume" => op.Resume(),
      _ => op.Cancel(),
    };
  }
}

pub fn download_forget(key: u64) {
  DOWNLOADS.with(|d| d.borrow_mut().1.remove(&key));
}

/// Explorateur ouvert avec le fichier sélectionné.
pub fn show_in_folder(path: &std::path::Path) {
  use std::os::windows::process::CommandExt;
  let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
}

/// Sélecteur de dossier natif.
pub fn pick_folder(parent_hwnd: isize, title: &str) -> Option<std::path::PathBuf> {
  unsafe {
    let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    let _guard = ComGuard(hr.is_ok());
    let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
    let opts = dlg.GetOptions().unwrap_or_default();
    let _ = dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR);
    let _ = dlg.SetTitle(&HSTRING::from(title));
    let owner = (parent_hwnd != 0).then(|| HWND(parent_hwnd as *mut core::ffi::c_void));
    dlg.Show(owner).ok()?;
    let item = dlg.GetResult().ok()?;
    let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let path = pwstr.to_string().ok();
    CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
    path.map(std::path::PathBuf::from)
  }
}

// Fenêtres demandées par une page (window.open), en attente de leur onglet.
thread_local! {
  static WINDOWS: std::cell::RefCell<(u64, std::collections::HashMap<u64, (ICoreWebView2NewWindowRequestedEventArgs, ICoreWebView2Deferral)>)> = Default::default();
}

/// Aucune fenêtre Edge : chaque demande est mise en attente puis ouverte en onglet (`adopt_window`).
pub fn on_new_window(wv: &WebView, mut cb: impl FnMut(u64, String) + 'static) {
  let handler = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
    let Some(args) = args else { return Ok(()) };
    unsafe {
      let mut uri = PWSTR::null();
      args.Uri(&mut uri)?;
      args.SetHandled(true)?;
      let deferral = args.GetDeferral()?;
      let key = WINDOWS.with(|w| {
        let mut w = w.borrow_mut();
        w.0 += 1;
        let key = w.0;
        w.1.insert(key, (args, deferral));
        key
      });
      cb(key, take_pwstr(uri));
    }
    Ok(())
  }));
  unsafe {
    let mut token = Default::default();
    let _ = wv.webview().add_NewWindowRequested(&handler, &mut token);
  }
}

/// Rattache la fenêtre en attente à `view` (qui garde `window.opener`, pour les connexions) ;
/// `None` : demande abandonnée.
pub fn adopt_window(key: u64, view: Option<&WebView>) {
  let Some((args, deferral)) = WINDOWS.with(|w| w.borrow_mut().1.remove(&key)) else { return };
  unsafe {
    if let Some(v) = view {
      let _ = args.SetNewWindow(&v.webview());
    }
    let _ = deferral.Complete();
  }
}

/// `window.close()` d'une page ouverte par script.
pub fn on_close_requested(wv: &WebView, mut cb: impl FnMut() + 'static) {
  let handler = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
    cb();
    Ok(())
  }));
  unsafe {
    let mut token = Default::default();
    let _ = wv.webview().add_WindowCloseRequested(&handler, &mut token);
  }
}

/// Capture JPEG du contenu de la WebView (asynchrone, thread UI).
pub fn capture(wv: &WebView, done: impl FnOnce(Vec<u8>) + 'static) -> bool {
  unsafe {
    let Ok(stream) = CreateStreamOnHGlobal(Default::default(), true) else { return false };
    let s2 = stream.clone();
    let handler = CapturePreviewCompletedHandler::create(Box::new(move |res| {
      done(if res.is_ok() { read_stream(&s2) } else { vec![] });
      Ok(())
    }));
    wv.webview()
      .CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG, &stream, &handler)
      .is_ok()
  }
}

/// Son en cours de lecture (vidéo, musique, appel, flux de jeu).
pub fn playing_audio(wv: &WebView) -> bool {
  unsafe {
    let Ok(w) = wv.webview().cast::<ICoreWebView2_8>() else { return false };
    let mut on = BOOL::default();
    w.IsDocumentPlayingAudio(&mut on).is_ok() && on.as_bool()
  }
}

pub fn set_memory_low(wv: &WebView, low: bool) {
  unsafe {
    if let Ok(w) = wv.webview().cast::<ICoreWebView2_19>() {
      let _ = w.SetMemoryUsageTargetLevel(if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL });
    }
  }
}

/// Suspend une WebView masquée ; sans effet si le moteur refuse (page visible, outils ouverts…).
pub fn suspend(wv: &WebView) {
  unsafe {
    if let Ok(w) = wv.webview().cast::<ICoreWebView2_3>() {
      let _ = w.TrySuspend(&webview2_com::TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))));
    }
  }
}

pub fn resume(wv: &WebView) {
  unsafe {
    if let Ok(w) = wv.webview().cast::<ICoreWebView2_3>() {
      let _ = w.Resume();
    }
  }
}

pub fn clear_browsing(wv: &WebView, cookies: bool, cache: bool) {
  let mut kinds = 0;
  if cookies {
    kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES.0 | COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE.0;
  }
  if cache {
    kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0 | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0;
  }
  unsafe {
    if let Ok(p) = wv.webview().cast::<ICoreWebView2_13>().and_then(|w| w.Profile()).and_then(|p| p.cast::<ICoreWebView2Profile2>()) {
      let done = webview2_com::ClearBrowsingDataCompletedHandler::create(Box::new(|_| Ok(())));
      let _ = p.ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS(kinds), &done);
    }
  }
}

fn profile(wv: &WebView) -> windows::core::Result<ICoreWebView2Profile7> {
  unsafe { wv.webview().cast::<ICoreWebView2_13>()?.Profile()?.cast::<ICoreWebView2Profile7>() }
}

#[derive(Clone, Debug)]
pub struct ExtInfo {
  pub id: String,
  pub name: String,
  pub enabled: bool,
}

fn ext_info(e: &ICoreWebView2BrowserExtension) -> ExtInfo {
  unsafe {
    let mut id = PWSTR::null();
    let mut name = PWSTR::null();
    let mut en = BOOL(0);
    let _ = e.Id(&mut id);
    let _ = e.Name(&mut name);
    let _ = e.IsEnabled(&mut en);
    ExtInfo { id: take_pwstr(id), name: take_pwstr(name), enabled: en.as_bool() }
  }
}

fn with_list(wv: &WebView, f: impl FnOnce(Vec<ICoreWebView2BrowserExtension>) + 'static) {
  let Ok(p) = profile(wv) else {
    f(vec![]);
    return;
  };
  let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |_, list| {
    let mut v = vec![];
    if let Some(list) = list {
      unsafe {
        let mut n = 0u32;
        let _ = list.Count(&mut n);
        for i in 0..n {
          if let Ok(e) = list.GetValueAtIndex(i) {
            v.push(e);
          }
        }
      }
    }
    f(v);
    Ok(())
  }));
  unsafe {
    let _ = p.GetBrowserExtensions(&handler);
  }
}

pub fn list_extensions(wv: &WebView, done: impl FnOnce(Vec<ExtInfo>) + 'static) {
  with_list(wv, move |v| done(v.iter().map(ext_info).collect()));
}

pub fn add_extension(wv: &WebView, path: &std::path::Path, done: impl FnOnce(Result<ExtInfo, String>) + 'static) {
  let p = match profile(wv) {
    Ok(p) => p,
    Err(e) => return done(Err(format!("Extensions non supportées par ce WebView2 : {}", e))),
  };
  // Le rappel doit être appelé exactement une fois, y compris si l'appel échoue immédiatement.
  let done = std::rc::Rc::new(std::cell::RefCell::new(Some(done)));
  let d2 = done.clone();
  let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |res, ext| {
    if let Some(done) = d2.borrow_mut().take() {
      match (res, ext) {
        (Ok(()), Some(e)) => done(Ok(ext_info(&e))),
        (Err(e), _) => done(Err(e.message().to_string())),
        _ => done(Err("échec inconnu".into())),
      }
    }
    Ok(())
  }));
  unsafe {
    if let Err(e) = p.AddBrowserExtension(&HSTRING::from(path), &handler) {
      if let Some(done) = done.borrow_mut().take() {
        done(Err(e.message().to_string()));
      }
    }
  }
}

/// Retire l'extension du profil ; `done` reçoit son nom (si elle était présente).
pub fn remove_extension(wv: &WebView, id: String, done: impl FnOnce(Option<String>) + 'static) {
  with_list(wv, move |v| {
    if let Some(e) = v.iter().find(|e| ext_info(e).id == id) {
      let name = ext_info(e).name;
      let done = std::rc::Rc::new(std::cell::RefCell::new(Some(done)));
      let d2 = done.clone();
      let n2 = name.clone();
      let h = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |_| {
        if let Some(done) = d2.borrow_mut().take() {
          done(Some(n2.clone()));
        }
        Ok(())
      }));
      unsafe {
        if e.Remove(&h).is_err() {
          if let Some(done) = done.borrow_mut().take() {
            done(Some(name));
          }
        }
      }
    } else {
      done(None);
    }
  });
}

pub fn enable_extension(wv: &WebView, id: String, enable: bool, done: impl FnOnce() + 'static) {
  with_list(wv, move |v| {
    if let Some(e) = v.iter().find(|e| ext_info(e).id == id) {
      let h = BrowserExtensionEnableCompletedHandler::create(Box::new(move |_| {
        done();
        Ok(())
      }));
      unsafe {
        let _ = e.Enable(enable, &h);
      }
    } else {
      done();
    }
  });
}

pub fn can_go(wv: &WebView) -> (bool, bool) {
  unsafe {
    let core = wv.webview();
    let mut b = BOOL(0);
    let mut f = BOOL(0);
    let _ = core.CanGoBack(&mut b);
    let _ = core.CanGoForward(&mut f);
    (b.as_bool(), f.as_bool())
  }
}

/// Plein écran HTML5 (vidéos YouTube, etc.).
/// Processus du moteur arrêté ou bloqué (sans cela, la fenêtre reste vide).
pub fn on_process_failed(wv: &WebView, mut cb: impl FnMut(i32) + 'static) {
  let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(move |_, args| {
    if let Some(a) = args {
      let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
      unsafe {
        let _ = a.ProcessFailedKind(&mut kind);
      }
      cb(kind.0);
    }
    Ok(())
  }));
  let mut token = 0i64;
  unsafe {
    let _ = wv.webview().add_ProcessFailed(&handler, &mut token);
  }
}

pub fn reload(wv: &WebView) {
  unsafe {
    let _ = wv.webview().Reload();
  }
}

pub fn on_fullscreen(wv: &WebView, mut cb: impl FnMut(bool) + 'static) {
  use webview2_com::ContainsFullScreenElementChangedEventHandler;
  let handler = ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
    if let Some(s) = sender {
      let mut b = BOOL(0);
      unsafe {
        let _ = s.ContainsFullScreenElement(&mut b);
      }
      cb(b.as_bool());
    }
    Ok(())
  }));
  let mut token = 0i64;
  unsafe {
    let _ = wv.webview().add_ContainsFullScreenElementChanged(&handler, &mut token);
  }
}

/// Ajoute « Traduire la page / la sélection » au menu contextuel natif des pages web.
/// `pick` reçoit `(Some(url), None)` pour la page ou `(None, Some(texte))` pour la sélection.
pub fn on_context_menu(wv: &WebView, lang: Arc<Mutex<String>>, pick: impl Fn(Option<String>, Option<String>) + 'static) {
  use webview2_com::{ContextMenuRequestedEventHandler, CustomItemSelectedEventHandler};
  let pick = Rc::new(pick);
  let core = wv.webview();
  let (Ok(menu_core), Ok(env)) = (
    core.cast::<ICoreWebView2_11>(),
    core.cast::<ICoreWebView2_2>().and_then(|c| unsafe { c.Environment() }).and_then(|e| e.cast::<ICoreWebView2Environment9>()),
  ) else {
    return; // Runtime WebView2 trop ancien : menu natif seul.
  };
  let handler = ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
    let Some(args) = args else { return Ok(()) };
    unsafe {
      let target = args.ContextMenuTarget()?;
      let mut s = PWSTR::null();
      target.PageUri(&mut s)?;
      let url = take_pwstr(s);
      if !crate::translate::is_web(&url) {
        return Ok(());
      }
      let mut has = BOOL(0);
      target.HasSelection(&mut has)?;
      let mut selection = String::new();
      if has.as_bool() {
        let mut s = PWSTR::null();
        target.SelectionText(&mut s)?;
        selection = take_pwstr(s);
      }
      let name = crate::translate::lang_name(&lang.lock().map(|l| l.clone()).unwrap_or_default());
      let items = args.MenuItems()?;
      let mut count = 0u32;
      items.Count(&mut count)?;
      let add = |index: u32, label: String, kind: COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND, choice: Option<(Option<String>, Option<String>)>| -> windows::core::Result<()> {
        let item = env.CreateContextMenuItem(&HSTRING::from(label), None, kind)?;
        if let Some(choice) = choice {
          let pick = pick.clone();
          let selected = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
            pick(choice.0.clone(), choice.1.clone());
            Ok(())
          }));
          let mut token = 0i64;
          item.add_CustomItemSelected(&selected, &mut token)?;
        }
        items.InsertValueAtIndex(index, &item)
      };
      let mut at = count;
      add(at, String::new(), COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR, None)?;
      at += 1;
      if !selection.trim().is_empty() {
        add(at, format!("Traduire la sélection en {name}"), COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND, Some((None, Some(selection))))?;
        at += 1;
      }
      add(at, format!("Traduire la page en {name}"), COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND, Some((Some(url), None)))?;
    }
    Ok(())
  }));
  let mut token = 0i64;
  unsafe {
    let _ = menu_core.add_ContextMenuRequested(&handler, &mut token);
  }
}

/// Verrouille le zoom de la barre Chrome à 100 % (1.0) pour éviter tout décalage ou rognage de la barre de favoris.
pub fn lock_zoom_100(wv: &WebView) {
  use webview2_com::ZoomFactorChangedEventHandler;
  let ctrl = wv.controller();
  unsafe {
    let _ = ctrl.SetZoomFactor(1.0);
    let handler = ZoomFactorChangedEventHandler::create(Box::new(move |sender, _| {
      if let Some(c) = sender {
        let mut z = 1.0f64;
        if c.ZoomFactor(&mut z).is_ok() && (z - 1.0).abs() > 0.001 {
          let _ = c.SetZoomFactor(1.0);
        }
      }
      Ok(())
    }));
    let mut tok = 0i64;
    let _ = ctrl.add_ZoomFactorChanged(&handler, &mut tok);
  }
}

struct ComGuard(bool);

impl Drop for ComGuard {
  fn drop(&mut self) {
    if self.0 {
      unsafe { CoUninitialize() };
    }
  }
}

unsafe fn pick_file_vista(
  parent_hwnd: isize,
  title: &str,
  filters: &[(&str, &str)],
  default_dir: Option<&std::path::Path>,
) -> Result<Option<std::path::PathBuf>, String> {
  let dlg: IFileOpenDialog =
    CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
  let opts = dlg.GetOptions().unwrap_or_default();
  let _ = dlg.SetOptions(opts | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR);
  let h_title = HSTRING::from(title);
  let _ = dlg.SetTitle(&h_title);

  let owned_specs: Vec<(HSTRING, HSTRING)> =
    filters.iter().map(|(n, s)| (HSTRING::from(*n), HSTRING::from(*s))).collect();
  let specs: Vec<COMDLG_FILTERSPEC> = owned_specs
    .iter()
    .map(|(n, s)| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(s.as_ptr()) })
    .collect();
  if !specs.is_empty() {
    let _ = dlg.SetFileTypes(&specs);
    let _ = dlg.SetFileTypeIndex(1);
  }

  if let Some(dir) = default_dir.filter(|d| d.is_dir()) {
    let h_dir = HSTRING::from(dir.as_os_str());
    if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&h_dir, None) {
      let _ = dlg.SetDefaultFolder(&folder);
    }
  }

  let owner = if parent_hwnd != 0 {
    Some(HWND(parent_hwnd as *mut core::ffi::c_void))
  } else {
    None
  };
  match dlg.Show(owner) {
    Ok(()) => {}
    Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
    Err(e) => return Err(e.to_string()),
  }

  let item = dlg.GetResult().map_err(|e| e.to_string())?;
  let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).map_err(|e| e.to_string())?;
  let path_res = pwstr.to_string().map_err(|e| e.to_string());
  CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
  path_res.map(|p| Some(std::path::PathBuf::from(p)))
}

unsafe fn pick_file_legacy(
  parent_hwnd: isize,
  title: &str,
  filters: &[(&str, &str)],
  default_dir: Option<&std::path::Path>,
) -> Result<Option<std::path::PathBuf>, String> {
  let mut filter_buf: Vec<u16> = Vec::new();
  for (name, spec) in filters {
    filter_buf.extend(name.encode_utf16());
    filter_buf.push(0);
    filter_buf.extend(spec.encode_utf16());
    filter_buf.push(0);
  }
  filter_buf.push(0);

  let title_buf: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
  let dir_buf: Vec<u16> = default_dir
    .filter(|d| d.is_dir())
    .map(|d| d.as_os_str().to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect())
    .unwrap_or_default();
  let mut file_buf: Vec<u16> = vec![0u16; 32768];

  let mut ofn = OPENFILENAMEW::default();
  ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
  ofn.hwndOwner = if parent_hwnd != 0 {
    HWND(parent_hwnd as *mut core::ffi::c_void)
  } else {
    HWND::default()
  };
  if !filter_buf.is_empty() {
    ofn.lpstrFilter = PCWSTR(filter_buf.as_ptr());
    ofn.nFilterIndex = 1;
  }
  ofn.lpstrFile = PWSTR(file_buf.as_mut_ptr());
  ofn.nMaxFile = file_buf.len() as u32;
  if !dir_buf.is_empty() {
    ofn.lpstrInitialDir = PCWSTR(dir_buf.as_ptr());
  }
  ofn.lpstrTitle = PCWSTR(title_buf.as_ptr());
  ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

  if GetOpenFileNameW(&mut ofn).as_bool() {
    let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    Ok(Some(std::path::PathBuf::from(String::from_utf16_lossy(&file_buf[..end]))))
  } else {
    let err = CommDlgExtendedError();
    if err.0 == 0 {
      Ok(None)
    } else {
      Err(format!("GetOpenFileNameW failed (0x{:x})", err.0))
    }
  }
}

/// Ouvre l'Explorateur de fichiers Windows natif (`IFileOpenDialog`, avec repli `GetOpenFileNameW`).
pub fn pick_file(parent_hwnd: isize, accept: &str) -> Result<Option<std::path::PathBuf>, String> {
  let acc = accept.to_ascii_lowercase();
  let (title, filters, use_downloads): (&str, &[(&str, &str)], bool) = if acc.contains("csv") {
    ("Choisir un fichier CSV", &[("Fichiers CSV (*.csv)", "*.csv"), ("Tous les fichiers (*.*)", "*.*")], true)
  } else if acc.contains("html") || acc.contains("htm") {
    ("Choisir un fichier HTML", &[("Fichiers HTML (*.html;*.htm)", "*.html;*.htm"), ("Tous les fichiers (*.*)", "*.*")], true)
  } else if acc.contains("image") {
    (
      "Choisir une image",
      &[
        ("Images (*.png;*.jpg;*.jpeg;*.webp;*.gif;*.bmp;*.svg)", "*.png;*.jpg;*.jpeg;*.webp;*.gif;*.bmp;*.svg"),
        ("Tous les fichiers (*.*)", "*.*"),
      ],
      false,
    )
  } else {
    ("Choisir un fichier", &[("Tous les fichiers (*.*)", "*.*")], false)
  };
  let default_dir = if use_downloads { dirs::download_dir() } else { None };
  unsafe {
    let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    let _guard = ComGuard(hr.is_ok());
    match pick_file_vista(parent_hwnd, title, filters, default_dir.as_deref()) {
      Ok(res) => Ok(res),
      Err(_) => pick_file_legacy(parent_hwnd, title, filters, default_dir.as_deref()),
    }
  }
}
