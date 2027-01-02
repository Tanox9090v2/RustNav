//! Téléchargement / décompression d'extensions du Chrome Web Store (format CRX3).
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

pub fn extensions_dir() -> PathBuf {
  let d = crate::store::data_dir().join("extensions");
  let _ = std::fs::create_dir_all(&d);
  d
}

/// Dossier d'une extension du profil : `extensions/<id>` (Web Store) ou, pour une extension
/// non empaquetée (identifiant calculé par WebView2), le dossier `local-*` portant le même nom.
/// `None` : extension inconnue de RustNav (ex. composants internes de WebView2).
pub fn ext_dir(id: &str, name: &str) -> Option<PathBuf> {
  let base = extensions_dir();
  let d = base.join(id);
  if is_valid_id(id) && d.join("manifest.json").exists() {
    return Some(d);
  }
  let locals: Vec<PathBuf> = std::fs::read_dir(&base)
    .ok()?
    .flatten()
    .map(|e| e.path())
    .filter(|p| p.extension().is_none() && p.file_name().map(|n| n.to_string_lossy().starts_with("local-")).unwrap_or(false))
    .collect();
  let saved = |p: &PathBuf| std::fs::read_to_string(p.join(ID_FILE)).ok();
  locals
    .iter()
    .find(|p| saved(p).as_deref() == Some(id))
    // Installées avant la mémorisation de l'identifiant : rapprochement par le nom.
    .or_else(|| locals.iter().find(|p| saved(p).is_none() && manifest_info(p).map(|i| i.1 == name).unwrap_or(false)))
    .cloned()
}

/// Fichiers ajoutés à la copie d'une extension non empaquetée.
pub const SOURCE_FILE: &str = "rustnav_source.txt";
pub const ID_FILE: &str = "rustnav_id.txt";

/// Dossier d'origine d'une extension non empaquetée.
pub fn source_of(dir: &Path) -> Option<PathBuf> {
  std::fs::read_to_string(dir.join(SOURCE_FILE)).ok().map(PathBuf::from)
}

pub fn copy_unpacked(from: &Path, to: &Path) -> std::io::Result<()> {
  let _ = std::fs::remove_dir_all(to);
  copy_dir(from, to)?;
  std::fs::write(to.join(SOURCE_FILE), from.to_string_lossy().as_bytes())
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
  std::fs::create_dir_all(to)?;
  for e in std::fs::read_dir(from)? {
    let e = e?;
    let (p, d) = (e.path(), to.join(e.file_name()));
    if e.file_type()?.is_dir() {
      // L'historique git n'appartient pas à l'extension.
      if e.file_name() != ".git" {
        copy_dir(&p, &d)?;
      }
    } else {
      std::fs::copy(&p, &d)?;
    }
  }
  Ok(())
}

pub fn is_valid_id(id: &str) -> bool {
  id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// Extrait l'identifiant d'une URL du Chrome Web Store.
pub fn id_from_store_url(url: &str) -> Option<String> {
  if !(url.starts_with("https://chromewebstore.google.com/detail/")
    || url.starts_with("https://chrome.google.com/webstore/detail/"))
  {
    return None;
  }
  url
    .split(['/', '?', '#'])
    .find(|s| is_valid_id(s))
    .map(String::from)
}

fn id_from_pubkey(key: &[u8]) -> String {
  let h = Sha256::digest(key);
  h[..16].iter().flat_map(|b| [b >> 4, b & 0xf]).map(|n| (b'a' + n) as char).collect()
}

// --- Mini parseur protobuf (CrxFileHeader) -------------------------------------
fn varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
  let mut v = 0u64;
  for shift in (0..64).step_by(7) {
    let b = *buf.get(*pos)?;
    *pos += 1;
    v |= ((b & 0x7f) as u64) << shift;
    if b & 0x80 == 0 {
      return Some(v);
    }
  }
  None
}

fn fields(buf: &[u8]) -> Vec<(u64, &[u8])> {
  let mut out = vec![];
  let mut pos = 0;
  while pos < buf.len() {
    let Some(tag) = varint(buf, &mut pos) else { break };
    match tag & 7 {
      0 => {
        if varint(buf, &mut pos).is_none() {
          break;
        }
      }
      2 => {
        let Some(len) = varint(buf, &mut pos) else { break };
        let end = pos + len as usize;
        if end > buf.len() {
          break;
        }
        out.push((tag >> 3, &buf[pos..end]));
        pos = end;
      }
      5 => pos += 4,
      1 => pos += 8,
      _ => break,
    }
  }
  out
}

