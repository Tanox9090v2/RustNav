#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! RustNav — navigateur web en Rust (moteur Chromium via WebView2 sous Windows,
//! WebKit sous Linux/macOS), interface façon Chrome, extensions Chrome Web Store,
//! gestionnaire de mots de passe et IA capable de piloter le navigateur.

mod ai;
mod crx;
mod downloads;
mod errpage;
mod favicon;
mod import;
mod instance;
mod journal;
mod memory;
mod secure;
mod shield;
mod store;
mod translate;
mod unlock;
mod update;
mod watchdog;
#[cfg(windows)]
mod win;

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tao::event::{ElementState, Event, MouseButton, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{CursorIcon, Fullscreen, Icon, ResizeDirection, Window, WindowBuilder};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{header::CONTENT_TYPE, Request, Response};
#[cfg(not(windows))]
use wry::NewWindowResponse;
use wry::{PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

use store::{Bookmarks, Downloads, History, Passwords, Sessions, Settings, TabGroups};

#[cfg(windows)]
pub const INTERNAL: &str = "http://rnav.localhost/";
#[cfg(not(windows))]
pub const INTERNAL: &str = "rnav://localhost/";

const UI_CHROME: &str = include_str!("../ui/chrome.html");
const UI_NEWTAB: &str = include_str!("../ui/newtab.html");
const UI_PAGES: &str = include_str!("../ui/pages.html");
const UI_AI: &str = include_str!("../ui/ai.html");
const UI_POPUP: &str = include_str!("../ui/popup.html");
const UI_COMMON: &str = include_str!("../ui/common.css");
const UI_COMMON_JS: &str = concat!(include_str!("../ui/common.js"), include_str!("../ui/i18n.js"));
const UI_DLBAR: &str = include_str!("../ui/dlbar.html");
/// Mesure la taille naturelle d'une pop-up d'extension.
const EXT_SIZE_JS: &str = "addEventListener('load',()=>{const m=()=>{const d=document.documentElement,s=document.createElement('style');s.textContent=':where(html,body){width:max-content;height:max-content;min-height:0}';d.appendChild(s);const r=d.getBoundingClientRect();s.remove();try{window.ipc.postMessage(JSON.stringify({cmd:'ext_size',w:Math.ceil(r.width),h:Math.ceil(r.height)}))}catch(e){}};m();setTimeout(m,300);setTimeout(m,1200)});";
const UI_ERROR: &str = include_str!("../ui/error.html");
const CONTENT_JS: &str = include_str!("../ui/content.js");

const TABBAR_H: f64 = 40.0;
const TOOLBAR_H: f64 = 44.0;
const BMBAR_H: f64 = 34.0;
const RESTORE_BAR_H: f64 = 36.0;
const FRAME: f64 = 4.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Src {
  Chrome,
  Ai,
  Popup,
  /// Barre des téléchargements, en bas de la fenêtre.
  Shelf,
  Tab(u32),
}

enum Then {
  Agent(Sender<ai::Observation>),
  Chat { text: String },
}

enum UserEvent {
  /// Réponse à la demande du code Windows ; rejoue la commande si elle est acceptée.
  Unlocked { ok: bool, src: Src, uri: String, body: String },
  Imported { src: Src, req: Value, data: Result<import::Data, String> },
  Ipc { src: Src, uri: String, body: String },
  PageLoad { tab: u32, started: bool, url: String },
  Title { tab: u32, title: String },
  #[cfg_attr(windows, allow(dead_code))]
  NewWindow { tab: u32, url: String },
  /// Adresses transmises par un second lancement.
  OpenUrls(Vec<String>),
  /// `op` : identifiant de l'opération WebView2 (0 ailleurs : pas de progression).
  DownloadStart { tab: u32, url: String, path: PathBuf, op: u64 },
  /// Dossier choisi pour une extension non empaquetée (`None` : annulé).
  Unpacked { src: Src, req: Value, path: Option<PathBuf> },
  PageError { tab: u32, failure: errpage::Failure },
  /// window.open (Windows) : `tab` = 0 pour une pop-up d'extension.
  WindowRequest { tab: u32, url: String, key: u64 },
  WindowClose { tab: u32 },
  DownloadDone { url: String, path: Option<PathBuf>, ok: bool },
  LiveFrame(Vec<u8>),
  SnapDom { dom: String, then: Then, mark: bool },
  SnapDone { dom: Value, img: Option<Vec<u8>>, then: Then, mark: bool },
  Agent(ai::AgentReq),
  AgentActJs { result: String, tx: Sender<String> },
  ToAi(Value),
  ChatDelta(String),
  ChatReply(Result<String, String>),
  ExtInstalled(Result<(PathBuf, String), String>),
  /// Résultat de l'ajout au profil WebView2 d'une extension décompressée (`pin` : épingler si succès).
  #[cfg_attr(not(windows), allow(dead_code))]
  ExtAdded { dir: PathBuf, pin: bool, r: Result<(String, String), String> },
  /// La liste des extensions a changé (activation, suppression…).
  #[cfg_attr(not(windows), allow(dead_code))]
  ExtChanged,
  ExtList { req: Option<(Src, Value)>, list: Vec<Value> },
  Reply { src: Src, req: Value, data: Value },
  HtmlFullscreen { tab: u32, on: bool },
  #[cfg_attr(not(windows), allow(dead_code))]
  ProcessFailed { src: Src, kind: i32 },
  Toast(String),
  /// Choix « Traduire… » du menu contextuel d'une page.
  #[cfg_attr(not(windows), allow(dead_code))]
  Translate { tab: u32, url: Option<String>, text: Option<String> },
  Update(update::Status),
}

#[cfg(windows)]
fn playing_audio(wv: &WebView) -> bool {
  win::playing_audio(wv)
}
#[cfg(not(windows))]
fn playing_audio(_: &WebView) -> bool {
  false
}

fn apply_level(wv: &WebView, level: memory::Level) {
  #[cfg(windows)]
  {
    if level >= memory::Level::Low {
      win::set_memory_low(wv, true);
    }
    if level >= memory::Level::Suspended {
      win::suspend(wv);
    }
  }
  #[cfg(not(windows))]
  let _ = (wv, level);
}

/// Ramène une WebView à son fonctionnement normal.
fn wake(wv: &WebView, level: &mut memory::Level) {
  if *level == memory::Level::Normal {
    return;
  }
  #[cfg(windows)]
  {
    win::resume(wv);
    win::set_memory_low(wv, false);
  }
  #[cfg(not(windows))]
  let _ = wv;
  *level = memory::Level::Normal;
}

struct Tab {
  id: u32,
  wv: Option<WebView>,
  url: String,
  title: String,
  icon: String,
  loading: bool,
  private: bool,
  token: String,
  group_id: Option<String>,
  frozen: bool,
  /// Économiseur de mémoire : depuis quand l'onglet est masqué, et palier appliqué.
  hidden_since: Option<Instant>,
  mem: memory::Level,
  /// Saisie en cours ou notifications autorisées : ne pas suspendre.
  keep: bool,
}

fn random_token() -> String {
  use std::hash::{BuildHasher, Hasher};
  let mut out = String::new();
  for i in 0..2u64 {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(store::now_ms() ^ i);
    h.write_u32(std::process::id());
    out += &format!("{:016x}", h.finish());
  }
  out
}

struct App {
  window: Window,
  proxy: EventLoopProxy<UserEvent>,
  ctx: WebContext,
  chrome: WebView,
  ai_view: Option<WebView>,
  ai_open: bool,
  ai_width: f64,
  popup: Option<WebView>,
  popup_kind: String,
  popup_data: Value,
  popup_rect: (f64, f64, f64, f64),
  tabs: Vec<Tab>,
  active: u32,
  next_tab: u32,
  closed: Vec<String>,
  settings: Settings,
  bookmarks: Bookmarks,
  history: History,
  passwords: Passwords,
  downloads: Downloads,
  shelf: downloads::Shelf,
  /// Adresse en échec de chaque onglet affichant une page d'erreur.
  failed: HashMap<u32, String>,
  /// Environnement de la page ouvrante, pour l'onglet créé à la demande de window.open.
  #[cfg(windows)]
  adopt_env: Option<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment>,
  /// Dossier de chaque extension (les non empaquetées n'ont pas le nom de leur identifiant).
  ext_dirs: HashMap<String, PathBuf>,
  tab_groups: TabGroups,
  sessions: Sessions,
  crash_restore: Option<store::SessionSnapshot>,
  session_dirty: bool,
  restarting: bool,
  started: Instant,
  last_mem_tick: Instant,
  last_session_save: Instant,
  last_auto_point: Instant,
  pending_pw: Option<(String, String, String)>,
  agent_stop: Option<Arc<AtomicBool>>,
  chat_stop: Option<Arc<AtomicBool>>,
  chat: Vec<ai::Msg>,
  capture_busy: bool,
  next_live: Instant,
  history_dirty: bool,
  last_save: Instant,
  fullscreen: bool,
  html_fullscreen: bool,
  dl_dir: Arc<Mutex<PathBuf>>,
  cursor: (f64, f64),
  #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
  protocol_registered: bool,
  updater: update::Updater,
  /// Version déjà annoncée à l'utilisateur (évite de répéter la notification).
  update_announced: String,
  /// Fin de validité du code Windows déjà saisi.
  unlocked_until: Option<std::time::Instant>,
  unlock_pending: bool,
  /// Rapport entre le pixel CSS de l'interface et le pixel logique de la fenêtre
  /// (« taille du texte » Windows, zoom hérité…). 1.0 en temps normal.
  ui_scale: f64,
  /// État réel des extensions dans le profil WebView2 (id -> activée), relu après chaque changement.
  /// None tant que la première lecture n'est pas arrivée.
  ext_state: Option<HashMap<String, bool>>,
  /// Langue de traduction, lue par le menu contextuel des onglets.
  translate_lang: Arc<Mutex<String>>,
  /// Dernier état de mise à jour journalisé.
  update_logged: &'static str,
}

/// uBlock Origin Lite (Chrome Web Store).
const UBO_LITE_ID: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";

// ------------------------------------------------------------------ Utilitaires

fn internal(page: &str) -> String {
  format!("{}{}", INTERNAL, page)
}

fn is_internal(url: &str) -> bool {
  url.starts_with(INTERNAL)
}

fn display_url(url: &str) -> String {
  if let Some(rest) = url.strip_prefix(INTERNAL) {
    let rest = rest.trim_end_matches('/');
    if rest.starts_with("error?k=game") {
      return "rnav://dino".into();
    }
    if rest.is_empty() || rest.starts_with("newtab") {
      return String::new();
    }
    return format!("rnav://{}", rest);
  }
  url.to_string()
}

fn resolve_input(text: &str, s: &Settings) -> String {
  let t = text.trim();
  if t.is_empty() {
    return internal("newtab");
  }
  if matches!(t.trim_end_matches('/'), "rnav://dino" | "chrome://dino" | "edge://surf") {
    return internal("error?k=game");
  }
  for p in ["rnav://", "chrome://", "edge://"] {
    if let Some(rest) = t.strip_prefix(p) {
      let rest = rest.trim_end_matches('/');
      let page = match rest {
        "newtab" | "" => "newtab",
        "extensions" | "extensions/" => "extensions",
        "password-manager" | "passwords" => "passwords",
        other => other,
      };
      return internal(page);
    }
  }
  let lower = t.to_lowercase();
  // Chemin Windows collé tel quel.
  let b = t.as_bytes();
  if b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
    return format!("file:///{}", t.replace('\\', "/"));
  }
  if ["mailto:", "tel:", "http://", "https://", "file://", "about:", "data:", "chrome-extension://", "view-source:", "javascript:"]
    .iter()
    .any(|p| lower.starts_with(p))
  {
    return t.to_string();
  }
  // « mot-clé requête » ou « @mot-clé requête » : recherche avec ce moteur.
  if let Some((kw, q)) = t.split_once(char::is_whitespace) {
    let q = q.trim();
    if !q.is_empty() {
      if let Some(e) = s.engine_by_keyword(kw.strip_prefix('@').unwrap_or(kw)) {
        return Settings::engine_search(e, q);
      }
    }
  }
  let host = t.split('/').next().unwrap_or("");
  if !t.contains(' ') {
    let (name, port) = match host.rsplit_once(':') {
      Some((n, p)) if p.parse::<u16>().is_ok() => (n, true),
      _ => (host, false),
    };
    if let Ok(ip) = name.parse::<std::net::Ipv4Addr>() {
      // Réseau local en HTTP, adresses publiques en HTTPS.
      let scheme = if ip.is_private() || ip.is_loopback() || ip.is_link_local() { "http" } else { "https" };
      if name.matches('.').count() == 3 {
        return format!("{}://{}", scheme, t);
      }
    }
    if name == "localhost" {
      return format!("http://{}", t);
    }
    if port && name.contains('.') {
      return format!("https://{}", t);
    }
    let tld_ok = host.rsplit('.').next().map(|x| x.len() >= 2 && x.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or(false);
    if host.contains('.') && tld_ok && !host.starts_with('.') {
      return format!("https://{}", t);
    }
  }
  s.search_url(t)
}

fn mime(path: &str) -> &'static str {
  match path.rsplit('.').next().unwrap_or("") {
    "png" => "image/png",
    "jpg" | "jpeg" => "image/jpeg",
    "svg" => "image/svg+xml",
    "gif" => "image/gif",
    "webp" => "image/webp",
    "ico" => "image/x-icon",
    "css" => "text/css",
    "js" => "text/javascript",
    _ => "application/octet-stream",
  }
}

/// Protocole interne `rnav://` (servi en http://rnav.localhost sous Windows).
fn favicon_response(origin: &str) -> Response<Cow<'static, [u8]>> {
  match favicon::load(origin) {
    Some((bytes, mime)) => Response::builder()
      .header(CONTENT_TYPE, mime)
      .header("Cache-Control", "max-age=86400")
      // Une icône SVG ouverte directement ne doit exécuter aucun script.
      .header("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; sandbox")
      .body(Cow::Owned(bytes))
      .unwrap(),
    None => Response::builder().status(404).body(Cow::Borrowed(&b""[..])).unwrap(),
  }
}

fn serve(req: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
  let path = req.uri().path().trim_start_matches('/').to_string();
  let html = |s: String| {
    Response::builder()
      .header(CONTENT_TYPE, "text/html; charset=utf-8")
      .header("Cache-Control", "no-store")
      .body(Cow::Owned(s.into_bytes()))
      .unwrap()
  };
  let page = path.split(['?', '#']).next().unwrap_or("");
  let with_css = |s: &str| s.replace("/*COMMON_CSS*/", UI_COMMON).replace("/*COMMON_JS*/", UI_COMMON_JS);
  match page {
    "chrome" => html(with_css(UI_CHROME)),
    "ai" => html(with_css(UI_AI)),
    "popup" => html(with_css(UI_POPUP)),
    "dlbar" => html(with_css(UI_DLBAR)),
    "error" => html(with_css(UI_ERROR)),
    "" | "newtab" => html(with_css(UI_NEWTAB)),
    p if p.starts_with("exticon/") => {
      // exticon/<id>/<chemin relatif>
      let rest = &p["exticon/".len()..];
      let decoded = urlencoding::decode(rest).map(|c| c.into_owned()).unwrap_or_default();
      let (id, rel) = decoded.split_once('/').unwrap_or(("", ""));
      let base = crx::extensions_dir().join(id);
      let file = base.join(rel);
      let ok = !id.contains("..") && !rel.contains("..") && file.starts_with(&base);
      match (ok, std::fs::read(&file)) {
        (true, Ok(bytes)) => Response::builder()
          .header(CONTENT_TYPE, mime(rel))
          .body(Cow::Owned(bytes))
          .unwrap(),
        _ => Response::builder().status(404).body(Cow::Borrowed(&b""[..])).unwrap(),
      }
    }
    "settings" | "history" | "sessions" | "bookmarks" | "passwords" | "downloads" | "extensions" | "about" | "ai-settings" => {
      html(with_css(UI_PAGES))
    }
    _ => Response::builder()
      .status(404)
      .header(CONTENT_TYPE, "text/html; charset=utf-8")
      .body(Cow::Owned(format!("<h1>Page introuvable : rnav://{}</h1>", page).into_bytes()))
      .unwrap(),
  }
}

fn js_call(v: &Value) -> String {
  format!("window.rn && window.rn.on({});", v)
}

fn app_icon() -> Option<Icon> {
  let n = 64u32;
  let mut rgba = Vec::with_capacity((n * n * 4) as usize);
  for y in 0..n {
    for x in 0..n {
      let (dx, dy) = (x as f32 - 31.5, y as f32 - 31.5);
      let d = (dx * dx + dy * dy).sqrt();
      let a = if d < 30.0 { 255 } else if d < 31.5 { ((31.5 - d) / 1.5 * 255.0) as u8 } else { 0 };
      let ang = dy.atan2(dx);
      let (r, g, b) = if d < 12.0 {
        (255, 255, 255)
      } else if d < 15.0 {
        (66, 133, 244)
      } else if ang < -0.5 {
        (222, 85, 45)
      } else if ang < 1.6 {
        (245, 170, 30)
      } else {
        (183, 65, 14)
      };
      rgba.extend_from_slice(&[r, g, b, a]);
    }
  }
  Icon::from_rgba(rgba, n, n).ok()
}

// ------------------------------------------------------------------ App

impl App {
  fn scale(&self) -> f64 {
    self.window.scale_factor()
  }

  fn frame(&self) -> f64 {
    if self.window.is_maximized() || self.fullscreen || self.html_fullscreen {
      0.0
    } else {
      FRAME
    }
  }

  fn chrome_h(&self) -> f64 {
    if self.fullscreen || self.html_fullscreen {
      return 0.0;
    }
    (TABBAR_H
      + TOOLBAR_H
      + if self.settings.show_bookmarks_bar { BMBAR_H } else { 0.0 }
      + if self.crash_restore.is_some() { RESTORE_BAR_H } else { 0.0 })
      * self.ui_scale
  }

  fn win_size(&self) -> (f64, f64) {
    let s: LogicalSize<f64> = self.window.inner_size().to_logical(self.scale());
    (s.width, s.height)
  }

  fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { position: LogicalPosition::new(x, y).into(), size: LogicalSize::new(w.max(1.0), h.max(1.0)).into() }
  }

  fn content_rect(&self) -> (f64, f64, f64, f64) {
    let (w, h) = self.win_size();
    let f = self.frame();
    let ch = self.chrome_h();
    let ai = if self.ai_open && !self.html_fullscreen { self.ai_width.min(w * 0.6) } else { 0.0 };
    (f, ch, w - 2.0 * f - ai, h - ch - f - self.shelf_h())
  }

  fn layout(&mut self) {
    let (w, h) = self.win_size();
    let f = self.frame();
    let ch = self.chrome_h();
    let _ = self.chrome.set_visible(ch > 0.0);
    let _ = self.chrome.set_bounds(Self::rect(f, 0.0, w - 2.0 * f, ch.max(1.0)));
    let _ = self.chrome.zoom(1.0);
    let (cx, cy, cw, chh) = self.content_rect();
    for t in &mut self.tabs {
      if let Some(wv) = &t.wv {
        if t.id == self.active {
          wake(wv, &mut t.mem);
          t.hidden_since = None;
          let _ = wv.set_bounds(Self::rect(cx, cy, cw, chh));
          let _ = wv.set_visible(true);
        } else {
          let _ = wv.set_visible(false);
        }
      }
    }
    if let Some(ai) = &self.ai_view {
      let show = self.ai_open && !self.html_fullscreen;
      let aw = self.ai_width.min(w * 0.6);
      let _ = ai.set_bounds(Self::rect(w - f - aw, ch, aw, h - ch - f - self.shelf_h()));
      let _ = ai.set_visible(show);
    }
    self.layout_shelf();
  }

  fn builder<'a>(ctx: &'a mut WebContext, proxy: &EventLoopProxy<UserEvent>, src: Src, register_protocol: bool) -> WebViewBuilder<'a> {
    let p = proxy.clone();
    let mut b = WebViewBuilder::new_with_web_context(ctx)
      .with_ipc_handler(move |req: Request<String>| {
        let _ = p.send_event(UserEvent::Ipc { src, uri: req.uri().to_string(), body: req.body().clone() });
      })
      .with_devtools(true)
      .with_hotkeys_zoom(!matches!(src, Src::Chrome | Src::Popup))
      .with_clipboard(true)
      .with_autoplay(true);
    if register_protocol {
      b = b.with_asynchronous_custom_protocol("rnav".into(), |_id, req, responder| match req.uri().path().strip_prefix("/favicon/") {
        Some(origin) => {
          let origin = urlencoding::decode(origin).map(|c| c.into_owned()).unwrap_or_default();
          std::thread::spawn(move || responder.respond(favicon_response(&origin)));
        }
        None => responder.respond(serve(req)),
      });
    }
    #[cfg(windows)]
    {
      use wry::WebViewBuilderExtWindows;
      b = b.with_browser_extensions_enabled(true).with_default_context_menus(true).with_browser_accelerator_keys(true);
      // Sans msSmartScreenProtection (désactivée par défaut par wry) : protection contre
      // le hameçonnage et les sites dangereux active, comme dans Chrome.
      #[allow(unused_mut)]
      // Fournir des arguments remplace ceux de wry, y compris celui de `with_autoplay` : on le remet
      // (sinon le son d'un flux de cloud gaming peut rester bloqué jusqu'à un clic).
      let mut args = String::from("--disable-features=msWebOOUI,msPdfOOUI --autoplay-policy=no-user-gesture-required");
      // Débogage à distance des builds de développement uniquement.
      #[cfg(debug_assertions)]
      if let Ok(port) = std::env::var("RUSTNAV_DEBUG_PORT") {
        args.push_str(&format!(" --remote-debugging-port={port} --remote-allow-origins=*"));
      }
      b = b.with_additional_browser_args(args);
    }
    b
  }

  fn register_protocol(&mut self) -> bool {
    // Windows / macOS : enregistrement par WebView. Linux (WebKitGTK) : une seule fois par contexte.
    #[cfg(not(target_os = "linux"))]
    {
      true
    }
    #[cfg(target_os = "linux")]
    {
      let r = !self.protocol_registered;
      self.protocol_registered = true;
      r
    }
  }

  fn send(&self, src: Src, v: Value) {
    let js = js_call(&v);
    match src {
      Src::Chrome => {
        let _ = self.chrome.evaluate_script(&js);
      }
      Src::Shelf => {
        if let Some(v) = &self.shelf.view {
          let _ = v.evaluate_script(&js);
        }
      }
      Src::Ai => {
        if let Some(a) = &self.ai_view {
          let _ = a.evaluate_script(&js);
        }
      }
      Src::Popup => {
        if let Some(p) = &self.popup {
          let _ = p.evaluate_script(&js);
        }
      }
      Src::Tab(id) => {
        if let Some(wv) = self.tabs.iter().find(|t| t.id == id).and_then(|t| t.wv.as_ref()) {
          let js = format!("(window.__rnc || window.rn) && (window.__rnc || window.rn).on({});", v);
          let _ = wv.evaluate_script(&js);
        }
      }
    }
  }

  fn toast(&self, msg: &str) {
    self.send(Src::Chrome, json!({"type":"toast","text":msg}));
  }

  // ---------------------------------------------------------------- Mises à jour

  fn update_notifier(&self) -> impl Fn(update::Status) + Send + 'static {
    let p = self.proxy.clone();
    move |s| {
      let _ = p.send_event(UserEvent::Update(s));
    }
  }

  /// Mise à jour prête ou disponible, pour le menu principal (null sinon).
  fn update_badge(&self) -> Value {
    let s = self.updater.snapshot();
    match s.state {
      "ready" | "available" => json!({"state": s.state, "version": s.version}),
      _ => Value::Null,
    }
  }

  fn on_update(&mut self, s: update::Status) {
    if s.state != self.update_logged {
      self.update_logged = s.state;
      journal::log("mise à jour", format!("{} {} {}", s.state, s.version, s.error).trim_end());
    }
    if matches!(s.state, "ready" | "available") && self.update_announced != s.version {
      self.update_announced = s.version.clone();
      let text = if s.state == "ready" {
        format!("RustNav {} est installée.", s.version)
      } else {
        format!("Nouvelle version {} disponible.", s.version)
      };
      self.send(Src::Chrome, json!({"type":"update","state": s.state,"text": text,"url": s.download_page}));
    }
    self.push_state();
  }

  fn update_restart(&mut self) {
    if self.updater.snapshot().state != "ready" {
      return;
    }
    self.save_all();
    match update::relaunch() {
      Ok(()) => {
        let _ = self.proxy.send_event(UserEvent::Toast("__exit__".into()));
      }
      Err(e) => self.toast(&e),
    }
  }

  fn token_ok(&self, src: Src, m: &Value) -> bool {
    match src {
      Src::Tab(id) => self.tab(id).map(|t| m["token"].as_str() == Some(t.token.as_str())).unwrap_or(false),
      _ => false,
    }
  }

  fn tab(&self, id: u32) -> Option<&Tab> {
    self.tabs.iter().find(|t| t.id == id)
  }
  fn tab_mut(&mut self, id: u32) -> Option<&mut Tab> {
    self.tabs.iter_mut().find(|t| t.id == id)
  }
  fn active_tab(&self) -> Option<&Tab> {
    self.tab(self.active)
  }

  fn build_tab_webview(&mut self, id: u32, target: &str, private: bool, visible: bool, token: &str) -> Result<WebView, String> {
    let reg = self.register_protocol();
    let (cx, cy, cw, ch) = self.content_rect();
    let proxy = self.proxy.clone();
    let p1 = proxy.clone();
    let p2 = proxy.clone();
    #[cfg(not(windows))]
    let p3 = proxy.clone();
    let p4 = proxy.clone();
    let p5 = proxy.clone();
    let dl_dir = self.dl_dir.clone();
    let content_js = CONTENT_JS.replace("__RN_TOKEN__", token);
    #[allow(unused_mut)]
    let mut b = Self::builder(&mut self.ctx, &proxy, Src::Tab(id), reg);
    #[cfg(windows)]
    let adopting = match self.adopt_env.take() {
      Some(env) => {
        use wry::WebViewBuilderExtWindows;
        b = b.with_environment(env);
        true
      }
      None => false,
    };
    #[cfg(not(windows))]
    let adopting = false;
    // Onglet adopté : c'est WebView2 qui y chargera la page demandée.
    if !adopting {
      b = b.with_url(target);
    }
    // Windows : les fenêtres sont traitées par `win::on_new_window`.
    #[cfg(not(windows))]
    {
      b = b.with_new_window_req_handler(move |url, features| {
        if features.size.is_some() && !url.is_empty() {
          return NewWindowResponse::Allow;
        }
        let _ = p3.send_event(UserEvent::NewWindow { tab: id, url });
        NewWindowResponse::Deny
      });
    }
    let wv = b
      .with_bounds(Self::rect(cx, cy, cw, ch))
      .with_visible(visible)
      .with_incognito(private)
      .with_initialization_script_for_main_only(content_js, true)
      .with_on_page_load_handler(move |ev, url| {
        let _ = p1.send_event(UserEvent::PageLoad { tab: id, started: matches!(ev, PageLoadEvent::Started), url });
      })
      .with_document_title_changed_handler(move |title| {
        let _ = p2.send_event(UserEvent::Title { tab: id, title });
      })
      .with_download_started_handler(move |url, path| {
        let dir = dl_dir.lock().map(|d| d.clone()).unwrap_or_default();
        let _ = std::fs::create_dir_all(&dir);
        let name = path
          .file_name()
          .map(|n| n.to_string_lossy().to_string())
          .filter(|n| !n.is_empty())
          .unwrap_or_else(|| url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("fichier").to_string());
        *path = store::unique_path(&dir, &name);
        // Windows : signalé par `win::on_download`, qui donne accès à la progression.
        if cfg!(not(windows)) {
          let _ = p4.send_event(UserEvent::DownloadStart { tab: id, url, path: path.clone(), op: 0 });
        }
        true
      })
      .with_download_completed_handler(move |url, path, ok| {
        let _ = p5.send_event(UserEvent::DownloadDone { url, path, ok });
      })
      .build_as_child(&self.window)
      .map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
      let p = self.proxy.clone();
      let pf = self.proxy.clone();
      win::on_process_failed(&wv, move |kind| {
        let _ = pf.send_event(UserEvent::ProcessFailed { src: Src::Tab(id), kind });
      });
      let pw = self.proxy.clone();
      win::on_new_window(&wv, move |key, url| {
        let _ = pw.send_event(UserEvent::WindowRequest { tab: id, url, key });
      });
      let pc = self.proxy.clone();
      win::on_close_requested(&wv, move || {
        let _ = pc.send_event(UserEvent::WindowClose { tab: id });
      });
      let pe = self.proxy.clone();
      shield::install(&wv);
      errpage::install(&wv, move |failure| {
        let _ = pe.send_event(UserEvent::PageError { tab: id, failure });
      });
      let pd = self.proxy.clone();
      win::on_download(&wv, move |op, url, path| {
        let _ = pd.send_event(UserEvent::DownloadStart { tab: id, url, path, op });
      });
      win::on_fullscreen(&wv, move |on| {
        let _ = p.send_event(UserEvent::HtmlFullscreen { tab: id, on });
      });
      let p = self.proxy.clone();
      win::on_context_menu(&wv, self.translate_lang.clone(), move |url, text| {
        let _ = p.send_event(UserEvent::Translate { tab: id, url, text });
      });
    }
    Ok(wv)
  }

  /// window.open : toujours un onglet de RustNav, jamais une fenêtre du moteur.
  #[cfg(windows)]
  fn open_requested_window(&mut self, opener: u32, url: String, key: u64) {
    use wry::WebViewExtWindows;
    let from = self.tab(opener).and_then(|t| t.wv.as_ref().map(|w| (w.environment(), t.private)));
    // Onglet ouvrant fermé entre-temps : demande abandonnée (jamais rouverte hors navigation privée).
    if opener != 0 && from.is_none() {
      return win::adopt_window(key, None);
    }
    match from {
      Some((env, private)) => {
        self.adopt_env = Some(env);
        let expected = self.next_tab;
        let id = self.new_tab(if url.is_empty() { "about:blank" } else { &url }, private, true);
        self.adopt_env = None;
        // En cas d'échec `new_tab` renvoie l'onglet actif : ne jamais l'adopter.
        win::adopt_window(key, self.tab(id).filter(|_| id == expected).and_then(|t| t.wv.as_ref()));
      }
      None => {
        // Pop-up d'extension : pas de page ouvrante à conserver.
        win::adopt_window(key, None);
        self.close_popup();
        if !url.is_empty() && url != "about:blank" {
          self.new_tab(&url, false, true);
        }
      }
    }
  }

  fn new_tab(&mut self, url: &str, private: bool, activate: bool) -> u32 {
    let id = self.next_tab;
    self.next_tab += 1;
    let target = if url.is_empty() { internal("newtab") } else { url.to_string() };
    let token = random_token();
    let wv = match self.build_tab_webview(id, &target, private, activate, &token) {
      Ok(w) => w,
      Err(e) => {
        journal::log("erreur", &format!("création d'onglet : {}", e));
        self.toast(&format!("Impossible de créer l'onglet : {}", e));
        return self.active;
      }
    };
    let idx = self.tabs.iter().position(|t| t.id == self.active).map(|i| i + 1).unwrap_or(self.tabs.len());
    self.tabs.insert(
      idx.min(self.tabs.len()),
      Tab {
        id,
        wv: Some(wv),
        url: target.clone(),
        title: if url.is_empty() { "Nouvel onglet".into() } else { target },
        icon: String::new(),
        loading: true,
        private,
        token,
        group_id: None,
        frozen: false,
        hidden_since: None,
        mem: memory::Level::Normal,
        keep: false,
      },
    );
    self.session_dirty = true;
    if activate {
      self.activate(id);
    } else {
      self.push_state();
    }
    id
  }

  /// Crée un onglet gelé (WebView non instanciée = 0 Mo de RAM) ; se dégèle automatiquement au clic.
  fn new_frozen_tab(&mut self, url: &str, title: &str, icon: &str, group_id: Option<String>) -> u32 {
    let id = self.next_tab;
    self.next_tab += 1;
    let target = if url.is_empty() { internal("newtab") } else { url.to_string() };
    let ttl = if title.is_empty() { target.clone() } else { title.to_string() };
    let token = random_token();
    self.tabs.push(Tab {
      id,
      wv: None,
      url: target,
      title: ttl,
      icon: icon.to_string(),
      loading: false,
      private: false,
      token,
      group_id,
      frozen: true,
      hidden_since: None,
      mem: memory::Level::Normal,
      keep: false,
    });
    self.session_dirty = true;
    id
  }

  /// Gèle un onglet (détruit sa WebView pour libérer la RAM tout en conservant sa place dans la barre).
  fn freeze_tab(&mut self, id: u32) -> bool {
    let Some(t) = self.tab(id) else { return false };
    if t.frozen && t.wv.is_none() {
      return false;
    }
    if id == self.active {
      // Ne gèle l'onglet actif que s'il existe un autre onglet non gelé ou différent vers lequel basculer.
      let other = self.tabs.iter().find(|x| x.id != id && !x.frozen).or_else(|| self.tabs.iter().find(|x| x.id != id)).map(|x| x.id);
      if let Some(oid) = other {
        self.activate(oid);
      } else {
        return false;
      }
    }
    if let Some(t) = self.tab_mut(id) {
      t.wv = None;
      t.hidden_since = None;
      t.mem = memory::Level::Normal;
      t.keep = false;
      t.frozen = true;
      t.loading = false;
      self.session_dirty = true;
      return true;
    }
    false
  }

  /// Moteur arrêté : sans réaction la fenêtre reste vide, seule la couleur de fond visible.
  fn on_process_failed(&mut self, src: Src, kind: i32) {
    let target = match src {
      Src::Tab(id) => format!("onglet {id}"),
      _ => "interface".into(),
    };
    journal::log("moteur", &format!("processus défaillant (type {kind}, {target})"));
    #[cfg(windows)]
    match kind {
      // Processus navigateur arrêté : toutes les vues sont mortes, seul un redémarrage les rend.
      // Chaque vue signale le même arrêt : un seul redémarrage, sinon les fenêtres se multiplient.
      0 if !self.restarting => {
        self.restarting = true;
        // Pas de boucle de redémarrages si le moteur tombe dès le lancement.
        if self.started.elapsed() < Duration::from_secs(30) {
          return;
        }
        self.save_all();
        // Traité comme un plantage : les onglets sont proposés ou restaurés au retour.
        self.sessions.clean_exit = false;
        self.sessions.save();
        if update::relaunch().is_ok() {
          let _ = self.proxy.send_event(UserEvent::Toast("__restart__".into()));
        }
      }
      // Page arrêtée ou bloquée : rechargement.
      1 | 2 => {
        let view = match src {
          Src::Tab(id) => self.tab(id).and_then(|t| t.wv.as_ref()),
          Src::Shelf => self.shelf.view.as_ref(),
          _ => Some(&self.chrome),
        };
        if let Some(wv) = view {
          win::reload(wv);
        }
        self.layout();
        self.push_state();
      }
      _ => {}
    }
  }

  /// Économiseur de mémoire : appelé régulièrement, agit sur les seuls onglets masqués.
  fn memory_tick(&mut self) {
    if self.last_mem_tick.elapsed() < Duration::from_secs(5) {
      return;
    }
    self.last_mem_tick = Instant::now();
    // Sans détection du son (Linux, macOS), rien d'automatique : le gel reste manuel.
    if !cfg!(windows) {
      return;
    }
    let mode = self.settings.memory_saver.clone();
    let downloading = self.downloads.items.iter().any(|d| (d.state == "progress" || d.state == "paused") && store::now_ms().saturating_sub(d.ts) < 6 * 3600 * 1000);
    let active = self.active;
    let mut discard = vec![];
    for t in &mut self.tabs {
      let Some(wv) = &t.wv else { continue };
      if t.id == active {
        continue;
      }
      // Les pages internes partagent leur processus avec l'interface : jamais mises en veille.
      if t.loading || is_internal(&t.url) || playing_audio(wv) {
        wake(wv, &mut t.mem);
        t.hidden_since = None;
        continue;
      }
      let since = *t.hidden_since.get_or_insert_with(Instant::now);
      #[allow(unused_mut)]
      let mut hidden = since.elapsed();
      // Builds de développement : temps accéléré pour les essais.
      #[cfg(debug_assertions)]
      if let Some(n) = std::env::var("RUSTNAV_MEM_SPEEDUP").ok().and_then(|v| v.parse::<u32>().ok()) {
        hidden *= n;
      }
      let mut level = memory::level(&mode, hidden, t.keep, t.private);
      // Détruire l'onglet à l'origine d'un téléchargement pourrait l'interrompre.
      if downloading {
        level = level.min(memory::Level::Low);
      }
      if level == memory::Level::Discard {
        discard.push(t.id);
      } else if level != t.mem {
        if level < t.mem {
          wake(wv, &mut t.mem);
        }
        apply_level(wv, level);
        t.mem = level;
      }
    }
    if !discard.is_empty() {
      for id in discard {
        self.freeze_tab(id);
      }
      self.push_state();
    }
  }

  /// Dégèle un onglet en recréant sa WebView sur son URL enregistrée.
  fn unfreeze_tab(&mut self, id: u32) {
    let Some((url, private, token, need)) = self.tab(id).map(|t| (t.url.clone(), t.private, t.token.clone(), t.wv.is_none())) else {
      return;
    };
    if !need {
      if let Some(t) = self.tab_mut(id) {
        t.frozen = false;
      }
      return;
    }
    let visible = id == self.active;
    match self.build_tab_webview(id, &url, private, visible, &token) {
      Ok(wv) => {
        if let Some(t) = self.tab_mut(id) {
          t.wv = Some(wv);
          t.frozen = false;
          t.loading = true;
        }
        self.session_dirty = true;
      }
      Err(e) => {
        journal::log("erreur", &format!("dégel d'onglet : {}", e));
        self.toast(&format!("Dégel impossible : {}", e));
      }
    }
  }

  fn activate(&mut self, id: u32) {
    let Some(gid) = self.tab(id).map(|t| t.group_id.clone()) else {
      return;
    };
    // Si l'onglet appartient à un groupe réduit, on le déplie automatiquement.
    if let Some(gid) = gid {
      if let Some(g) = self.tab_groups.find_mut(&gid) {
        if g.collapsed {
          g.collapsed = false;
          self.tab_groups.save();
        }
      }
    }
    if self.html_fullscreen && id != self.active {
      self.eval_active("document.exitFullscreen && document.exitFullscreen()");
      self.html_fullscreen = false;
      self.window.set_fullscreen(if self.fullscreen { Some(Fullscreen::Borderless(None)) } else { None });
    }
    self.active = id;
    self.unfreeze_tab(id);
    self.close_popup();
    self.layout();
    if let Some(t) = self.active_tab() {
      if is_internal(&t.url) && t.url.contains("newtab") {
        let _ = self.chrome.evaluate_script("window.rn && rn.focusOmnibox && rn.focusOmnibox()");
      } else if let Some(wv) = &t.wv {
        let _ = wv.focus();
      }
    }
    self.push_state();
  }

  /// Fermeture demandée par l'utilisateur : fermer le dernier onglet ferme le navigateur.
  fn close_tab(&mut self, id: u32) {
    self.close_tab_ex(id, true);
  }

  /// Fermeture automatique (groupe supprimé, extension retirée…) : on garde un onglet ouvert.
  fn close_tab_keep(&mut self, id: u32) {
    self.close_tab_ex(id, false);
  }

  fn close_tab_ex(&mut self, id: u32, quit_if_empty: bool) {
    let Some(pos) = self.tabs.iter().position(|t| t.id == id) else { return };
    let t = self.tabs.remove(pos);
    let was_grouped = t.group_id.is_some();
    if !t.private && !is_internal(&t.url) {
      self.closed.push(t.url.clone());
    }
    drop(t);
    self.session_dirty = true;
    if was_grouped {
      self.sync_groups_from_tabs();
    }
    if self.tabs.is_empty() {
      if quit_if_empty {
        // Comme Chrome : fermer le dernier onglet ferme le navigateur.
        let _ = self.proxy.send_event(UserEvent::Toast("__exit__".into()));
      } else {
        self.new_tab("", false, true);
      }
      return;
    }
    if self.active == id {
      let next = self.tabs[pos.min(self.tabs.len() - 1)].id;
      self.activate(next);
    } else {
      self.push_state();
    }
  }

  fn navigate(&mut self, input: &str) {
    let url = resolve_input(input, &self.settings);
    if url.to_lowercase().starts_with("javascript:") {
      return;
    }
    self.unfreeze_tab(self.active);
    let mut grouped = false;
    if let Some(t) = self.tab_mut(self.active) {
      t.url = url.clone();
      t.loading = true;
      grouped = t.group_id.is_some();
      if let Some(wv) = &t.wv {
        let _ = wv.load_url(&url);
        let _ = wv.focus();
      }
    } else {
      self.new_tab(&url, false, true);
    }
    self.session_dirty = true;
    if grouped {
      self.sync_groups_from_tabs();
    }
    self.push_state();
  }

  fn eval_active(&self, js: &str) {
    if let Some(wv) = self.active_tab().and_then(|t| t.wv.as_ref()) {
      let _ = wv.evaluate_script(js);
    }
  }

  /// Synchronise la liste des onglets de chaque groupe permanent avec `groups.json`.
  fn sync_groups_from_tabs(&mut self) {
    let now = store::now_ms();
    let mut changed = false;
    for g in &mut self.tab_groups.groups {
      if !g.permanent {
        continue;
      }
      let items: Vec<store::TabGroupItem> = self
        .tabs
        .iter()
        .filter(|t| !t.private && t.group_id.as_deref() == Some(g.id.as_str()))
        .map(|t| store::TabGroupItem {
          url: t.url.clone(),
          title: t.title.clone(),
          icon: t.icon.clone(),
        })
        .collect();
      if g.tabs != items {
        g.tabs = items;
        g.updated_ms = now;
        changed = true;
      }
    }
    if changed {
      self.tab_groups.save();
    }
  }

  /// Construit un instantané de la session actuelle (onglets non privés).
  fn build_session_tabs(&self) -> (Vec<store::SessionTab>, usize) {
    let mut tabs = Vec::new();
    let mut active_idx = 0usize;
    for t in &self.tabs {
      if t.private {
        continue;
      }
      if t.id == self.active {
        active_idx = tabs.len();
      }
      tabs.push(store::SessionTab {
        url: t.url.clone(),
        title: t.title.clone(),
        group_id: t.group_id.clone(),
        frozen: t.frozen,
      });
    }
    (tabs, active_idx)
  }

  fn update_last_session(&mut self) {
    let (tabs, active_index) = self.build_session_tabs();
    let has_real = tabs.iter().any(|t| !is_internal(&t.url) || t.group_id.is_some());
    if has_real {
      self.sessions.last_session = Some(store::SessionSnapshot {
        id: 0,
        ts: store::now_ms(),
        label: "Dernière session".into(),
        reason: "auto".into(),
        active_index,
        tabs,
      });
    }
    self.sessions.save();
    self.session_dirty = false;
    self.last_session_save = Instant::now();
  }

  fn restore_snapshot_tabs(&mut self, snap: &store::SessionSnapshot, freeze_inactive: bool) {
    let mut first_id = None;
    let mut target_active = None;
    // Onglets déjà ouverts : chacun ne masque qu'un seul onglet identique de la sauvegarde.
    let mut open: Vec<(String, Option<String>)> = self.tabs.iter().map(|t| (t.url.clone(), t.group_id.clone())).collect();
    for (idx, st) in snap.tabs.iter().enumerate() {
      if st.url.is_empty() {
        continue;
      }
      let group_id = st.group_id.clone().filter(|g| self.tab_groups.groups.iter().any(|x| &x.id == g));
      if let Some(p) = open.iter().position(|(u, g)| u == &st.url && g == &group_id) {
        open.swap_remove(p);
        continue;
      }
      let id = if freeze_inactive && idx != snap.active_index {
        self.new_frozen_tab(&st.url, &st.title, "", group_id)
      } else {
        let tid = self.new_tab(&st.url, false, false);
        // En fin de barre, dans l'ordre de la sauvegarde.
        if let Some(pos) = self.tabs.iter().position(|t| t.id == tid) {
          let t = self.tabs.remove(pos);
          self.tabs.push(t);
        }
        if let Some(t) = self.tab_mut(tid) {
          t.group_id = group_id;
          if !st.title.is_empty() {
            t.title = st.title.clone();
          }
        }
        tid
      };
      if first_id.is_none() {
        first_id = Some(id);
      }
      if idx == snap.active_index {
        target_active = Some(id);
      }
    }
    if let Some(id) = target_active.or(first_id) {
      self.activate(id);
    }
    self.push_state();
  }

  fn bookmark_bar_json(&self) -> Value {
    serde_json::to_value(&self.bookmarks.bar).unwrap_or(json!([]))
  }

  fn pinned_extensions(&self) -> Vec<Value> {
    let mut v = vec![];
    // Une extension désactivée (ou absente du profil) reste épinglée mais n'est pas affichée : sa pop-up serait bloquée.
    let shown = |id: &String| self.ext_state.as_ref().map(|m| m.get(id) == Some(&true)).unwrap_or(true);
    for id in self.settings.pinned_extensions.iter().filter(|id| shown(id)) {
      let dir = self.ext_path(id);
      let folder = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
      if let Some((_, name, popup, icon)) = crx::manifest_info(&dir) {
        v.push(json!({
          "id": id, "name": name, "popup": popup.is_some(),
          "icon": icon.map(|i| internal(&format!("exticon/{}/{}", folder, i.trim_start_matches('/')))),
        }));
      }
    }
    v
  }

  fn ext_path(&self, id: &str) -> PathBuf {
    let d = crx::extensions_dir().join(id);
    if d.join("manifest.json").exists() {
      return d;
    }
    self.ext_dirs.get(id).cloned().unwrap_or(d)
  }

  fn push_state(&self) {
    let t = self.active_tab();
    let url = t.map(|t| t.url.clone()).unwrap_or_default();
    #[cfg(windows)]
    let (can_back, can_fwd) = t.and_then(|t| t.wv.as_ref()).map(win::can_go).unwrap_or((false, false));
    #[cfg(not(windows))]
    let (can_back, can_fwd) = (true, true);
    let tabs: Vec<Value> = self
      .tabs
      .iter()
      .map(|t| {
        json!({
          "id": t.id, "title": t.title, "url": display_url(&t.url), "icon": t.icon,
          "loading": t.loading, "private": t.private, "group_id": t.group_id, "frozen": t.frozen
        })
      })
      .collect();
    let crash_banner = self.crash_restore.as_ref().map(|s| json!({"count": s.tabs.len(), "ts": s.ts}));
    self.send(
      Src::Chrome,
      json!({
        "type": "state",
        "tabs": tabs,
        "groups": self.tab_groups.groups,
        "crash_restore": crash_banner,
        "active": self.active,
        "url": display_url(&url),
        "secure": url.starts_with("https://") || is_internal(&url),
        "internal": is_internal(&url),
        "loading": t.map(|t| t.loading).unwrap_or(false),
        "private": t.map(|t| t.private).unwrap_or(false),
        "can_back": can_back,
        "can_fwd": can_fwd,
        "bookmarked": self.bookmarks.id_for(&url).or_else(|| self.bookmarks.id_for(&display_url(&url))).is_some(),
        "bar": self.bookmark_bar_json(),
        "show_bar": self.settings.show_bookmarks_bar,
        "show_home": self.settings.show_home_button,
        "ai_enabled": self.settings.ai.enabled,
        "translate_lang": self.settings.translate_lang,
        "toolbar_hidden": self.settings.toolbar_hidden,
        "developer_mode": self.settings.developer_mode,
        "ai_open": self.ai_open,
        "ai_model": self.settings.ai.model,
        "ai_provider": self.settings.ai.provider,
        "theme": self.settings.theme,
        "glass": self.settings.glass,
        "maximized": self.window.is_maximized(),
        "cws_id": crx::id_from_store_url(&url).filter(|id| !self.ext_installed(id)),
        "extensions": self.pinned_extensions(),
        "pw_pending": self.pending_pw.is_some(),
        "downloads_active": self.downloads.items.iter().any(|d| d.state == "progress" || d.state == "paused"),
        "agent_running": self.agent_stop.is_some(),
        "update": self.update_badge(),
        "adblock": self.adblock_json(),
      }),
    );
    let title = t.map(|t| t.title.clone()).unwrap_or_default();
    self.window.set_title(&if title.is_empty() { "RustNav".into() } else { format!("{} - RustNav", title) });
  }

  // ---------------------------------------------------------------- Pop-ups

  fn close_popup(&mut self) {
    if self.popup.take().is_some() {
      self.popup_kind.clear();
      self.send(Src::Chrome, json!({"type":"popup_closed"}));
    }
  }

  fn open_popup(&mut self, kind: &str, x: f64, y: f64, w: f64, h: f64, data: Value, url: Option<String>, focus: bool) {
    self.popup = None;
    // Coordonnées reçues en pixels CSS de l'interface.
    let k = self.ui_scale;
    let (x, y, w, h) = (x * k, y * k, w * k, h * k);
    let (ww, wh) = self.win_size();
    let f = self.frame();
    let w = w.min(ww - 8.0);
    let h = h.min(wh - y - 8.0);
    let x = (x + f).clamp(4.0, (ww - w - 4.0).max(4.0));
    let reg = self.register_protocol();
    let proxy = self.proxy.clone();
    let target = url.clone().unwrap_or_else(|| internal(&format!("popup#{}", kind)));
    let mut b = Self::builder(&mut self.ctx, &proxy, Src::Popup, reg)
      .with_url(&target)
      .with_bounds(Self::rect(x, y, w, h))
      .with_focused(focus);
    if url.is_none() {
      b = b.with_transparent(false);
    } else {
      // Page d'extension : fermeture au clic extérieur.
      b = b
        .with_initialization_script("window.addEventListener('blur',()=>{try{window.ipc.postMessage(JSON.stringify({cmd:'popup_close'}))}catch(e){}});")
        .with_initialization_script_for_main_only(EXT_SIZE_JS, true);
    }
    match b.build_as_child(&self.window) {
      Ok(wv) => {
        #[cfg(windows)]
        {
          let p = self.proxy.clone();
          win::on_new_window(&wv, move |key, url| {
            let _ = p.send_event(UserEvent::WindowRequest { tab: 0, url, key });
          });
        }
        if url.is_none() {
          #[cfg(windows)]
          win::lock_zoom_100(&wv);
          let _ = wv.zoom(1.0);
        }
        if focus {
          let _ = wv.focus();
        }
        self.popup = Some(wv);
        self.popup_kind = kind.to_string();
        self.popup_data = data;
        self.popup_rect = (x, y, w, h);
      }
      Err(e) => self.toast(&format!("Pop-up impossible : {}", e)),
    }
  }

  /// Comme Chrome : la fenêtre prend la taille du contenu (800 x 600 au plus, sans sortir de la fenêtre).
  fn fit_ext_popup(&mut self, w: f64, h: f64) {
    if w < 1.0 || h < 1.0 {
      return;
    }
    let (ww, wh) = self.win_size();
    let (x, y, old_w, _) = self.popup_rect;
    let w = w.clamp(160.0, 800.0).min(ww - 8.0);
    let h = h.clamp(40.0, 600.0).min((wh - y - 8.0).max(40.0));
    // Le bord droit reste sous le bouton.
    let x = (x + old_w - w).clamp(4.0, (ww - w - 4.0).max(4.0));
    if let Some(wv) = &self.popup {
      let _ = wv.set_bounds(Self::rect(x, y, w, h));
      self.popup_rect = (x, y, w, h);
    }
  }

  fn resize_popup_h(&mut self, desired_h: f64) {
    if self.popup_kind == "extpopup" {
      return;
    }
    let (_, wh) = self.win_size();
    let (x, y, w, _) = self.popup_rect;
    let h = (desired_h * self.ui_scale).ceil().clamp(64.0, (wh - y - 10.0).max(80.0));
    if let Some(wv) = &self.popup {
      let _ = wv.set_bounds(Self::rect(x, y, w, h));
      self.popup_rect.3 = h;
    }
  }

  // ---------------------------------------------------------------- Panneau IA

  fn ensure_ai_view(&mut self) {
    if self.ai_view.is_some() {
      return;
    }
    let reg = self.register_protocol();
    let proxy = self.proxy.clone();
    let (w, h) = self.win_size();
    let ch = self.chrome_h();
    let r = Self::builder(&mut self.ctx, &proxy, Src::Ai, reg)
      .with_url(internal("ai"))
      .with_bounds(Self::rect(w - self.ai_width, ch, self.ai_width, h - ch))
      .build_as_child(&self.window);
    match r {
      Ok(v) => self.ai_view = Some(v),
      Err(e) => self.toast(&format!("Panneau IA indisponible : {}", e)),
    }
  }

  fn set_ai_open(&mut self, open: bool) {
    if open && !self.settings.ai.enabled {
      self.toast("L'IA est désactivée (Paramètres › IA).");
      return;
    }
    if open {
      self.ensure_ai_view();
    }
    self.ai_open = open;
    self.layout();
    self.push_state();
    self.next_live = Instant::now();
  }

  fn ai_cfg(&self) -> ai::Cfg {
    ai::Cfg { s: self.settings.ai.clone(), key: self.settings.api_key() }
  }

  /// Observation de la page : DOM (+ repères) puis capture d'écran.
  fn snapshot(&mut self, mark: bool, then: Then) {
    let Some(wv) = self.active_tab().and_then(|t| t.wv.as_ref()) else {
      self.finish_snapshot(json!({}), None, then, mark);
      return;
    };
    let p = self.proxy.clone();
    let then_cell = Arc::new(Mutex::new(Some(then)));
    let tc = then_cell.clone();
    let js = format!("(function(){{try{{return JSON.stringify(window.__rn?__rn.observe({}):{{}})}}catch(e){{return '{{}}'}}}})()", mark);
    let r = wv.evaluate_script_with_callback(&js, move |res| {
      if let Some(then) = tc.lock().ok().and_then(|mut g| g.take()) {
        let _ = p.send_event(UserEvent::SnapDom { dom: res, then, mark });
      }
    });
    if r.is_err() {
      if let Some(then) = then_cell.lock().ok().and_then(|mut g| g.take()) {
        self.finish_snapshot(json!({}), None, then, mark);
      }
    }
  }

  fn on_snap_dom(&mut self, dom: String, then: Then, mark: bool) {
    // Résultat : chaîne JSON d'une chaîne JSON.
    let dom: Value = serde_json::from_str::<String>(&dom)
      .ok()
      .and_then(|s| serde_json::from_str(&s).ok())
      .or_else(|| serde_json::from_str(&dom).ok())
      .unwrap_or(json!({}));
    let want_img = self.settings.ai.vision;
    #[cfg(windows)]
    if want_img {
      if let Some(wv) = self.active_tab().and_then(|t| t.wv.as_ref()) {
        let p = self.proxy.clone();
        let cell = Arc::new(Mutex::new(Some((dom.clone(), then))));
        let c2 = cell.clone();
        let ok = win::capture(wv, move |bytes| {
          if let Some((dom, then)) = c2.lock().ok().and_then(|mut g| g.take()) {
            let _ = p.send_event(UserEvent::SnapDone { dom, img: if bytes.is_empty() { None } else { Some(bytes) }, then, mark });
          }
        });
        if ok {
          return;
        }
        if let Some((dom, then)) = cell.lock().ok().and_then(|mut g| g.take()) {
          self.finish_snapshot(dom, None, then, mark);
        }
        return;
      }
    }
    let _ = want_img;
    self.finish_snapshot(dom, None, then, mark);
  }

  fn finish_snapshot(&mut self, dom: Value, img: Option<Vec<u8>>, then: Then, mark: bool) {
    if mark {
      self.eval_active("window.__rn && __rn.unmark()");
    }
    let t = self.active_tab();
    let obs = ai::Observation {
      url: t.map(|t| t.url.clone()).unwrap_or_default(),
      title: t.map(|t| t.title.clone()).unwrap_or_default(),
      elements: dom["elements"].as_str().unwrap_or("").to_string(),
      text: dom["text"].as_str().unwrap_or("").to_string(),
      image: img.map(|b| B64.encode(b)),
    };
    match then {
      Then::Agent(tx) => {
        let _ = tx.send(obs);
      }
      Then::Chat { text } => {
        let ctx_text = format!(
          "{}\n\n---\nContexte de la page active :\nURL : {}\nTitre : {}\nTexte (extrait) :\n{}",
          text, obs.url, obs.title, obs.text
        );
        if let Some(img) = &obs.image {
          self.send(Src::Ai, json!({"type":"shot","src": format!("data:image/jpeg;base64,{}", img)}));
        }
        self.start_chat(ctx_text, obs.image);
      }
    }
  }

  fn start_chat(&mut self, text: String, image: Option<String>) {
    if let Some(s) = self.chat_stop.take() {
      s.store(true, Ordering::SeqCst);
    }
    let stop = Arc::new(AtomicBool::new(false));
    self.chat_stop = Some(stop.clone());
    for m in self.chat.iter_mut() {
      m.image = None; // seules les images récentes sont envoyées
    }
    self.chat.push(ai::Msg { role: "user".into(), text, image });
    if self.chat.len() > 30 {
      self.chat.drain(0..self.chat.len() - 30);
    }
    let cfg = self.ai_cfg();
    let msgs = self.chat.clone();
    let p = self.proxy.clone();
    let p_delta = self.proxy.clone();
    let live_ctx = format!(
      "\n\nÉTAT ACTUEL DU NAVIGATEUR DE L'UTILISATEUR :\n- Thème : {} | Liquid Glass : {} (opacité {}%, flou {}px)\n- Bloqueur de pubs (uBlock) : {}\n- Modèle IA actif : {} ({})\n- Nombre d'onglets ouverts : {}",
      self.settings.theme,
      if self.settings.glass.enabled { "activé" } else { "désactivé" },
      self.settings.glass.opacity,
      self.settings.glass.blur,
      if self.settings.adblock { "activé" } else { "désactivé" },
      self.settings.ai.model,
      self.settings.ai.provider,
      self.tabs.len()
    );
    let system = if cfg.s.system_prompt.trim().is_empty() {
      format!("{}{}", ai::CHAT_SYSTEM, live_ctx)
    } else {
      format!("{}{}\n\nInstructions personnalisées de l'utilisateur :\n{}", ai::CHAT_SYSTEM, live_ctx, cfg.s.system_prompt)
    };
    std::thread::spawn(move || {
      let r = ai::chat_stream(&cfg, &system, &msgs, stop, move |delta| {
        let _ = p_delta.send_event(UserEvent::ChatDelta(delta.to_string()));
      });
      let _ = p.send_event(UserEvent::ChatReply(r));
    });
  }

  fn start_agent(&mut self, task: String) {
    if let Some(s) = self.agent_stop.take() {
      s.store(true, Ordering::SeqCst);
    }
    let stop = Arc::new(AtomicBool::new(false));
    self.agent_stop = Some(stop.clone());
    let cfg = self.ai_cfg();
    let p1 = self.proxy.clone();
    let p2 = self.proxy.clone();
    self.send(Src::Ai, json!({"type":"agent_start","task":task}));
    self.push_state();
    std::thread::spawn(move || {
      ai::run_agent(
        cfg,
        task,
        stop,
        move |req| {
          let _ = p1.send_event(UserEvent::Agent(req));
        },
        move |v| {
          let _ = p2.send_event(UserEvent::ToAi(v));
        },
      );
    });
  }

  fn agent_act(&mut self, action: Value, tx: Sender<String>) {
    let kind = action["type"].as_str().unwrap_or("");
    let s = |x: &str| x.to_string();
    match kind {
      "navigate" => {
        let u = action["url"].as_str().unwrap_or("").to_string();
        self.navigate(&u);
        let _ = tx.send(s("navigation lancée"));
      }
      "search" => {
        let q = action["query"].as_str().unwrap_or("").to_string();
        let u = self.settings.search_url(&q);
        self.navigate(&u);
        let _ = tx.send(s("recherche lancée"));
      }
      "back" => {
        self.eval_active("history.back()");
        let _ = tx.send(s("ok"));
      }
      "forward" => {
        self.eval_active("history.forward()");
        let _ = tx.send(s("ok"));
      }
      "reload" => {
        self.eval_active("location.reload()");
        let _ = tx.send(s("ok"));
      }
      "new_tab" => {
        let u = resolve_input(action["url"].as_str().unwrap_or(""), &self.settings);
        self.new_tab(&u, false, true);
        let _ = tx.send(s("nouvel onglet ouvert"));
      }
      "wait" => {
        let _ = tx.send(s("attente"));
      }
      _ => {
        let Some(wv) = self.active_tab().and_then(|t| t.wv.as_ref()) else {
          let _ = tx.send(s("aucun onglet"));
          return;
        };
        let p = self.proxy.clone();
        let js = format!("(function(){{try{{return window.__rn?__rn.act({}):'script absent'}}catch(e){{return 'erreur: '+e}}}})()", action);
        let tx2 = tx.clone();
        if wv
          .evaluate_script_with_callback(&js, move |res| {
            let _ = p.send_event(UserEvent::AgentActJs { result: res, tx: tx2.clone() });
          })
          .is_err()
        {
          let _ = tx.send(s("échec d'exécution"));
        }
      }
    }
  }

  fn live_tick(&mut self) {
    // Plein écran d'une page : le panneau est masqué, inutile de capturer (coûteux en cloud gaming).
    if !(self.ai_open && self.settings.ai.enabled && self.settings.ai.live_stream) || self.capture_busy || self.html_fullscreen {
      return;
    }
    #[cfg(windows)]
    if let Some(wv) = self.active_tab().and_then(|t| t.wv.as_ref()) {
      let p = self.proxy.clone();
      if win::capture(wv, move |b| {
        let _ = p.send_event(UserEvent::LiveFrame(b));
      }) {
        self.capture_busy = true;
      }
    }
  }

  // ---------------------------------------------------------------- Extensions

  fn any_view(&self) -> &WebView {
    self.active_tab().and_then(|t| t.wv.as_ref()).unwrap_or(&self.chrome)
  }

  #[allow(unused_variables)]
  fn refresh_extensions(&self, req: Option<(Src, Value)>) {
    #[cfg(windows)]
    {
      let p = self.proxy.clone();
      win::list_extensions(self.any_view(), move |list| {
        // Seules les extensions installées par RustNav (dossier dans `extensions/`) sont listées :
        // WebView2 renvoie aussi ses composants internes (Microsoft Clipboard Extension, PDF Viewer…).
        let list = list
          .into_iter()
          .filter_map(|e| {
            let dir = crx::ext_dir(&e.id, &e.name)?;
            let info = Some(crx::manifest_info(&dir)?);
            let dname = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            Some(json!({
              "id": e.id, "name": e.name, "enabled": e.enabled,
              "version": info.as_ref().map(|i| i.0["version"].clone()).unwrap_or(Value::Null),
              "description": info.as_ref().map(|i| crx::resolve_msg(&dir, &i.0, i.0["description"].as_str().unwrap_or(""))).unwrap_or_default(),
              "popup": info.as_ref().and_then(|i| i.2.clone()),
              "dir": dname,
              "unpacked": dname.starts_with("local-"),
              "source": std::fs::read_to_string(dir.join(crx::SOURCE_FILE)).ok(),
              "icon": info.as_ref().and_then(|i| i.3.clone()).map(|ic| internal(&format!("exticon/{}/{}", dname, ic.trim_start_matches('/')))),
              "options": info.as_ref().and_then(|i| i.0["options_page"].as_str().or(i.0["options_ui"]["page"].as_str()).map(String::from)),
            }))
          })
          .collect();
        let _ = p.send_event(UserEvent::ExtList { req, list });
      });
    }
    #[cfg(not(windows))]
    {
      let _ = self.proxy.send_event(UserEvent::ExtList { req, list: vec![] });
    }
  }

  fn install_extension_dir(&mut self, dir: PathBuf, name: String, pin: bool) {
    #[cfg(windows)]
    {
      let p = self.proxy.clone();
      let d = dir.clone();
      win::add_extension(self.any_view(), &dir, move |r| {
        let r = r.map(|e| (e.id, if e.name.is_empty() { name } else { e.name }));
        let _ = p.send_event(UserEvent::ExtAdded { dir: d, pin, r });
      });
    }
    #[cfg(not(windows))]
    {
      let _ = (dir, name, pin);
      self.toast("Les extensions Chrome nécessitent la version Windows (WebView2).");
    }
  }

  #[cfg(windows)]
  fn on_ext_added(&mut self, dir: PathBuf, pin: bool, r: Result<(String, String), String>) {
    let folder = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    match r {
      Ok((id, name)) => {
        if folder.starts_with("local-") {
          let _ = std::fs::write(dir.join(crx::ID_FILE), &id);
          self.ext_dirs.insert(id.clone(), dir.clone());
        }
        if pin && !self.settings.pinned_extensions.contains(&id) {
          self.settings.pinned_extensions.push(id.clone());
          self.settings.save();
        }
        journal::log("extension", &format!("installée : {} ({})", name, id));
        self.toast(&format!("Extension « {} » installée", name));
      }
      Err(e) => {
        // Refusée par WebView2 : on ne garde ni le dossier (sinon elle paraîtrait installée) ni l'épingle.
        if dir.parent() == Some(crx::extensions_dir().as_path()) && !dir.join(crx::ID_FILE).exists() {
          let _ = std::fs::remove_dir_all(&dir);
        }
        self.settings.pinned_extensions.retain(|x| x != &folder);
        self.settings.save();
        journal::log("extension", &format!("refusée ({}) : {}", folder, e));
        self.toast(&format!("Échec de l'installation : {}", e));
      }
    }
    self.ext_changed();
  }

  /// Charge un dossier non empaqueté : copié dans `extensions/`, l'origine est retenue pour « Recharger ».
  fn load_unpacked(&mut self, path: &std::path::Path) -> Value {
    let fail = |e: &str| json!({"ok": false, "error": e});
    let Some((_, name, _, _)) = crx::manifest_info(path) else {
      return fail("Dossier invalide (manifest.json introuvable)");
    };
    if path.starts_with(crx::extensions_dir()) {
      return fail("Dossier invalide (manifest.json introuvable)");
    }
    // Déjà chargée depuis ce dossier : on la recharge, sans créer de doublon.
    if let Some((id, _)) = self.ext_dirs.iter().find(|(_, d)| crx::source_of(d).as_deref() == Some(path)) {
      let id = id.clone();
      return self.reload_unpacked(&id);
    }
    let dest = crx::extensions_dir().join(format!("local-{}", store::now_ms()));
    if crx::copy_unpacked(path, &dest).is_err() {
      let _ = std::fs::remove_dir_all(&dest);
      return fail("Copie impossible");
    }
    self.install_extension_dir(dest, name, false);
    json!({"ok": true})
  }

  fn pick_unpacked(&mut self, src: Src, req: Value) {
    #[cfg(windows)]
    {
      use tao::platform::windows::WindowExtWindows;
      let hwnd = self.window.hwnd() as isize;
      let p = self.proxy.clone();
      std::thread::spawn(move || {
        let path = win::pick_folder(hwnd, "Dossier de l'extension non empaquetée");
        let _ = p.send_event(UserEvent::Unpacked { src, req, path });
      });
    }
    #[cfg(not(windows))]
    {
      self.toast("Les extensions Chrome nécessitent la version Windows (WebView2).");
      self.send(src, json!({"type":"reply","req": req, "data": {"cancelled": true}}));
    }
  }

  /// Recopie le dossier d'origine au même endroit (même identifiant, épingle conservée).
  fn reload_unpacked(&mut self, id: &str) -> Value {
    let fail = |e: &str| json!({"ok": false, "error": e});
    let dir = self.ext_path(id);
    let Some(source) = crx::source_of(&dir) else {
      return fail("Dossier d'origine inconnu");
    };
    let fresh = dir.with_extension("new");
    if !source.join("manifest.json").exists() || crx::copy_unpacked(&source, &fresh).is_err() {
      let _ = std::fs::remove_dir_all(&fresh);
      return fail("Dossier d'origine introuvable");
    }
    if self.popup_kind == "extpopup" {
      self.close_popup();
    }
    self.finish_reload(dir);
    json!({"ok": true})
  }

  fn finish_reload(&mut self, dir: PathBuf) {
    let fresh = dir.with_extension("new");
    // L'identifiant suit la copie : un manifeste refusé ne fait pas disparaître l'extension.
    let _ = std::fs::copy(dir.join(crx::ID_FILE), fresh.join(crx::ID_FILE));
    if std::fs::remove_dir_all(&dir).is_err() || std::fs::rename(&fresh, &dir).is_err() {
      journal::log("extension", "rechargement : remplacement du dossier impossible");
    }
    let name = crx::manifest_info(&dir).map(|i| i.1).unwrap_or_default();
    self.install_extension_dir(dir, name, false);
  }

  /// Après un changement d'extensions : relit l'état, met à jour la barre d'outils,
  /// les pages internes (rnav://extensions) et le bouton des fiches du Web Store.
  fn ext_changed(&mut self) {
    self.refresh_extensions(None);
    for t in self.tabs.iter().filter(|t| is_internal(&t.url)) {
      self.send(Src::Tab(t.id), json!({"type": "ext_changed"}));
    }
    self.push_cws_state();
    self.push_state();
  }

  /// Installée = fichiers présents ET extension connue de WebView2 (elle a pu être retirée par le Store).
  fn ext_installed(&self, id: &str) -> bool {
    crx::is_valid_id(id)
      && crx::extensions_dir().join(id).join("manifest.json").exists()
      && self.ext_state.as_ref().map(|m| m.contains_key(id)).unwrap_or(true)
  }

  /// Indique aux fiches du Chrome Web Store ouvertes si leur extension est installée.
  fn push_cws_state(&self) {
    for t in &self.tabs {
      if let Some(id) = crx::id_from_store_url(&t.url) {
        self.send(Src::Tab(t.id), json!({"type": "cws_state", "id": id, "installed": self.ext_installed(&id)}));
      }
    }
  }

  // ---------------------------------------------------------------- Bloqueur de pubs

  fn adblock_json(&self) -> Value {
    json!({
      "type": "adblock",
      "enabled": self.settings.adblock,
      "supported": cfg!(windows),
      "blocked": shield::blocked_count(),
    })
  }

  fn push_adblock(&self) {
    let v = self.adblock_json();
    self.send(Src::Chrome, v.clone());
    for t in self.tabs.iter().filter(|t| is_internal(&t.url)) {
      self.send(Src::Tab(t.id), v.clone());
    }
  }

  /// Applique le réglage au bouclier ; la page affichée est rechargée pour que l'effet se voie.
  fn apply_adblock(&mut self) {
    shield::set_enabled(self.settings.adblock);
    if self.active_tab().is_some_and(|t| !is_internal(&t.url)) {
      self.eval_active("location.reload()");
    }
    self.push_adblock();
  }

  /// Une fois : l'extension uBlock Origin Lite que RustNav installait seul est mise en pause
  /// (le bouclier la remplace). Elle reste dans la liste, réactivable par l'utilisateur.
  #[cfg(windows)]
  fn retire_ubo(&mut self) {
    if self.settings.ubo_retired {
      return;
    }
    self.settings.ubo_retired = true;
    self.settings.save();
    if crx::extensions_dir().join(UBO_LITE_ID).join("manifest.json").exists() {
      let p = self.proxy.clone();
      win::enable_extension(self.any_view(), UBO_LITE_ID.into(), false, move || {
        let _ = p.send_event(UserEvent::ExtChanged);
      });
    }
  }

  // ---------------------------------------------------------------- Thème

  /// Applique le thème et le mode Liquid Glass courants à la fenêtre et à toutes les webviews.
  fn broadcast_theme(&self) {
    let light = self.settings.is_light();
    let _ = self.window.set_background_color(Some(if light { (233, 235, 240, 255) } else { (18, 20, 25, 255) }));
    let js = format!(
      "if(window.rn){{rn.theme&&rn.theme({});rn.glass&&rn.glass({});}}",
      json!(self.settings.theme),
      json!(self.settings.glass)
    );
    let _ = self.chrome.evaluate_script(&js);
    if let Some(a) = &self.ai_view {
      let _ = a.evaluate_script(&js);
    }
    if let Some(p) = &self.popup {
      if self.popup_kind != "extpopup" {
        let _ = p.evaluate_script(&js);
      }
    }
    for t in self.tabs.iter().filter(|t| is_internal(&t.url)) {
      if let Some(wv) = &t.wv {
        let _ = wv.evaluate_script(&js);
      }
    }
  }

  // ---------------------------------------------------------------- Téléchargements

  // ---------------------------------------------------------------- Raccourcis

  fn shortcut(&mut self, k: &str) {
    match k {
      "Ctrl+T" => {
        self.new_tab("", false, true);
      }
      "Ctrl+Shift+N" => {
        self.new_tab("", true, true);
      }
      "Ctrl+N" => {
        self.new_tab("", false, true);
      }
      "Ctrl+W" | "Ctrl+F4" => self.close_tab(self.active),
      "Ctrl+Shift+T" => {
        if let Some(u) = self.closed.pop() {
          self.new_tab(&u, false, true);
        }
      }
      "Ctrl+Tab" | "Ctrl+PageDown" | "Ctrl+Shift+Tab" | "Ctrl+PageUp" => {
        if let Some(i) = self.tabs.iter().position(|t| t.id == self.active) {
          let n = self.tabs.len();
          let j = if k.contains("Shift") || k.ends_with("PageUp") { (i + n - 1) % n } else { (i + 1) % n };
          let id = self.tabs[j].id;
          self.activate(id);
        }
      }
      "Ctrl+L" | "Alt+D" | "F6" => {
        let _ = self.chrome.focus();
        let _ = self.chrome.evaluate_script("window.rn && rn.focusOmnibox()");
      }
      "Ctrl+D" => {
        let _ = self.chrome.evaluate_script("window.rn && rn.openStar()");
      }
      "Ctrl+H" => self.open_internal("history"),
      "Ctrl+J" => self.open_internal("downloads"),
      "Ctrl+Shift+O" => self.open_internal("bookmarks"),
      "Ctrl+Shift+Delete" => self.open_internal("settings#privacy"),
      "Ctrl+Shift+B" => {
        self.settings.show_bookmarks_bar = !self.settings.show_bookmarks_bar;
        self.settings.save();
        self.layout();
        self.push_state();
      }
      "Alt+ArrowLeft" | "BrowserBack" => self.eval_active("history.back()"),
      "Alt+ArrowRight" | "BrowserForward" => self.eval_active("history.forward()"),
      "Alt+Home" => {
        let h = self.settings.homepage.clone();
        self.navigate(&h);
      }
      "F11" => {
        self.fullscreen = !self.fullscreen;
        self.window.set_fullscreen(if self.fullscreen { Some(Fullscreen::Borderless(None)) } else { None });
        self.layout();
      }
      "Ctrl+Shift+A" | "Ctrl+E" => {
        let o = !self.ai_open;
        self.set_ai_open(o);
      }
      "F12" | "Ctrl+Shift+I" => {
        if let Some(wv) = self.active_tab().and_then(|t| t.wv.as_ref()) {
          wv.open_devtools();
        }
      }
      k if k.starts_with("Ctrl+") && k.len() == 6 => {
        if let Some(d) = k[5..].chars().next().and_then(|c| c.to_digit(10)) {
          if d >= 1 && !self.tabs.is_empty() {
            let i = if d == 9 { self.tabs.len() - 1 } else { (d as usize - 1).min(self.tabs.len() - 1) };
            let id = self.tabs[i].id;
            self.activate(id);
          }
        }
      }
      _ => {}
    }
  }

  fn open_internal(&mut self, page: &str) {
    let url = internal(page);
    let base = url.split('#').next().unwrap_or("").to_string();
    if let Some(id) = self.tabs.iter().find(|t| t.url.split('#').next() == Some(base.as_str())).map(|t| t.id) {
      self.activate(id);
      if let Some(t) = self.tab_mut(id) {
        t.url = url.clone();
        if let Some(wv) = &t.wv {
          let _ = wv.load_url(&url);
        }
      }
      return;
    }
    // Réutilise l'onglet « Nouvel onglet » actif s'il est vide.
    if let Some(t) = self.active_tab() {
      if is_internal(&t.url) && t.url.contains("newtab") {
        self.navigate(&url);
        return;
      }
    }
    self.new_tab(&url, false, true);
  }

  // ---------------------------------------------------------------- IPC

  fn on_unlocked(&mut self, ok: bool, src: Src, uri: String, body: String) {
    self.unlock_pending = false;
    if ok {
      self.unlocked_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
      self.on_ipc(src, uri, body);
    } else if let Ok(m) = serde_json::from_str::<Value>(&body) {
      self.send(src, json!({"type":"reply","req": m["req"], "data": Value::Null}));
      self.toast("Vérification Windows annulée ou refusée.");
    }
  }

  fn on_imported(&mut self, src: Src, req: Value, data: Result<import::Data, String>) {
    let result = match data {
      Ok(d) => {
        let errors = d.errors.clone();
        let (marks, pages) = import::merge(d, &mut self.bookmarks, &mut self.history);
        if marks > 0 {
          self.bookmarks.save();
        }
        self.history.save();
        self.push_state();
        journal::log("import", &format!("{} favoris, {} pages {}", marks, pages, errors.join(" ; ")));
        json!({"ok": errors.is_empty(), "bookmarks": marks, "history": pages, "error": errors.join(" ; ")})
      }
      Err(e) => {
        journal::log("import", &format!("échec : {}", e));
        json!({"ok": false, "bookmarks": 0, "history": 0, "error": e})
      }
    };
    self.send(src, json!({"type":"reply","req": req, "data": result}));
  }

  fn on_ipc(&mut self, src: Src, uri: String, body: String) {
    let Ok(m) = serde_json::from_str::<Value>(&body) else { return };
    let cmd = m["cmd"].as_str().unwrap_or("").to_string();
    // Dernières actions de l'interface, pour reproduire un blocage (nom seul, sans données).
    if matches!(src, Src::Chrome | Src::Popup) && !matches!(cmd.as_str(), "mousedown" | "suggest" | "popup_close" | "get") {
      journal::log("action", &cmd.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(30).collect::<String>());
    }
    let trusted = match src {
      Src::Chrome | Src::Ai | Src::Shelf => is_internal(&uri),
      // Une pop-up d'extension (chrome-extension://) est du code tiers : jamais de confiance.
      Src::Popup => is_internal(&uri),
      Src::Tab(_) => is_internal(&uri),
    };
    let popup_trusted = src == Src::Popup && is_internal(&uri);

    // ---- Commandes autorisées pour toutes les pages web
    match cmd.as_str() {
      "key" => {
        // Une page ne peut piloter le navigateur que si elle est active et passe par notre script.
        let allowed = match src {
          Src::Tab(id) => id == self.active && self.token_ok(src, &m),
          Src::Popup => is_internal(&uri),
          _ => true,
        };
        if !allowed {
          return;
        }
        let k = m["k"].as_str().unwrap_or("").to_string();
        self.shortcut(&k);
        return;
      }
      "keep" => {
        if let Src::Tab(id) = src {
          if let Some(t) = self.tab_mut(id) {
            t.keep = true;
          }
        }
        return;
      }
      "mousedown" => {
        if self.popup.is_some() && self.popup_kind != "suggest" {
          self.close_popup();
        }
        return;
      }
      "popup_close" if src == Src::Popup => {
        self.close_popup();
        return;
      }
      // Dimensions seulement : accepté d'une pop-up d'extension, bornées ensuite.
      "ext_size" => {
        if src == Src::Popup && self.popup_kind == "extpopup" {
          self.fit_ext_popup(m["w"].as_f64().unwrap_or(0.0), m["h"].as_f64().unwrap_or(0.0));
        }
        return;
      }
      "urlchange" => {
        if let Src::Tab(id) = src {
          let url = m["url"].as_str().unwrap_or("").to_string();
          if let Some(t) = self.tab_mut(id) {
            // Même origine que la page émettrice : pas d'usurpation de la barre d'adresse.
            if !url.is_empty() && !url.starts_with("about:") && store::origin_of(&url) == store::origin_of(&uri) {
              t.url = url;
            }
          }
          if id == self.active {
            self.push_state();
          }
        }
        return;
      }
      "meta" => {
        if let (Src::Tab(id), false) = (src, is_internal(&uri)) {
          let icon = m["icon"].as_str().unwrap_or("").to_string();
          if icon.starts_with("https://") || icon.starts_with("http://") || icon.starts_with("data:image/") {
            if let Some(t) = self.tab_mut(id) {
              t.icon = icon.chars().take(100_000).collect();
            }
            self.push_state();
          }
        }
        return;
      }
      "pw_submit" => {
        if let Src::Tab(id) = src {
          if !self.settings.passwords_enabled || self.tab(id).map(|t| t.private).unwrap_or(true) || is_internal(&uri) {
            return;
          }
          let origin = store::origin_of(&uri);
          let user = m["username"].as_str().unwrap_or("").chars().take(500).collect::<String>();
          let pass = m["password"].as_str().unwrap_or("").chars().take(1000).collect::<String>();
          if pass.is_empty() || self.passwords.never_save.contains(&origin) || self.passwords.exists(&origin, &user, &pass) {
            return;
          }
          self.pending_pw = Some((origin, user, pass));
          self.push_state();
          let _ = self.chrome.evaluate_script("window.rn && rn.openSavePw()");
        }
        return;
      }
      "pw_query" | "pw_fill" if !self.token_ok(src, &m) => return,
      "pw_query" => {
        if !self.settings.passwords_enabled || is_internal(&uri) {
          return;
        }
        let origin = store::origin_of(&uri);
        let creds = self.passwords.for_origin(&origin);
        let list: Vec<Value> = creds.iter().map(|c| json!({"id": c.id, "username": c.username})).collect();
        // Connexion automatique : un seul identifiant pour ce site (hors navigation privée).
        let auto = self.settings.passwords_autosignin
          && creds.len() == 1
          && matches!(src, Src::Tab(id) if self.tab(id).map(|t| !t.private).unwrap_or(false));
        let auto_id = if auto { creds.first().map(|c| c.id) } else { None };
        self.send(src, json!({"type":"pw_list","items": list}));
        if let Some(id) = auto_id {
          if let (Some(pass), Some(c)) = (self.passwords.reveal(id), self.passwords.items.iter_mut().find(|c| c.id == id)) {
            c.last_used = store::now_ms();
            let user = c.username.clone();
            self.send(src, json!({"type":"pw_fill","username": user, "password": pass}));
          }
        }
        return;
      }
      "pw_fill" => {
        let origin = store::origin_of(&uri);
        let id = m["id"].as_u64().unwrap_or(0);
        if let Some(c) = self.passwords.items.iter_mut().find(|c| c.id == id && c.origin == origin) {
          c.last_used = store::now_ms();
          let user = c.username.clone();
          if let Some(pass) = self.passwords.reveal(id) {
            self.send(src, json!({"type":"pw_fill","username": user, "password": pass}));
          }
        }
        return;
      }
      "cws_install" => {
        let id = m["id"].as_str().unwrap_or("").to_string();
        let from_store = uri.starts_with("https://chromewebstore.google.com/") || uri.starts_with("https://chrome.google.com/webstore");
        if (from_store || trusted) && crx::is_valid_id(&id) {
          if self.ext_installed(&id) {
            // Déjà installée (bouton « Installée » ou « Supprimer de Chrome » du Store) : pas de
            // réinstallation, qui écraserait les fichiers chargés ; gestion dans rnav://extensions.
            let name = crx::manifest_info(&crx::extensions_dir().join(&id)).map(|i| i.1).unwrap_or_default();
            self.toast(&format!("« {} » est déjà installée : gérez-la ici.", name));
            self.open_internal("extensions");
            self.push_cws_state();
          } else {
            let _ = self.chrome.evaluate_script(&format!("window.rn && rn.confirmInstall({})", json!(id)));
          }
        }
        return;
      }
      "cws_query" => {
        // Fiche du Web Store : état du bouton « Ajouter à RustNav ».
        if let Src::Tab(t) = src {
          let id = m["id"].as_str().unwrap_or("").to_string();
          if uri.starts_with("https://chromewebstore.google.com/") && crx::is_valid_id(&id) {
            self.send(Src::Tab(t), json!({"type": "cws_state", "id": id, "installed": self.ext_installed(&id)}));
          }
        }
        return;
      }
      _ => {}
    }

    if !trusted {
      return;
    }
    let req = m["req"].clone();
    let reply = |app: &App, data: Value| app.send(src, json!({"type":"reply","req": req, "data": data}));

    // Comme Chrome : montrer, modifier ou exporter un mot de passe demande le code Windows.
    if matches!(cmd.as_str(), "pw_reveal" | "pw_update" | "pw_export") && !self.unlocked_until.is_some_and(|t| t > std::time::Instant::now()) {
      if self.unlock_pending {
        reply(self, Value::Null);
        return;
      }
      self.unlock_pending = true;
      #[cfg(windows)]
      let hwnd = {
        use tao::platform::windows::WindowExtWindows;
        self.window.hwnd() as isize
      };
      #[cfg(not(windows))]
      let hwnd = 0;
      let proxy = self.proxy.clone();
      std::thread::spawn(move || {
        let ok = unlock::verify_user(hwnd, "Confirmez votre identité pour accéder à vos mots de passe.");
        let _ = proxy.send_event(UserEvent::Unlocked { ok, src, uri, body });
      });
      return;
    }

    match cmd.as_str() {
      "ready" => match src {
        Src::Shelf => {}
        Src::Chrome => {
          let _ = self.chrome.zoom(1.0);
          self.push_state();
          self.send(Src::Chrome, self.adblock_json());
        }
        Src::Ai => {
          let a = &self.settings.ai;
          self.send(Src::Ai, json!({"type":"config","provider":a.provider,"model":a.model,"live":a.live_stream,"vision":a.vision,"enabled":a.enabled,"theme":self.settings.theme,"glass":self.settings.glass,"has_key": !a.api_key_enc.is_empty()}));
        }
        Src::Popup => {
          let d = json!({"type":"popup","kind": self.popup_kind, "data": self.popup_data, "theme": self.settings.theme, "glass": self.settings.glass});
          self.send(Src::Popup, d);
        }
        Src::Tab(_) => {}
      },
      // -------- Navigation / onglets
      "navigate" => {
        let t = m["text"].as_str().unwrap_or("").to_string();
        self.close_popup();
        if m["new_tab"].as_bool().unwrap_or(false) {
          let u = resolve_input(&t, &self.settings);
          self.new_tab(&u, false, !m["background"].as_bool().unwrap_or(false));
        } else {
          self.navigate(&t);
        }
      }
      "back" => self.eval_active("history.back()"),
      "forward" => self.eval_active("history.forward()"),
      "reload" => {
        let aid = self.active;
        self.unfreeze_tab(aid);
        if let Some(t) = self.active_tab() {
          let u = t.url.clone();
          if let Some(wv) = &t.wv {
            let _ = wv.load_url(&u);
          }
        }
      }
      "stop" => self.eval_active("window.stop()"),
      "home" => {
        let h = self.settings.homepage.clone();
        self.navigate(&h);
      }
      "new_tab" => {
        let u = m["url"].as_str().map(|u| resolve_input(u, &self.settings)).unwrap_or_default();
        self.new_tab(&u, m["private"].as_bool().unwrap_or(false), true);
      }
      "close_tab" => {
        let id = m["id"].as_u64().map(|x| x as u32).unwrap_or(self.active);
        self.close_tab(id);
      }
      "activate" => {
        if let Some(id) = m["id"].as_u64() {
          self.activate(id as u32);
        }
      }
      "move_tab" => {
        let id = m["id"].as_u64().unwrap_or(0) as u32;
        let to = m["index"].as_u64().unwrap_or(0) as usize;
        if let Some(pos) = self.tabs.iter().position(|t| t.id == id) {
          let t = self.tabs.remove(pos);
          self.tabs.insert(to.min(self.tabs.len()), t);
          self.push_state();
        }
      }
      "duplicate_tab" => {
        let id = m["id"].as_u64().map(|x| x as u32).unwrap_or(self.active);
        if let Some((u, private)) = self.tab(id).map(|t| (t.url.clone(), t.private)) {
          self.new_tab(&u, private, true);
        }
      }
      "close_others" => {
        let keep = m["id"].as_u64().map(|x| x as u32).unwrap_or(self.active);
        let ids: Vec<u32> = self.tabs.iter().filter(|t| t.id != keep).map(|t| t.id).collect();
        for id in ids {
          self.close_tab(id);
        }
      }
      "reopen_closed" => self.shortcut("Ctrl+Shift+T"),
      "open_internal" => {
        let p = m["page"].as_str().unwrap_or("settings").to_string();
        self.close_popup();
        self.open_internal(&p);
      }
      "devtools" => {
        if let Some(wv) = self.active_tab().and_then(|t| t.wv.as_ref()) {
          wv.open_devtools();
        }
        self.close_popup();
      }
      "print" => {
        self.close_popup();
        self.eval_active("window.print()");
      }
      "zoom" => {
        let d = m["delta"].as_f64().unwrap_or(0.0);
        self.eval_active(&format!(
          "(function(){{var z=parseFloat(document.documentElement.style.zoom||1);z={};document.documentElement.style.zoom=z;}})()",
          if d == 0.0 { "1".to_string() } else { format!("Math.min(3,Math.max(0.3,z+({})))", d) }
        ));
      }
      "find" => {
        let q = m["text"].as_str().unwrap_or("");
        self.eval_active(&format!("window.find({}, false, {}, true)", json!(q), m["back"].as_bool().unwrap_or(false)));
      }
      "shortcut" => {
        let k = m["k"].as_str().unwrap_or("").to_string();
        self.close_popup();
        self.shortcut(&k);
      }
      "focus_content" => {
        if let Some(wv) = self.active_tab().and_then(|t| t.wv.as_ref()) {
          let _ = wv.focus();
        }
      }
      // -------- Gel / Dégel d'onglets & Groupes permanents
      "tab_freeze" => {
        let id = m["id"].as_u64().map(|x| x as u32).unwrap_or(self.active);
        self.close_popup();
        if self.freeze_tab(id) {
          self.toast("Onglet gelé (RAM libérée)");
        }
        self.push_state();
      }
      "tab_unfreeze" => {
        let id = m["id"].as_u64().map(|x| x as u32).unwrap_or(self.active);
        self.close_popup();
        self.unfreeze_tab(id);
        self.push_state();
      }
      "group_create" => {
        let name: String = m["name"].as_str().unwrap_or("Groupe").trim().chars().take(40).collect();
        let name = if name.is_empty() { "Groupe".into() } else { name };
        let color = m["color"].as_str().unwrap_or("blue").to_string();
        let color = if store::GROUP_COLORS.contains(&color.as_str()) { color } else { "blue".into() };
        let now = store::now_ms();
        let gid = format!("grp-{now:x}");
        self.tab_groups.groups.push(store::TabGroup {
          id: gid.clone(),
          name,
          color,
          collapsed: false,
          permanent: true,
          tabs: vec![],
          updated_ms: now,
        });
        if let Some(tid) = m["tab_id"].as_u64().map(|x| x as u32) {
          if let Some(t) = self.tab_mut(tid) {
            if !t.private {
              t.group_id = Some(gid.clone());
            }
          }
        }
        self.sync_groups_from_tabs();
        self.tab_groups.save();
        self.close_popup();
        self.push_state();
        reply(self, json!(gid));
      }
      "group_update" => {
        let id = m["id"].as_str().unwrap_or("").to_string();
        let mut collapse_now = false;
        if let Some(g) = self.tab_groups.find_mut(&id) {
          if let Some(name) = m["name"].as_str() {
            let n: String = name.trim().chars().take(40).collect();
            if !n.is_empty() {
              g.name = n;
            }
          }
          if let Some(c) = m["color"].as_str() {
            if store::GROUP_COLORS.contains(&c) {
              g.color = c.into();
            }
          }
          if let Some(col) = m["collapsed"].as_bool() {
            if col && !g.collapsed {
              collapse_now = true;
            }
            g.collapsed = col;
          }
          g.updated_ms = store::now_ms();
        }
        if collapse_now {
          let ids: Vec<u32> = self
            .tabs
            .iter()
            .filter(|t| t.group_id.as_deref() == Some(id.as_str()))
            .map(|t| t.id)
            .collect();
          if ids.contains(&self.active) {
            match self.tabs.iter().find(|t| !ids.contains(&t.id)).map(|t| t.id) {
              Some(other) => self.activate(other),
              None => {
                self.new_tab("", false, true);
              }
            }
          }
          for tid in ids {
            let _ = self.freeze_tab(tid);
          }
        }
        self.tab_groups.save();
        self.close_popup();
        self.push_state();
        reply(self, json!(true));
      }
      "group_assign" => {
        let tid = m["tab_id"].as_u64().unwrap_or(0) as u32;
        let gid = m["group_id"].as_str().map(String::from).filter(|s| !s.is_empty());
        if let Some(t) = self.tab_mut(tid) {
          if !t.private {
            t.group_id = gid.clone();
          }
        }
        // Place l'onglet juste après les autres onglets du même groupe
        if let Some(ref g) = gid {
          if let Some(pos) = self.tabs.iter().position(|t| t.id == tid) {
            let tab = self.tabs.remove(pos);
            let insert_at = self
              .tabs
              .iter()
              .rposition(|t| t.group_id.as_deref() == Some(g.as_str()))
              .map(|i| i + 1)
              .unwrap_or(pos.min(self.tabs.len()));
            self.tabs.insert(insert_at, tab);
          }
        }
        self.sync_groups_from_tabs();
        self.close_popup();
        self.push_state();
        reply(self, json!(true));
      }
      "group_freeze_all" | "group_unfreeze_all" => {
        let gid = m["id"].as_str().unwrap_or("").to_string();
        let ids: Vec<u32> = self
          .tabs
          .iter()
          .filter(|t| t.group_id.as_deref() == Some(gid.as_str()))
          .map(|t| t.id)
          .collect();
        if cmd == "group_freeze_all" {
          let mut n = 0;
          for tid in ids {
            if self.freeze_tab(tid) {
              n += 1;
            }
          }
          if n > 0 {
            self.toast(&format!("{} onglet(s) gelé(s) — RAM libérée", n));
          }
        } else {
          for tid in ids {
            self.unfreeze_tab(tid);
          }
          self.toast("Groupe dégelé");
        }
        self.close_popup();
        self.push_state();
        reply(self, json!(true));
      }
      "group_delete" => {
        let gid = m["id"].as_str().unwrap_or("").to_string();
        let close_tabs = m["close_tabs"].as_bool().unwrap_or(false);
        if self.tab_groups.remove(&gid) {
          self.tab_groups.save();
        }
        if close_tabs {
          let ids: Vec<u32> = self
            .tabs
            .iter()
            .filter(|t| t.group_id.as_deref() == Some(gid.as_str()))
            .map(|t| t.id)
            .collect();
          for tid in ids {
            self.close_tab_keep(tid);
          }
        } else {
          for t in &mut self.tabs {
            if t.group_id.as_deref() == Some(gid.as_str()) {
              t.group_id = None;
            }
          }
        }
        self.close_popup();
        self.push_state();
        reply(self, json!(true));
      }
      // -------- Points de restauration & crash recovery
      "session_restore_crash" => {
        if let Some(snap) = self.crash_restore.take() {
          self.layout();
          self.restore_snapshot_tabs(&snap, true);
          self.toast(&format!("{} onglet(s) restauré(s)", snap.tabs.len()));
        }
        self.push_state();
        reply(self, json!(true));
      }
      "session_dismiss_crash" => {
        self.crash_restore = None;
        self.layout();
        self.push_state();
        reply(self, json!(true));
      }
      "session_create_point" => {
        let label = m["label"].as_str().unwrap_or("").trim();
        let label = if label.is_empty() { "Point manuel".to_string() } else { label.chars().take(80).collect() };
        let (tabs, active_idx) = self.build_session_tabs();
        let id = self.sessions.record_snapshot(&label, "manual", tabs, active_idx);
        self.sessions.save();
        self.toast("Point de restauration créé");
        reply(self, json!({"ok": id.is_some(), "id": id}));
      }
      "session_restore" => {
        let id = m["id"].as_u64().unwrap_or(0);
        let freeze = m["freeze"].as_bool().unwrap_or(true);
        if let Some(snap) = self.sessions.history.iter().find(|s| s.id == id).cloned() {
          self.restore_snapshot_tabs(&snap, freeze);
          self.toast(&format!("Session « {} » restaurée ({} onglets)", snap.label, snap.tabs.len()));
          reply(self, json!(true));
        } else {
          reply(self, json!(false));
        }
      }
      "session_delete" => {
        let id = m["id"].as_u64().unwrap_or(0);
        self.sessions.history.retain(|s| s.id != id);
        self.sessions.save();
        reply(self, json!(true));
      }
      // -------- Fenêtre
      "win_min" => self.window.set_minimized(true),
      "win_max" => {
        let m = !self.window.is_maximized();
        self.window.set_maximized(m);
      }
      "win_close" => {
        let _ = self.proxy.send_event(UserEvent::Toast("__exit__".into()));
      }
      "drag" => {
        let _ = self.window.drag_window();
      }
      "resize_drag" => {
        let dir = match m["dir"].as_str().unwrap_or("") {
          "n" => ResizeDirection::North,
          "nw" => ResizeDirection::NorthWest,
          "ne" => ResizeDirection::NorthEast,
          _ => ResizeDirection::North,
        };
        if !self.window.is_maximized() {
          let _ = self.window.drag_resize_window(dir);
        }
      }
      // -------- Pop-ups
      "chrome_metrics" if src == Src::Chrome => {
        let dpr = m["dpr"].as_f64().unwrap_or(1.0);
        let k = (dpr / self.scale()).clamp(0.5, 3.0);
        if (k - self.ui_scale).abs() > 0.01 {
          self.ui_scale = k;
          self.layout();
        }
      }
      "popup" => {
        let kind = m["kind"].as_str().unwrap_or("").to_string();
        if src == Src::Popup {
          // ouverture d'un sous-menu depuis un pop-up : on remplace
        }
        let (x, y, w, h) = (
          m["x"].as_f64().unwrap_or(0.0),
          m["y"].as_f64().unwrap_or(0.0),
          m["w"].as_f64().unwrap_or(300.0),
          m["h"].as_f64().unwrap_or(300.0),
        );
        let mut data = m["data"].clone();
        let url = self.active_tab().map(|t| t.url.clone()).unwrap_or_default();
        match kind.as_str() {
          "bookmark" => {
            let id = self.bookmarks.id_for(&url).or_else(|| self.bookmarks.id_for(&display_url(&url)));
            let title = self.active_tab().map(|t| t.title.clone()).unwrap_or_default();
            let id = match id {
              Some(i) => i,
              None => {
                let i = self.bookmarks.add(0, &title, Some(url.clone()));
                self.bookmarks.save();
                i
              }
            };
            let folders: Vec<Value> = std::iter::once(json!({"id":0,"title":"Barre de favoris"}))
              .chain(std::iter::once(json!({"id":1,"title":"Autres favoris"})))
              .chain(self.bookmarks.bar.iter().filter(|b| b.url.is_none()).map(|b| json!({"id": b.id, "title": b.title})))
              .collect();
            data = json!({"id": id, "title": title, "url": url, "folders": folders, "_x": x, "_y": y, "_ww": m["data"]["_ww"]});
            self.push_state();
          }
          "savepw" => {
            if let Some((o, u, _)) = &self.pending_pw {
              data = json!({"origin": o, "username": u});
            } else {
              return;
            }
          }
          "suggest" => {
            if self.popup_kind == "suggest" && self.popup.is_some() {
              self.popup_data = data.clone();
              self.send(Src::Popup, json!({"type":"popup","kind":"suggest","data": data}));
              return;
            }
          }
          "extpopup" => {
            let id = data["id"].as_str().unwrap_or("").to_string();
            let dir = self.ext_path(&id);
            if let Some((_, _, Some(popup), _)) = crx::manifest_info(&dir) {
              let u = format!("chrome-extension://{}/{}", id, popup.trim_start_matches('/'));
              self.open_popup(&kind, x, y, w, h, data, Some(u), true);
            } else {
              self.toast("Cette extension n'a pas de fenêtre pop-up.");
            }
            return;
          }
          _ => {}
        }
        let focus = kind != "suggest";
        self.open_popup(&kind, x, y, w, h, data, None, focus);
      }
      "popup_close" => self.close_popup(),
      "popup_resize" if src == Src::Popup => {
        if let Some(h) = m["h"].as_f64() {
          self.resize_popup_h(h);
        }
      }
      "suggest" => {
        let q = m["text"].as_str().unwrap_or("").to_lowercase();
        let mut out: Vec<Value> = vec![];
        if !q.is_empty() {
          let mut seen = std::collections::HashSet::new();
          for (t, u) in self.bookmarks.all() {
            if out.len() >= 3 {
              break;
            }
            if (t.to_lowercase().contains(&q) || u.to_lowercase().contains(&q)) && seen.insert(u.clone()) {
              out.push(json!({"kind":"bookmark","title":t,"url":u}));
            }
          }
          let mut hist: Vec<&store::HistoryEntry> =
            self.history.entries.iter().filter(|e| e.url.to_lowercase().contains(&q) || e.title.to_lowercase().contains(&q)).collect();
          hist.sort_by(|a, b| b.visits.cmp(&a.visits).then(b.ts.cmp(&a.ts)));
          for e in hist {
            if out.len() >= 7 {
              break;
            }
            if seen.insert(e.url.clone()) {
              out.push(json!({"kind":"history","title":e.title,"url":e.url}));
            }
          }
        }
        reply(self, json!(out));
      }
      // -------- Favoris
      "bookmark_toggle" => {
        let url = self.active_tab().map(|t| t.url.clone()).unwrap_or_default();
        if let Some(id) = self.bookmarks.id_for(&url).or_else(|| self.bookmarks.id_for(&display_url(&url))) {
          self.bookmarks.remove(id);
        } else {
          let title = self.active_tab().map(|t| t.title.clone()).unwrap_or_default();
          self.bookmarks.add(0, &title, Some(url.clone()));
        }
        self.bookmarks.save();
        self.push_state();
      }
      "bookmark_add" => {
        let url = m["url"].as_str().map(String::from);
        let id = self.bookmarks.add(m["parent"].as_u64().unwrap_or(0), m["title"].as_str().unwrap_or(""), url.clone());
        self.bookmarks.save();
        self.push_state();
        reply(self, json!(id));
      }
      "bookmark_update" => {
        let id = m["id"].as_u64().unwrap_or(0);
        let url = m["url"].as_str().map(String::from);
        self.bookmarks.update(id, m["title"].as_str().unwrap_or(""), url.clone());
        if let Some(p) = m["parent"].as_u64() {
          self.bookmarks.move_to(id, p, None);
        }
        self.bookmarks.save();
        self.push_state();
        reply(self, json!(true));
      }
      "bookmark_move" => {
        self.bookmarks.move_to(m["id"].as_u64().unwrap_or(0), m["parent"].as_u64().unwrap_or(0), m["index"].as_u64().map(|i| i as usize));
        self.bookmarks.save();
        self.push_state();
        reply(self, json!(true));
      }
      "bookmark_remove" => {
        self.bookmarks.remove(m["id"].as_u64().unwrap_or(0));
        self.bookmarks.save();
        self.push_state();
        reply(self, json!(true));
      }
      "bookmarks_import_chrome" => {
        let r = self.bookmarks.import_chrome();
        self.bookmarks.save();
        self.push_state();
        reply(self, match r { Ok(n) => json!({"ok": true, "count": n}), Err(e) => json!({"ok": false, "error": e}) });
      }
      // -------- Lecture des données (pages internes)
      "get" => {
        let what = m["what"].as_str().unwrap_or("");
        let data = match what {
          "settings" => self.settings.public_json(),
          "bookmarks" => serde_json::to_value(&self.bookmarks).unwrap_or(json!({})),
          "history" => {
            let q = m["q"].as_str().unwrap_or("").to_lowercase();
            json!(self
              .history
              .entries
              .iter()
              .rev()
              .filter(|e| q.is_empty() || e.url.to_lowercase().contains(&q) || e.title.to_lowercase().contains(&q))
              .take(800)
              .collect::<Vec<_>>())
          }
          "top_sites" => {
            let mut v: Vec<Value> = self.history.top_sites(8).iter().map(|e| json!({"title": e.title, "url": e.url})).collect();
            if v.is_empty() {
              v = self.bookmarks.bar.iter().filter_map(|b| b.url.as_ref().map(|u| json!({"title": b.title, "url": u}))).take(8).collect();
            }
            json!(v)
          }
          "passwords" => self.passwords.list_json(),
          "sessions" => json!({
            "crash_restore": self.crash_restore,
            "history": self.sessions.history.iter().rev().collect::<Vec<_>>(),
            "groups": self.tab_groups.groups,
          }),
          "downloads" => json!(self.downloads_json()),
          "adblock" => self.adblock_json(),
          "pw_check" => self.passwords.check(),
          "pw_never" => json!(self.passwords.never_save),
          "newtab" => json!({
            "wallpaper": self.settings.wallpaper, "dim": self.settings.wallpaper_dim,
            "seconds": self.settings.clock_seconds, "engine": self.settings.search_engine,
            "engine_name": self.settings.default_engine().map(|e| e.name.clone()).unwrap_or_default(),
            "ai_enabled": self.settings.ai.enabled, "ntp": self.settings.ntp, "theme": self.settings.theme,
            "glass": self.settings.glass,
          }),
          "extensions" => {
            self.refresh_extensions(Some((src, req.clone())));
            return;
          }
          _ => Value::Null,
        };
        reply(self, data);
      }
      "set_settings" => {
        let mut v = m["settings"].clone();
        let new_key = v["ai"]["api_key"].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let clear_key = v["ai"]["clear_key"].as_bool().unwrap_or(false);
        let old_key = self.settings.ai.api_key_enc.clone();
        if let Some(ai) = v.get_mut("ai").and_then(|a| a.as_object_mut()) {
          ai.remove("api_key");
          ai.remove("clear_key");
          ai.remove("has_key");
          ai.remove("key_hint");
          ai.insert("api_key_enc".into(), json!(if clear_key { String::new() } else { old_key }));
        }
        let mut cur = serde_json::to_value(&self.settings).unwrap_or(json!({}));
        merge(&mut cur, &v);
        if let Ok(mut s) = serde_json::from_value::<Settings>(cur) {
          if let Some(k) = new_key {
            s.ai.api_key_enc = secure::protect_b64(&k);
          } else if clear_key {
            s.ai.api_key_enc.clear();
          }
          s.ai.live_fps = s.ai.live_fps.clamp(1, 15);
          s.sanitize();
          let theme_changed = s.theme != self.settings.theme;
          let glass_changed = s.glass != self.settings.glass;
          let adblock_changed = s.adblock != self.settings.adblock;
          self.settings = s;
          self.settings.save();
          if let Ok(mut l) = self.translate_lang.lock() {
            *l = self.settings.translate_lang.clone();
          }
          if theme_changed || glass_changed {
            self.broadcast_theme();
          }
          if adblock_changed {
            self.apply_adblock();
          }
          self.updater.auto.store(self.settings.auto_update, std::sync::atomic::Ordering::Relaxed);
          if let Ok(mut d) = self.dl_dir.lock() {
            *d = self.settings.downloads_path();
          }
          if !self.settings.ai.enabled && self.ai_open {
            self.set_ai_open(false);
          }
          self.layout();
          self.push_state();
          let a = &self.settings.ai;
          self.send(Src::Ai, json!({"type":"config","provider":a.provider,"model":a.model,"live":a.live_stream,"vision":a.vision,"enabled":a.enabled,"theme":self.settings.theme,"glass":self.settings.glass,"has_key": !a.api_key_enc.is_empty()}));
          reply(self, json!(true));
        } else {
          reply(self, json!(false));
        }
      }
      "history_remove" => {
        let url = m["url"].as_str().unwrap_or("");
        self.history.entries.retain(|e| e.url != url);
        self.history_dirty = true;
        reply(self, json!(true));
      }
      "clear_data" => {
        let what: Vec<String> = m["what"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        if what.iter().any(|w| w == "history") {
          journal::clear();
          self.history.entries.clear();
          self.history.save();
          // Les points de restauration automatiques contiennent aussi des adresses (les manuels restent).
          self.sessions.history.retain(|s| !["auto", "exit", "crash"].contains(&s.reason.as_str()));
          self.sessions.last_session = None;
          self.sessions.save();
          self.settings.restore_tabs.clear();
          self.settings.save();
          self.closed.clear();
          favicon::clear();
        }
        if what.iter().any(|w| w == "downloads") {
          self.downloads_clear();
        }
        let cookies = what.iter().any(|w| w == "cookies");
        let cache = what.iter().any(|w| w == "cache");
        if cookies || cache {
          if let Some(wv) = self.active_tab().and_then(|t| t.wv.as_ref()) {
            #[cfg(windows)]
            win::clear_browsing(wv, cookies, cache);
            // Ailleurs le moteur efface tout : seulement si la déconnexion est demandée.
            #[cfg(not(windows))]
            if cookies {
              let _ = wv.clear_all_browsing_data();
            }
          }
        }
        reply(self, json!(true));
      }
      // -------- Mots de passe
      "pw_save" if popup_trusted || src == Src::Chrome => {
        if let Some((o, _, p)) = self.pending_pw.take() {
          let u = m["username"].as_str().unwrap_or("").to_string();
          self.passwords.upsert(&o, &u, &p);
          self.passwords.save();
          self.toast("Mot de passe enregistré");
        }
        self.close_popup();
        self.push_state();
      }
      "pw_never" => {
        if let Some((o, _, _)) = self.pending_pw.take() {
          self.passwords.never_save.push(o);
          self.passwords.save();
        }
        self.close_popup();
        self.push_state();
      }
      "pw_dismiss" => {
        self.pending_pw = None;
        self.close_popup();
        self.push_state();
      }
      "open_passkeys" => {
        let _ = open::that_detached("ms-settings:savedpasskeys");
      }
      "import_list" => reply(self, import::list_json()),
      "import_run" => {
        let id = m["id"].as_str().unwrap_or("").to_string();
        let (marks, hist) = (m["bookmarks"].as_bool().unwrap_or(true), m["history"].as_bool().unwrap_or(true));
        let (proxy, req) = (self.proxy.clone(), m["req"].clone());
        std::thread::spawn(move || {
          let data = import::read(&id, marks, hist);
          let _ = proxy.send_event(UserEvent::Imported { src, req, data });
        });
      }
      "import_html" => {
        let html = m["html"].as_str().unwrap_or("");
        let data = if html.len() > 20_000_000 { Err("Fichier trop volumineux".into()) } else { Ok(import::parse_html(html)) };
        let _ = self.proxy.send_event(UserEvent::Imported { src, req: m["req"].clone(), data });
      }
      "pw_reveal" => {
        let id = m["id"].as_u64().unwrap_or(0);
        reply(self, json!(self.passwords.reveal(id)));
      }
      "pw_update" => {
        let id = m["id"].as_u64().unwrap_or(0);
        if let Some(c) = self.passwords.items.iter_mut().find(|c| c.id == id) {
          if let Some(u) = m["username"].as_str() {
            c.username = u.into();
          }
          if let Some(n) = m["note"].as_str() {
            c.note = n.into();
          }
          if let Some(p) = m["password"].as_str().filter(|p| !p.is_empty()) {
            c.password_enc = secure::protect_b64(p);
          }
          c.updated = store::now_ms();
        }
        self.passwords.save();
        reply(self, json!(true));
      }
      "pw_add" => {
        let raw = m["url"].as_str().unwrap_or("").trim();
        let url = if raw.contains("://") { raw.to_string() } else { format!("https://{}", raw) };
        let origin = store::origin_of(&url);
        let pass = m["password"].as_str().unwrap_or("");
        let host_ok = origin.split("//").nth(1).map(|h| h.contains('.') || h.starts_with("localhost")).unwrap_or(false);
        if !(origin.starts_with("https://") || origin.starts_with("http://")) || !host_ok || pass.is_empty() {
          reply(self, json!(false));
          return;
        }
        let user = m["username"].as_str().unwrap_or("");
        let id = self.passwords.upsert(&origin, user, pass);
        if let Some(n) = m["note"].as_str() {
          if let Some(c) = self.passwords.items.iter_mut().find(|c| c.id == id) {
            c.note = n.chars().take(2000).collect();
          }
        }
        self.passwords.save();
        reply(self, json!(true));
      }
      "pw_delete" => {
        let id = m["id"].as_u64().unwrap_or(0);
        self.passwords.items.retain(|c| c.id != id);
        self.passwords.save();
        reply(self, json!(true));
      }
      "pw_never_remove" => {
        let o = m["origin"].as_str().unwrap_or("");
        self.passwords.never_save.retain(|x| x != o);
        self.passwords.save();
        reply(self, json!(true));
      }
      // -------- Bloqueur de pubs
      "adblock_toggle" => {
        self.settings.adblock = m["enabled"].as_bool().unwrap_or(!self.settings.adblock);
        self.settings.save();
        self.apply_adblock();
        reply(self, self.adblock_json());
      }
      "pw_export" => reply(self, json!(self.passwords.export_csv())),
      "pw_import" => {
        let n = self.passwords.import_csv(m["csv"].as_str().unwrap_or(""));
        self.passwords.save();
        reply(self, json!(n));
      }
      "pick_file" => {
        let accept = m["accept"].as_str().unwrap_or("").to_string();
        let mode = m["mode"].as_str().unwrap_or("text").to_string();
        let max_bytes = m["max_bytes"].as_u64().unwrap_or(20_000_000).min(25_000_000);
        #[cfg(windows)]
        let parent_hwnd = {
          use tao::platform::windows::WindowExtWindows;
          self.window.hwnd() as isize
        };
        #[cfg(not(windows))]
        let parent_hwnd: isize = 0;
        let proxy = self.proxy.clone();
        let req2 = req.clone();
        std::thread::spawn(move || {
          let data = match pick_file_native(parent_hwnd, &accept) {
            PickOutcome::Cancelled => json!({"cancelled": true}),
            PickOutcome::Unsupported => json!({"unsupported": true}),
            PickOutcome::Error(e) => json!({"error": e}),
            PickOutcome::Selected(path) => match std::fs::metadata(&path) {
              Err(e) => json!({"error": e.to_string()}),
              Ok(meta) if meta.len() > max_bytes => json!({"error": "too_large"}),
              Ok(_) => match std::fs::read(&path) {
                Err(e) => json!({"error": e.to_string()}),
                Ok(bytes) if (bytes.len() as u64) > max_bytes => json!({"error": "too_large"}),
                Ok(bytes) => {
                  let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                  let len = bytes.len();
                  if mode == "dataurl" {
                    let mime = detect_image_mime(&bytes, &path);
                    let b64 = B64.encode(&bytes);
                    json!({"ok": true, "name": name, "size": len, "mime": mime, "data": format!("data:{mime};base64,{b64}")})
                  } else {
                    let text = decode_text_bytes(&bytes);
                    json!({"ok": true, "name": name, "size": len, "text": text})
                  }
                }
              },
            },
          };
          let _ = proxy.send_event(UserEvent::Reply { src, req: req2, data });
        });
      }
      // -------- Téléchargements
      "dl_open" | "dl_folder" | "dl_pause" | "dl_resume" | "dl_cancel" | "dl_retry" | "shelf_hide" | "shelf_close" | "shelf_ready" => {
        self.download_cmd(&cmd, m["id"].as_u64().unwrap_or(0));
      }
      "dl_remove" => {
        self.download_remove(m["id"].as_u64().unwrap_or(0));
        reply(self, json!(true));
      }
      // -------- Extensions
      "ext_install_store" => {
        let id = m["id"].as_str().unwrap_or("").to_string();
        if !crx::is_valid_id(&id) {
          self.toast("Identifiant d'extension invalide.");
          return;
        }
        self.close_popup();
        self.toast("Téléchargement de l'extension…");
        let p = self.proxy.clone();
        std::thread::spawn(move || {
          let _ = p.send_event(UserEvent::ExtInstalled(crx::download_and_unpack(&id)));
        });
      }
      "ext_load_unpacked" => {
        let path = PathBuf::from(m["path"].as_str().unwrap_or("").trim().trim_matches('"'));
        let r = self.load_unpacked(&path);
        reply(self, r);
      }
      "ext_pick_unpacked" => self.pick_unpacked(src, req.clone()),
      "ext_reload" => {
        let id = m["id"].as_str().unwrap_or("").to_string();
        let r = self.reload_unpacked(&id);
        reply(self, r);
      }
      "ext_move" => {
        let id = m["id"].as_str().unwrap_or("");
        store::move_before(&mut self.settings.pinned_extensions, id, m["before"].as_str().unwrap_or(""));
        self.settings.save();
        self.push_state();
      }
      "ext_remove" => {
        let id = m["id"].as_str().unwrap_or("").to_string();
        journal::log("extension", &format!("suppression : {}", id));
        self.settings.pinned_extensions.retain(|x| x != &id);
        self.settings.save();
        // Ferme les pages de l'extension (options…) : WebView2 les remplacerait par une page vide.
        let prefix = format!("chrome-extension://{}/", id);
        let ext_tabs: Vec<u32> = self.tabs.iter().filter(|t| t.url.starts_with(&prefix)).map(|t| t.id).collect();
        for t in ext_tabs {
          self.close_tab_keep(t);
        }
        if self.popup_kind == "extpopup" {
          self.close_popup();
        }
        #[cfg(windows)]
        {
          let p = self.proxy.clone();
          let idc = id.clone();
          win::remove_extension(self.any_view(), id, move |name| {
            if let Some(d) = crx::ext_dir(&idc, name.as_deref().unwrap_or("")) {
              let _ = std::fs::remove_dir_all(d);
            }
            let _ = p.send_event(UserEvent::Toast("Extension supprimée".into()));
            let _ = p.send_event(UserEvent::ExtChanged);
          });
        }
        self.push_state();
        reply(self, json!(true));
      }
      "ext_enable" => {
        #[cfg(windows)]
        {
          let id = m["id"].as_str().unwrap_or("").to_string();
          let on = m["enabled"].as_bool().unwrap_or(true);
          if let Some(m) = &mut self.ext_state {
            m.insert(id.clone(), on);
          }
          if !on {
            if self.popup_kind == "extpopup" && self.popup_data["id"].as_str() == Some(id.as_str()) {
              self.close_popup();
            }
          }
          self.push_state();
          let p = self.proxy.clone();
          win::enable_extension(self.any_view(), id, on, move || {
            let _ = p.send_event(UserEvent::ExtChanged);
          });
        }
        reply(self, json!(true));
      }
      "ext_pin" => {
        let id = m["id"].as_str().unwrap_or("").to_string();
        if m["pin"].as_bool().unwrap_or(true) {
          if !self.settings.pinned_extensions.contains(&id) {
            self.settings.pinned_extensions.push(id.clone());
          }
        } else {
          self.settings.pinned_extensions.retain(|x| x != &id);
        }
        self.settings.save();
        self.push_state();
        for t in self.tabs.iter().filter(|t| is_internal(&t.url)) {
          self.send(Src::Tab(t.id), json!({"type": "ext_changed"}));
        }
        reply(self, json!(true));
      }
      "ext_options" => {
        let id = m["id"].as_str().unwrap_or("");
        let page = m["page"].as_str().unwrap_or("");
        if crx::is_valid_id(id) || id.starts_with("local") {
          let u = format!("chrome-extension://{}/{}", id, page.trim_start_matches('/'));
          self.close_popup();
          self.new_tab(&u, false, true);
        }
      }
      // -------- IA
      "ai_toggle" => {
        let o = m["open"].as_bool().unwrap_or(!self.ai_open);
        self.close_popup();
        self.set_ai_open(o);
      }
      "ai_width" => {
        self.ai_width = m["w"].as_f64().unwrap_or(420.0).clamp(300.0, 900.0);
        self.layout();
      }
      "ai_action" => {
        // Menu IA de la barre d'outils : capture automatique + action.
        let action = m["action"].as_str().unwrap_or("").to_string();
        self.close_popup();
        self.set_ai_open(true);
        if !self.ai_open {
          return;
        }
        let text = match action.as_str() {
          "summarize" => "Résume cette page de manière structurée.".to_string(),
          "explain" => "Explique ce que montre cette page et ce que je peux y faire.".to_string(),
          "translate" => "Traduis en français le contenu principal de cette page.".to_string(),
          "agent" => {
            self.send(Src::Ai, json!({"type":"focus_agent"}));
            return;
          }
          _ => {
            self.send(Src::Ai, json!({"type":"focus_chat","with_page": true}));
            return;
          }
        };
        self.send(Src::Ai, json!({"type":"user_msg","text": text}));
        self.snapshot(false, Then::Chat { text });
      }
      "ai_chat" => {
        let text = m["text"].as_str().unwrap_or("").to_string();
        if m["with_page"].as_bool().unwrap_or(false) {
          self.snapshot(false, Then::Chat { text });
        } else {
          self.start_chat(text, None);
        }
      }
      "ai_reset" => {
        if let Some(s) = self.chat_stop.take() {
          s.store(true, Ordering::SeqCst);
        }
        self.chat.clear();
      }
      "ai_chat_stop" => {
        if let Some(s) = self.chat_stop.take() {
          s.store(true, Ordering::SeqCst);
        }
      }
      "ai_agent" => {
        let task = m["task"].as_str().unwrap_or("").to_string();
        if !task.is_empty() {
          self.start_agent(task);
        }
      }
      "ai_stop" => {
        if let Some(s) = self.agent_stop.take() {
          s.store(true, Ordering::SeqCst);
        }
        self.push_state();
      }
      "ai_models" => {
        let mut cfg = self.ai_cfg();
        // Permet de tester avant d'enregistrer
        if let Some(p) = m["provider"].as_str() {
          cfg.s.provider = p.into();
        }
        if let Some(b) = m["base_url"].as_str() {
          cfg.s.base_url = b.into();
        }
        if let Some(k) = m["api_key"].as_str().filter(|k| !k.is_empty()) {
          cfg.key = k.into();
        }
        let p = self.proxy.clone();
        let req2 = req.clone();
        std::thread::spawn(move || {
          let data = match ai::list_models(&cfg) {
            Ok(v) => json!({"ok": true, "models": v}),
            Err(e) => json!({"ok": false, "error": e}),
          };
          let _ = p.send_event(UserEvent::Reply { src, req: req2, data });
        });
      }
      "ai_test" => {
        let mut cfg = self.ai_cfg();
        if let Some(p) = m["provider"].as_str().filter(|x| !x.is_empty()) { cfg.s.provider = p.into(); }
        if let Some(b) = m["base_url"].as_str() { cfg.s.base_url = b.into(); }
        if let Some(md) = m["model"].as_str() { cfg.s.model = md.into(); }
        if let Some(k) = m["api_key"].as_str().filter(|k| !k.trim().is_empty()) { cfg.key = k.trim().into(); }
        if let Some(u) = m["custom_url"].as_str() { cfg.s.custom_url = u.into(); }
        if let Some(h) = m["custom_headers"].as_str() { cfg.s.custom_headers = h.into(); }
        if let Some(b) = m["custom_body"].as_str() { cfg.s.custom_body = b.into(); }
        if let Some(rp) = m["custom_response_path"].as_str() { cfg.s.custom_response_path = rp.into(); }
        let p = self.proxy.clone();
        let req2 = req.clone();
        std::thread::spawn(move || {
          let data = match ai::test_connection(&cfg) {
            Ok((t, ms)) => json!({"ok": true, "text": t, "ms": ms}),
            Err(e) => json!({"ok": false, "error": e}),
          };
          let _ = p.send_event(UserEvent::Reply { src, req: req2, data });
        });
      }
      "ai_live" => {
        self.settings.ai.live_stream = m["on"].as_bool().unwrap_or(true);
        self.settings.save();
      }
      "ai_shot" => {
        #[cfg(windows)]
        if let Some(wv) = self.active_tab().and_then(|t| t.wv.as_ref()) {
          let p = self.proxy.clone();
          win::capture(wv, move |b| {
            let _ = p.send_event(UserEvent::ToAi(json!({"type":"shot","src": format!("data:image/jpeg;base64,{}", B64.encode(b))})));
          });
        }
      }
      "open_urls" => {
        // « Ouvrir tout » d'un dossier de favoris (limité à 50 onglets).
        self.close_popup();
        let urls: Vec<String> = m["urls"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        for u in urls.iter().take(50) {
          let u = resolve_input(u, &self.settings);
          self.new_tab(&u, false, true);
        }
      }
      "open_url" => {
        let u = m["url"].as_str().unwrap_or("").to_string();
        if !u.is_empty() {
          self.close_popup();
          let u = resolve_input(&u, &self.settings);
          if m["new_tab"].as_bool().unwrap_or(false) {
            self.new_tab(&u, false, true);
          } else {
            self.navigate(&u);
          }
        }
      }
      // -------- Traduction
      "translate_page" => {
        self.close_popup();
        let lang = m["lang"].as_str().map(String::from);
        let url = self.active_tab().map(|t| t.url.clone()).unwrap_or_default();
        self.translate(self.active, Some(url), None, lang);
      }
      "translate_selection" => {
        self.close_popup();
        let lang = m["lang"].as_str().map(String::from);
        let text = m["text"].as_str().unwrap_or("").to_string();
        self.translate(self.active, None, Some(text), lang);
      }
      // -------- Journal (mode développeur)
      "get_logs" => {
        let data = if self.settings.developer_mode {
          json!({"lines": journal::lines()})
        } else {
          json!({"lines": [], "error": "developer_mode_disabled"})
        };
        reply(self, data);
      }
      "clear_logs" => {
        if self.settings.developer_mode {
          journal::clear();
        }
        reply(self, json!(self.settings.developer_mode));
      }
      "logs_folder" if src == Src::Chrome || matches!(src, Src::Tab(_) if is_internal(&uri)) => {
        let dir = store::data_dir().join("logs");
        #[cfg(windows)]
        let program = "explorer";
        #[cfg(target_os = "macos")]
        let program = "open";
        #[cfg(target_os = "linux")]
        let program = "xdg-open";
        let _ = std::process::Command::new(program).arg(dir).spawn();
      }
      // -------- Mises à jour
      "update_status" => reply(self, serde_json::to_value(self.updater.snapshot()).unwrap_or(Value::Null)),
      "update_check" => {
        let n = self.update_notifier();
        self.updater.check_now(n);
        reply(self, json!(true));
      }
      "update_restart" => self.update_restart(),
      _ => {}
    }
  }

  /// Ouvre la traduction d'une page (`url`) ou d'un texte dans un nouvel onglet, privé si la source l'est.
  fn translate(&mut self, tab: u32, url: Option<String>, text: Option<String>, lang: Option<String>) {
    let lang = lang.unwrap_or_else(|| self.settings.translate_lang.clone());
    let target = match (&url, &text) {
      (_, Some(t)) => translate::selection_url(t, &lang),
      (Some(u), None) => translate::page_url(u, &lang),
      _ => None,
    };
    let Some(target) = target else {
      self.toast(if text.is_some() { "Aucun texte à traduire." } else { "Seules les pages web peuvent être traduites." });
      return;
    };
    let private = self.tab(tab).map(|t| t.private).unwrap_or(false);
    self.new_tab(&target, private, true);
  }

  fn save_all(&mut self) {
    instance::release(&store::data_dir());
    self.sync_groups_from_tabs();
    let (stabs, active_idx) = self.build_session_tabs();
    let has_real = stabs.iter().any(|t| !is_internal(&t.url) || t.group_id.is_some());
    if has_real {
      self.sessions.record_snapshot("Fermeture normale", "exit", stabs.clone(), active_idx);
      self.sessions.last_session = Some(store::SessionSnapshot {
        id: 0,
        ts: store::now_ms(),
        label: "Dernière session".into(),
        reason: "exit".into(),
        active_index: active_idx,
        tabs: stabs,
      });
    }
    self.sessions.clean_exit = true;
    self.sessions.save();
    self.tab_groups.save();
    self.settings.restore_tabs = self.tabs.iter().filter(|t| !t.private && !is_internal(&t.url) && t.group_id.is_none()).map(|t| t.url.clone()).collect();
    self.settings.save();
    self.history.save();
    self.passwords.save();
    self.downloads.save();
  }
}

enum PickOutcome {
  Selected(PathBuf),
  Cancelled,
  #[cfg_attr(windows, allow(dead_code))]
  Unsupported,
  Error(String),
}

fn pick_file_native(parent_hwnd: isize, accept: &str) -> PickOutcome {
  #[cfg(windows)]
  {
    match win::pick_file(parent_hwnd, accept) {
      Ok(Some(p)) => PickOutcome::Selected(p),
      Ok(None) => PickOutcome::Cancelled,
      Err(e) => PickOutcome::Error(e),
    }
  }
  #[cfg(target_os = "linux")]
  {
    let _ = parent_hwnd;
    use std::process::Command;
    let acc = accept.to_ascii_lowercase();
    let mut z = Command::new("zenity");
    z.arg("--file-selection");
    if acc.contains("csv") {
      z.args(["--title=Choisir un fichier CSV", "--file-filter=Fichiers CSV (*.csv) | *.csv *.CSV", "--file-filter=Tous les fichiers | *"]);
      if let Some(dl) = dirs::download_dir().filter(|d| d.is_dir()) {
        z.arg(format!("--filename={}/", dl.display()));
      }
    } else if acc.contains("html") || acc.contains("htm") {
      z.args(["--title=Choisir un fichier HTML", "--file-filter=Fichiers HTML (*.html *.htm) | *.html *.htm *.HTML *.HTM", "--file-filter=Tous les fichiers | *"]);
      if let Some(dl) = dirs::download_dir().filter(|d| d.is_dir()) {
        z.arg(format!("--filename={}/", dl.display()));
      }
    } else if acc.contains("image") {
      z.args(["--title=Choisir une image", "--file-filter=Images | *.png *.jpg *.jpeg *.webp *.gif *.bmp *.svg", "--file-filter=Tous les fichiers | *"]);
    } else {
      z.arg("--title=Choisir un fichier");
    }
    match z.output() {
      Ok(out) => {
        if out.status.success() {
          let s = String::from_utf8_lossy(&out.stdout).trim_end_matches(['\r', '\n']).to_string();
          return if s.is_empty() { PickOutcome::Cancelled } else { PickOutcome::Selected(PathBuf::from(s)) };
        }
        return PickOutcome::Cancelled;
      }
      Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
      Err(e) => return PickOutcome::Error(e.to_string()),
    }

    let mut k = Command::new("kdialog");
    k.arg("--getopenfilename");
    let start_dir = if acc.contains("csv") || acc.contains("html") || acc.contains("htm") {
      dirs::download_dir().unwrap_or_else(|| PathBuf::from("."))
    } else {
      dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
    };
    k.arg(start_dir);
    if acc.contains("csv") {
      k.arg("*.csv|Fichiers CSV");
    } else if acc.contains("html") || acc.contains("htm") {
      k.arg("*.html *.htm|Fichiers HTML");
    } else if acc.contains("image") {
      k.arg("*.png *.jpg *.jpeg *.webp *.gif *.bmp *.svg|Images");
    }
    match k.output() {
      Ok(out) => {
        if out.status.success() {
          let s = String::from_utf8_lossy(&out.stdout).trim_end_matches(['\r', '\n']).to_string();
          if s.is_empty() { PickOutcome::Cancelled } else { PickOutcome::Selected(PathBuf::from(s)) }
        } else {
          PickOutcome::Cancelled
        }
      }
      Err(e) if e.kind() == std::io::ErrorKind::NotFound => PickOutcome::Unsupported,
      Err(e) => PickOutcome::Error(e.to_string()),
    }
  }
  #[cfg(target_os = "macos")]
  {
    let _ = parent_hwnd;
    use std::process::Command;
    let acc = accept.to_ascii_lowercase();
    let script = if acc.contains("csv") {
      "POSIX path of (choose file with prompt \"Choisir un fichier CSV\" of type {\"csv\", \"public.comma-separated-values-text\"} default location (path to downloads folder))"
    } else if acc.contains("html") || acc.contains("htm") {
      "POSIX path of (choose file with prompt \"Choisir un fichier HTML\" of type {\"html\", \"htm\", \"public.html\"} default location (path to downloads folder))"
    } else if acc.contains("image") {
      "POSIX path of (choose file with prompt \"Choisir une image\" of type {\"public.image\"})"
    } else {
      "POSIX path of (choose file with prompt \"Choisir un fichier\")"
    };
    match Command::new("osascript").args(["-e", script]).output() {
      Ok(out) if out.status.success() => {
        let s = String::from_utf8_lossy(&out.stdout).trim_end_matches(['\r', '\n']).to_string();
        if s.is_empty() { PickOutcome::Cancelled } else { PickOutcome::Selected(PathBuf::from(s)) }
      }
      Ok(out) => {
        let err = String::from_utf8_lossy(&out.stderr);
        if err.contains("-128") {
          PickOutcome::Cancelled
        } else {
          PickOutcome::Error(err.trim().to_string())
        }
      }
      Err(e) => PickOutcome::Error(e.to_string()),
    }
  }
  #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
  {
    let _ = (parent_hwnd, accept);
    PickOutcome::Unsupported
  }
}

fn detect_image_mime(bytes: &[u8], path: &std::path::Path) -> &'static str {
  if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
    return "image/png";
  }
  if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
    return "image/jpeg";
  }
  if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
    return "image/webp";
  }
  if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
    return "image/gif";
  }
  if bytes.starts_with(b"BM") {
    return "image/bmp";
  }
  let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).trim_start().to_ascii_lowercase();
  if head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg")) {
    return "image/svg+xml";
  }
  match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
    "png" => "image/png",
    "jpg" | "jpeg" => "image/jpeg",
    "webp" => "image/webp",
    "gif" => "image/gif",
    "bmp" => "image/bmp",
    "svg" => "image/svg+xml",
    _ => "application/octet-stream",
  }
}

