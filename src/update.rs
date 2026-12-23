//! Mises à jour intégrées : manifeste signé (Ed25519), téléchargement vérifié
//! (taille + SHA-256 + signature), remplacement de l'exécutable et redémarrage.

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// Serveur de mises à jour (surchargeable par `RUSTNAV_UPDATE_URL` pour les tests).
pub const BASE_URL: &str = "https://github.com/Tanox9090v2/RustNav/releases/latest/download";
/// Page de téléchargement manuel (macOS, dossier non inscriptible).
pub const DOWNLOAD_PAGE: &str = "https://github.com/Tanox9090v2/RustNav/releases/latest";
/// Clé publique Ed25519 (32 octets bruts, base64) qui signe les binaires publiés.
const PUBLIC_KEY_B64: &str = "v22anVOU2SfXkbM4ELKysxGWo9Lso9xbnYOAVPtRcSY=";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PERIOD: Duration = Duration::from_secs(6 * 3600);
const FIRST_DELAY: Duration = Duration::from_secs(10);

pub const PLATFORM: &str = if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
  "windows-x64"
} else if cfg!(all(target_os = "windows", target_arch = "x86")) {
  "windows-x86"
} else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
  "windows-arm64"
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
  "linux-x64"
} else if cfg!(all(target_os = "linux", target_arch = "x86")) {
  "linux-x86"
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
  "linux-arm64"
} else if cfg!(all(target_os = "linux", target_arch = "arm")) {
  "linux-armv7"
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
  "macos-arm64"
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
  "macos-x64"
} else {
  "unsupported"
};

#[derive(Deserialize)]
struct Manifest {
  version: String,
  #[serde(default)]
  date: String,
  #[serde(default)]
  notes: String,
  #[serde(default)]
  assets: HashMap<String, Asset>,
}

#[derive(Deserialize)]
struct Asset {
  url: String,
  sha256: String,
  size: u64,
  sig: String,
}

/// État exposé à l'interface (page À propos, chrome).
#[derive(Serialize, Clone)]
pub struct Status {
  /// idle | checking | uptodate | downloading | ready | available | error
  pub state: &'static str,
  pub current: &'static str,
  pub version: String,
  pub date: String,
  pub notes: String,
  pub progress: f64,
  pub error: String,
  /// Installation manuelle requise (macOS ou dossier non inscriptible).
  pub manual: bool,
  pub download_page: &'static str,
}

impl Default for Status {
  fn default() -> Self {
    Self {
      state: "idle",
      current: CURRENT,
      version: String::new(),
      date: String::new(),
      notes: String::new(),
      progress: 0.0,
      error: String::new(),
      manual: false,
      download_page: DOWNLOAD_PAGE,
    }
  }
}

// ---------------------------------------------------------------- Versions & signature

pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
  let core = s.trim().trim_start_matches('v').split(['-', '+']).next()?;
  let mut it = core.split('.').map(|p| p.parse::<u64>());
  let v = (it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?);
  it.next().is_none().then_some(v)
}

pub fn is_newer(remote: &str, current: &str) -> bool {
  matches!((parse_version(remote), parse_version(current)), (Some(r), Some(c)) if r > c)
}

pub fn signed_message(platform: &str, version: &str, sha256: &str) -> String {
  format!("rustnav|{}|{}|{}", platform, version, sha256)
}

pub fn verify_signature(pubkey_b64: &str, platform: &str, version: &str, sha256: &str, sig_b64: &str) -> Result<(), String> {
  let pk: [u8; 32] = B64
    .decode(pubkey_b64.trim())
    .ok()
    .and_then(|b| b.try_into().ok())
    .ok_or("clé publique invalide")?;
  let key = VerifyingKey::from_bytes(&pk).map_err(|_| "clé publique invalide")?;
  let sig = B64.decode(sig_b64.trim()).map_err(|_| "signature mal encodée")?;
  let sig = Signature::from_slice(&sig).map_err(|_| "signature mal formée")?;
  key
    .verify_strict(signed_message(platform, version, sha256).as_bytes(), &sig)
    .map_err(|_| "signature invalide".to_string())
}

fn public_key() -> String {
  // Surcharge réservée aux builds de développement (tests de bout en bout).
  #[cfg(debug_assertions)]
  if let Ok(k) = std::env::var("RUSTNAV_UPDATE_PUBKEY") {
    return k;
  }
  PUBLIC_KEY_B64.into()
}

