//! Bouclier : blocage des publicités et traqueurs avec le moteur de Brave (crate `adblock`).
//!
//! Listes EasyList, EasyPrivacy et Liste FR téléchargées dans `<données>/shield`, moteur construit
//! sur un thread dédié et mis en cache (`engine.dat`). Tant qu'il n'est pas prêt, rien n'est bloqué.

use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, SystemTime};

const LISTS: [(&str, &str); 3] = [
  ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
  ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt"),
  ("liste_fr.txt", "https://easylist-downloads.adblockplus.org/liste_fr.txt"),
];
const CACHE: &str = "engine.dat";
const MAX_AGE: Duration = Duration::from_secs(4 * 24 * 3600);
const MAX_LIST: u64 = 16 * 1024 * 1024;

static ENABLED: AtomicBool = AtomicBool::new(true);
static BLOCKED: AtomicU64 = AtomicU64::new(0);
static ENGINE: RwLock<Option<Engine>> = RwLock::new(None);
static WORKER: OnceLock<std::thread::Thread> = OnceLock::new();

/// À appeler une fois au démarrage. Rend la main immédiatement ; désactivé, rien n'est chargé
/// ni téléchargé avant la réactivation.
pub fn init(enabled: bool) {
  ENABLED.store(enabled, Ordering::Relaxed);
  if WORKER.get().is_some() {
    return;
  }
  let spawned = std::thread::Builder::new().name("shield".into()).spawn(|| worker(crate::store::data_dir().join("shield")));
  if let Ok(h) = spawned {
    let _ = WORKER.set(h.thread().clone());
  }
}

/// Effet immédiat sur les requêtes ; les masquages déjà posés disparaissent au rechargement.
pub fn set_enabled(on: bool) {
  ENABLED.store(on, Ordering::Relaxed);
  if on {
    if let Some(t) = WORKER.get() {
      t.unpark();
    }
  }
}

pub fn enabled() -> bool {
  ENABLED.load(Ordering::Relaxed)
}

/// Requêtes bloquées depuis le lancement.
pub fn blocked_count() -> u64 {
  BLOCKED.load(Ordering::Relaxed)
}

/// Les listes sont chargées : le blocage est réellement actif.
pub fn ready() -> bool {
  ENGINE.read().map(|e| e.is_some()).unwrap_or(false)
}

// ---------------------------------------------------------------- Listes et moteur

fn worker(dir: PathBuf) {
  while !enabled() {
    std::thread::park();
  }
  let _ = fs::create_dir_all(&dir);
  if let Some(e) = load_cache(&dir) {
    publish(e);
  }
  loop {
    let mut failed = false;
    if enabled() {
      let mut changed = false;
      for (name, url) in LISTS {
        let path = dir.join(name);
        if stale(&path) {
          match download(url, &path) {
            Ok(()) => changed = true,
            Err(e) => {
              failed = true;
              eprintln!("bouclier : {name} : {e}");
            }
          }
        }
      }
      if changed || !ready() {
        if let Some(e) = build(&dir) {
          let _ = write_atomic(&dir.join(CACHE), &e.serialize());
          publish(e);
        }
      }
    }
    // Hors ligne : nouvel essai dans 10 minutes.
    std::thread::park_timeout(Duration::from_secs(if failed { 600 } else { 6 * 3600 }));
  }
}

fn publish(engine: Engine) {
  if let Ok(mut slot) = ENGINE.write() {
    *slot = Some(engine);
  }
}

fn stale(path: &Path) -> bool {
  match fs::metadata(path).and_then(|m| m.modified()) {
    Ok(t) => SystemTime::now().duration_since(t).map(|age| age > MAX_AGE).unwrap_or(false),
    Err(_) => true,
  }
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
  let tmp = path.with_extension("tmp");
  fs::write(&tmp, data)?;
  fs::rename(&tmp, path)
}

fn download(url: &str, path: &Path) -> Result<(), String> {
  let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout(Duration::from_secs(90)).build();
  let resp = agent.get(url).call().map_err(|e| e.to_string())?;
  let mut data = Vec::new();
  resp.into_reader().take(MAX_LIST + 1).read_to_end(&mut data).map_err(|e| e.to_string())?;
  if data.len() as u64 > MAX_LIST {
    return Err("liste trop volumineuse".into());
  }
  // Refuse une page de portail captif à la place d'une liste.
  if !(data.starts_with(b"[Adblock") || data.starts_with(b"!")) {
    return Err("contenu inattendu".into());
  }
  write_atomic(path, &data).map_err(|e| e.to_string())
}

