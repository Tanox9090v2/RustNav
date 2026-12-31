//! Import des favoris et de l'historique des navigateurs installés (à la demande de l'utilisateur).
//! Les mots de passe passent volontairement par l'export CSV du navigateur d'origine :
//! RustNav ne lit pas leurs coffres chiffrés.

use crate::store::{Bookmark, Bookmarks, History, HistoryEntry};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::{fs, path::{Path, PathBuf}};

pub struct Profile {
  pub id: String,
  pub browser: &'static str,
  pub name: String,
  dir: PathBuf,
  firefox: bool,
}

/// (identifiant, nom, dossier relatif à %LOCALAPPDATA% ou %APPDATA%, dans %APPDATA%)
const CHROMIUM: &[(&str, &str, &str, bool)] = &[
  ("chrome", "Google Chrome", "Google/Chrome/User Data", false),
  ("edge", "Microsoft Edge", "Microsoft/Edge/User Data", false),
  ("brave", "Brave", "BraveSoftware/Brave-Browser/User Data", false),
  ("vivaldi", "Vivaldi", "Vivaldi/User Data", false),
  ("chromium", "Chromium", "Chromium/User Data", false),
  ("opera", "Opera", "Opera Software/Opera Stable", true),
  ("operagx", "Opera GX", "Opera Software/Opera GX Stable", true),
];

fn chromium_root(rel: &str, roaming: bool) -> Option<PathBuf> {
  if cfg!(windows) {
    Some(if roaming { dirs::config_dir()? } else { dirs::data_local_dir()? }.join(rel))
  } else if cfg!(target_os = "macos") {
    Some(dirs::data_dir()?.join(rel.trim_end_matches("/User Data")))
  } else {
    let lin = match rel {
      "Google/Chrome/User Data" => "google-chrome",
      "Microsoft/Edge/User Data" => "microsoft-edge",
      "BraveSoftware/Brave-Browser/User Data" => "BraveSoftware/Brave-Browser",
      "Vivaldi/User Data" => "vivaldi",
      "Chromium/User Data" => "chromium",
      _ => "opera",
    };
    Some(dirs::config_dir()?.join(lin))
  }
}

/// Firefox et ses dérivés : (identifiant, nom, dossier sous %APPDATA%, dossier sous $HOME sur Linux).
const GECKO: &[(&str, &str, &str, &str)] = &[
  ("firefox", "Mozilla Firefox", "Mozilla/Firefox", ".mozilla/firefox"),
  ("floorp", "Floorp", "Floorp", ".floorp"),
  ("zen", "Zen Browser", "zen", ".zen"),
  ("librewolf", "LibreWolf", "librewolf", ".librewolf"),
  ("waterfox", "Waterfox", "Waterfox", ".waterfox"),
];

fn gecko_root(rel: &str, linux: &str) -> Option<PathBuf> {
  if cfg!(windows) {
    Some(dirs::config_dir()?.join(rel).join("Profiles"))
  } else if cfg!(target_os = "macos") {
    Some(dirs::data_dir()?.join(rel.trim_start_matches("Mozilla/")).join("Profiles"))
  } else {
    Some(dirs::home_dir()?.join(linux))
  }
}

/// Chrome range les favoris locaux dans `Bookmarks` et ceux du compte Google dans `AccountBookmarks`.
const BOOKMARK_FILES: [&str; 2] = ["Bookmarks", "AccountBookmarks"];

fn has_data(dir: &Path) -> bool {
  BOOKMARK_FILES.iter().chain(&["History"]).any(|f| dir.join(f).is_file())
}