fn base_url() -> String {
  std::env::var("RUSTNAV_UPDATE_URL").ok().filter(|u| !u.trim().is_empty()).unwrap_or_else(|| BASE_URL.into()).trim_end_matches('/').to_string()
}

// ---------------------------------------------------------------- Chemins

static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Chemin de l'exécutable lancé (mémorisé avant tout renommage).
fn exe() -> Option<&'static PathBuf> {
  EXE.get_or_init(|| std::env::current_exe().ok().and_then(|p| p.canonicalize().ok().or(Some(p)))).as_ref()
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
  let mut s = p.as_os_str().to_owned();
  s.push(suffix);
  PathBuf::from(s)
}

/// Supprime un éventuel `*.old` laissé par une mise à jour précédente
/// (quelques essais : l'ancien processus peut encore se terminer).
fn cleanup_old() {
  let Some(exe) = exe() else { return };
  let old = with_suffix(exe, ".old");
  for _ in 0..10 {
    if !old.exists() || fs::remove_file(&old).is_ok() {
      return;
    }
    std::thread::sleep(Duration::from_secs(1));
  }
}

// ---------------------------------------------------------------- Vérification / installation

fn agent() -> ureq::Agent {
  ureq::AgentBuilder::new()
    .timeout_connect(Duration::from_secs(10))
    .timeout_read(Duration::from_secs(30))
    .user_agent(&format!("RustNav/{} ({})", CURRENT, PLATFORM))
    .build()
}

fn fetch_manifest(agent: &ureq::Agent) -> Result<Manifest, String> {
  let resp = agent.get(&format!("{}/latest.json", base_url())).call().map_err(|e| format!("serveur de mises à jour injoignable ({})", e))?;
  let mut body = String::new();
  resp.into_reader().take(1 << 20).read_to_string(&mut body).map_err(|e| format!("lecture du manifeste : {}", e))?;
  serde_json::from_str(&body).map_err(|e| format!("manifeste invalide : {}", e))
}

/// Télécharge `asset` dans `dest` en vérifiant taille et SHA-256 au fil de l'eau.
fn download(agent: &ureq::Agent, asset: &Asset, dest: &mut fs::File, progress: &dyn Fn(f64)) -> Result<(), String> {
  let resp = agent.get(&asset.url).call().map_err(|e| format!("téléchargement impossible ({})", e))?;
  let mut r = resp.into_reader();
  let mut h = Sha256::new();
  let mut buf = vec![0u8; 64 * 1024];
  let mut total = 0u64;
  let mut last = 0u64;
  loop {
    let n = r.read(&mut buf).map_err(|e| format!("téléchargement interrompu ({})", e))?;
    if n == 0 {
      break;
    }
    total += n as u64;
    if total > asset.size {
      return Err("fichier plus gros qu'annoncé".into());
    }
    h.update(&buf[..n]);
    dest.write_all(&buf[..n]).map_err(|e| format!("écriture impossible : {}", e))?;
    if total - last > 256 * 1024 {
      last = total;
      progress(total as f64 / asset.size.max(1) as f64);
    }
  }
  dest.sync_all().map_err(|e| format!("écriture impossible : {}", e))?;
  if total != asset.size {
    return Err(format!("taille incorrecte ({} octets reçus, {} attendus)", total, asset.size));
  }
  let hex: String = h.finalize().iter().map(|b| format!("{:02x}", b)).collect();
  if !hex.eq_ignore_ascii_case(asset.sha256.trim()) {
    return Err("empreinte SHA-256 incorrecte".into());
  }
  Ok(())
}

/// Remplace l'exécutable courant par `new` (déjà vérifié).
fn swap(exe: &Path, new: &Path) -> std::io::Result<()> {
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(new, fs::Permissions::from_mode(0o755))?;
  }
  let old = with_suffix(exe, ".old");
  let _ = fs::remove_file(&old);
  fs::rename(exe, &old)?;
  if let Err(e) = fs::rename(new, exe) {
    let _ = fs::rename(&old, exe);
    return Err(e);
  }
  Ok(())
}

fn not_writable(e: &std::io::Error) -> bool {
  matches!(e.kind(), std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem)
}