/// Renvoie (archive zip, clé publique de l'extension si trouvée).
pub fn parse_crx(data: &[u8]) -> Result<(&[u8], Option<Vec<u8>>), String> {
  if data.len() < 16 || &data[..4] != b"Cr24" {
    // Peut-être déjà un zip
    if data.starts_with(b"PK") {
      return Ok((data, None));
    }
    return Err("Fichier CRX invalide".into());
  }
  let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
  match version {
    3 => {
      let hlen = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
      let header = data.get(12..12 + hlen).ok_or("En-tête CRX tronqué")?;
      let zip = &data[12 + hlen..];
      let hf = fields(header);
      let crx_id = hf
        .iter()
        .find(|(n, _)| *n == 10000)
        .and_then(|(_, sd)| fields(sd).into_iter().find(|(n, _)| *n == 1).map(|(_, v)| v.to_vec()));
      let mut key = None;
      for (n, proof) in &hf {
        if *n == 2 || *n == 3 {
          if let Some((_, pk)) = fields(proof).into_iter().find(|(n, _)| *n == 1) {
            let h = Sha256::digest(pk);
            if crx_id.as_deref().map(|id| h[..16] == *id).unwrap_or(*n == 2) {
              key = Some(pk.to_vec());
              break;
            }
          }
        }
      }
      Ok((zip, key))
    }
    2 => {
      let klen = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
      let slen = u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
      let key = data.get(16..16 + klen).map(|k| k.to_vec());
      let zip = data.get(16usize.saturating_add(klen).saturating_add(slen)..).ok_or("CRX tronqué")?;
      Ok((zip, key))
    }
    _ => Err(format!("Version CRX {} non supportée", version)),
  }
}