pub fn detect() -> Vec<Profile> {
  let mut out = vec![];
  for &(key, browser, rel, roaming) in CHROMIUM {
    let Some(root) = chromium_root(rel, roaming) else { continue };
    let mut dirs_: Vec<(String, PathBuf)> = vec![];
    // Seul Opera range son profil à la racine.
    if roaming && has_data(&root) {
      dirs_.push(("Profil principal".into(), root.clone()));
    }
    if let Ok(rd) = fs::read_dir(&root) {
      for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if (n == "Default" || n.starts_with("Profile ")) && has_data(&e.path()) {
          let label = fs::read_to_string(e.path().join("Preferences"))
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v["profile"]["name"].as_str().map(String::from))
            .unwrap_or_else(|| n.clone());
          dirs_.push((label, e.path()));
        }
      }
    }
    for (i, (name, dir)) in dirs_.into_iter().enumerate() {
      out.push(Profile { id: format!("{key}:{i}"), browser, name, dir, firefox: false });
    }
  }
  for &(key, browser, rel, linux) in GECKO {
    let Some(rd) = gecko_root(rel, linux).and_then(|r| fs::read_dir(r).ok()) else { continue };
    for (i, e) in rd.flatten().filter(|e| e.path().join("places.sqlite").is_file()).enumerate() {
      let n = e.file_name().to_string_lossy().into_owned();
      let name = n.split_once('.').map(|x| x.1.to_string()).unwrap_or(n);
      out.push(Profile { id: format!("{key}:{i}"), browser, name, dir: e.path(), firefox: true });
    }
  }
  out
}

pub fn list_json() -> Value {
  json!(detect().iter().map(|p| json!({"id": p.id, "browser": p.browser, "profile": p.name})).collect::<Vec<_>>())
}

/// Favori lu dans un autre navigateur (sans identifiant).
pub struct Node {
  title: String,
  url: Option<String>,
  children: Vec<Node>,
}

#[derive(Default)]
pub struct Data {
  pub source: String,
  bar: Vec<Node>,
  other: Vec<Node>,
  history: Vec<HistoryEntry>,
  pub errors: Vec<String>,
}

fn web(u: &str) -> bool {
  u.starts_with("http://") || u.starts_with("https://")
}

fn chromium_node(n: &Value) -> Option<Node> {
  let title = n["name"].as_str().unwrap_or("").to_string();
  if n["type"] == "url" {
    let url = n["url"].as_str().filter(|u| web(u))?;
    Some(Node { title, url: Some(url.into()), children: vec![] })
  } else {
    Some(Node { title, url: None, children: chromium_list(&n["children"]) })
  }
}

fn chromium_list(v: &Value) -> Vec<Node> {
  v.as_array().map(|a| a.iter().filter_map(chromium_node).collect()).unwrap_or_default()
}

const BLOCKED: &str = "Accès à ce profil refusé (souvent par l'antivirus, ESET par exemple). Exportez les favoris en fichier HTML depuis ce navigateur, puis importez ce fichier ci-dessous.";

fn read_error(e: std::io::Error) -> String {
  if e.kind() == std::io::ErrorKind::PermissionDenied {
    BLOCKED.into()
  } else {
    format!("lecture impossible (fermez le navigateur d'origine) : {e}")
  }
}

fn entity(name: &str) -> Option<char> {
  if let Some(n) = name.strip_prefix('#') {
    let code = match n.strip_prefix(['x', 'X']) {
      Some(hex) => u32::from_str_radix(hex, 16).ok()?,
      None => n.parse().ok()?,
    };
    return char::from_u32(code);
  }
  Some(match name {
    "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', "nbsp" => ' ',
    "eacute" => 'é', "egrave" => 'è', "ecirc" => 'ê', "agrave" => 'à', "acirc" => 'â', "ccedil" => 'ç',
    "icirc" => 'î', "iuml" => 'ï', "ocirc" => 'ô', "ugrave" => 'ù', "ucirc" => 'û', "Eacute" => 'É',
    "uuml" => 'ü', "ouml" => 'ö', "auml" => 'ä', "szlig" => 'ß', "ntilde" => 'ñ', "aacute" => 'á',
    "iacute" => 'í', "oacute" => 'ó', "uacute" => 'ú', "rsquo" => '’', "hellip" => '…', "ndash" => '–', "mdash" => '—',
    _ => return None,
  })
}

