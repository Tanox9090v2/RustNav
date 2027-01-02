//! Persistance : paramètres, favoris, historique, mots de passe, téléchargements.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::secure;

pub fn now_ms() -> u64 {
  SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Mode portable : un fichier `portable.txt` à côté de l'exécutable garde les données
/// dans `RustNavData`, au même endroit (clé USB, dossier déplaçable).
fn portable_dir() -> Option<PathBuf> {
  let exe = std::env::current_exe().ok()?;
  let dir = exe.parent()?;
  dir.join("portable.txt").is_file().then(|| dir.join("RustNavData"))
}

pub fn data_dir() -> PathBuf {
  // `RUSTNAV_DATA_DIR` : dossier de données alternatif (tests, profils portables).
  let d = match std::env::var_os("RUSTNAV_DATA_DIR").filter(|v| !v.is_empty()) {
    Some(p) => PathBuf::from(p),
    None => portable_dir().unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("RustNav")),
  };
  let _ = fs::create_dir_all(&d);
  d
}

/// Fichiers chiffrés sur disque (AES-256-GCM, résistant aux attaques quantiques connues).
const SEALED: &[&str] = &["passwords.json", "history.json", "sessions.json"];

/// Chiffre les fichiers sensibles encore en clair (anciennes versions), sans rien perdre.
pub fn seal_plain_files() {
  for name in SEALED {
    let path = data_dir().join(name);
    let Ok(raw) = fs::read(&path) else { continue };
    if raw.starts_with(secure::VAULT_MAGIC) || serde_json::from_slice::<serde_json::Value>(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw)).is_err() {
      continue;
    }
    if let Some(sealed) = secure::seal(&raw) {
      let tmp = path.with_extension("tmp");
      if fs::write(&tmp, sealed).is_ok() {
        let _ = fs::rename(&tmp, &path);
      }
    }
  }
}

fn load<T: for<'de> Deserialize<'de> + Default>(name: &str) -> T {
  let path = data_dir().join(name);
  let Ok(raw) = fs::read(&path) else { return T::default() };
  let text = if raw.starts_with(secure::VAULT_MAGIC) {
    let Some(plain) = secure::open(&raw) else {
      // Clé indisponible ou fichier abîmé : on le met de côté au lieu de l'écraser.
      let _ = fs::rename(&path, path.with_extension(format!("illisible-{}", now_ms())));
      return T::default();
    };
    String::from_utf8(plain).ok()
  } else {
    String::from_utf8(raw).ok() // ancien format en clair, chiffré à la prochaine écriture
  };
  match text.and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()) {
    Some(v) => v,
    None => {
      // Fichier abîmé : conservé à côté plutôt qu'écrasé par les valeurs par défaut.
      let _ = fs::rename(&path, path.with_extension(format!("illisible-{}", now_ms())));
      T::default()
    }
  }
}

fn save<T: Serialize>(name: &str, v: &T) {
  let path = data_dir().join(name);
  let tmp = path.with_extension("tmp");
  if let Ok(s) = serde_json::to_string_pretty(v) {
    let bytes = if SEALED.contains(&name) {
      // Sans clé, on n'écrit rien plutôt que d'écrire en clair.
      let Some(sealed) = secure::seal(s.as_bytes()) else { return };
      sealed
    } else {
      s.into_bytes()
    };
    // Vidé sur le disque avant le renommage : pas de fichier vide après une coupure.
    let written = fs::File::create(&tmp).and_then(|mut f| {
      std::io::Write::write_all(&mut f, &bytes)?;
      f.sync_all()
    });
    if written.is_ok() {
      let _ = fs::rename(&tmp, &path);
    }
  }
}

// ---------------------------------------------------------------- Paramètres

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct AiSettings {
  pub enabled: bool,
  /// openai | anthropic | ollama | custom
  pub provider: String,
  pub preset: String,
  pub base_url: String,
  /// Clé chiffrée (DPAPI sous Windows) encodée base64.
  pub api_key_enc: String,
  pub model: String,
  pub vision: bool,
  pub live_stream: bool,
  pub live_fps: u32,
  pub max_steps: u32,
  pub system_prompt: String,
  pub custom_url: String,
  pub custom_headers: String,
  pub custom_body: String,
  pub custom_response_path: String,
}

impl Default for AiSettings {
  fn default() -> Self {
    Self {
      // Désactivée pour les nouvelles installations ; les réglages enregistrés sont conservés.
      enabled: false,
      provider: "openai".into(),
      preset: "openai".into(),
      base_url: "https://api.openai.com/v1".into(),
      api_key_enc: String::new(),
      model: "gpt-4o-mini".into(),
      vision: true,
      live_stream: true,
      live_fps: 4,
      max_steps: 25,
      system_prompt: String::new(),
      custom_url: String::new(),
      custom_headers: "Content-Type: application/json".into(),
      custom_body: String::new(),
      custom_response_path: "choices.0.message.content".into(),
    }
  }
}

/// Moteur de recherche (équivalent de chrome://settings/searchEngines).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Engine {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub keyword: String,
  /// URL de recherche, `%s` = termes recherchés.
  pub url: String,
  #[serde(default)]
  pub suggest_url: Option<String>,
}

fn eng(id: &str, name: &str, keyword: &str, url: &str, suggest: Option<&str>) -> Engine {
  Engine { id: id.into(), name: name.into(), keyword: keyword.into(), url: url.into(), suggest_url: suggest.map(String::from) }
}

