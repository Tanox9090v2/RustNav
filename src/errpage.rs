//! Pages d'erreur RustNav à la place de celles d'Edge / WebView2.
//!
//! La page intégrée du moteur est désactivée (`IsBuiltInErrorPageEnabled`) : un échec
//! laisse un document vide, que l'application remplace par `rnav://error`.

/// Navigation principale qui n'a rien pu afficher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
  pub url: String,
  pub kind: &'static str,
  pub code: String,
}

/// Type de page d'erreur pour un `COREWEBVIEW2_WEB_ERROR_STATUS` et un code HTTP (0 : aucune
/// réponse). `None` : rien à remplacer. Pour `"http"`, il faut encore que le moteur ait
/// affiché sa propre page d'erreur (réponse au corps vide).
pub fn kind_of(web_error_status: i32, http: i32) -> Option<&'static str> {
  // 14 : navigation annulée. 9 (ERR_ABORTED) sans erreur HTTP : navigation remplacée par une
  // autre, téléchargement, réponse 204, ou événement qui suit le véritable échec.
  if web_error_status == 14 || (web_error_status == 9 && http < 400) {
    return None;
  }
  if http >= 400 {
    return Some("http");
  }
  if http > 0 {
    return None; // Réponse reçue : la page est au moins partiellement affichée.
  }
  Some(match web_error_status {
    1..=5 => "cert",
    7 => "timeout",
    11 => "offline",
    12 => "refused",
    13 => "dns",
    _ => "generic",
  })
}

/// Nom du statut WebView2, affiché discrètement sur la page.
fn status_name(web_error_status: i32) -> &'static str {
  const NAMES: [&str; 19] = [
    "UNKNOWN",
    "CERTIFICATE_COMMON_NAME_IS_INCORRECT",
    "CERTIFICATE_EXPIRED",
    "CLIENT_CERTIFICATE_CONTAINS_ERRORS",
    "CERTIFICATE_REVOKED",
    "CERTIFICATE_IS_INVALID",
    "SERVER_UNREACHABLE",
    "TIMEOUT",
    "ERROR_HTTP_INVALID_SERVER_RESPONSE",
    "CONNECTION_ABORTED",
    "CONNECTION_RESET",
    "DISCONNECTED",
    "CANNOT_CONNECT",
    "HOST_NAME_NOT_RESOLVED",
    "OPERATION_CANCELED",
    "REDIRECT_FAILED",
    "UNEXPECTED_ERROR",
    "VALID_AUTHENTICATION_CREDENTIALS_REQUIRED",
    "VALID_PROXY_AUTHENTICATION_REQUIRED",
  ];
  usize::try_from(web_error_status).ok().and_then(|i| NAMES.get(i)).copied().unwrap_or("UNKNOWN")
}

/// Chemin relatif de la page d'erreur (à préfixer par l'adresse des pages internes).
pub fn query(f: &Failure) -> String {
  format!("error?u={}&k={}&s={}", urlencoding::encode(&f.url), f.kind, urlencoding::encode(&f.code))
}

/// URL d'origine d'une page d'erreur RustNav (pour la barre d'adresse, la session, les favoris).
pub fn original(url: &str) -> Option<String> {
  let q = ["rnav://error?", "rnav://localhost/error?", "http://rnav.localhost/error?"]
    .iter()
    .find_map(|p| url.strip_prefix(p))?;
  let q = q.split('#').next().unwrap_or("");
  let u = q.split('&').find_map(|p| p.strip_prefix("u="))?;
  let u = urlencoding::decode(u).ok()?.into_owned();
  let lower = u.to_ascii_lowercase();
  ["http://", "https://", "file://"].iter().any(|p| lower.starts_with(p)).then_some(u)
}