fn build(dir: &Path) -> Option<Engine> {
  let mut set = FilterSet::new(false);
  let mut any = false;
  for (name, _) in LISTS {
    if let Ok(text) = fs::read_to_string(dir.join(name)) {
      set.add_filter_list(text, ParseOptions::default());
      any = true;
    }
  }
  any.then(|| Engine::new_with_filter_set(set))
}

/// `None` si le cache manque, est plus ancien qu'une liste ou vient d'une autre version du moteur.
fn load_cache(dir: &Path) -> Option<Engine> {
  let path = dir.join(CACHE);
  let cached = fs::metadata(&path).ok()?.modified().ok()?;
  let newer = LISTS.iter().any(|(n, _)| fs::metadata(dir.join(n)).and_then(|m| m.modified()).map(|t| t > cached).unwrap_or(false));
  if newer {
    return None;
  }
  let mut engine = Engine::default();
  engine.deserialize(&fs::read(&path).ok()?).ok()?;
  Some(engine)
}

// ---------------------------------------------------------------- Décisions

fn web(url: &str) -> bool {
  ["http://", "https://", "ws://", "wss://"].iter().any(|p| url.starts_with(p))
}

/// Pages de RustNav et des extensions : jamais filtrées.
fn internal(url: &str) -> bool {
  ["rnav:", "chrome-extension:", "extension:", "edge:", "chrome:", "http://rnav.localhost", "https://rnav.localhost"]
    .iter()
    .any(|p| url.starts_with(p))
}

/// `kind` : type au sens Adblock (`script`, `image`, `sub_frame`, `xmlhttprequest`…).
fn decide(engine: &Engine, url: &str, source: &str, kind: &str) -> bool {
  if !web(url) || internal(url) || internal(source) {
    return false;
  }
  let source = if web(source) { source } else { "" };
  Request::new(url, source, kind, "get").map(|r| engine.check_network_request(&r).should_block()).unwrap_or(false)
}

fn should_block(url: &str, source: &str, kind: &str) -> bool {
  enabled() && ENGINE.read().ok().and_then(|e| e.as_ref().map(|e| decide(e, url, source, kind))).unwrap_or(false)
}

/// Une règle CSS par sélecteur : un sélecteur invalide ne fait pas tomber les autres.
fn css_rules<'a>(selectors: impl IntoIterator<Item = &'a String>) -> Vec<String> {
  selectors.into_iter().filter(|s| !s.contains(['{', '}'])).map(|s| format!("{s}{{display:none!important}}")).collect()
}

// ---------------------------------------------------------------- WebView2

#[cfg(windows)]
pub use webview::install;

#[cfg(windows)]
mod webview {
  use super::*;
  use std::cell::RefCell;
  use std::rc::Rc;
  use webview2_com::{
    take_pwstr, AddScriptToExecuteOnDocumentCreatedCompletedHandler, ContentLoadingEventHandler, DOMContentLoadedEventHandler,
    ExecuteScriptCompletedHandler, Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    WebResourceRequestedEventHandler,
  };
  use windows::core::{Interface, HSTRING, PWSTR};
  use windows::Win32::System::Com::IStream;
  use wry::{WebView, WebViewExtWindows};