pub fn default_engines() -> Vec<Engine> {
  vec![
    eng("google", "Google", "g", "https://www.google.com/search?q=%s", Some("https://www.google.com/complete/search?client=firefox&q=%s")),
    eng("bing", "Bing", "b", "https://www.bing.com/search?q=%s", Some("https://api.bing.com/osjson.aspx?query=%s")),
    eng("duckduckgo", "DuckDuckGo", "d", "https://duckduckgo.com/?q=%s", Some("https://duckduckgo.com/ac/?q=%s&type=list")),
    eng("qwant", "Qwant", "q", "https://www.qwant.com/?q=%s", None),
    eng("ecosia", "Ecosia", "e", "https://www.ecosia.org/search?q=%s", Some("https://ac.ecosia.org/autocomplete?q=%s&type=list")),
    eng("brave", "Brave Search", "br", "https://search.brave.com/search?q=%s", None),
    eng("startpage", "Startpage", "s", "https://www.startpage.com/do/search?q=%s", None),
    eng("yahoo", "Yahoo", "y", "https://search.yahoo.com/search?p=%s", None),
    eng("wikipedia", "Wikipédia (FR)", "w", "https://fr.wikipedia.org/w/index.php?search=%s", None),
    eng("youtube", "YouTube", "yt", "https://www.youtube.com/results?search_query=%s", None),
  ]
}

pub const THEMES: [&str; 9] = ["system", "dark", "light", "emerald", "ruby", "diamond", "sapphire", "amethyst", "gold"];

/// Couleur au choix, façon Chrome : `c:#rrggbb:d` (sombre) ou `c:#rrggbb:l` (clair).
pub fn is_custom_theme(t: &str) -> bool {
  let b = t.as_bytes();
  b.len() == 11 && t.starts_with("c:#") && b[3..9].iter().all(u8::is_ascii_hexdigit) && b[9] == b':' && matches!(b[10], b'd' | b'l')
}

/// Vrai si Windows est réglé sur le mode clair des applications.
pub fn system_prefers_light() -> bool {
  #[cfg(windows)]
  {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut data: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let r = unsafe {
      RegGetValueW(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("AppsUseLightTheme"),
        RRF_RT_REG_DWORD,
        None,
        Some(&mut data as *mut u32 as *mut _),
        Some(&mut size),
      )
    };
    r.is_ok() && data != 0
  }
  #[cfg(not(windows))]
  {
    false
  }
}

/// Valide une URL de moteur : https et contient %s.
pub fn engine_url_ok(url: &str) -> bool {
  let u = url.trim();
  u.starts_with("https://") && u.contains("%s") && u.len() > 12 && !u.contains(char::is_whitespace)
}

/// Effet Liquid Glass (verre liquide) : désactivé par défaut, entièrement personnalisable.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct GlassSettings {
  pub enabled: bool,
  /// Opacité des surfaces verre (20 à 95 %).
  pub opacity: u32,
  /// Intensité du flou d'arrière-plan (4 à 40 px).
  pub blur: u32,
  /// Saturation des couleurs derrière le verre (100 à 220 %).
  pub saturation: u32,
  /// Intensité des reflets spéculaires sur les bordures (0 à 60 %).
  pub border_glow: u32,
  /// Teinte personnalisée optionnelle (#rrggbb, vide = automatique selon le thème).
  pub tint: String,
}

impl Default for GlassSettings {
  fn default() -> Self {
    Self {
      enabled: false,
      opacity: 72,
      blur: 22,
      saturation: 165,
      border_glow: 26,
      tint: String::new(),
    }
  }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
  /// Id du moteur par défaut (dans `engines`).
  pub search_engine: String,
  /// Ancien réglage (migré vers `engines`).
  #[serde(skip_serializing_if = "String::is_empty")]
  pub custom_search_url: String,
  pub engines: Vec<Engine>,
  pub homepage: String,
  pub startup: String, // newtab | restore | homepage
  pub show_bookmarks_bar: bool,
  pub show_home_button: bool,
  /// system | dark | light | emerald | ruby | diamond | sapphire | amethyst | gold
  pub theme: String,
  pub glass: GlassSettings,
  pub wallpaper: String,
  pub wallpaper_dim: u32,
  pub clock_seconds: bool,
  pub passwords_enabled: bool,
  /// Remplissage automatique quand un seul identifiant correspond au site.
  pub passwords_autosignin: bool,
  /// L'import depuis un autre navigateur a déjà été proposé.
  pub import_offered: bool,
  /// Bloqueur de publicités (uBlock Origin Lite).
  pub adblock: bool,
  /// uBlock Origin Lite (installé automatiquement avant le bouclier intégré) mis en pause.
  pub ubo_retired: bool,
  pub ask_download_location: bool,
  pub downloads_dir: String,
  pub restore_tabs: Vec<String>,
  /// Langue cible de la traduction (Google Translate).
  pub translate_lang: String,
  /// Boutons masqués de la barre d'outils (voir TOOLBAR_IDS).
  pub toolbar_hidden: Vec<String>,
  /// Mode développeur : donne accès au journal de diagnostic.
  pub developer_mode: bool,
  /// Économiseur de mémoire des onglets : off | balanced | max.
  pub memory_saver: String,
  pub pinned_extensions: Vec<String>,
  pub auto_update: bool,
  /// Personnalisation libre du nouvel onglet (gérée par ui/newtab.html).
  pub ntp: serde_json::Value,
  pub ai: AiSettings,
}

/// Boutons de la barre d'outils que l'utilisateur peut masquer.
pub const TOOLBAR_IDS: [&str; 6] = ["translate", "screenshot", "ai", "extensions", "downloads", "star"];

