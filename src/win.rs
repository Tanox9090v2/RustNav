//! Fonctions spécifiques Windows / WebView2 : capture d'écran et extensions Chrome.
use webview2_com::{
  take_pwstr, BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
  CapturePreviewCompletedHandler, Microsoft::Web::WebView2::Win32::*,
  ProfileAddBrowserExtensionCompletedHandler, ProfileGetBrowserExtensionsCompletedHandler,
};
use windows::core::{Interface, BOOL, HSTRING, PWSTR};
use windows::Win32::System::Com::{IStream, StructuredStorage::CreateStreamOnHGlobal, STATSTG, STATFLAG_NONAME, STREAM_SEEK_SET};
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