  /// YouTube : retire les publicités des réponses du lecteur. Écrit à la main (pas issu des listes).
  const YOUTUBE: &str = r#"(()=>{
if(!/(^|\.)youtube(-nocookie)?\.com$/.test(location.hostname))return;
const K=['adPlacements','adSlots','playerAds','adBreakHeartbeatParams'];
const strip=o=>{if(o&&typeof o==='object')for(const k of K)if(k in o)delete o[k]};
const clean=o=>{strip(o);if(o&&typeof o==='object')strip(o.playerResponse);return o};
const parse=JSON.parse;JSON.parse=function(){return clean(parse.apply(this,arguments))};
const json=Response.prototype.json;Response.prototype.json=function(){return json.apply(this,arguments).then(clean)};
let v;Object.defineProperty(window,'ytInitialPlayerResponse',{configurable:true,get:()=>v,set:x=>{v=clean(x)}});
})()"#;

  const COLLECT: &str = "(()=>{const c=new Set(),i=new Set();for(const e of document.querySelectorAll('[class],[id]')){if(c.size+i.size>20000)break;if(e.id)i.add(String(e.id));for(const k of e.classList)c.add(k)}return[[...c],[...i]]})()";

  #[derive(Default)]
  struct Script {
    wanted: bool,
    id: Option<String>,
  }

  fn string(f: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> String {
    let mut p = PWSTR::null();
    if f(&mut p).is_err() {
      return String::new();
    }
    take_pwstr(p)
  }

  fn source(w: &ICoreWebView2) -> String {
    string(|p| unsafe { w.Source(p) })
  }

  fn same_page(a: &str, b: &str) -> bool {
    a.split('#').next() == b.split('#').next()
  }

  fn kind(c: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match c {
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "sub_frame",
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT => "csp_report",
      _ => "other",
    }
  }

  fn run(w: &ICoreWebView2, js: &str, done: impl FnOnce(String) + 'static) {
    let h = ExecuteScriptCompletedHandler::create(Box::new(move |res, json| {
      if res.is_ok() {
        done(json);
      }
      Ok(())
    }));
    unsafe {
      let _ = w.ExecuteScript(&HSTRING::from(js), &h);
    }
  }

  fn inject_css(w: &ICoreWebView2, rules: &[String]) {
    if rules.is_empty() {
      return;
    }
    let Ok(json) = serde_json::to_string(rules) else { return };
    run(
      w,
      &format!("(()=>{{const s=new CSSStyleSheet();for(const r of {json}){{try{{s.insertRule(r,s.cssRules.length)}}catch(e){{}}}}document.adoptedStyleSheets=[...document.adoptedStyleSheets,s]}})()"),
      |_| {},
    );
  }

  /// `generic` : ajoute les règles génériques d'après les classes et identifiants présents.
  fn cosmetics(w: &ICoreWebView2, generic: bool) {
    let url = source(w);
    if !enabled() || !web(&url) || internal(&url) {
      return;
    }
    let Some(res) = ENGINE.read().ok().and_then(|e| e.as_ref().map(|e| e.url_cosmetic_resources(&url))) else { return };
    if !generic {
      inject_css(w, &css_rules(&res.hide_selectors));
    } else if !res.generichide {
      let page = w.clone();
      run(w, COLLECT, move |json| {
        // La page a pu changer pendant l'exécution du script.
        if source(&page) != url {
          return;
        }
        let Ok((classes, ids)) = serde_json::from_str::<(Vec<String>, Vec<String>)>(&json) else { return };
        let found = ENGINE.read().ok().and_then(|e| e.as_ref().map(|e| e.hidden_class_id_selectors(&classes, &ids, &res.exceptions)));
        if let Some(selectors) = found {
          inject_css(&page, &css_rules(&selectors));
        }
      });
    }
  }

  fn sync_youtube(w: &ICoreWebView2, state: &Rc<RefCell<Script>>) {
    let on = enabled();
    let mut s = state.borrow_mut();
    if on == s.wanted {
      return;
    }
    s.wanted = on;
    if on {
      let state = state.clone();
      let view = w.clone();
      let h = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |res, id| {
        if res.is_ok() {
          let mut s = state.borrow_mut();
          if s.wanted {
            s.id = Some(id);
          } else {
            unsafe {
              let _ = view.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id));
            }
          }
        }
        Ok(())
      }));
      drop(s);
      unsafe {
        let _ = w.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(YOUTUBE), &h);
      }
    } else if let Some(id) = s.id.take() {
      unsafe {
        let _ = w.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id));
      }
    }
  }

  /// À appeler une fois par WebView de page web (onglet), juste après sa construction.
  pub fn install(wv: &WebView) {
    if let Err(e) = attach(&wv.webview(), wv.environment()) {
      eprintln!("bouclier : {e}");
    }
  }

  fn attach(w: &ICoreWebView2, env: ICoreWebView2Environment) -> windows::core::Result<()> {
    let mut token = Default::default();
    // Adresse de la navigation principale en cours : son document n'est jamais bloqué.
    let nav = Rc::new(RefCell::new(String::new()));
    let script = Rc::new(RefCell::new(Script::default()));
    sync_youtube(w, &script);

    let navigation = {
      let (nav, script) = (nav.clone(), script.clone());
      NavigationStartingEventHandler::create(Box::new(move |sender, args| {
        if let Some(args) = args {
          *nav.borrow_mut() = string(|p| unsafe { args.Uri(p) });
        }
        if let Some(w) = sender {
          sync_youtube(&w, &script);
        }
        Ok(())
      }))
    };

    let request = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
      if !enabled() {
        return Ok(());
      }
      let (Some(w), Some(args)) = (sender, args) else { return Ok(()) };
      unsafe {
        let req = args.Request()?;
        let uri = string(|p| req.Uri(p));
        if !web(&uri) || internal(&uri) {
          return Ok(());
        }
        let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
        args.ResourceContext(&mut context)?;
        let page = source(&w);
        if context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
          let nav = nav.borrow();
          if nav.is_empty() || same_page(&uri, &nav) || same_page(&uri, &page) {
            return Ok(());
          }
        }
        if should_block(&uri, &page, kind(context)) {
          let response = env.CreateWebResourceResponse(None::<&IStream>, 403, &HSTRING::from("Blocked"), &HSTRING::new())?;
          args.SetResponse(&response)?;
          BLOCKED.fetch_add(1, Ordering::Relaxed);
        }
      }
      Ok(())
    }));

    unsafe {
      w.add_NavigationStarting(&navigation, &mut token)?;
      let filter = HSTRING::from("*");
      match w.cast::<ICoreWebView2_22>() {
        Ok(w22) => w22.AddWebResourceRequestedFilterWithRequestSourceKinds(
          &filter,
          COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
          COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        )?,
        Err(_) => w.AddWebResourceRequestedFilter(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
      }
      w.add_WebResourceRequested(&request, &mut token)?;

      w.add_ContentLoading(
        &ContentLoadingEventHandler::create(Box::new(|sender, _| {
          if let Some(w) = sender {
            cosmetics(&w, false);
          }
          Ok(())
        })),
        &mut token,
      )?;
      if let Ok(w2) = w.cast::<ICoreWebView2_2>() {
        w2.add_DOMContentLoaded(
          &DOMContentLoadedEventHandler::create(Box::new(|sender, _| {
            if let Some(w) = sender.and_then(|w| w.cast::<ICoreWebView2>().ok()) {
              cosmetics(&w, true);
            }
            Ok(())
          })),
          &mut token,
        )?;
      }
      // Second passage pour les emplacements insérés pendant le chargement.
      w.add_NavigationCompleted(
        &NavigationCompletedEventHandler::create(Box::new(|sender, _| {
          if let Some(w) = sender {
            cosmetics(&w, true);
          }
          Ok(())
        })),
        &mut token,
      )?;
    }
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn engine(rules: &str) -> Engine {
    let mut set = FilterSet::new(false);
    set.add_filter_list(rules.to_string(), ParseOptions::default());
    Engine::new_with_filter_set(set)
  }

  const RULES: &str = "||ads.example^\n||tracker.example^$third-party\n/banner.js$script\n@@||ads.example/ok.js\n||frame.example^$subdocument\nsite.example##.pub\n##.adsbox\n";

  #[test]
  fn blocks_by_rule_type_and_party() {
    let e = engine(RULES);
    let page = "https://site.example/";
    assert!(decide(&e, "https://ads.example/a.png", page, "image"));
    assert!(!decide(&e, "https://ads.example/ok.js", page, "script"));
    assert!(decide(&e, "https://tracker.example/t", page, "xmlhttprequest"));
    assert!(!decide(&e, "https://tracker.example/t", "https://tracker.example/", "xmlhttprequest"));
    assert!(decide(&e, "https://cdn.example/banner.js", page, "script"));
    assert!(!decide(&e, "https://cdn.example/banner.js", page, "image"));
    assert!(decide(&e, "https://frame.example/", page, "sub_frame"));
    assert!(!decide(&e, "https://site.example/app.js", page, "script"));
  }

  #[test]
  fn never_filters_internal_pages() {
    let e = engine(RULES);
    let ad = "https://ads.example/a.png";
    assert!(!decide(&e, ad, "chrome-extension://abc/popup.html", "image"));
    assert!(!decide(&e, ad, "http://rnav.localhost/newtab", "image"));
    assert!(!decide(&e, "chrome-extension://abc/banner.js", "https://site.example/", "script"));
    assert!(decide(&e, ad, "", "image"));
  }

  #[test]
  fn cosmetics_and_cache_round_trip() {
    let e = engine(RULES);
    let mut copy = Engine::default();
    copy.deserialize(&e.serialize()).expect("cache relisible");
    let res = copy.url_cosmetic_resources("https://site.example/x");
    assert_eq!(css_rules(&res.hide_selectors), vec![".pub{display:none!important}".to_string()]);
    let generic = copy.hidden_class_id_selectors(["adsbox"], [""; 0], &res.exceptions);
    assert_eq!(generic, vec![".adsbox".to_string()]);
    assert!(decide(&copy, "https://ads.example/a.png", "https://site.example/", "image"));
  }

  #[test]
  fn refuses_braces_in_selectors() {
    assert!(css_rules(&["a{}body".to_string()]).is_empty());
  }
}