impl Default for Settings {
  fn default() -> Self {
    Self {
      search_engine: "google".into(),
      custom_search_url: String::new(),
      engines: default_engines(),
      homepage: "rnav://newtab".into(),
      startup: "newtab".into(),
      show_bookmarks_bar: true,
      show_home_button: true,
      theme: "dark".into(),
      glass: GlassSettings::default(),
      wallpaper: String::new(),
      wallpaper_dim: 35,
      clock_seconds: true,
      passwords_enabled: true,
      passwords_autosignin: true,
      import_offered: false,
      adblock: true,
      ubo_retired: false,
      ask_download_location: false,
      downloads_dir: String::new(),
      restore_tabs: vec![],
      translate_lang: "fr".into(),
      toolbar_hidden: vec![],
      developer_mode: false,
      memory_saver: "balanced".into(),
      pinned_extensions: vec![],
      auto_update: true,
      ntp: serde_json::json!({}),
      ai: AiSettings::default(),
    }
  }
}

impl Settings {
  pub fn load() -> Self {
    let mut s: Self = load("settings.json");
    s.sanitize();
    s
  }
  pub fn save(&self) {
    save("settings.json", self)
  }
  /// Migration et validation (thème, moteurs de recherche).
  pub fn sanitize(&mut self) {
    if !THEMES.contains(&self.theme.as_str()) && !is_custom_theme(&self.theme) {
      self.theme = "dark".into();
    }
    self.glass.opacity = self.glass.opacity.clamp(20, 95);
    self.glass.blur = self.glass.blur.clamp(4, 40);
    self.glass.saturation = self.glass.saturation.clamp(100, 220);
    self.glass.border_glow = self.glass.border_glow.clamp(0, 60);
    let tint = self.glass.tint.trim().to_string();
    if !tint.is_empty() && !(tint.len() == 7 && tint.starts_with('#') && tint[1..].chars().all(|c| c.is_ascii_hexdigit())) {
      self.glass.tint.clear();
    } else {
      self.glass.tint = tint;
    }
    self.translate_lang = crate::translate::lang(&self.translate_lang);
    if !crate::memory::MODES.contains(&self.memory_saver.as_str()) {
      self.memory_saver = "balanced".into();
    }
    let mut seen = std::collections::HashSet::new();
    self.toolbar_hidden.retain(|x| TOOLBAR_IDS.contains(&x.as_str()) && seen.insert(x.clone()));
    // Ancien moteur « custom » : moteur personnalisé.
    let old = std::mem::take(&mut self.custom_search_url);
    if self.search_engine == "custom" && !self.engines.iter().any(|e| e.id == "custom") {
      if engine_url_ok(&old) {
        self.engines.push(eng("custom", "Personnalisé", "perso", old.trim(), None));
      } else {
        self.search_engine = "google".into();
      }
    }
    let mut seen_id = std::collections::HashSet::new();
    let mut seen_kw = std::collections::HashSet::new();
    self.engines.retain_mut(|e| {
      e.id = e.id.trim().to_string();
      e.name = e.name.trim().chars().take(80).collect();
      e.keyword = e.keyword.trim().trim_start_matches('@').to_lowercase().chars().filter(|c| !c.is_whitespace()).take(30).collect();
      e.url = e.url.trim().to_string();
      if e.suggest_url.as_deref().map(|u| !engine_url_ok(u)).unwrap_or(false) {
        e.suggest_url = None;
      }
      if !e.keyword.is_empty() && !seen_kw.insert(e.keyword.clone()) {
        e.keyword.clear();
      }
      !e.id.is_empty() && !e.name.is_empty() && engine_url_ok(&e.url) && seen_id.insert(e.id.clone())
    });
    if self.engines.is_empty() {
      self.engines = default_engines();
    }
    if !self.engines.iter().any(|e| e.id == self.search_engine) {
      self.search_engine = self.engines[0].id.clone();
    }
  }
  pub fn default_engine(&self) -> Option<&Engine> {
    self.engines.iter().find(|e| e.id == self.search_engine).or(self.engines.first())
  }
  pub fn engine_by_keyword(&self, kw: &str) -> Option<&Engine> {
    let kw = kw.to_lowercase();
    if kw.is_empty() {
      return None;
    }
    self.engines.iter().find(|e| e.keyword == kw)
  }
  pub fn engine_search(e: &Engine, q: &str) -> String {
    e.url.replace("%s", &urlencoding::encode(q))
  }
  pub fn search_url(&self, q: &str) -> String {
    match self.default_engine() {
      Some(e) => Self::engine_search(e, q),
      None => format!("https://www.google.com/search?q={}", urlencoding::encode(q)),
    }
  }
  /// Thème clair effectif (light, diamond, ou system en mode clair Windows).
  pub fn is_light(&self) -> bool {
    match self.theme.as_str() {
      "light" | "diamond" => true,
      t if is_custom_theme(t) => t.ends_with(":l"),
      "system" => system_prefers_light(),
      _ => false,
    }
  }
  pub fn api_key(&self) -> String {
    secure::unprotect_b64(&self.ai.api_key_enc).unwrap_or_default()
  }
  /// Aperçu masqué de la clé enregistrée (ex. « sk-…4a2f ») pour confirmer la persistance sans exposer le secret.
  pub fn api_key_hint(&self) -> String {
    let k = self.api_key();
    let chars: Vec<char> = k.chars().collect();
    if chars.is_empty() {
      return String::new();
    }
    if chars.len() <= 8 {
      return "••••••••".into();
    }
    let head: String = chars[..3].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{}••••{}", head, tail)
  }
  /// Vue envoyée aux pages internes (clé masquée).
  pub fn public_json(&self) -> Value {
    let mut v = serde_json::to_value(self).unwrap_or(json!({}));
    if let Some(ai) = v.get_mut("ai") {
      let has = !self.ai.api_key_enc.is_empty() && !self.api_key().is_empty();
      ai["api_key_enc"] = json!("");
      ai["has_key"] = json!(has);
      ai["key_hint"] = json!(self.api_key_hint());
    }
    v
  }
  pub fn downloads_path(&self) -> PathBuf {
    if !self.downloads_dir.is_empty() {
      return PathBuf::from(&self.downloads_dir);
    }
    dirs::download_dir().unwrap_or_else(|| data_dir().join("Downloads"))
  }
}

