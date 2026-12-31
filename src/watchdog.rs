//! Signale dans le journal une interface figée (la boucle principale ne répond plus).
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static BEAT: AtomicU64 = AtomicU64::new(0);

/// Appelé à chaque tour de la boucle d'événements (au moins toutes les 5 s).
pub fn beat() {
  BEAT.store(crate::store::now_ms(), Ordering::Relaxed);
}

pub fn start() {
  beat();
  std::thread::spawn(|| {
    let mut reported = false;
    loop {
      std::thread::sleep(Duration::from_secs(5));
      let silent = crate::store::now_ms().saturating_sub(BEAT.load(Ordering::Relaxed)) / 1000;
      if silent >= 20 && !reported {
        crate::journal::log("blocage", &format!("interface sans réponse depuis {silent} s"));
      } else if silent < 20 && reported {
        crate::journal::log("blocage", "l'interface répond de nouveau");
      }
      reported = silent >= 20;
    }
  });
}
