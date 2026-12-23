//! Chiffrement des secrets (mots de passe, clés API).
//! Windows : DPAPI (lié au compte utilisateur). Autres OS : XOR avec une clé locale
//! (fichier `key.bin`, droits 600) — à remplacer par le trousseau système si besoin.
use base64::{engine::general_purpose::STANDARD as B64, Engine};

pub const VAULT_MAGIC: &[u8] = b"RNV1";

/// Clé AES-256 du coffre local, elle-même protégée par le compte Windows (DPAPI).
fn vault_key() -> Option<[u8; 32]> {
  static KEY: std::sync::OnceLock<Option<[u8; 32]>> = std::sync::OnceLock::new();
  *KEY.get_or_init(|| {
    let path = crate::store::data_dir().join("vault.key");
    if let Ok(enc) = std::fs::read(&path) {
      // Clé existante illisible : ne jamais la remplacer.
      return unprotect(&enc)?.try_into().ok();
    }
    let mut key = [0u8; 32];
    getrandom::getrandom(&mut key).ok()?;
    let wrapped = protect(&key);
    if wrapped.is_empty() {
      return None;
    }
    std::fs::write(&path, wrapped).ok()?;
    Some(key)
  })
}

pub fn seal(plain: &[u8]) -> Option<Vec<u8>> {
  use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
  let mut nonce = [0u8; 12];
  getrandom::getrandom(&mut nonce).ok()?;
  let body = Aes256Gcm::new(&vault_key()?.into()).encrypt(Nonce::from_slice(&nonce), plain).ok()?;
  Some([VAULT_MAGIC, &nonce, &body].concat())
}

pub fn open(data: &[u8]) -> Option<Vec<u8>> {
  use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
  let rest = data.strip_prefix(VAULT_MAGIC)?;
  if rest.len() < 12 {
    return None;
  }
  let (nonce, body) = rest.split_at(12);
  Aes256Gcm::new(&vault_key()?.into()).decrypt(Nonce::from_slice(nonce), body).ok()
}

pub fn protect_b64(plain: &str) -> String {
  if plain.is_empty() {
    return String::new();
  }
  B64.encode(protect(plain.as_bytes()))
}

pub fn unprotect_b64(enc: &str) -> Option<String> {
  if enc.is_empty() {
    return Some(String::new());
  }
  let raw = B64.decode(enc).ok()?;
  String::from_utf8(unprotect(&raw)?).ok()
}

#[cfg(windows)]
fn protect(data: &[u8]) -> Vec<u8> {
  use windows::Win32::Foundation::{LocalFree, HLOCAL};
  use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};
  unsafe {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    if CryptProtectData(&input, None, None, None, None, 0, &mut out).is_ok() {
      let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
      let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
      v
    } else {
      Vec::new()
    }
  }
}

#[cfg(windows)]
fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
  use windows::Win32::Foundation::{LocalFree, HLOCAL};
  use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};
  unsafe {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    CryptUnprotectData(&input, None, None, None, None, 0, &mut out).ok()?;
    let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
    let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
    Some(v)
  }
}

#[cfg(not(windows))]
fn local_key() -> Vec<u8> {
  use sha2::{Digest, Sha256};
  let p = crate::store::data_dir().join("key.bin");
  if let Ok(k) = std::fs::read(&p) {
    if k.len() == 32 {
      return k;
    }
  }
  let seed = format!("{:?}{}{:?}", std::time::SystemTime::now(), std::process::id(), p);
  let k = Sha256::digest(seed.as_bytes()).to_vec();
  let _ = std::fs::write(&p, &k);
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
  }
  k
}

#[cfg(not(windows))]
fn keystream(len: usize) -> Vec<u8> {
  use sha2::{Digest, Sha256};
  let key = local_key();
  let mut out = Vec::with_capacity(len + 32);
  let mut ctr: u64 = 0;
  while out.len() < len {
    let mut h = Sha256::new();
    h.update(&key);
    h.update(ctr.to_le_bytes());
    out.extend_from_slice(&h.finalize());
    ctr += 1;
  }
  out.truncate(len);
  out
}

#[cfg(not(windows))]
fn protect(data: &[u8]) -> Vec<u8> {
  data.iter().zip(keystream(data.len())).map(|(a, b)| a ^ b).collect()
}

#[cfg(not(windows))]
fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
  Some(protect(data))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn coffre_aller_retour_et_alteration() {
    std::env::set_var("RUSTNAV_DATA_DIR", std::env::temp_dir().join("rustnav-test-coffre"));
    let mut c = seal(b"secret").unwrap();
    assert!(!c.windows(6).any(|w| w == b"secret"));
    assert_eq!(open(&c).as_deref(), Some(&b"secret"[..]));
    *c.last_mut().unwrap() ^= 1;
    assert!(open(&c).is_none());
  }
}