// ---------------------------------------------------------------- Favoris

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct Bookmark {
  pub id: u64,
  pub title: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub url: Option<String>,
  #[serde(default)]
  pub children: Vec<Bookmark>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Bookmarks {
  pub next_id: u64,
  pub bar: Vec<Bookmark>,
  pub other: Vec<Bookmark>,
}

impl Default for Bookmarks {
  fn default() -> Self {
    Self {
      next_id: 10,
      bar: vec![
        Bookmark { id: 1, title: "Google".into(), url: Some("https://www.google.com/".into()), children: vec![] },
        Bookmark { id: 2, title: "YouTube".into(), url: Some("https://www.youtube.com/".into()), children: vec![] },
        Bookmark { id: 3, title: "Chrome Web Store".into(), url: Some("https://chromewebstore.google.com/".into()), children: vec![] },
      ],
      other: vec![],
    }
  }
}

fn find_url(list: &[Bookmark], url: &str) -> Option<u64> {
  for b in list {
    if b.url.as_deref() == Some(url) {
      return Some(b.id);
    }
    if let Some(id) = find_url(&b.children, url) {
      return Some(id);
    }
  }
  None
}

fn remove_id(list: &mut Vec<Bookmark>, id: u64) -> Option<Bookmark> {
  if let Some(pos) = list.iter().position(|b| b.id == id) {
    return Some(list.remove(pos));
  }
  for b in list.iter_mut() {
    if let Some(x) = remove_id(&mut b.children, id) {
      return Some(x);
    }
  }
  None
}

fn find_mut(list: &mut [Bookmark], id: u64) -> Option<&mut Bookmark> {
  for b in list.iter_mut() {
    if b.id == id {
      return Some(b);
    }
    if let Some(x) = find_mut(&mut b.children, id) {
      return Some(x);
    }
  }
  None
}

fn collect(list: &[Bookmark], out: &mut Vec<(String, String)>) {
  for b in list {
    if let Some(u) = &b.url {
      out.push((b.title.clone(), u.clone()));
    }
    collect(&b.children, out);
  }
}

impl Bookmarks {
  pub fn load() -> Self {
    load("bookmarks.json")
  }
  pub fn save(&self) {
    save("bookmarks.json", self)
  }
  pub fn id_for(&self, url: &str) -> Option<u64> {
    find_url(&self.bar, url).or_else(|| find_url(&self.other, url))
  }
  pub fn all(&self) -> Vec<(String, String)> {
    let mut v = vec![];
    collect(&self.bar, &mut v);
    collect(&self.other, &mut v);
    v
  }
  /// `parent` : 0 = barre, 1 = autres favoris, sinon id de dossier.
  pub fn add(&mut self, parent: u64, title: &str, url: Option<String>) -> u64 {
    self.next_id += 1;
    let b = Bookmark { id: self.next_id, title: title.to_string(), url, children: vec![] };
    match parent {
      0 => self.bar.push(b),
      1 => self.other.push(b),
      p => match find_mut(&mut self.bar, p).or(None) {
        Some(f) => f.children.push(b),
        None => match find_mut(&mut self.other, p) {
          Some(f) => f.children.push(b),
          None => self.bar.push(b),
        },
      },
    }
    self.next_id
  }
  pub fn remove(&mut self, id: u64) -> Option<Bookmark> {
    remove_id(&mut self.bar, id).or_else(|| remove_id(&mut self.other, id))
  }
  pub fn update(&mut self, id: u64, title: &str, url: Option<String>) {
    let url = url.filter(|u| !u.trim().is_empty());
    if let Some(b) = find_mut(&mut self.bar, id) {
      b.title = title.into();
      if b.url.is_some() && url.is_some() {
        b.url = url;
      }
    } else if let Some(b) = find_mut(&mut self.other, id) {
      b.title = title.into();
      if b.url.is_some() && url.is_some() {
        b.url = url;
      }
    }
  }
  pub fn move_to(&mut self, id: u64, parent: u64, index: Option<usize>) {
    if id == parent {
      return;
    }
    if let Some(b) = self.remove(id) {
      let list: &mut Vec<Bookmark> = match parent {
        0 => &mut self.bar,
        1 => &mut self.other,
        p => {
          if find_mut(&mut self.bar, p).is_some() {
            &mut find_mut(&mut self.bar, p).unwrap().children
          } else if find_mut(&mut self.other, p).is_some() {
            &mut find_mut(&mut self.other, p).unwrap().children
          } else {
            &mut self.bar
          }
        }
      };
      let i = index.unwrap_or(list.len()).min(list.len());
      list.insert(i, b);
    }
  }

  /// Import du fichier « Bookmarks » (JSON) de Google Chrome.
  pub fn import_chrome(&mut self) -> Result<usize, String> {
    let base = dirs::data_local_dir().ok_or("dossier introuvable")?;
    let candidates = [
      base.join("Google/Chrome/User Data/Default/Bookmarks"),
      base.join("Microsoft/Edge/User Data/Default/Bookmarks"),
      base.join("BraveSoftware/Brave-Browser/User Data/Default/Bookmarks"),
      dirs::config_dir().unwrap_or_default().join("google-chrome/Default/Bookmarks"),
      dirs::data_dir().unwrap_or_default().join("Google/Chrome/Default/Bookmarks"),
    ];
    let path = candidates.iter().find(|p| p.exists()).ok_or("Aucun profil Chrome/Edge/Brave trouvé")?;
    let v: Value = serde_json::from_str(&fs::read_to_string(path).map_err(|e| e.to_string())?)
      .map_err(|e| e.to_string())?;
    let mut count = 0;
    fn conv(this: &mut Bookmarks, n: &Value, count: &mut usize) -> Option<Bookmark> {
      let title = n["name"].as_str().unwrap_or("").to_string();
      this.next_id += 1;
      let id = this.next_id;
      if n["type"] == "url" {
        *count += 1;
        Some(Bookmark { id, title, url: n["url"].as_str().map(String::from), children: vec![] })
      } else {
        let children = n["children"]
          .as_array()
          .map(|a| a.iter().filter_map(|c| conv(this, c, count)).collect())
          .unwrap_or_default();
        Some(Bookmark { id, title, url: None, children })
      }
    }
    let existing: Vec<String> = self.all().into_iter().map(|(_, u)| u).collect();
    if let Some(bar) = v["roots"]["bookmark_bar"]["children"].as_array() {
      for c in bar {
        if let Some(b) = conv(self, c, &mut count) {
          if b.url.as_ref().map(|u| !existing.contains(u)).unwrap_or(true) {
            self.bar.push(b);
          }
        }
      }
    }
    if let Some(other) = v["roots"]["other"]["children"].as_array() {
      let mut folder = Bookmark { id: 0, title: "Importés".into(), url: None, children: vec![] };
      for c in other {
        if let Some(b) = conv(self, c, &mut count) {
          folder.children.push(b);
        }
      }
      if !folder.children.is_empty() {
        self.next_id += 1;
        folder.id = self.next_id;
        self.other.push(folder);
      }
    }
    Ok(count)
  }
}

// ---------------------------------------------------------------- Historique

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HistoryEntry {
  pub url: String,
  pub title: String,
  pub ts: u64,
  #[serde(default)]
  pub visits: u32,
}

#[derive(Serialize, Deserialize, Default)]
pub struct History {
  pub entries: Vec<HistoryEntry>,
}

impl History {
  pub fn load() -> Self {
    load("history.json")
  }
  pub fn save(&self) {
    save("history.json", self)
  }
  pub fn visit(&mut self, url: &str, title: &str) {
    if url.starts_with("rnav:") || url.starts_with("about:") || url.starts_with("data:") || url.contains("rnav.localhost") {
      return;
    }
    let visits = self
      .entries
      .iter()
      .position(|e| e.url == url)
      .map(|p| self.entries.remove(p).visits)
      .unwrap_or(0);
    self.entries.push(HistoryEntry { url: url.into(), title: title.into(), ts: now_ms(), visits: visits + 1 });
    if self.entries.len() > 20000 {
      self.entries.drain(0..1000);
    }
  }
  pub fn set_title(&mut self, url: &str, title: &str) {
    if let Some(e) = self.entries.iter_mut().rev().find(|e| e.url == url) {
      e.title = title.into();
    }
  }
  pub fn top_sites(&self, n: usize) -> Vec<&HistoryEntry> {
    let mut seen = std::collections::HashSet::new();
    let mut v: Vec<&HistoryEntry> = self.entries.iter().collect();
    v.sort_by(|a, b| b.visits.cmp(&a.visits).then(b.ts.cmp(&a.ts)));
    v.into_iter()
      .filter(|e| {
        let host = e.url.split('/').nth(2).unwrap_or("").to_string();
        seen.insert(host)
      })
      .take(n)
      .collect()
  }
}

// ---------------------------------------------------------------- Mots de passe

#[derive(Serialize, Deserialize, Clone)]
pub struct Credential {
  pub id: u64,
  pub origin: String,
  pub username: String,
  /// Mot de passe chiffré (DPAPI sous Windows), base64.
  pub password_enc: String,
  #[serde(default)]
  pub note: String,
  pub created: u64,
  #[serde(default)]
  pub updated: u64,
  #[serde(default)]
  pub last_used: u64,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Passwords {
  pub next_id: u64,
  pub items: Vec<Credential>,
  #[serde(default)]
  pub never_save: Vec<String>,
}

pub fn origin_of(url: &str) -> String {
  let mut parts = url.splitn(4, '/');
  let scheme = parts.next().unwrap_or("");
  parts.next();
  let host = parts.next().unwrap_or("");
  format!("{}//{}", scheme, host)
}

impl Passwords {
  pub fn load() -> Self {
    load("passwords.json")
  }
  pub fn save(&self) {
    save("passwords.json", self)
  }
  pub fn upsert(&mut self, origin: &str, username: &str, password: &str) -> u64 {
    let enc = secure::protect_b64(password);
    let now = now_ms();
    if let Some(c) = self.items.iter_mut().find(|c| c.origin == origin && c.username == username) {
      c.password_enc = enc;
      c.updated = now;
      return c.id;
    }
    self.next_id += 1;
    self.items.push(Credential {
      id: self.next_id,
      origin: origin.into(),
      username: username.into(),
      password_enc: enc,
      note: String::new(),
      created: now,
      updated: now,
      last_used: 0,
    });
    self.next_id
  }
  pub fn exists(&self, origin: &str, username: &str, password: &str) -> bool {
    self.items.iter().any(|c| {
      c.origin == origin && c.username == username && secure::unprotect_b64(&c.password_enc).as_deref() == Some(password)
    })
  }
  pub fn for_origin(&self, origin: &str) -> Vec<&Credential> {
    self.items.iter().filter(|c| c.origin == origin).collect()
  }
  pub fn reveal(&self, id: u64) -> Option<String> {
    self.items.iter().find(|c| c.id == id).and_then(|c| secure::unprotect_b64(&c.password_enc))
  }
  pub fn list_json(&self) -> Value {
    json!(self
      .items
      .iter()
      .map(|c| json!({"id": c.id, "origin": c.origin, "username": c.username, "note": c.note, "created": c.created}))
      .collect::<Vec<_>>())
  }
  /// Vérification locale : ids des mots de passe faibles et réutilisés.
  pub fn check(&self) -> Value {
    let mut weak = vec![];
    let mut by_pw: std::collections::HashMap<String, Vec<u64>> = Default::default();
    for c in &self.items {
      let p = secure::unprotect_b64(&c.password_enc).unwrap_or_default();
      if is_weak(&p) {
        weak.push(c.id);
      }
      by_pw.entry(p).or_default().push(c.id);
    }
    let mut reused: Vec<Vec<u64>> = by_pw.into_iter().filter(|(p, v)| !p.is_empty() && v.len() > 1).map(|(_, v)| v).collect();
    reused.sort();
    json!({"weak": weak, "reused": reused, "total": self.items.len()})
  }
  pub fn export_csv(&self) -> String {
    let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut out = String::from("name,url,username,password,note\n");
    for c in &self.items {
      let host = c.origin.split("//").nth(1).unwrap_or(&c.origin);
      out += &format!(
        "{},{},{},{},{}\n",
        esc(host),
        esc(&c.origin),
        esc(&c.username),
        esc(&secure::unprotect_b64(&c.password_enc).unwrap_or_default()),
        esc(&c.note)
      );
    }
    out
  }
  /// Import CSV au format Chrome (name,url,username,password,note).
  pub fn import_csv(&mut self, csv: &str) -> usize {
    let csv = csv.trim_start_matches('\u{feff}');
    let first_line = csv.lines().next().unwrap_or("");
    let delim = if !first_line.contains(',') && first_line.contains(';') { ';' } else { ',' };
    let rows = parse_csv_delim(csv, delim);
    let Some(header) = rows.first() else { return 0 };
    let col = |n: &str| header.iter().position(|h| h.trim().trim_start_matches('\u{feff}').eq_ignore_ascii_case(n));
    let (Some(u), Some(us), Some(p)) = (col("url"), col("username"), col("password")) else { return 0 };
    let mut n = 0;
    for r in rows.iter().skip(1) {
      if r.len() <= p.max(u).max(us) {
        continue;
      }
      let origin = origin_of(r[u].trim());
      if origin.len() < 4 || !(origin.starts_with("https://") || origin.starts_with("http://")) || r[p].is_empty() {
        continue;
      }
      let id = self.upsert(&origin, &r[us], &r[p]);
      if let Some(note) = col("note").and_then(|i| r.get(i)).filter(|s| !s.is_empty()) {
        if let Some(c) = self.items.iter_mut().find(|c| c.id == id) {
          c.note = note.clone();
        }
      }
      n += 1;
    }
    n
  }
}

/// Mot de passe faible : court, peu varié ou très courant.
pub fn is_weak(p: &str) -> bool {
  let n = p.chars().count();
  let classes = [
    p.chars().any(|c| c.is_lowercase()),
    p.chars().any(|c| c.is_uppercase()),
    p.chars().any(|c| c.is_ascii_digit()),
    p.chars().any(|c| !c.is_alphanumeric()),
  ]
  .iter()
  .filter(|b| **b)
  .count();
  let distinct = p.chars().collect::<std::collections::HashSet<_>>().len();
  let common = ["password", "motdepasse", "azerty", "qwerty", "123456", "admin", "soleil", "bonjour", "iloveyou"];
  let lower = p.to_lowercase();
  n < 8 || (n < 12 && classes < 3) || classes < 2 || distinct < 5 || common.iter().any(|c| lower.contains(c))
}

#[cfg(test)]
fn parse_csv(s: &str) -> Vec<Vec<String>> {
  parse_csv_delim(s, ',')
}

fn parse_csv_delim(s: &str, delim: char) -> Vec<Vec<String>> {
  let mut rows = vec![];
  let mut row = vec![];
  let mut field = String::new();
  let mut q = false;
  let mut chars = s.chars().peekable();
  while let Some(c) = chars.next() {
    if q {
      if c == '"' {
        if chars.peek() == Some(&'"') {
          field.push('"');
          chars.next();
        } else {
          q = false;
        }
      } else {
        field.push(c);
      }
    } else if c == delim {
      row.push(std::mem::take(&mut field));
    } else {
      match c {
        '"' => q = true,
        '\r' => {}
        '\n' => {
          row.push(std::mem::take(&mut field));
          rows.push(std::mem::take(&mut row));
        }
        _ => field.push(c),
      }
    }
  }
  if !field.is_empty() || !row.is_empty() {
    row.push(field);
    rows.push(row);
  }
  rows
}

// ---------------------------------------------------------------- Téléchargements

#[derive(Serialize, Deserialize, Clone)]
pub struct Download {
  pub id: u64,
  /// Navigation privée : affiché dans la barre, jamais enregistré.
  #[serde(skip)]
  pub private: bool,
  pub url: String,
  pub path: String,
  pub state: String, // progress | paused | done | failed | canceled
  pub ts: u64,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Downloads {
  pub next_id: u64,
  pub items: Vec<Download>,
}

impl Downloads {
  pub fn load() -> Self {
    load("downloads.json")
  }
  pub fn save(&self) {
    let kept = Downloads { next_id: self.next_id, items: self.items.iter().filter(|d| !d.private).cloned().collect() };
    save("downloads.json", &kept)
  }
}

// ---------------------------------------------------------------- Groupes permanents d'onglets (Cloud + Gel/Dégel)

/// Déplace `id` avant `before` (à la fin si `before` est absent).
pub fn move_before(v: &mut Vec<String>, id: &str, before: &str) {
  let Some(i) = v.iter().position(|x| x == id) else { return };
  if id == before {
    return;
  }
  let item = v.remove(i);
  let at = v.iter().position(|x| x == before).unwrap_or(v.len());
  v.insert(at, item);
}

pub const GROUP_COLORS: [&str; 9] = ["blue", "red", "green", "yellow", "purple", "pink", "cyan", "orange", "grey"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TabGroupItem {
  pub url: String,
  #[serde(default)]
  pub title: String,
  #[serde(default)]
  pub icon: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct TabGroup {
  pub id: String,
  pub name: String,
  pub color: String,
  pub collapsed: bool,
  pub permanent: bool,
  pub tabs: Vec<TabGroupItem>,
  pub updated_ms: u64,
}

impl Default for TabGroup {
  fn default() -> Self {
    Self {
      id: String::new(),
      name: "Groupe".into(),
      color: "blue".into(),
      collapsed: false,
      permanent: true,
      tabs: vec![],
      updated_ms: 0,
    }
  }
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct TabGroups {
  pub groups: Vec<TabGroup>,
}

impl TabGroups {
  pub fn load() -> Self {
    let mut g: Self = load("groups.json");
    for x in &mut g.groups {
      if !GROUP_COLORS.contains(&x.color.as_str()) {
        x.color = "blue".into();
      }
      if x.name.trim().is_empty() {
        x.name = "Groupe".into();
      }
    }
    g
  }
  pub fn save(&self) {
    save("groups.json", self)
  }
  pub fn find_mut(&mut self, id: &str) -> Option<&mut TabGroup> {
    self.groups.iter_mut().find(|g| g.id == id)
  }
  pub fn remove(&mut self, id: &str) -> bool {
    let n = self.groups.len();
    self.groups.retain(|g| g.id != id);
    self.groups.len() != n
  }
}

// ---------------------------------------------------------------- Points de restauration (sessions & crash recovery)

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionTab {
  pub url: String,
  #[serde(default)]
  pub title: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub group_id: Option<String>,
  #[serde(default)]
  pub frozen: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct SessionSnapshot {
  pub id: u64,
  pub ts: u64,
  pub label: String,
  pub reason: String, // auto | crash | exit | manual
  pub active_index: usize,
  pub tabs: Vec<SessionTab>,
}

impl Default for SessionSnapshot {
  fn default() -> Self {
    Self {
      id: 0,
      ts: 0,
      label: String::new(),
      reason: "auto".into(),
      active_index: 0,
      tabs: vec![],
    }
  }
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Sessions {
  pub next_id: u64,
  /// Mis à `false` au démarrage et remis à `true` lors d'une fermeture propre.
  pub clean_exit: bool,
  pub last_session: Option<SessionSnapshot>,
  pub history: Vec<SessionSnapshot>,
}

impl Sessions {
  pub fn load() -> Self {
    let mut s: Self = load("sessions.json");
    if s.next_id == 0 && s.history.is_empty() && s.last_session.is_none() {
      s.clean_exit = true;
    }
    s
  }
  pub fn save(&self) {
    save("sessions.json", self)
  }
  /// Enregistre un point de restauration dans l'historique (max 25, dédupliqué si identique au dernier auto).
  pub fn record_snapshot(&mut self, label: &str, reason: &str, tabs: Vec<SessionTab>, active_index: usize) -> Option<u64> {
    if tabs.is_empty() {
      return None;
    }
    if reason != "manual" {
      if let Some(last) = self.history.last() {
        let same = last.tabs.len() == tabs.len()
          && last.tabs.iter().zip(tabs.iter()).all(|(a, b)| a.url == b.url && a.group_id == b.group_id);
        if same {
          return Some(last.id);
        }
      }
    }
    self.next_id += 1;
    let id = self.next_id;
    self.history.push(SessionSnapshot {
      id,
      ts: now_ms(),
      label: label.to_string(),
      reason: reason.to_string(),
      active_index,
      tabs,
    });
    if self.history.len() > 25 {
      // Garde toujours les points manuels en priorité si possible
      if let Some(pos) = self.history.iter().position(|x| x.reason != "manual") {
        self.history.remove(pos);
      } else {
        self.history.remove(0);
      }
    }
    Some(id)
  }
}

/// Chemin unique : « fichier (1).ext » si déjà présent.
pub fn unique_path(dir: &std::path::Path, name: &str) -> PathBuf {
  let clean: String = name
    .chars()
    .map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c })
    .collect();
  let clean = if clean.trim().is_empty() { "telechargement".to_string() } else { clean };
  let p = dir.join(&clean);
  if !p.exists() {
    return p;
  }
  let (stem, ext) = match clean.rfind('.') {
    Some(i) if i > 0 => (clean[..i].to_string(), clean[i..].to_string()),
    _ => (clean.clone(), String::new()),
  };
  for i in 1..10000 {
    let p = dir.join(format!("{} ({}){}", stem, i, ext));
    if !p.exists() {
      return p;
    }
  }
  p
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn nouveaux_reglages() {
    let d = Settings::default();
    assert!(!d.ai.enabled && !d.developer_mode);
    assert_eq!(d.translate_lang, "fr");
    // Réglages existants : le choix de l'utilisateur sur l'IA est conservé.
    let mut s: Settings =
      serde_json::from_str(r#"{"ai":{"enabled":true},"translate_lang":"x&y","toolbar_hidden":["ai","zzz","ai","star"]}"#).unwrap();
    s.sanitize();
    assert!(s.ai.enabled);
    assert_eq!(s.translate_lang, "fr");
    assert_eq!(s.toolbar_hidden, ["ai", "star"]);
  }

  #[test]
  fn migration_theme_et_moteur_perso() {
    let mut s: Settings = serde_json::from_str(r#"{"theme":"neon","search_engine":"custom","custom_search_url":"https://ex.com/?q=%s"}"#).unwrap();
    s.sanitize();
    assert_eq!(s.theme, "dark");
    assert_eq!(s.search_engine, "custom");
    assert!(s.engines.iter().any(|e| e.id == "custom" && e.url == "https://ex.com/?q=%s"));
    assert!(s.custom_search_url.is_empty());
    assert_eq!(s.search_url("a b"), "https://ex.com/?q=a%20b");
  }

  #[test]
  fn moteurs_par_defaut_et_validation() {
    let mut s = Settings::default();
    assert_eq!(s.engine_by_keyword("yt").map(|e| e.id.as_str()), Some("youtube"));
    s.engines.push(Engine { id: "bad".into(), name: "Bad".into(), keyword: "x".into(), url: "http://ex.com/%s".into(), suggest_url: None });
    s.search_engine = "inconnu".into();
    s.sanitize();
    assert!(!s.engines.iter().any(|e| e.id == "bad"));
    assert_eq!(s.search_engine, "google");
    for t in ["diamond", "light"] {
      s.theme = t.into();
      assert!(s.is_light());
    }
    s.theme = "ruby".into();
    assert!(!s.is_light());
  }

  #[test]
  fn faiblesse() {
    assert!(is_weak("abc123"));
    assert!(is_weak("password2024!"));
    assert!(!is_weak("Tr0ub4dour&3xQ"));
  }

  #[test]
  fn csv_google() {
    let rows = parse_csv("name,url,username,password,note\n\"ex.com\",\"https://ex.com/login\",\"bob\",\"p,\"\"w\",\"n\"\n");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1][3], "p,\"w");
    assert_eq!(origin_of("https://ex.com/login"), "https://ex.com");
  }

  #[test]
  fn import_csv_google() {
    let mut p = Passwords::default();
    let n = p.import_csv("name,url,username,password,note\nex.com,https://ex.com/login,bob,S3cret!pass,ma note\nbad,ftp://x,a,b,\n");
    assert_eq!(n, 1);
    assert_eq!(p.items[0].origin, "https://ex.com");
    assert_eq!(p.items[0].note, "ma note");
    assert_eq!(p.reveal(p.items[0].id).as_deref(), Some("S3cret!pass"));
    assert!(p.export_csv().contains("\"S3cret!pass\""));
  }

  #[test]
  fn import_csv_utf8_bom() {
    let mut p = Passwords::default();
    let n = p.import_csv("\u{feff}url,username,password,note\nhttps://bom.example/login,alice,P@ssw0rd!99,ok\n");
    assert_eq!(n, 1);
    assert_eq!(p.items[0].origin, "https://bom.example");
    assert_eq!(p.items[0].username, "alice");
    assert_eq!(p.reveal(p.items[0].id).as_deref(), Some("P@ssw0rd!99"));
    assert_eq!(p.items[0].note, "ok");
  }

  #[test]
  fn import_csv_semicolon_excel() {
    let mut p = Passwords::default();
    let n = p.import_csv("\u{feff}name;url;username;password;note\r\n\"ex.fr\";\"https://ex.fr/auth\";\"jean\";\"mot;de\"\"passe\";\"export excel\"\r\n");
    assert_eq!(n, 1);
    assert_eq!(p.items[0].origin, "https://ex.fr");
    assert_eq!(p.items[0].username, "jean");
    assert_eq!(p.reveal(p.items[0].id).as_deref(), Some("mot;de\"passe"));
    assert_eq!(p.items[0].note, "export excel");
  }

  #[test]
  fn liquid_glass_defaut_et_clamping() {
    let mut s = Settings::default();
    assert!(!s.glass.enabled);
    s.glass.opacity = 5;
    s.glass.blur = 999;
    s.glass.tint = "invalid".into();
    s.sanitize();
    assert_eq!(s.glass.opacity, 20);
    assert_eq!(s.glass.blur, 40);
    assert!(s.glass.tint.is_empty());
    s.glass.tint = "#1a2b3c".into();
    s.sanitize();
    assert_eq!(s.glass.tint, "#1a2b3c");
  }

  #[test]
  fn deplacement_des_extensions_epinglees() {
    let mut v: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
    super::move_before(&mut v, "c", "a");
    assert_eq!(v, ["c", "a", "b"]);
    super::move_before(&mut v, "c", "");
    assert_eq!(v, ["a", "b", "c"]);
    super::move_before(&mut v, "z", "a");
    assert_eq!(v, ["a", "b", "c"]);
  }

  #[test]
  fn sessions_et_points_de_restauration() {
    let mut ss = Sessions::default();
    let t1 = vec![SessionTab { url: "https://example.com".into(), title: "Ex".into(), group_id: None, frozen: false }];
    let id1 = ss.record_snapshot("Auto", "auto", t1.clone(), 0);
    assert!(id1.is_some());
    // Déduplication pour les auto identiques
    let id2 = ss.record_snapshot("Auto", "auto", t1.clone(), 0);
    assert_eq!(id1, id2);
    assert_eq!(ss.history.len(), 1);
    // Point manuel toujours conservé
    let id3 = ss.record_snapshot("Travail", "manual", t1, 0);
    assert_ne!(id1, id3);
    assert_eq!(ss.history.len(), 2);
  }
}