fn decode_text_bytes(bytes: &[u8]) -> String {
  if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
    let u16s: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    return String::from_utf16_lossy(&u16s);
  }
  if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
    let u16s: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
    return String::from_utf16_lossy(&u16s);
  }
  if let Ok(s) = std::str::from_utf8(bytes) {
    return s.trim_start_matches('\u{feff}').to_string();
  }
  bytes.iter().map(|&b| b as char).collect()
}

fn merge(a: &mut Value, b: &Value) {
  match (a, b) {
    (Value::Object(a), Value::Object(b)) => {
      for (k, v) in b {
        merge(a.entry(k.clone()).or_insert(Value::Null), v);
      }
    }
    (a, b) => *a = b.clone(),
  }
}

fn main() {
  let args: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with("--")).collect();
  if instance::forward(&store::data_dir(), &args) {
    return;
  }
  let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
  let proxy = event_loop.create_proxy();
  store::seal_plain_files();
  let settings = Settings::load();
  let dark = !settings.is_light();

  let window = WindowBuilder::new()
    .with_title("RustNav")
    .with_decorations(false)
    .with_inner_size(tao::dpi::LogicalSize::new(1360.0, 860.0))
    .with_min_inner_size(tao::dpi::LogicalSize::new(480.0, 360.0))
    .with_window_icon(app_icon())
    .with_background_color(if dark { (18, 20, 25, 255) } else { (233, 235, 240, 255) })
    .build(&event_loop)
    .expect("création de la fenêtre");

  let mut ctx = WebContext::new(Some(store::data_dir().join("profile")));
  let chrome = App::builder(&mut ctx, &proxy, Src::Chrome, true)
    .with_url(internal("chrome"))
    .with_bounds(App::rect(FRAME, 0.0, 1352.0, TABBAR_H + TOOLBAR_H + BMBAR_H))
    .build_as_child(&window)
    .expect("WebView2 est requis (https://developer.microsoft.com/microsoft-edge/webview2/)");
  #[cfg(windows)]
  win::lock_zoom_100(&chrome);
  #[cfg(windows)]
  {
    let p = proxy.clone();
    win::on_process_failed(&chrome, move |kind| {
      let _ = p.send_event(UserEvent::ProcessFailed { src: Src::Chrome, kind });
    });
  }
  let _ = chrome.zoom(1.0);

  let dl_dir = Arc::new(Mutex::new(settings.downloads_path()));
  let auto_update = settings.auto_update;
  let mut sessions = Sessions::load();
  let crash_restore = if !sessions.clean_exit {
    if let Some(last) = sessions.last_session.clone() {
      let real_count = last.tabs.iter().filter(|t| !is_internal(&t.url)).count();
      if real_count > 0 {
        sessions.record_snapshot("Fermeture brusque", "crash", last.tabs.clone(), last.active_index);
        Some(last)
      } else {
        None
      }
    } else {
      None
    }
  } else {
    None
  };
  // Après un plantage : restauration directe si demandée, bannière sinon.
  let (resume, crash_restore) = if settings.startup == "restore" { (crash_restore, None) } else { (None, crash_restore) };
  sessions.clean_exit = false;
  sessions.save();
  let tab_groups = TabGroups::load();

  let mut app = App {
    window,
    proxy: proxy.clone(),
    ctx,
    chrome,
    ai_view: None,
    ai_open: false,
    ai_width: 420.0,
    popup: None,
    popup_kind: String::new(),
    popup_data: Value::Null,
    popup_rect: (0.0, 0.0, 300.0, 300.0),
    tabs: vec![],
    active: 0,
    next_tab: 1,
    closed: vec![],
    bookmarks: Bookmarks::load(),
    history: History::load(),
    passwords: Passwords::load(),
    downloads: Downloads::load(),
    shelf: Default::default(),
    failed: HashMap::new(),
    #[cfg(windows)]
    adopt_env: None,
    ext_dirs: HashMap::new(),
    tab_groups,
    sessions,
    crash_restore,
    session_dirty: false,
    restarting: false,
    started: Instant::now(),
    last_mem_tick: Instant::now(),
    last_session_save: Instant::now(),
    last_auto_point: Instant::now(),
    settings,
    pending_pw: None,
    agent_stop: None,
    chat_stop: None,
    chat: vec![],
    capture_busy: false,
    next_live: Instant::now(),
    history_dirty: false,
    last_save: Instant::now(),
    fullscreen: false,
    html_fullscreen: false,
    dl_dir,
    cursor: (0.0, 0.0),
    protocol_registered: true,
    updater: update::Updater::new(auto_update),
    update_announced: String::new(),
    ui_scale: 1.0,
    unlocked_until: None,
    unlock_pending: false,
    ext_state: None,
    translate_lang: Arc::new(Mutex::new(String::new())),
    update_logged: "idle",
  };
  journal::init(&store::data_dir().join("logs"));
  std::panic::set_hook(Box::new(|info| journal::log("plantage", &info.to_string())));
  watchdog::start();
  journal::log("démarrage", &format!("RustNav {} ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH));
  if let Ok(mut l) = app.translate_lang.lock() {
    *l = app.settings.translate_lang.clone();
  }
  let n = app.update_notifier();
  app.updater.start(n);
  shield::init(app.settings.adblock);
  // Téléchargements interrompus lors de la dernière session
  for d in app.downloads.items.iter_mut().filter(|d| d.state == "progress" || d.state == "paused") {
    d.state = "failed".into();
  }

  // Charge d'abord les groupes permanents en onglets gelés (0 Mo de RAM au démarrage).
  let saved_groups = app.tab_groups.groups.clone();
  for g in saved_groups {
    if !g.permanent {
      continue;
    }
    for item in &g.tabs {
      if !item.url.is_empty() {
        app.new_frozen_tab(&item.url, &item.title, &item.icon, Some(g.id.clone()));
      }
    }
  }

  let p = app.proxy.clone();
  let _ = std::fs::create_dir_all(store::data_dir());
  instance::listen(&store::data_dir(), random_token(), move |urls| {
    let _ = p.send_event(UserEvent::OpenUrls(urls));
  });

  // Onglets de départ : URL en argument, session précédente ou nouvel onglet.
  if !args.is_empty() {
    for a in &args {
      let u = resolve_input(a, &app.settings);
      app.new_tab(&u, false, true);
    }
  } else if let Some(snap) = resume {
    app.restore_snapshot_tabs(&snap, true);
    if app.tabs.is_empty() {
      app.new_tab("", false, true);
    }
  } else if app.settings.startup == "restore" && !app.settings.restore_tabs.is_empty() {
    for (i, u) in app.settings.restore_tabs.clone().into_iter().enumerate() {
      if i == 0 {
        app.new_tab(&u, false, true);
      } else {
        app.new_frozen_tab(&u, &u, "", None);
      }
    }
  } else if app.settings.startup == "homepage" {
    let h = resolve_input(&app.settings.homepage.clone(), &app.settings);
    app.new_tab(&h, false, true);
  } else {
    app.new_tab("", false, true);
  }
  app.layout();
  // Bloqueur de pubs : installation / (dés)activation en arrière-plan.
  #[cfg(windows)]
  app.retire_ubo();
  // État (activé / désactivé) des extensions pour la barre d'outils.
  app.refresh_extensions(None);

  // Première fois : proposer d'importer les données des navigateurs installés.
  if !app.settings.import_offered && !import::detect().is_empty() {
    app.settings.import_offered = true;
    app.settings.save();
    app.open_internal("settings#import");
  }

  event_loop.run(move |event, _, control_flow| {
    let fps = app.settings.ai.live_fps.clamp(1, 15) as u64;
    let live_on = app.ai_open && app.settings.ai.enabled && app.settings.ai.live_stream;
    *control_flow = if live_on {
      ControlFlow::WaitUntil(app.next_live.max(Instant::now() + Duration::from_millis(10)))
    } else {
      ControlFlow::WaitUntil(Instant::now() + Duration::from_secs(5))
    };

    watchdog::beat();
    app.memory_tick();
    // Progression et vitesse : réveil régulier seulement pendant un téléchargement.
    if app.downloads_tick() {
      let soon = Instant::now() + Duration::from_millis(500);
      if !matches!(*control_flow, ControlFlow::WaitUntil(t) if t < soon) {
        *control_flow = ControlFlow::WaitUntil(soon);
      }
    }
    // Contrôlé à chaque événement : une page bavarde repoussait sans cesse la minuterie.
    if app.history_dirty && app.last_save.elapsed() > Duration::from_secs(8) {
      app.history.save();
      app.history_dirty = false;
      app.last_save = Instant::now();
    }
    if app.session_dirty && app.last_session_save.elapsed() > Duration::from_secs(5) {
      app.update_last_session();
    }
    if app.last_auto_point.elapsed() > Duration::from_secs(900) {
      let (stabs, active_idx) = app.build_session_tabs();
      if stabs.iter().any(|t| !is_internal(&t.url)) {
        app.sessions.record_snapshot("Point automatique", "auto", stabs, active_idx);
        app.sessions.save();
      }
      app.last_auto_point = Instant::now();
    }

    match event {
      Event::NewEvents(StartCause::ResumeTimeReached { .. }) => {
        if live_on && Instant::now() >= app.next_live {
          app.next_live = Instant::now() + Duration::from_millis(1000 / fps);
          app.live_tick();
        }
      }
      Event::WindowEvent { event, .. } => match event {
        WindowEvent::CloseRequested => {
          app.save_all();
          *control_flow = ControlFlow::Exit;
        }
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
          app.close_popup();
          app.layout();
          app.push_state();
        }
        WindowEvent::Moved(_) => app.close_popup(),
        WindowEvent::Focused(false) => {
          if app.popup_kind != "extpopup" {
            app.close_popup();
          }
        }
        WindowEvent::CursorMoved { position, .. } => {
          let p: LogicalPosition<f64> = position.to_logical(app.scale());
          app.cursor = (p.x, p.y);
          let (w, h) = app.win_size();
          let e = FRAME + 2.0;
          let (l, r, b) = (p.x < e, p.x > w - e, p.y > h - e);
          let icon = match (l, r, b) {
            (true, _, true) => CursorIcon::SwResize,
            (_, true, true) => CursorIcon::SeResize,
            (true, _, _) | (_, true, _) => CursorIcon::EwResize,
            (_, _, true) => CursorIcon::NsResize,
            _ => CursorIcon::Default,
          };
          app.window.set_cursor_icon(icon);
        }
        WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
          if app.window.is_maximized() {
            return;
          }
          let (w, h) = app.win_size();
          let (x, y) = app.cursor;
          let e = FRAME + 2.0;
          let (l, r, b) = (x < e, x > w - e, y > h - e);
          let dir = match (l, r, b) {
            (true, _, true) => Some(ResizeDirection::SouthWest),
            (_, true, true) => Some(ResizeDirection::SouthEast),
            (true, _, _) => Some(ResizeDirection::West),
            (_, true, _) => Some(ResizeDirection::East),
            (_, _, true) => Some(ResizeDirection::South),
            _ => None,
          };
          if let Some(d) = dir {
            let _ = app.window.drag_resize_window(d);
          }
        }
        _ => {}
      },
      Event::UserEvent(ev) => match ev {
        UserEvent::Ipc { src, uri, body } => app.on_ipc(src, uri, body),
        UserEvent::Unlocked { ok, src, uri, body } => app.on_unlocked(ok, src, uri, body),
        UserEvent::Imported { src, req, data } => app.on_imported(src, req, data),
        UserEvent::PageError { tab, failure } => {
            if let Some(wv) = app.tab(tab).and_then(|t| t.wv.as_ref()) {
              let page = internal(&errpage::query(&failure));
              let _ = wv.evaluate_script(&format!("location.replace({})", Value::String(page)));
              app.failed.insert(tab, failure.url);
            }
        }
        UserEvent::PageLoad { tab, started, url } => {
          // Page d'erreur : la barre d'adresse garde l'adresse demandée, sans entrée d'historique.
          let shown = errpage::original(&url).filter(|o| app.failed.get(&tab) == Some(o));
          let is_error = shown.is_some();
          let url = shown.unwrap_or(url);
          let mut record = None;
          let mut grouped = false;
          if let Some(t) = app.tab_mut(tab) {
            if started && !t.private && !url.is_empty() {
              journal::log("navigation", &journal::clean_url(&url));
            }
            t.loading = started;
            if started {
              t.keep = false;
            }
            grouped = t.group_id.is_some();
            if !url.is_empty() {
              if started && store::origin_of(&url) != store::origin_of(&t.url) {
                t.icon.clear();
              }
              t.url = url.clone();
            }
            if !started && !t.private && !is_error {
              record = Some((t.url.clone(), t.title.clone()));
            }
          }
          if let Some((u, title)) = record {
            app.history.visit(&u, &title);
            app.history_dirty = true;
            app.session_dirty = true;
            if grouped {
              app.sync_groups_from_tabs();
            }
          }
          app.push_state();
        }
        UserEvent::Title { tab, title } => {
          let mut url = None;
          let mut grouped = false;
          if let Some(t) = app.tab_mut(tab) {
            t.title = title.clone();
            grouped = t.group_id.is_some();
            if !t.private {
              url = Some(t.url.clone());
            }
          }
          if let Some(u) = url {
            app.history.set_title(&u, &title);
            app.history_dirty = true;
            app.session_dirty = true;
            if grouped {
              app.sync_groups_from_tabs();
            }
          }
          app.push_state();
        }
        UserEvent::OpenUrls(urls) => {
          app.window.set_minimized(false);
          app.window.set_focus();
          for u in urls {
            let u = resolve_input(&u, &app.settings);
            app.new_tab(&u, false, true);
          }
        }
        UserEvent::NewWindow { tab, url } => {
          app.new_tab(&url, app.tab(tab).map(|t| t.private).unwrap_or(false), true);
        }
        UserEvent::DownloadStart { tab, url, path, op } => {
          let private = app.tab(tab).map(|t| t.private).unwrap_or(false);
          app.on_download_start(url, path, private, op);
        }
        UserEvent::DownloadDone { url, path, ok } => app.on_download_done(url, path, ok),
        UserEvent::LiveFrame(bytes) => {
          app.capture_busy = false;
          if !bytes.is_empty() && app.ai_open {
            let js = format!("window.rn && rn.frame('data:image/jpeg;base64,{}')", B64.encode(&bytes));
            if let Some(a) = &app.ai_view {
              let _ = a.evaluate_script(&js);
            }
          }
        }
        UserEvent::SnapDom { dom, then, mark } => app.on_snap_dom(dom, then, mark),
        UserEvent::SnapDone { dom, img, then, mark } => app.finish_snapshot(dom, img, then, mark),
        UserEvent::Agent(req) => match req {
          ai::AgentReq::Observe(tx) => app.snapshot(true, Then::Agent(tx)),
          ai::AgentReq::Act(action, tx) => app.agent_act(action, tx),
        },
        UserEvent::AgentActJs { result, tx } => {
          let r = serde_json::from_str::<String>(&result).unwrap_or(result);
          let _ = tx.send(r);
        }
        UserEvent::ToAi(v) => {
          if v["type"] == "agent_end" {
            app.agent_stop = None;
            app.push_state();
          }
          app.send(Src::Ai, v);
        }
        UserEvent::ChatDelta(delta) => {
          app.send(Src::Ai, json!({"type":"chat_delta","delta": delta}));
        }
        UserEvent::ChatReply(r) => {
          app.chat_stop = None;
          match &r {
            Ok(t) => app.chat.push(ai::Msg { role: "assistant".into(), text: t.clone(), image: None }),
            Err(_) => {
              app.chat.pop();
            }
          }
          app.send(
            Src::Ai,
            match r {
              Ok(t) => json!({"type":"assistant","text": t}),
              Err(e) => json!({"type":"error","text": e}),
            },
          );
        }
        UserEvent::ExtInstalled(r) => match r {
          // Épinglée seulement si WebView2 l'accepte (voir on_ext_added).
          Ok((dir, name)) => app.install_extension_dir(dir, name, true),
          Err(e) => {
            journal::log("extension", &format!("échec du téléchargement : {}", e));
            app.toast(&format!("Échec de l'installation : {}", e));
          }
        },
        #[cfg(windows)]
        UserEvent::ExtAdded { dir, pin, r } => app.on_ext_added(dir, pin, r),
        #[cfg(windows)]
        UserEvent::ExtChanged => app.ext_changed(),
        #[cfg(not(windows))]
        UserEvent::ExtAdded { .. } | UserEvent::ExtChanged => {}
        UserEvent::ExtList { req, list } => {
          // Met à jour le cache de l'état réel (icônes épinglées, fiches du Web Store).
          let state: HashMap<String, bool> =
            list.iter().filter_map(|e| Some((e["id"].as_str()?.to_string(), e["enabled"].as_bool().unwrap_or(true)))).collect();
          let dirs: HashMap<String, PathBuf> = list
            .iter()
            .filter_map(|e| Some((e["id"].as_str()?.to_string(), crx::extensions_dir().join(e["dir"].as_str()?))))
            .collect();
          if app.ext_state.as_ref() != Some(&state) || app.ext_dirs != dirs {
            app.ext_dirs = dirs;
            app.ext_state = Some(state);
            app.push_state();
            app.push_cws_state();
          }
          if let Some((src, req)) = req {
            app.send(src, json!({"type":"reply","req": req, "data": list}));
          }
        }
        UserEvent::Unpacked { src, req, path } => {
          let data = match path {
            Some(p) => app.load_unpacked(&p),
            None => json!({"cancelled": true}),
          };
          app.send(src, json!({"type":"reply","req": req, "data": data}));
        }
        #[cfg(windows)]
        UserEvent::WindowRequest { tab, url, key } => app.open_requested_window(tab, url, key),
        UserEvent::WindowClose { tab } => {
          if app.tab(tab).is_some() {
            app.close_tab_keep(tab);
          }
        }
        #[cfg(not(windows))]
        UserEvent::WindowRequest { .. } => {}
        UserEvent::Reply { src, req, data } => app.send(src, json!({"type":"reply","req": req, "data": data})),
        UserEvent::ProcessFailed { src, kind } => app.on_process_failed(src, kind),
        UserEvent::HtmlFullscreen { tab, on } => {
          if tab == app.active {
            app.html_fullscreen = on;
            app.window.set_fullscreen(if on || app.fullscreen { Some(Fullscreen::Borderless(None)) } else { None });
            app.layout();
          }
        }
        UserEvent::Toast(msg) => {
          if msg == "__restart__" {
            // Session déjà enregistrée : ne pas la marquer comme fermeture normale.
            *control_flow = ControlFlow::Exit;
          } else if msg == "__exit__" {
            app.save_all();
            *control_flow = ControlFlow::Exit;
          } else {
            app.toast(&msg);
            app.push_state();
          }
        }
        UserEvent::Translate { tab, url, text } => app.translate(tab, url, text, None),
        UserEvent::Update(s) => app.on_update(s),
      },
      _ => {}
    }
  });
}