/// Désactive la page d'erreur du moteur et signale à `cb` les échecs d'affichage de la
/// navigation principale (les sous-cadres ont leurs propres événements, non suivis).
///
/// Le réglage ne couvre pas les réponses HTTP 4xx / 5xx au corps vide : le moteur affiche
/// alors quand même sa page, reconnue par `ContentLoading.IsErrorPage`. Un site qui a sa
/// propre page d'erreur n'a pas ce marqueur et la garde.
#[cfg(windows)]
pub fn install(wv: &wry::WebView, mut cb: impl FnMut(Failure) + 'static) {
  use std::cell::RefCell;
  use std::collections::{HashMap, HashSet};
  use std::rc::Rc;
  use webview2_com::{
    take_pwstr, ContentLoadingEventHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
  };
  use windows::core::{Interface, BOOL, PWSTR};
  use wry::WebViewExtWindows;

  #[derive(Default)]
  struct State {
    /// NavigationId -> URL demandée (mise à jour à chaque redirection).
    urls: HashMap<u64, String>,
    /// Navigations pour lesquelles le moteur charge sa page d'erreur.
    error_pages: HashSet<u64>,
  }

  let core = wv.webview();
  unsafe {
    // Un moteur trop ancien garde sa page : ne pas la doubler.
    if core.Settings().and_then(|s| s.SetIsBuiltInErrorPageEnabled(false)).is_err() {
      return;
    }
  }
  let state = Rc::new(RefCell::new(State::default()));

  let s = state.clone();
  let starting = NavigationStartingEventHandler::create(Box::new(move |_, args| {
    let Some(args) = args else { return Ok(()) };
    unsafe {
      let mut id = 0u64;
      args.NavigationId(&mut id)?;
      let mut uri = PWSTR::null();
      args.Uri(&mut uri)?;
      s.borrow_mut().urls.insert(id, take_pwstr(uri));
    }
    Ok(())
  }));

  let s = state.clone();
  let loading = ContentLoadingEventHandler::create(Box::new(move |_, args| {
    let Some(args) = args else { return Ok(()) };
    unsafe {
      let mut error = BOOL(0);
      args.IsErrorPage(&mut error)?;
      if error.as_bool() {
        let mut id = 0u64;
        args.NavigationId(&mut id)?;
        s.borrow_mut().error_pages.insert(id);
      }
    }
    Ok(())
  }));

  let completed = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
    let (Some(core), Some(args)) = (sender, args) else { return Ok(()) };
    unsafe {
      let mut id = 0u64;
      args.NavigationId(&mut id)?;
      let (tracked, error_page) = {
        let mut s = state.borrow_mut();
        (s.urls.remove(&id), s.error_pages.remove(&id))
      };
      let mut ok = BOOL(0);
      args.IsSuccess(&mut ok)?;
      if ok.as_bool() {
        return Ok(());
      }
      let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
      args.WebErrorStatus(&mut status)?;
      let mut http = 0i32;
      if let Ok(a) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
        let _ = a.HttpStatusCode(&mut http);
      }
      let Some(kind) = kind_of(status.0, http) else { return Ok(()) };
      if kind == "http" && !error_page {
        return Ok(());
      }
      let url = match tracked {
        Some(u) => u,
        None => {
          let mut uri = PWSTR::null();
          core.Source(&mut uri)?;
          take_pwstr(uri)
        }
      };
      // Jamais de page d'erreur pour la page d'erreur (ni les autres pages internes).
      if url.starts_with("http://rnav.localhost/") || url.starts_with("rnav:") || url == "about:blank" {
        return Ok(());
      }
      let code = if kind == "http" { http.to_string() } else { status_name(status.0).to_string() };
      cb(Failure { url, kind, code });
    }
    Ok(())
  }));

  let mut token = 0i64;
  unsafe {
    let _ = core.add_NavigationStarting(&starting, &mut token);
    let _ = core.add_ContentLoading(&loading, &mut token);
    let _ = core.add_NavigationCompleted(&completed, &mut token);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn kinds() {
    assert_eq!(kind_of(14, 0), None);
    assert_eq!(kind_of(14, 404), None);
    assert_eq!(kind_of(9, 200), None);
    assert_eq!(kind_of(9, 0), None);
    assert_eq!(kind_of(0, 204), None);
    assert_eq!(kind_of(0, 404), Some("http"));
    assert_eq!(kind_of(8, 503), Some("http"));
    assert_eq!(kind_of(2, 0), Some("cert"));
    assert_eq!(kind_of(7, 0), Some("timeout"));
    assert_eq!(kind_of(11, 0), Some("offline"));
    assert_eq!(kind_of(12, 0), Some("refused"));
    assert_eq!(kind_of(13, 0), Some("dns"));
    assert_eq!(kind_of(0, 0), Some("generic"));
    assert_eq!(status_name(13), "HOST_NAME_NOT_RESOLVED");
    assert_eq!(status_name(-1), "UNKNOWN");
  }

  #[test]
  fn query_roundtrip() {
    let f = Failure { url: "https://exemple.fr/a b?x=1&y=é#z".into(), kind: "dns", code: "HOST_NAME_NOT_RESOLVED".into() };
    let q = query(&f);
    assert!(q.starts_with("error?u=https%3A%2F%2F") && q.ends_with("&k=dns&s=HOST_NAME_NOT_RESOLVED"));
    for base in ["rnav://", "rnav://localhost/", "http://rnav.localhost/"] {
      assert_eq!(original(&format!("{base}{q}")).as_deref(), Some(f.url.as_str()));
    }
  }

  #[test]
  fn original_rejects() {
    assert_eq!(original("http://rnav.localhost/error?k=game"), None);
    assert_eq!(original("http://rnav.localhost/error?u=javascript%3Aalert(1)"), None);
    assert_eq!(original("https://exemple.fr/error?u=https%3A%2F%2Fa.fr"), None);
  }
}
