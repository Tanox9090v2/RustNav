//! Journal de diagnostic : dernières lignes en mémoire (mode développeur) et fichiers quotidiens
//! dans le dossier « logs », supprimés après 7 jours. Aucun mot de passe, clé, jeton ni contenu de
//! page ne doit y entrer ; les adresses visitées ne sont jamais écrites sur disque.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

const MAX_LINES: usize = 1000;
const MAX_LINE_CHARS: usize = 500;

const KEEP: Duration = Duration::from_secs(7 * 24 * 3600);
const MAX_FILE: u64 = 2 * 1024 * 1024;

static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
static LINES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

pub fn log(kind: &str, message: &str) {
  let secs = crate::store::now_ms() / 1000;
  let line = format!("{:02}:{:02}:{:02} UTC [{}] {}", secs / 3600 % 24, secs / 60 % 60, secs % 60, kind, clean(message));
  // L'historique de navigation reste en mémoire : il ne doit pas survivre dans un fichier.
  if kind != "navigation" {
    write(&line);
  }
  if let Ok(mut l) = LINES.lock() {
    push(&mut l, line);
  }
}

/// Active l'écriture des fichiers dans `dir` et supprime ceux de plus de 7 jours.
pub fn init(dir: &Path) {
  if std::fs::create_dir_all(dir).is_ok() {
    purge(dir, SystemTime::now());
    if let Ok(mut d) = DIR.lock() {
      *d = Some(dir.to_path_buf());
    }
  }
}

fn purge(dir: &Path, now: SystemTime) {
  let Ok(entries) = std::fs::read_dir(dir) else { return };
  for e in entries.flatten() {
    let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| now.duration_since(t).ok()).map(|a| a > KEEP).unwrap_or(false);
    if old && e.path().extension().is_some_and(|x| x == "log") {
      let _ = std::fs::remove_file(e.path());
    }
  }
}

/// Date civile (UTC) à partir du nombre de jours depuis 1970.
fn date(days: u64) -> String {
  let z = days + 719_468;
  let era = z / 146_097;
  let doe = z - era * 146_097;
  let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
  let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
  let mp = (5 * doy + 2) / 153;
  let d = doy - (153 * mp + 2) / 5 + 1;
  let m = if mp < 10 { mp + 3 } else { mp - 9 };
  format!("{:04}-{:02}-{:02}", yoe + era * 400 + u64::from(m <= 2), m, d)
}

fn write(line: &str) {
  let Ok(dir) = DIR.lock() else { return };
  let Some(dir) = dir.as_ref() else { return };
  let path = dir.join(format!("rustnav-{}.log", date(crate::store::now_ms() / 86_400_000)));
  if std::fs::metadata(&path).map(|m| m.len() > MAX_FILE).unwrap_or(false) {
    return;
  }
  if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
    let _ = writeln!(f, "{line}");
  }
}

fn push(lines: &mut VecDeque<String>, line: String) {
  while lines.len() >= MAX_LINES {
    lines.pop_front();
  }
  lines.push_back(line);
}

pub fn lines() -> Vec<String> {
  LINES.lock().map(|l| l.iter().cloned().collect()).unwrap_or_default()
}

pub fn clear() {
  if let Ok(mut l) = LINES.lock() {
    l.clear();
  }
}

/// Retire `utilisateur:motdepasse@` d'une URL.
pub fn strip_credentials(url: &str) -> String {
  let Some(start) = url.find("://").map(|i| i + 3) else { return url.to_string() };
  let end = url[start..].find(['/', '?', '#']).map(|i| start + i).unwrap_or(url.len());
  match url[start..end].rfind('@') {
    Some(at) => format!("{}{}", &url[..start], &url[start + at + 1..]),
    None => url.to_string(),
  }
}

/// URL sans identifiants, paramètres ni fragment ; le contenu des `data:` / `javascript:` est omis.
pub fn clean_url(url: &str) -> String {
  let lower = url.to_ascii_lowercase();
  for scheme in ["data:", "javascript:", "blob:", "view-source:", "mailto:"] {
    if lower.starts_with(scheme) {
      return format!("{scheme}…");
    }
  }
  let url = strip_credentials(url);
  url.split(['?', '#']).next().unwrap_or("").to_string()
}

/// Nettoie un message libre (erreurs…) : URL, chemin du dossier personnel, sauts de ligne, longueur.
fn clean(message: &str) -> String {
  let home = dirs::home_dir().map(|h| h.to_string_lossy().to_string()).unwrap_or_default();
  clean_with_home(message, &home)
}

fn clean_with_home(message: &str, home: &str) -> String {
  let mut msg = message.to_string();
  if !home.is_empty() {
    msg = msg.replace(home, "~").replace(&home.replace('\\', "/"), "~");
  }
  let words: Vec<String> = msg
    .split_whitespace()
    .map(|w| {
      // La ponctuation qui précède l'URL est conservée : « (https://… ».
      let scheme_char = |c: char| c.is_ascii_alphanumeric() || "+-.".contains(c);
      let at = w.find("://").map(|i| i - w[..i].chars().rev().take_while(|c| scheme_char(*c)).count()).or_else(|| {
        ["data:", "javascript:", "blob:", "mailto:"]
          .iter()
          .filter_map(|s| w.find(s))
          .filter(|&i| !w[..i].ends_with(scheme_char))
          .min()
      });
      match at {
        Some(i) => format!("{}{}", &w[..i], clean_url(&w[i..])),
        None => w.to_string(),
      }
    })
    .collect();
  words.join(" ").chars().take(MAX_LINE_CHARS).collect()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn url_sans_secrets() {
    assert_eq!(clean_url("https://bob:pw@ex.com/a/b?token=abc#frag"), "https://ex.com/a/b");
    assert_eq!(clean_url("https://a@b:pw@ex.com"), "https://ex.com");
    assert_eq!(clean_url("https://ex.com/@nom?x=1"), "https://ex.com/@nom");
    assert_eq!(clean_url("https://ex.com#access_token=zzz"), "https://ex.com");
    assert_eq!(clean_url("data:text/html,secret"), "data:…");
    assert_eq!(clean_url("rnav://settings"), "rnav://settings");
  }

  #[test]
  fn message_nettoye() {
    let m = clean_with_home("échec (https://u:p@ex.com/x?key=sk-123): dans C:\\Users\\Moi\\a\nfin", "C:\\Users\\Moi");
    assert_eq!(m, "échec (https://ex.com/x dans ~\\a fin");
    assert!(!m.contains("sk-123") && !m.contains("u:p") && !m.contains("Moi"));
    assert_eq!(clean_with_home(&"a".repeat(2000), "").len(), MAX_LINE_CHARS);
  }

  #[test]
  fn fichiers_dates_et_purges() {
    assert_eq!(date(0), "1970-01-01");
    assert_eq!(date(20_818), "2026-12-31");
    let d = std::env::temp_dir().join(format!("rn-logs-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("a.log"), "x").unwrap();
    purge(&d, SystemTime::now());
    assert!(d.join("a.log").exists());
    purge(&d, SystemTime::now() + KEEP + Duration::from_secs(60));
    assert!(!d.join("a.log").exists());
    let _ = std::fs::remove_dir_all(&d);
  }

  #[test]
  fn anneau_borne() {
    let mut l = VecDeque::new();
    for i in 0..MAX_LINES + 5 {
      push(&mut l, i.to_string());
    }
    assert_eq!(l.len(), MAX_LINES);
    assert_eq!(l.front().unwrap(), "5");
  }
}