const INSTALLER_HINT: &str = "Le dossier de RustNav n'est pas accessible en écriture : installez la nouvelle version avec l'installateur.";

pub struct Updater {
  pub status: Arc<Mutex<Status>>,
  busy: Arc<AtomicBool>,
  pub auto: Arc<AtomicBool>,
}

impl Updater {
  pub fn new(auto: bool) -> Self {
    let _ = exe();
    Self { status: Arc::new(Mutex::new(Status::default())), busy: Arc::new(AtomicBool::new(false)), auto: Arc::new(AtomicBool::new(auto)) }
  }

  pub fn snapshot(&self) -> Status {
    self.status.lock().map(|s| s.clone()).unwrap_or_default()
  }

  /// Nettoyage du `*.old`, puis vérification après ~10 s et toutes les 6 h si activé.
  pub fn start<F: Fn(Status) + Send + 'static>(&self, notify: F) {
    let (status, busy, auto) = (self.status.clone(), self.busy.clone(), self.auto.clone());
    std::thread::spawn(move || {
      cleanup_old();
      std::thread::sleep(FIRST_DELAY);
      loop {
        if auto.load(Ordering::Relaxed) {
          run_guarded(&status, &busy, &notify);
        }
        std::thread::sleep(PERIOD);
      }
    });
  }

  /// Vérification à la demande (thread séparé). Ignorée si une vérification est en cours.
  pub fn check_now<F: Fn(Status) + Send + 'static>(&self, notify: F) {
    let (status, busy) = (self.status.clone(), self.busy.clone());
    std::thread::spawn(move || run_guarded(&status, &busy, &notify));
  }
}

fn run_guarded(status: &Mutex<Status>, busy: &AtomicBool, notify: &dyn Fn(Status)) {
  if busy.swap(true, Ordering::SeqCst) {
    return;
  }
  // Une mise à jour déjà installée attend le redémarrage : rien à refaire.
  if status.lock().map(|s| s.state == "ready").unwrap_or(false) {
    busy.store(false, Ordering::SeqCst);
    return;
  }
  let set = |f: &dyn Fn(&mut Status)| {
    if let Ok(mut s) = status.lock() {
      f(&mut s);
    }
  };
  set(&|s| {
    s.state = "checking";
    s.error.clear();
    s.progress = 0.0;
  });
  let snap = || status.lock().map(|s| s.clone()).unwrap_or_default();
  notify(snap());
  let r = check_and_install(&set);
  match r {
    Ok(()) => {}
    Err(e) => set(&|s| {
      s.state = "error";
      s.error = e.clone();
    }),
  }
  busy.store(false, Ordering::SeqCst);
  notify(snap());
}

fn check_and_install(set: &dyn Fn(&dyn Fn(&mut Status))) -> Result<(), String> {
  let agent = agent();
  let m = fetch_manifest(&agent)?;
  if parse_version(&m.version).is_none() {
    return Err(format!("version invalide dans le manifeste : {}", m.version));
  }
  set(&|s| {
    s.version = m.version.clone();
    s.date = m.date.clone();
    s.notes = m.notes.clone();
  });
  if !is_newer(&m.version, CURRENT) {
    set(&|s| s.state = "uptodate");
    return Ok(());
  }
  let asset = m.assets.get(PLATFORM).ok_or_else(|| format!("aucun binaire publié pour {}", PLATFORM))?;
  if !(asset.url.starts_with("https://") || asset.url.starts_with("http://")) {
    return Err("URL de téléchargement invalide".into());
  }
  // La signature couvre la plateforme, la version et l'empreinte : vérifiée avant tout téléchargement.
  verify_signature(&public_key(), PLATFORM, &m.version, asset.sha256.trim(), &asset.sig).map_err(|e| format!("mise à jour rejetée : {}", e))?;

  if cfg!(target_os = "macos") {
    set(&|s| {
      s.state = "available";
      s.manual = true;
    });
    return Ok(());
  }
  let exe = exe().ok_or("emplacement de l'exécutable inconnu")?;
  let tmp = with_suffix(exe, ".update.tmp");
  let mut file = match fs::OpenOptions::new().write(true).create(true).truncate(true).open(&tmp) {
    Ok(f) => f,
    Err(e) if not_writable(&e) => {
      set(&|s| {
        s.state = "available";
        s.manual = true;
        s.error = INSTALLER_HINT.into();
      });
      return Ok(());
    }
    Err(e) => return Err(format!("fichier temporaire impossible : {}", e)),
  };
  set(&|s| s.state = "downloading");
  let progress = |p: f64| set(&|s| s.progress = p.min(1.0));
  let res = download(&agent, asset, &mut file, &progress);
  drop(file);
  if let Err(e) = res {
    let _ = fs::remove_file(&tmp);
    return Err(format!("mise à jour abandonnée : {}", e));
  }
  if let Err(e) = swap(exe, &tmp) {
    let _ = fs::remove_file(&tmp);
    if not_writable(&e) {
      set(&|s| {
        s.state = "available";
        s.manual = true;
        s.error = INSTALLER_HINT.into();
      });
      return Ok(());
    }
    return Err(format!("installation impossible ({})", e));
  }
  set(&|s| {
    s.state = "ready";
    s.progress = 1.0;
  });
  Ok(())
}

