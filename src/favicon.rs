//! Icônes des sites : découverte, téléchargement et cache disque (`favicons/`).
//! L'interface demande `/favicon/<origine encodée>` ; rien n'est demandé à un service tiers.

use crate::store::data_dir;
use base64::Engine;
use std::{fs, io::Read, path::PathBuf, time::Duration};

const MAX_ICON: u64 = 512 * 1024;
const RETRY_AFTER: Duration = Duration::from_secs(24 * 3600);

fn dir() -> PathBuf {
  data_dir().join("favicons")
}

pub fn clear() {
  let _ = fs::remove_dir_all(dir());
}

/// Origine `http(s)://hôte[:port]` valide, sinon `None`.
fn valid_origin(o: &str) -> Option<&str> {
  let host = o.strip_prefix("https://").or_else(|| o.strip_prefix("http://"))?;
  let ok = !host.is_empty() && host.len() < 200 && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:[]_".contains(c));
  ok.then_some(o)
}

fn cache_path(origin: &str) -> PathBuf {
  let name: String = origin.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
  dir().join(name)
}

/// Type MIME d'après le contenu (les serveurs annoncent souvent n'importe quoi).
fn sniff(b: &[u8]) -> Option<&'static str> {
  if b.starts_with(b"\x89PNG") {
    Some("image/png")
  } else if b.starts_with(&[0, 0, 1, 0]) {
    Some("image/x-icon")
  } else if b.starts_with(b"GIF8") {
    Some("image/gif")
  } else if b.starts_with(&[0xff, 0xd8, 0xff]) {
    Some("image/jpeg")
  } else if b.len() > 12 && &b[8..12] == b"WEBP" {
    Some("image/webp")
  } else {
    let head = String::from_utf8_lossy(&b[..b.len().min(512)]).to_ascii_lowercase();
    (head.trim_start().starts_with("<svg") || (head.trim_start().starts_with("<?xml") && head.contains("<svg"))).then_some("image/svg+xml")
  }
}

fn get(agent: &ureq::Agent, url: &str, limit: u64) -> Option<Vec<u8>> {
  let resp = agent.get(url).set("User-Agent", "Mozilla/5.0 RustNav").call().ok()?;
  let mut buf = vec![];
  resp.into_reader().take(limit).read_to_end(&mut buf).ok()?;
  Some(buf)
}

/// Adresse déclarée par `<link rel="…icon…" href="…">`.
fn link_icon(html: &str) -> Option<String> {
  let lower = html.to_ascii_lowercase();
  let mut at = 0;
  while let Some(i) = lower[at..].find("<link") {
    let start = at + i;
    let end = start + lower[start..].find('>')?;
    let tag = &html[start..end];
    at = end;
    if attr(tag, "rel").is_some_and(|r| r.to_ascii_lowercase().split_whitespace().any(|w| w == "icon" || w == "apple-touch-icon")) {
      if let Some(h) = attr(tag, "href") {
        return Some(h.replace("&amp;", "&"));
      }
    }
  }
  None
}

fn attr(tag: &str, name: &str) -> Option<String> {
  let lower = tag.to_ascii_lowercase();
  let mut at = 0;
  while let Some(i) = lower[at..].find(name) {
    let k = at + i;
    at = k + name.len();
    if !lower[..k].ends_with(|c: char| c.is_whitespace()) {
      continue;
    }
    let Some(rest) = tag[at..].trim_start().strip_prefix('=') else { continue };
    let rest = rest.trim_start();
    return Some(match rest.chars().next()? {
      q @ ('"' | '\'') => rest[1..].split(q).next()?.to_string(),
      _ => rest.split_whitespace().next()?.trim_end_matches('/').to_string(),
    });
  }
  None
}

fn resolve(origin: &str, href: &str) -> String {
  if href.starts_with("http://") || href.starts_with("https://") {
    href.to_string()
  } else if let Some(rest) = href.strip_prefix("//") {
    format!("https://{rest}")
  } else {
    format!("{origin}/{}", href.trim_start_matches("./").trim_start_matches('/'))
  }
}

fn download(origin: &str) -> Option<Vec<u8>> {
  let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(8)).build();
  let declared = get(&agent, &format!("{origin}/"), 400 * 1024).and_then(|h| link_icon(&String::from_utf8_lossy(&h)));
  if let Some(h) = declared {
    if let Some(data) = h.strip_prefix("data:").and_then(|d| d.split_once(";base64,")) {
      if let Ok(b) = base64::engine::general_purpose::STANDARD.decode(data.1) {
        if sniff(&b).is_some() {
          return Some(b);
        }
      }
    } else if let Some(b) = get(&agent, &resolve(origin, &h), MAX_ICON).filter(|b| sniff(b).is_some()) {
      return Some(b);
    }
  }
  get(&agent, &format!("{origin}/favicon.ico"), MAX_ICON).filter(|b| sniff(b).is_some())
}

/// Icône d'une origine (cache d'abord). Bloquant : à appeler hors du fil d'interface.
pub fn load(origin: &str) -> Option<(Vec<u8>, &'static str)> {
  let origin = valid_origin(origin)?;
  let path = cache_path(origin);
  if let Ok(b) = fs::read(&path) {
    if let Some(m) = sniff(&b) {
      return Some((b, m));
    }
    // Fichier vide = échec récent.
    let fresh = fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e < RETRY_AFTER);
    if fresh {
      return None;
    }
  }
  let data = download(origin).unwrap_or_default();
  let _ = fs::create_dir_all(dir());
  let _ = fs::write(&path, &data);
  let mime = sniff(&data)?;
  Some((data, mime))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn lien_icone() {
    let h = r#"<head><link rel="stylesheet" href="a.css"><link rel='shortcut icon' href='/img/f.png?v=1&amp;x=2'></head>"#;
    assert_eq!(link_icon(h).as_deref(), Some("/img/f.png?v=1&x=2"));
    assert_eq!(resolve("https://a.fr", "/img/f.png"), "https://a.fr/img/f.png");
    assert_eq!(resolve("https://a.fr", "//cdn.a.fr/i.png"), "https://cdn.a.fr/i.png");
    assert!(valid_origin("https://a.fr:8080").is_some());
    assert!(valid_origin("https://a.fr/../x").is_none());
    assert!(valid_origin("file:///c:/x").is_none());
  }
}
