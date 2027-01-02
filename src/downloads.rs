//! Téléchargements : suivi (progression, vitesse, pause) et barre en bas de la fenêtre.
use super::*;
use std::path::Path;

const SHELF_H: f64 = 58.0;
/// Nombre d'éléments gardés dans la barre.
const SHELF_MAX: usize = 20;

struct Live {
  op: u64,
  received: u64,
  total: u64,
  speed: f64,
  at: Instant,
}

#[derive(Default)]
pub struct Shelf {
  pub view: Option<WebView>,
  /// Identifiants affichés, le plus récent en premier.
  ids: Vec<u64>,
  live: HashMap<u64, Live>,
}

/// Vitesse lissée (octets/s) : évite un affichage qui saute à chaque mesure.
fn smooth(previous: f64, bytes: u64, secs: f64) -> f64 {
  let now = bytes as f64 / secs.max(0.001);
  if previous <= 0.0 {
    now
  } else {
    previous * 0.6 + now * 0.4
  }
}

fn file_name(path: &str) -> String {
  Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

impl App {
  pub(crate) fn shelf_h(&self) -> f64 {
    if self.shelf.ids.is_empty() || self.fullscreen || self.html_fullscreen {
      0.0
    } else {
      SHELF_H * self.ui_scale
    }
  }

  pub(crate) fn layout_shelf(&self) {
    let Some(v) = &self.shelf.view else { return };
    let (w, h) = self.win_size();
    let (f, sh) = (self.frame(), self.shelf_h());
    let _ = v.set_bounds(Self::rect(f, h - f - sh, w - 2.0 * f, sh));
    let _ = v.set_visible(sh > 0.0);
    let _ = v.zoom(1.0);
  }

  /// La WebView de la barre n'existe que tant qu'elle a quelque chose à montrer (RAM).
  fn sync_shelf(&mut self) {
    if self.shelf.ids.is_empty() {
      if self.shelf.view.take().is_some() {
        self.layout();
      }
      return;
    }
    if self.shelf.view.is_some() {
      return self.send_shelf();
    }
    let reg = self.register_protocol();
    let proxy = self.proxy.clone();
    let r = Self::builder(&mut self.ctx, &proxy, Src::Shelf, reg)
      .with_url(internal("dlbar"))
      .with_bounds(Self::rect(0.0, 0.0, 100.0, SHELF_H))
      .with_focused(false)
      .build_as_child(&self.window);
    match r {
      Ok(v) => {
        #[cfg(windows)]
        win::lock_zoom_100(&v);
        self.shelf.view = Some(v);
        self.layout();
      }
      Err(e) => {
        journal::log("téléchargement", &format!("barre indisponible : {}", e));
        self.shelf.ids.clear();
      }
    }
  }

  fn send_shelf(&self) {
    let items: Vec<Value> = self
      .shelf
      .ids
      .iter()
      .filter_map(|id| self.downloads.items.iter().find(|d| d.id == *id))
      .map(|d| self.download_json(d))
      .collect();
    self.send(Src::Shelf, json!({"type":"shelf","items": items,"theme": self.settings.theme,"glass": self.settings.glass}));
  }

  fn download_json(&self, d: &store::Download) -> Value {
    let live = self.shelf.live.get(&d.id);
    let done_size = || if d.state == "done" { std::fs::metadata(&d.path).map(|m| m.len()).unwrap_or(0) } else { 0 };
    json!({
      "id": d.id, "url": d.url, "path": d.path, "name": file_name(&d.path), "state": d.state, "ts": d.ts,
      "received": live.map(|l| l.received).unwrap_or_else(done_size),
      "total": live.map(|l| l.total).unwrap_or(0),
      "speed": live.map(|l| l.speed as u64).unwrap_or(0),
      // Sans opération WebView2 (Linux, macOS) : ni pause ni annulation.
      "control": live.map(|l| l.op != 0).unwrap_or(false),
    })
  }

  /// Liste de la page Téléchargements (les téléchargements privés restent dans la barre).
  pub(crate) fn downloads_json(&self) -> Vec<Value> {
    self.downloads.items.iter().rev().filter(|d| !d.private).map(|d| self.download_json(d)).collect()
  }

  pub(crate) fn on_download_start(&mut self, url: String, path: PathBuf, private: bool, op: u64) {
    self.downloads.next_id += 1;
    let id = self.downloads.next_id;
    let path = path.to_string_lossy().to_string();
    self.downloads.items.push(store::Download { id, private, url, path, state: "progress".into(), ts: store::now_ms() });
    self.downloads.save();
    self.shelf.live.insert(id, Live { op, received: 0, total: 0, speed: 0.0, at: Instant::now() });
    self.shelf.ids.insert(0, id);
    self.shelf.ids.truncate(SHELF_MAX);
    self.sync_shelf();
    self.push_state();
  }

  /// Linux / macOS : fin signalée par le moteur (Windows la lit dans `downloads_tick`).
  pub(crate) fn on_download_done(&mut self, url: String, path: Option<PathBuf>, ok: bool) {
    if cfg!(windows) {
      return;
    }
    let Some(d) = self.downloads.items.iter_mut().rev().find(|d| d.url == url && d.state == "progress") else { return };
    if let Some(p) = path {
      d.path = p.to_string_lossy().to_string();
    }
    let id = d.id;
    self.download_finish(id, if ok { "done" } else { "failed" });
  }

  fn download_finish(&mut self, id: u64, state: &str) {
    #[cfg(windows)]
    if let Some(l) = self.shelf.live.get(&id) {
      win::download_forget(l.op);
    }
    self.shelf.live.remove(&id);
    if let Some(d) = self.downloads.items.iter_mut().find(|d| d.id == id) {
      d.state = state.into();
      let name = file_name(&d.path);
      self.downloads.save();
      // La barre le montre déjà ; message seulement si elle est fermée.
      if !self.shelf.ids.contains(&id) {
        match state {
          "done" => self.toast(&format!("Téléchargé : {}", name)),
          "failed" => self.toast(&format!("Échec du téléchargement : {}", name)),
          _ => {}
        }
      }
    }
    self.sync_shelf();
    self.push_state();
  }

  /// Mesure la progression ; renvoie `true` tant qu'un téléchargement avance.
  pub(crate) fn downloads_tick(&mut self) -> bool {
    #[cfg(windows)]
    {
      let mut ended = vec![];
      let mut changed = false;
      for (id, l) in self.shelf.live.iter_mut() {
        let dt = l.at.elapsed().as_secs_f64();
        if dt < 0.45 {
          continue;
        }
        let Some(d) = self.downloads.items.iter_mut().find(|d| d.id == *id) else { continue };
        let Some((state, received, total)) = win::download_info(l.op) else {
          ended.push((*id, "failed"));
          continue;
        };
        // En pause et sans nouveauté : rien à redessiner.
        if state == "paused" && d.state == "paused" && received == l.received {
          continue;
        }
        l.speed = if state == "progress" { smooth(l.speed, received.saturating_sub(l.received), dt) } else { 0.0 };
        l.received = received;
        l.total = total;
        l.at = Instant::now();
        changed = true;
        match state {
          "progress" | "paused" => d.state = state.into(),
          _ => ended.push((*id, state)),
        }
      }
      for (id, state) in ended {
        self.download_finish(id, state);
      }
      if changed {
        self.send_shelf();
      }
    }
    // En pause : plus rien ne bouge, inutile de réveiller le processeur.
    self.shelf.live.iter().any(|(id, l)| l.op != 0 && self.downloads.items.iter().any(|d| d.id == *id && d.state == "progress"))
  }

  pub(crate) fn download_cmd(&mut self, cmd: &str, id: u64) {
    match cmd {
      "shelf_ready" => return self.send_shelf(),
      "shelf_close" => return self.shelf_clear(),
      "shelf_hide" => {
        self.shelf.ids.retain(|x| *x != id);
        return self.sync_shelf();
      }
      _ => {}
    }
    let Some(d) = self.downloads.items.iter().find(|d| d.id == id) else { return };
    let (path, url, state, private) = (PathBuf::from(&d.path), d.url.clone(), d.state.clone(), d.private);
    match cmd {
      "dl_open" if state == "done" => {
        if !path.exists() || open::that_detached(&path).is_err() {
          self.toast("Fichier introuvable");
        }
      }
      "dl_folder" => {
        #[cfg(windows)]
        if path.exists() {
          return win::show_in_folder(&path);
        }
        let _ = open::that_detached(path.parent().unwrap_or(&path));
      }
      "dl_retry" if state == "failed" || state == "canceled" => {
        self.download_cmd("shelf_hide", id);
        self.new_tab(&url, private, true);
      }
      "dl_pause" | "dl_resume" | "dl_cancel" => {
        #[cfg(windows)]
        if let Some(l) = self.shelf.live.get_mut(&id) {
          win::download_control(l.op, &cmd[3..]);
          // Mesure immédiate, pour que le bouton réagisse sans attendre.
          l.at = Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or(l.at);
          self.downloads_tick();
        }
      }
      _ => {}
    }
  }

  pub(crate) fn download_remove(&mut self, id: u64) {
    #[cfg(windows)]
    if let Some(l) = self.shelf.live.get(&id) {
      win::download_control(l.op, "cancel");
      win::download_forget(l.op);
    }
    self.shelf.live.remove(&id);
    self.downloads.items.retain(|d| d.id != id);
    self.downloads.save();
    self.download_cmd("shelf_hide", id);
    self.push_state();
  }

  /// « Effacer l'historique des téléchargements » : ceux en cours restent visibles et annulables.
  pub(crate) fn downloads_clear(&mut self) {
    let live = &self.shelf.live;
    self.downloads.items.retain(|d| live.contains_key(&d.id));
    self.downloads.save();
    self.shelf.ids.retain(|id| live.contains_key(id));
    self.sync_shelf();
  }

  pub(crate) fn shelf_clear(&mut self) {
    self.shelf.ids.clear();
    self.sync_shelf();
  }
}

#[cfg(test)]
mod tests {
  #[test]
  fn vitesse_lissee() {
    assert_eq!(super::smooth(0.0, 500, 0.5), 1000.0);
    assert_eq!(super::smooth(1000.0, 1000, 0.5), 1400.0);
  }
}
