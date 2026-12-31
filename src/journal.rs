//! Journal de diagnostic du mode développeur : en mémoire uniquement (jamais écrit sur disque),
//! limité aux dernières lignes. Aucun mot de passe, clé, jeton ni contenu de page ne doit y entrer ;
//! les URL sont en plus nettoyées de tout ce qui peut porter un secret.

use std::collections::VecDeque;
use std::sync::Mutex;

const MAX_LINES: usize = 1000;
const MAX_LINE_CHARS: usize = 500;

static LINES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

pub fn log(kind: &str, message: &str) {
  let secs = crate::store::now_ms() / 1000;
  let line = format!("{:02}:{:02}:{:02} UTC [{}] {}", secs / 3600 % 24, secs / 60 % 60, secs % 60, kind, clean(message));
  if let Ok(mut l) = LINES.lock() {
    push(&mut l, line);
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
  fn anneau_borne() {
    let mut l = VecDeque::new();
    for i in 0..MAX_LINES + 5 {
      push(&mut l, i.to_string());
    }
    assert_eq!(l.len(), MAX_LINES);
    assert_eq!(l.front().unwrap(), "5");
  }
}