/// Lance le nouvel exécutable (même chemin que l'actuel).
pub fn relaunch() -> Result<(), String> {
  let exe = exe().ok_or("emplacement de l'exécutable inconnu")?;
  std::process::Command::new(exe).spawn().map(|_| ()).map_err(|e| format!("redémarrage impossible : {}", e))
}

#[cfg(test)]
mod tests {
  use super::*;
  use ed25519_dalek::{Signer, SigningKey};

  fn keypair(seed: u8) -> (SigningKey, String) {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let pk = B64.encode(sk.verifying_key().to_bytes());
    (sk, pk)
  }

  #[test]
  fn versions() {
    assert_eq!(parse_version("0.2.0"), Some((0, 2, 0)));
    assert_eq!(parse_version("v1.10.3"), Some((1, 10, 3)));
    assert_eq!(parse_version("1.2.3-beta"), Some((1, 2, 3)));
    assert_eq!(parse_version("1.2"), None);
    assert_eq!(parse_version("1.2.3.4"), None);
    assert_eq!(parse_version("a.b.c"), None);
    assert!(is_newer("0.2.1", "0.2.0"));
    assert!(is_newer("0.10.0", "0.9.9"));
    assert!(is_newer("1.0.0", "0.99.99"));
    assert!(!is_newer("0.2.0", "0.2.0"));
    assert!(!is_newer("0.1.9", "0.2.0"));
    assert!(!is_newer("garbage", "0.2.0"));
    assert!(parse_version(CURRENT).is_some());
  }

  #[test]
  fn signature() {
    let (sk, pk) = keypair(7);
    let sha = "ab12cd34".repeat(8);
    let sig = B64.encode(sk.sign(signed_message("windows-x64", "0.3.0", &sha).as_bytes()).to_bytes());
    assert!(verify_signature(&pk, "windows-x64", "0.3.0", &sha, &sig).is_ok());
    // Toute altération du message est rejetée
    assert!(verify_signature(&pk, "linux-x64", "0.3.0", &sha, &sig).is_err());
    assert!(verify_signature(&pk, "windows-x64", "0.3.1", &sha, &sig).is_err());
    assert!(verify_signature(&pk, "windows-x64", "0.3.0", &"00".repeat(32), &sig).is_err());
    // Mauvaise clé, signature corrompue ou mal encodée
    let (_, other) = keypair(9);
    assert!(verify_signature(&other, "windows-x64", "0.3.0", &sha, &sig).is_err());
    let mut raw = B64.decode(&sig).unwrap();
    raw[0] ^= 1;
    assert!(verify_signature(&pk, "windows-x64", "0.3.0", &sha, &B64.encode(raw)).is_err());
    assert!(verify_signature(&pk, "windows-x64", "0.3.0", &sha, "%%%").is_err());
    assert!(verify_signature("AAAA", "windows-x64", "0.3.0", &sha, &sig).is_err());
  }

  #[test]
  fn embedded_key_is_valid() {
    let b = B64.decode(PUBLIC_KEY_B64).unwrap();
    let arr: [u8; 32] = b.try_into().unwrap();
    assert!(VerifyingKey::from_bytes(&arr).is_ok());
    assert_ne!(PLATFORM, "unsupported");
  }
}
