//! Traduction via Google Translate (logique pure : URL et noms de langues).

/// Longueur maximale (en caractères) d'une sélection envoyée : au-delà, l'URL est refusée par Google.
const MAX_SELECTION: usize = 5000;
/// Longueur maximale de l'URL générée (les caractères non ASCII prennent jusqu'à 12 octets chacun).
const MAX_URL: usize = 15_000;

/// Code de langue valide (`fr`, `zh-CN`…), sinon `fr`.
pub fn lang(code: &str) -> String {
  if is_lang(code.trim()) {
    code.trim().to_string()
  } else {
    "fr".into()
  }
}

fn is_lang(c: &str) -> bool {
  let mut parts = c.split('-');
  let base = parts.next().unwrap_or("");
  let base_ok = (2..=3).contains(&base.len()) && base.bytes().all(|b| b.is_ascii_alphabetic());
  let region_ok = parts.next().map(|r| (2..=4).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or(true);
  base_ok && region_ok && parts.next().is_none()
}

/// Nom français de la langue (« Traduire la page en … »), à défaut son code.
pub fn lang_name(code: &str) -> String {
  let name = match code.to_ascii_lowercase().as_str() {
    "fr" => "français",
    "en" => "anglais",
    "es" => "espagnol",
    "de" => "allemand",
    "it" => "italien",
    "pt" | "pt-br" | "pt-pt" => "portugais",
    "nl" => "néerlandais",
    "pl" => "polonais",
    "ru" => "russe",
    "uk" => "ukrainien",
    "tr" => "turc",
    "ar" => "arabe",
    "he" | "iw" => "hébreu",
    "hi" => "hindi",
    "ja" => "japonais",
    "ko" => "coréen",
    "zh" | "zh-cn" => "chinois simplifié",
    "zh-tw" => "chinois traditionnel",
    "sv" => "suédois",
    "da" => "danois",
    "no" => "norvégien",
    "fi" => "finnois",
    "el" => "grec",
    "cs" => "tchèque",
    "ro" => "roumain",
    "hu" => "hongrois",
    "vi" => "vietnamien",
    "th" => "thaï",
    "id" => "indonésien",
    _ => return code.to_string(),
  };
  name.to_string()
}

/// Seules les pages web peuvent être envoyées à Google (jamais les pages internes ni les fichiers).
pub fn is_web(url: &str) -> bool {
  let lower = url.to_ascii_lowercase();
  let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"));
  let Some(rest) = rest else { return false };
  let host = rest.split(['/', '?', '#']).next().unwrap_or("");
  let host = host.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("");
  !host.is_empty() && host != "rnav.localhost"
}

/// Traduction d'une page entière.
pub fn page_url(url: &str, to: &str) -> Option<String> {
  if !is_web(url) {
    return None;
  }
  // Les identifiants `user:motdepasse@` ne sortent jamais du navigateur.
  let url = crate::journal::strip_credentials(url);
  Some(format!("https://translate.google.com/translate?sl=auto&tl={}&u={}", lang(to), urlencoding::encode(&url)))
}

/// Traduction d'un texte sélectionné (tronqué pour que l'URL reste acceptée).
pub fn selection_url(text: &str, to: &str) -> Option<String> {
  let text = text.trim();
  if text.is_empty() {
    return None;
  }
  let prefix = format!("https://translate.google.com/?sl=auto&tl={}&op=translate&text=", lang(to));
  let mut out = prefix.clone();
  let mut buf = [0u8; 4];
  for c in text.chars().take(MAX_SELECTION) {
    let enc = urlencoding::encode(c.encode_utf8(&mut buf)).into_owned();
    if out.len() + enc.len() > MAX_URL {
      break;
    }
    out += &enc;
  }
  Some(out)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn langue_validee() {
    assert_eq!(lang("en"), "en");
    assert_eq!(lang(" zh-CN "), "zh-CN");
    for bad in ["", "auto", "fr&x=1", "f", "fr-", "a-b-c"] {
      assert_eq!(lang(bad), "fr", "{bad}");
    }
    assert_eq!(lang_name("en"), "anglais");
    assert_eq!(lang_name("xx"), "xx");
  }

  #[test]
  fn page_web_seulement() {
    assert_eq!(
      page_url("https://ex.com/a?b=1&c=2", "en").unwrap(),
      "https://translate.google.com/translate?sl=auto&tl=en&u=https%3A%2F%2Fex.com%2Fa%3Fb%3D1%26c%3D2"
    );
    for u in ["rnav://settings", "http://rnav.localhost/settings", "file:///C:/a.txt", "about:blank", "data:text/html,x", "chrome-extension://abc/x.html", "https://"] {
      assert!(page_url(u, "fr").is_none(), "{u}");
    }
    assert!(!page_url("https://user:secret@ex.com/", "fr").unwrap().contains("secret"));
  }

  #[test]
  fn selection() {
    assert_eq!(selection_url("  a & b ", "fr").unwrap(), "https://translate.google.com/?sl=auto&tl=fr&op=translate&text=a%20%26%20b");
    assert!(selection_url("   ", "fr").is_none());
    let long = selection_url(&"é".repeat(20_000), "fr").unwrap();
    assert!(long.len() <= MAX_URL && long.ends_with("%C3%A9"));
  }
}
