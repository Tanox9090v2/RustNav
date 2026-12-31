//! Une seule instance par profil : un second lancement transmet ses adresses à la première
//! (deux instances écraseraient mutuellement favoris, session et mots de passe).
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn file(dir: &Path) -> PathBuf {
  dir.join("instance.lock")
}

/// Vrai si une instance ouverte a accepté les adresses : le nouveau processus doit alors se fermer.
pub fn forward(dir: &Path, args: &[String]) -> bool {
  let Ok(info) = std::fs::read_to_string(file(dir)) else { return false };
  let Some((port, token)) = info.split_once(' ') else { return false };
  let Ok(port) = port.parse::<u16>() else { return false };
  let Ok(mut s) = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_millis(400)) else { return false };
  let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
  let msg = format!("{}\n{}\n\n", token, args.join("\n"));
  if s.write_all(msg.as_bytes()).is_err() {
    return false;
  }
  let mut ok = [0u8; 2];
  s.read_exact(&mut ok).is_ok() && &ok == b"ok"
}

/// Écoute les lancements suivants (boucle locale, jeton aléatoire propre au profil).
pub fn listen(dir: &Path, token: String, open: impl Fn(Vec<String>) + Send + 'static) {
  let Ok(l) = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)) else { return };
  let Ok(addr) = l.local_addr() else { return };
  if std::fs::write(file(dir), format!("{} {}", addr.port(), token)).is_err() {
    return;
  }
  std::thread::spawn(move || {
    for s in l.incoming() {
      let Ok(mut s) = s else { continue };
      let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
      let Ok(r) = s.try_clone() else { continue };
      let mut lines = BufReader::new(r.take(32 * 1024)).lines().map_while(Result::ok);
      if lines.next().as_deref() != Some(token.as_str()) {
        continue;
      }
      let args: Vec<String> = lines.take_while(|l| !l.is_empty()).collect();
      let _ = s.write_all(b"ok");
      open(args);
    }
  });
}

/// À appeler en quittant : le processus suivant (redémarrage après mise à jour) doit démarrer seul.
pub fn release(dir: &Path) {
  let _ = std::fs::remove_file(file(dir));
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn transmission() {
    let d = std::env::temp_dir().join(format!("rn-instance-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    assert!(!forward(&d, &[]));
    let (tx, rx) = std::sync::mpsc::channel();
    listen(&d, "secret".into(), move |a| {
      let _ = tx.send(a);
    });
    assert!(forward(&d, &["https://exemple.fr".into()]));
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), vec!["https://exemple.fr".to_string()]);
    release(&d);
    assert!(!forward(&d, &[]));
    let _ = std::fs::remove_dir_all(&d);
  }
}