fn unzip_to(zip: &[u8], dest: &Path) -> Result<(), String> {
  let mut ar = zip::ZipArchive::new(Cursor::new(zip)).map_err(|e| e.to_string())?;
  for i in 0..ar.len() {
    let mut f = ar.by_index(i).map_err(|e| e.to_string())?;
    let Some(rel) = f.enclosed_name() else { continue }; // protège contre « zip slip »
    let out = dest.join(rel);
    if f.is_dir() {
      std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
      continue;
    }
    if let Some(p) = out.parent() {
      std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    std::fs::write(&out, buf).map_err(|e| e.to_string())?;
  }
  Ok(())
}

/// Télécharge l'extension `id` depuis Google et la décompresse.
/// Renvoie (dossier, nom).
pub fn download_and_unpack(id: &str) -> Result<(PathBuf, String), String> {
  if !is_valid_id(id) {
    return Err("Identifiant d'extension invalide".into());
  }
  // `RUSTNAV_CRX_URL` : serveur de téléchargement alternatif (tests, ex. simulation hors ligne).
  let base = std::env::var("RUSTNAV_CRX_URL")
    .ok()
    .filter(|u| !u.trim().is_empty())
    .unwrap_or_else(|| "https://clients2.google.com/service/update2/crx".into());
  let url = format!(
    "{}?response=redirect&prodversion=157.0.0.0&acceptformat=crx2,crx3&x=id%3D{}%26installsource%3Dondemand%26uc",
    base, id
  );
  let resp = ureq::get(&url)
    .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/157.0.0.0 Safari/537.36")
    .call()
    .map_err(|e| match e {
      ureq::Error::Status(404 | 410, _) => "extension introuvable sur le Chrome Web Store (ID inconnu ou extension retirée)".to_string(),
      ureq::Error::Status(code, _) => format!("le Chrome Web Store a refusé le téléchargement (HTTP {})", code),
      ureq::Error::Transport(_) => "connexion au Chrome Web Store impossible (vérifiez la connexion Internet)".to_string(),
    })?;
  if resp.status() == 204 {
    return Err("extension introuvable ou incompatible (aucun fichier fourni par le Chrome Web Store)".into());
  }
  let mut data = Vec::new();
  resp
    .into_reader()
    .take(200 * 1024 * 1024)
    .read_to_end(&mut data)
    .map_err(|e| format!("téléchargement interrompu : {}", e))?;
  if data.is_empty() {
    return Err("extension introuvable ou incompatible (fichier vide)".into());
  }
  install_crx_bytes(&data, Some(id))
}

pub fn install_crx_bytes(data: &[u8], expected_id: Option<&str>) -> Result<(PathBuf, String), String> {
  let (zip, key) = parse_crx(data)?;
  let id = match (&key, expected_id) {
    (Some(k), _) => id_from_pubkey(k),
    (None, Some(e)) => e.to_string(),
    (None, None) => format!("local{}", crate::store::now_ms()),
  };
  if let Some(e) = expected_id {
    if key.is_some() && id != e {
      return Err("Signature de l'extension inattendue (id différent)".into());
    }
  }
  let dest = extensions_dir().join(&id);
  let _ = std::fs::remove_dir_all(&dest);
  std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
  let r = unpack_into(zip, key, &dest);
  if r.is_err() {
    // Pas de dossier à moitié décompressé (il bloquerait une nouvelle tentative depuis le Store).
    let _ = std::fs::remove_dir_all(&dest);
  }
  r.map(|name| (dest, name))
}

fn unpack_into(zip: &[u8], key: Option<Vec<u8>>, dest: &Path) -> Result<String, String> {
  unzip_to(zip, dest)?;
  // Injecte la clé publique pour conserver l'identifiant du Web Store.
  let mpath = dest.join("manifest.json");
  let mut manifest: serde_json::Value =
    serde_json::from_str(&std::fs::read_to_string(&mpath).map_err(|_| "manifest.json manquant")?)
      .map_err(|e| format!("manifest.json invalide : {}", e))?;
  if let Some(k) = key {
    manifest["key"] = serde_json::json!(B64.encode(k));
  }
  if let Some(o) = manifest.as_object_mut() {
    o.remove("update_url");
  }
  std::fs::write(&mpath, serde_json::to_string_pretty(&manifest).unwrap()).map_err(|e| e.to_string())?;
  Ok(resolve_name(dest, &manifest))
}

/// Résout « __MSG_xxx__ » via _locales.
pub fn resolve_name(dir: &Path, manifest: &serde_json::Value) -> String {
  let raw = manifest["name"].as_str().unwrap_or("Extension").to_string();
  resolve_msg(dir, manifest, &raw)
}

pub fn resolve_msg(dir: &Path, manifest: &serde_json::Value, raw: &str) -> String {
  if let Some(key) = raw.strip_prefix("__MSG_").and_then(|s| s.strip_suffix("__")) {
    let def = manifest["default_locale"].as_str().unwrap_or("en");
    for loc in ["fr", def, "en"] {
      if let Ok(s) = std::fs::read_to_string(dir.join("_locales").join(loc).join("messages.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
          if let Some(obj) = v.as_object() {
            if let Some((_, m)) = obj.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
              if let Some(t) = m["message"].as_str() {
                return t.to_string();
              }
            }
          }
        }
      }
    }
  }
  raw.to_string()
}

/// Infos d'affichage : (popup, chemin d'icône) depuis le manifeste.
pub fn manifest_info(dir: &Path) -> Option<(serde_json::Value, String, Option<String>, Option<String>)> {
  let m: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).ok()?).ok()?;
  let name = resolve_name(dir, &m);
  let action = if m["action"].is_object() { &m["action"] } else { &m["browser_action"] };
  let popup = action["default_popup"].as_str().map(String::from);
  let pick = |v: &serde_json::Value| -> Option<String> {
    if let Some(s) = v.as_str() {
      return Some(s.to_string());
    }
    let o = v.as_object()?;
    let mut keys: Vec<(u32, &String)> = o.iter().filter_map(|(k, _)| k.parse().ok().map(|n| (n, k))).collect();
    keys.sort();
    keys.iter().find(|(n, _)| *n >= 32).or(keys.last()).and_then(|(_, k)| o[*k].as_str().map(String::from))
  };
  let icon = pick(&action["default_icon"]).or_else(|| pick(&m["icons"]));
  Some((m.clone(), name, popup, icon))
}