/// Décode les entités HTML en un seul passage (`&amp;lt;` donne `&lt;`).
fn decode(s: &str) -> String {
  let mut out = String::with_capacity(s.len());
  let mut rest = s;
  while let Some(i) = rest.find('&') {
    out.push_str(&rest[..i]);
    rest = &rest[i + 1..];
    let found = rest.find(';').filter(|&n| n <= 10).and_then(|n| entity(&rest[..n]).map(|c| (c, n)));
    match found {
      Some((c, n)) => {
        out.push(c);
        rest = &rest[n + 1..];
      }
      None => out.push('&'),
    }
  }
  out.push_str(rest);
  out.trim().to_string()
}

/// Valeur d'un attribut `nom="..."` dans une balise.
fn attr(tag: &str, name: &str) -> Option<String> {
  let start = tag.to_ascii_lowercase().find(&format!(" {name}=\""))? + name.len() + 3;
  let end = tag[start..].find('"')? + start;
  Some(decode(&tag[start..end]))
}

/// Fichier de favoris HTML (format « Netscape » exporté par Chrome, Edge, Firefox…).
pub fn parse_html(html: &str) -> Data {
  let mut d = Data { source: "un fichier".into(), ..Data::default() };
  // (nom du dossier, barre de favoris, contenu)
  let mut stack: Vec<(Option<String>, bool, Vec<Node>)> = vec![(None, false, vec![])];
  let mut pending: Option<(String, bool)> = None;
  let mut rest = html;
  while let Some(open) = rest.find('<') {
    rest = &rest[open + 1..];
    let Some(close) = rest.find('>') else { break };
    let tag = &rest[..close];
    rest = &rest[close + 1..];
    let text = || decode(&rest[..rest.find('<').unwrap_or(rest.len())]);
    let name = tag.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    match name.as_str() {
      "h3" => pending = Some((text(), attr(tag, "personal_toolbar_folder").as_deref() == Some("true"))),
      "dl" => {
        if let Some((n, bar)) = pending.take() {
          if stack.len() < 32 {
            stack.push((Some(n), bar, vec![]));
          }
        }
      }
      "/dl" if stack.len() > 1 => {
        if let Some((title, bar, children)) = stack.pop() {
          if bar {
            d.bar.extend(children);
          } else if let Some(top) = stack.last_mut() {
            top.2.push(Node { title: title.unwrap_or_default(), url: None, children });
          }
        }
      }
      "a" => {
        if let (Some(url), Some(top)) = (attr(tag, "href").filter(|u| web(u)), stack.last_mut()) {
          top.2.push(Node { title: text(), url: Some(url), children: vec![] });
        }
      }
      _ => {}
    }
  }
  // Fichier tronqué : on rattache les dossiers restés ouverts.
  while stack.len() > 1 {
    let (title, _, children) = stack.pop().unwrap_or_default();
    if let Some(top) = stack.last_mut() {
      top.2.push(Node { title: title.unwrap_or_default(), url: None, children });
    }
  }
  d.other = stack.pop().map(|x| x.2).unwrap_or_default();
  if d.bar.is_empty() && d.other.is_empty() {
    d.errors.push("Aucun favori trouvé dans ce fichier.".into());
  }
  d
}

/// Copie temporaire d'une base SQLite (le navigateur d'origine la verrouille s'il est ouvert).
fn with_copy<T>(db: &Path, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
  let tmp = std::env::temp_dir().join(format!("rustnav-import-{}-{}", std::process::id(), crate::store::now_ms()));
  fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
  let copy = tmp.join("db");
  let result = (|| {
    fs::copy(db, &copy).map_err(read_error)?;
    let mut wal = db.as_os_str().to_owned();
    wal.push("-wal");
    let _ = fs::copy(PathBuf::from(wal), tmp.join("db-wal"));
    let c = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| e.to_string())?;
    f(&c).map_err(|e| e.to_string())
  })();
  let _ = fs::remove_dir_all(&tmp);
  result
}

