//! Économiseur de mémoire : décide du niveau d'un onglet masqué selon le temps écoulé.
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
  Normal,
  /// Le moteur libère ses caches ; la page continue de tourner.
  Low,
  /// Page suspendue (ni minuteurs ni scripts).
  Suspended,
  /// WebView détruite ; l'onglet est rechargé au clic.
  Discard,
}

pub const MODES: [&str; 3] = ["off", "balanced", "max"];

/// `keep` : saisie en cours ou notifications autorisées (jamais suspendu). `private` : jamais détruit.
pub fn level(mode: &str, hidden: Duration, keep: bool, private: bool) -> Level {
  let (low, suspend, discard) = match mode {
    "balanced" => (30, 300, 1800),
    "max" => (0, 30, 300),
    _ => return Level::Normal,
  };
  let s = hidden.as_secs();
  let level = if s >= discard {
    Level::Discard
  } else if s >= suspend {
    Level::Suspended
  } else if s >= low {
    Level::Low
  } else {
    Level::Normal
  };
  if keep {
    level.min(Level::Low)
  } else if private {
    level.min(Level::Suspended)
  } else {
    level
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  fn at(mode: &str, s: u64) -> Level {
    level(mode, Duration::from_secs(s), false, false)
  }

  #[test]
  fn paliers() {
    assert_eq!(at("off", 99999), Level::Normal);
    assert_eq!(at("balanced", 10), Level::Normal);
    assert_eq!(at("balanced", 60), Level::Low);
    assert_eq!(at("balanced", 600), Level::Suspended);
    assert_eq!(at("balanced", 1800), Level::Discard);
    assert_eq!(at("max", 1), Level::Low);
    assert_eq!(at("max", 300), Level::Discard);
  }

  #[test]
  fn protections() {
    let long = Duration::from_secs(99999);
    assert_eq!(level("max", long, true, false), Level::Low);
    assert_eq!(level("max", long, false, true), Level::Suspended);
  }
}