fn history_rows(c: &Connection, sql: &str, to_ms: fn(i64) -> u64) -> rusqlite::Result<Vec<HistoryEntry>> {
  let mut st = c.prepare(sql)?;
  let rows = st.query_map([], |r| {
    Ok(HistoryEntry {
      url: r.get(0)?,
      title: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
      visits: r.get::<_, i64>(2)?.clamp(1, u32::MAX as i64) as u32,
      ts: to_ms(r.get::<_, Option<i64>>(3)?.unwrap_or(0)),
    })
  })?;
  Ok(rows.flatten().filter(|e| web(&e.url)).collect())
}

/// Microsecondes depuis 1601 (Chromium) vers millisecondes Unix.
fn webkit_ms(t: i64) -> u64 {
  (t / 1000 - 11_644_473_600_000).max(0) as u64
}

fn unix_us_ms(t: i64) -> u64 {
  (t / 1000).max(0) as u64
}

fn firefox_bookmarks(c: &Connection) -> rusqlite::Result<(Vec<Node>, Vec<Node>)> {
  fn children(c: &Connection, parent: i64, depth: u32) -> rusqlite::Result<Vec<Node>> {
    if depth > 32 {
      return Ok(vec![]);
    }
    let mut st = c.prepare("SELECT b.id, b.type, b.title, p.url FROM moz_bookmarks b LEFT JOIN moz_places p ON p.id = b.fk WHERE b.parent = ?1 ORDER BY b.position")?;
    let rows: Vec<(i64, i64, Option<String>, Option<String>)> =
      st.query_map([parent], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.flatten().collect();
    let mut out = vec![];
    for (id, kind, title, url) in rows {
      let title = title.unwrap_or_default();
      if kind == 2 {
        out.push(Node { title, url: None, children: children(c, id, depth + 1)? });
      } else if let Some(url) = url.filter(|u| web(u)) {
        out.push(Node { title, url: Some(url), children: vec![] });
      }
    }
    Ok(out)
  }
  let root = |guid: &str| c.query_row("SELECT id FROM moz_bookmarks WHERE guid = ?1", [guid], |r| r.get::<_, i64>(0));
  let bar = root("toolbar_____").and_then(|i| children(c, i, 0)).unwrap_or_default();
  let mut other = vec![];
  for g in ["menu________", "unfiled_____"] {
    if let Ok(i) = root(g) {
      other.extend(children(c, i, 0)?);
    }
  }
  Ok((bar, other))
}

fn chromium_roots(v: &Value, d: &mut Data) {
  d.bar.extend(chromium_list(&v["roots"]["bookmark_bar"]["children"]));
  d.other.extend(chromium_list(&v["roots"]["other"]["children"]));
  // « Favoris sur mobile » : rangés avec les autres.
  d.other.extend(chromium_list(&v["roots"]["synced"]["children"]));
}

/// Lecture (bloquante : à appeler hors du fil d'interface).
pub fn read(id: &str, bookmarks: bool, history: bool) -> Result<Data, String> {
  let p = detect().into_iter().find(|p| p.id == id).ok_or("Navigateur introuvable")?;
  let mut d = Data { source: p.browser.into(), ..Data::default() };
  if p.firefox {
    let db = p.dir.join("places.sqlite");
    if bookmarks {
      match with_copy(&db, firefox_bookmarks) {
        Ok((bar, other)) => (d.bar, d.other) = (bar, other),
        Err(e) => d.errors.push(format!("Favoris : {e}")),
      }
    }
    if history {
      let sql = "SELECT url, title, visit_count, last_visit_date FROM moz_places WHERE visit_count > 0 AND hidden = 0 ORDER BY last_visit_date DESC LIMIT 20000";
      match with_copy(&db, |c| history_rows(c, sql, unix_us_ms)) {
        Ok(h) => d.history = h,
        Err(e) => d.errors.push(format!("Historique : {e}")),
      }
    }
  } else {
    if bookmarks {
      for file in BOOKMARK_FILES.map(|f| p.dir.join(f)).iter().filter(|f| f.is_file()) {
        match fs::read_to_string(file).map_err(read_error).and_then(|s| serde_json::from_str::<Value>(&s).map_err(|e| e.to_string())) {
          Ok(v) => chromium_roots(&v, &mut d),
          Err(e) => d.errors.push(format!("Favoris : {e}")),
        }
      }
    }
    if history && p.dir.join("History").is_file() {
      let sql = "SELECT url, title, visit_count, last_visit_time FROM urls WHERE hidden = 0 ORDER BY last_visit_time DESC LIMIT 20000";
      match with_copy(&p.dir.join("History"), |c| history_rows(c, sql, webkit_ms)) {
        Ok(h) => d.history = h,
        Err(e) => d.errors.push(format!("Historique : {e}")),
      }
    }
  }
  // Un seul message quand tout le profil est bloqué.
  if d.errors.iter().any(|e| e.ends_with(BLOCKED)) {
    d.errors = vec![BLOCKED.into()];
  }
  Ok(d)
}

fn build(b: &mut Bookmarks, n: Node, known: &std::collections::HashSet<String>, count: &mut usize) -> Option<Bookmark> {
  if let Some(u) = &n.url {
    if known.contains(u) {
      return None;
    }
    *count += 1;
  }
  let children: Vec<Bookmark> = n.children.into_iter().filter_map(|c| build(b, c, known, count)).collect();
  if n.url.is_none() && children.is_empty() {
    return None;
  }
  b.next_id += 1;
  Some(Bookmark { id: b.next_id, title: n.title, url: n.url, children })
}

/// Ajoute un favori ou un dossier à la barre ; un dossier de même nom est complété.
fn merge_into_bar(b: &mut Bookmarks, n: Node, count: &mut usize) {
  fn insert(next_id: &mut u64, list: &mut Vec<Bookmark>, n: Node, count: &mut usize) {
    if n.url.is_some() {
      if list.iter().any(|x| x.url == n.url) {
        return;
      }
      *count += 1;
      *next_id += 1;
      list.push(Bookmark { id: *next_id, title: n.title, url: n.url, children: vec![] });
      return;
    }
    let found = list.iter().position(|x| x.url.is_none() && x.title == n.title);
    let i = found.unwrap_or_else(|| {
      *next_id += 1;
      list.push(Bookmark { id: *next_id, title: n.title.clone(), url: None, children: vec![] });
      list.len() - 1
    });
    for c in n.children {
      insert(next_id, &mut list[i].children, c, count);
    }
    if found.is_none() && list[i].children.is_empty() {
      list.remove(i);
    }
  }
  insert(&mut b.next_id, &mut b.bar, n, count);
}

/// Fusionne sans doublons ; renvoie (favoris ajoutés, pages d'historique ajoutées).
pub fn merge(d: Data, b: &mut Bookmarks, h: &mut History) -> (usize, usize) {
  let mut marks = 0;
  // La barre n'est comparée qu'à elle-même : un favori déjà rangé ailleurs doit quand même y revenir.
  for n in d.bar {
    merge_into_bar(b, n, &mut marks);
  }
  let known: std::collections::HashSet<String> = b.all().into_iter().map(|(_, u)| u).collect();
  let folder = Node { title: format!("Importés de {}", d.source), url: None, children: d.other };
  if let Some(x) = build(b, folder, &known, &mut marks) {
    b.other.push(x);
  }
  let mut seen: std::collections::HashSet<String> = h.entries.iter().map(|e| e.url.clone()).collect();
  let mut pages = 0;
  for e in d.history {
    if seen.insert(e.url.clone()) {
      h.entries.push(e);
      pages += 1;
    }
  }
  h.entries.sort_by_key(|e| e.ts);
  let extra = h.entries.len().saturating_sub(20000);
  h.entries.drain(0..extra);
  (marks, pages)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn fusion_sans_doublons() {
    let v = json!([{"type":"url","name":"A","url":"https://a.fr/"},{"type":"url","name":"js","url":"javascript:alert(1)"},
      {"type":"folder","name":"D","children":[{"type":"url","name":"B","url":"https://b.fr/"}]}]);
    let data = || Data { source: "Test".into(), bar: chromium_list(&v), ..Data::default() };
    let mut b = Bookmarks { next_id: 1, bar: vec![], other: vec![] };
    let mut h = History::default();
    assert_eq!(merge(data(), &mut b, &mut h).0, 2);
    assert_eq!(merge(data(), &mut b, &mut h).0, 0);
    assert_eq!(b.bar.len(), 2);
    assert_eq!(webkit_ms(11_644_473_601_000_000), 1000);
  }

  #[test]
  fn barre_completee_meme_si_le_favori_existe_ailleurs() {
    let html = r#"<DL><p><DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Barre</H3><DL><p><DT><A HREF="https://a.fr/">A</A></DL><p></DL><p>"#;
    let mut b = Bookmarks { next_id: 1, bar: vec![], other: vec![] };
    let mut h = History::default();
    b.other.push(Bookmark { id: 1, title: "A".into(), url: Some("https://a.fr/".into()), children: vec![] });
    assert_eq!(merge(parse_html(html), &mut b, &mut h).0, 1);
    assert_eq!(b.bar.len(), 1);
    assert_eq!(merge(parse_html(html), &mut b, &mut h).0, 0);
    assert_eq!(b.bar.len(), 1);
  }

  #[test]
  fn entites_html() {
    assert_eq!(decode("&#233;t&eacute; &amp;lt; A & B &#x41;"), "été &lt; A & B A");
    assert!(!parse_html("<html>rien</html>").errors.is_empty());
  }

  #[test]
  fn fichier_html_de_favoris() {
    let d = parse_html(r#"<!DOCTYPE NETSCAPE-Bookmark-file-1><H1>Bookmarks</H1><DL><p>
      <DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Barre</H3><DL><p><DT><A HREF="https://a.fr/?x=1&amp;y=2">A &amp; B</A></DL><p>
      <DT><H3>Dossier</H3><DL><p><DT><A HREF="https://b.fr/">B</A><DT><A HREF="javascript:alert(1)">js</A></DL><p>
    </DL><p>"#);
    let mut b = Bookmarks { next_id: 1, bar: vec![], other: vec![] };
    assert_eq!(merge(d, &mut b, &mut History::default()).0, 2);
    assert_eq!(b.bar[0].title, "A & B");
    assert_eq!(b.bar[0].url.as_deref(), Some("https://a.fr/?x=1&y=2"));
    assert_eq!(b.other[0].children[0].title, "Dossier");
  }

  #[test]
  fn favoris_et_historique_firefox() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
      "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_date INTEGER, hidden INTEGER);
       CREATE TABLE moz_bookmarks(id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, position INTEGER, title TEXT, guid TEXT);
       INSERT INTO moz_places VALUES(1,'https://m.fr/','M',3,2000000,0);
       INSERT INTO moz_bookmarks VALUES(2,2,NULL,0,0,'bar','toolbar_____');
       INSERT INTO moz_bookmarks VALUES(3,1,1,2,0,'M','x');",
    )
    .unwrap();
    assert_eq!(firefox_bookmarks(&c).unwrap().0.len(), 1);
    let h = history_rows(&c, "SELECT url, title, visit_count, last_visit_date FROM moz_places", unix_us_ms).unwrap();
    assert_eq!((h[0].ts, h[0].visits), (2000, 3));
  }
}
