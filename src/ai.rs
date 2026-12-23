//! IA : fournisseurs (OpenAI-compatible, Anthropic, Ollama, requête personnalisée « curl »),
//! streaming temps réel (SSE / NDJSON), test d'API et agent capable de piloter le navigateur.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::store::AiSettings;

#[derive(Clone)]
pub struct Msg {
  pub role: String,
  pub text: String,
  /// JPEG base64
  pub image: Option<String>,
}

pub struct Cfg {
  pub s: AiSettings,
  pub key: String,
}

fn agent_with_timeout(read_secs: u64) -> ureq::Agent {
  ureq::AgentBuilder::new()
    .timeout_connect(Duration::from_secs(12))
    .timeout_read(Duration::from_secs(read_secs))
    .timeout_write(Duration::from_secs(30))
    .build()
}

fn read_body(r: ureq::Response) -> Result<Value, String> {
  let mut s = String::new();
  r.into_reader().take(32 * 1024 * 1024).read_to_string(&mut s).map_err(|e| e.to_string())?;
  serde_json::from_str(&s).map_err(|_| format!("Réponse non JSON : {}", s.chars().take(300).collect::<String>()))
}

fn http_err(e: ureq::Error) -> String {
  match e {
    ureq::Error::Status(code, r) => {
      let body = r.into_string().unwrap_or_default();
      let clean = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| {
          v["error"]["message"]
            .as_str()
            .or(v["error"].as_str())
            .or(v["message"].as_str())
            .map(String::from)
        })
        .unwrap_or_else(|| body.chars().take(400).collect());
      format!("HTTP {} : {}", code, clean)
    }
    e => format!("Connexion impossible : {}", e),
  }
}

fn get_path<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
  let mut cur = v;
  for p in path.split('.').filter(|p| !p.is_empty()) {
    cur = match p.parse::<usize>() {
      Ok(i) if cur.is_array() => cur.get(i)?,
      _ => cur.get(p)?,
    };
  }
  Some(cur)
}

fn openai_chat_url(base_url: &str) -> String {
  let base = if base_url.trim().is_empty() {
    "https://api.openai.com/v1".to_string()
  } else {
    base_url.trim().trim_end_matches('/').to_string()
  };
  if base.ends_with("/chat/completions") {
    base
  } else {
    format!("{}/chat/completions", base)
  }
}

fn anthropic_base(base_url: &str) -> String {
  let base = if base_url.trim().is_empty() {
    "https://api.anthropic.com".to_string()
  } else {
    base_url.trim().trim_end_matches('/').to_string()
  };
  base.trim_end_matches("/v1").to_string()
}

fn ollama_base(base_url: &str) -> String {
  if base_url.trim().is_empty() {
    "http://localhost:11434".to_string()
  } else {
    base_url.trim().trim_end_matches('/').to_string()
  }
}

fn anthropic_messages(msgs: &[Msg], vision: bool) -> Vec<Value> {
  msgs
    .iter()
    .map(|m| {
      let mut content = vec![];
      if let (true, Some(img)) = (vision, &m.image) {
        content.push(json!({"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":img}}));
      }
      content.push(json!({"type":"text","text": if m.text.is_empty() { " " } else { &m.text }}));
      json!({"role": m.role, "content": content})
    })
    .collect()
}

fn openai_messages(system: &str, msgs: &[Msg], vision: bool) -> Vec<Value> {
  let mut out = vec![json!({"role":"system","content":system})];
  for m in msgs {
    match (&m.image, vision) {
      (Some(img), true) => out.push(json!({"role": m.role, "content": [
        {"type":"text","text": m.text},
        {"type":"image_url","image_url":{"url": format!("data:image/jpeg;base64,{}", img)}}
      ]})),
      _ => out.push(json!({"role": m.role, "content": m.text})),
    }
  }
  out
}

/// Extrait un morceau de texte d'une ligne SSE OpenAI-compatible (`data: {...}`).
pub fn parse_openai_sse_line(line: &str) -> Option<String> {
  let data = line.trim().strip_prefix("data:")?.trim();
  if data.is_empty() || data == "[DONE]" {
    return None;
  }
  let v: Value = serde_json::from_str(data).ok()?;
  if let Some(s) = v["choices"][0]["delta"]["content"].as_str() {
    if !s.is_empty() {
      return Some(s.to_string());
    }
  }
  if let Some(s) = v["choices"][0]["message"]["content"].as_str() {
    if !s.is_empty() {
      return Some(s.to_string());
    }
  }
  None
}

/// Extrait un morceau de texte d'une ligne SSE Anthropic (`data: {...}`).
pub fn parse_anthropic_sse_line(line: &str) -> Option<String> {
  let data = line.trim().strip_prefix("data:")?.trim();
  if data.is_empty() || data == "[DONE]" {
    return None;
  }
  let v: Value = serde_json::from_str(data).ok()?;
  if v["type"].as_str() == Some("content_block_delta") {
    if let Some(s) = v["delta"]["text"].as_str() {
      if !s.is_empty() {
        return Some(s.to_string());
      }
    }
  }
  None
}

/// Extrait un morceau de texte d'une ligne NDJSON Ollama (`/api/chat` stream).
pub fn parse_ollama_ndjson_line(line: &str) -> Option<String> {
  let v: Value = serde_json::from_str(line.trim()).ok()?;
  let s = v["message"]["content"].as_str()?;
  if s.is_empty() {
    None
  } else {
    Some(s.to_string())
  }
}

/// Appel synchrone (utilisé par l'agent JSON et les requêtes cURL personnalisées).
pub fn chat(cfg: &Cfg, system: &str, msgs: &[Msg]) -> Result<String, String> {
  chat_with_opts(cfg, system, msgs, None, 120)
}

fn chat_with_opts(cfg: &Cfg, system: &str, msgs: &[Msg], max_tokens: Option<u32>, timeout_s: u64) -> Result<String, String> {
  let s = &cfg.s;
  let vision = s.vision;
  let ag = agent_with_timeout(timeout_s);
  match s.provider.as_str() {
    "anthropic" => {
      let base = anthropic_base(&s.base_url);
      let body = json!({
        "model": s.model,
        "max_tokens": max_tokens.unwrap_or(4096),
        "system": system,
        "messages": anthropic_messages(msgs, vision)
      });
      let r = ag
        .post(&format!("{}/v1/messages", base))
        .set("x-api-key", &cfg.key)
        .set("anthropic-version", "2023-06-01")
        .set("content-type", "application/json")
        .send_json(body)
        .map_err(http_err)?;
      let v = read_body(r)?;
      let text: String = v["content"]
        .as_array()
        .map(|a| a.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join(""))
        .unwrap_or_default();
      if text.is_empty() {
        Err(format!("Réponse vide : {}", v))
      } else {
        Ok(text)
      }
    }
    "ollama" => {
      let base = ollama_base(&s.base_url);
      let mut messages = vec![json!({"role":"system","content":system})];
      for m in msgs {
        let mut o = json!({"role": m.role, "content": m.text});
        if let (true, Some(img)) = (vision, &m.image) {
          o["images"] = json!([img]);
        }
        messages.push(o);
      }
      let r = ag
        .post(&format!("{}/api/chat", base))
        .send_json(json!({"model": s.model, "messages": messages, "stream": false}))
        .map_err(http_err)?;
      let v = read_body(r)?;
      v["message"]["content"].as_str().map(String::from).ok_or_else(|| format!("Réponse inattendue : {}", v))
    }
    "custom" => {
      let messages = openai_messages(system, msgs, vision);
      let last = msgs.last().cloned().unwrap_or(Msg { role: "user".into(), text: String::new(), image: None });
      let full_prompt = msgs.iter().map(|m| format!("{}: {}", m.role, m.text)).collect::<Vec<_>>().join("\n\n");
      let esc = |t: &str| {
        let j = serde_json::to_string(t).unwrap_or_default();
        j[1..j.len() - 1].to_string()
      };
      let body = s
        .custom_body
        .replace("{{MODEL}}", &esc(&s.model))
        .replace("{{SYSTEM}}", &esc(system))
        .replace("{{PROMPT}}", &esc(&last.text))
        .replace("{{CONVERSATION}}", &esc(&full_prompt))
        .replace("{{MESSAGES}}", &serde_json::to_string(&messages).unwrap_or_default())
        .replace("{{IMAGE_B64}}", last.image.as_deref().unwrap_or(""))
        .replace("{{API_KEY}}", &esc(&cfg.key));
      let mut req = ag.post(&s.custom_url);
      for line in s.custom_headers.lines() {
        if let Some((k, v)) = line.split_once(':') {
          req = req.set(k.trim(), &v.trim().replace("{{API_KEY}}", &cfg.key));
        }
      }
      let r = req.send_string(&body).map_err(http_err)?;
      let v = read_body(r)?;
      let path = if s.custom_response_path.is_empty() { "choices.0.message.content" } else { &s.custom_response_path };
      match get_path(&v, path) {
        Some(Value::String(t)) => Ok(t.clone()),
        Some(other) => Ok(other.to_string()),
        None => Err(format!("Chemin « {} » introuvable dans : {}", path, v.to_string().chars().take(400).collect::<String>())),
      }
    }
    _ => {
      let url = openai_chat_url(&s.base_url);
      let mut req = ag.post(&url).set("Content-Type", "application/json");
      if !cfg.key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", cfg.key));
      }
      let mut payload = json!({"model": s.model, "messages": openai_messages(system, msgs, vision)});
      if let Some(mt) = max_tokens {
        payload["max_tokens"] = json!(mt);
      }
      let r = req.send_json(payload).map_err(http_err)?;
      let v = read_body(r)?;
      v["choices"][0]["message"]["content"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| format!("Réponse inattendue : {}", v.to_string().chars().take(400).collect::<String>()))
    }
  }
}

/// Appel en streaming temps réel (token par token) pour une réactivité immédiate dans le panneau IA.
pub fn chat_stream(
  cfg: &Cfg,
  system: &str,
  msgs: &[Msg],
  stop: Arc<AtomicBool>,
  mut on_delta: impl FnMut(&str),
) -> Result<String, String> {
  let s = &cfg.s;
  let vision = s.vision;
  if s.provider == "custom" {
    let full = chat(cfg, system, msgs)?;
    on_delta(&full);
    return Ok(full);
  }
  let ag = agent_with_timeout(90);
  match s.provider.as_str() {
    "anthropic" => {
      let base = anthropic_base(&s.base_url);
      let body = json!({
        "model": s.model,
        "max_tokens": 4096,
        "stream": true,
        "system": system,
        "messages": anthropic_messages(msgs, vision)
      });
      let r = ag
        .post(&format!("{}/v1/messages", base))
        .set("x-api-key", &cfg.key)
        .set("anthropic-version", "2023-06-01")
        .set("content-type", "application/json")
        .send_json(body)
        .map_err(http_err)?;
      let mut out = String::new();
      let reader = BufReader::new(r.into_reader());
      for line in reader.lines() {
        if stop.load(Ordering::SeqCst) {
          break;
        }
        let Ok(l) = line else { break };
        if let Some(delta) = parse_anthropic_sse_line(&l) {
          out.push_str(&delta);
          on_delta(&delta);
        }
      }
      if out.is_empty() && !stop.load(Ordering::SeqCst) {
        Err("Réponse vide du serveur Anthropic.".into())
      } else {
        Ok(out)
      }
    }
    "ollama" => {
      let base = ollama_base(&s.base_url);
      let mut messages = vec![json!({"role":"system","content":system})];
      for m in msgs {
        let mut o = json!({"role": m.role, "content": m.text});
        if let (true, Some(img)) = (vision, &m.image) {
          o["images"] = json!([img]);
        }
        messages.push(o);
      }
      let r = ag
        .post(&format!("{}/api/chat", base))
        .send_json(json!({"model": s.model, "messages": messages, "stream": true}))
        .map_err(http_err)?;
      let mut out = String::new();
      let reader = BufReader::new(r.into_reader());
      for line in reader.lines() {
        if stop.load(Ordering::SeqCst) {
          break;
        }
        let Ok(l) = line else { break };
        if let Some(delta) = parse_ollama_ndjson_line(&l) {
          out.push_str(&delta);
          on_delta(&delta);
        }
      }
      if out.is_empty() && !stop.load(Ordering::SeqCst) {
        Err("Réponse vide d'Ollama.".into())
      } else {
        Ok(out)
      }
    }
    _ => {
      // OpenAI & compatibles (SSE streaming, avec repli propre si le serveur renvoie du JSON normal)
      let url = openai_chat_url(&s.base_url);
      let mut req = ag.post(&url).set("Content-Type", "application/json");
      if !cfg.key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", cfg.key));
      }
      let r = req
        .send_json(json!({"model": s.model, "stream": true, "messages": openai_messages(system, msgs, vision)}))
        .map_err(http_err)?;
      let ct = r.content_type().to_lowercase();
      if ct.contains("application/json") {
        let v = read_body(r)?;
        let text = v["choices"][0]["message"]["content"]
          .as_str()
          .map(String::from)
          .ok_or_else(|| format!("Réponse inattendue : {}", v.to_string().chars().take(400).collect::<String>()))?;
        on_delta(&text);
        return Ok(text);
      }
      let mut out = String::new();
      let mut raw_fallback = String::new();
      let reader = BufReader::new(r.into_reader());
      for line in reader.lines() {
        if stop.load(Ordering::SeqCst) {
          break;
        }
        let Ok(l) = line else { break };
        if l.trim_start().starts_with("data:") {
          if let Some(delta) = parse_openai_sse_line(&l) {
            out.push_str(&delta);
            on_delta(&delta);
          }
        } else if raw_fallback.len() < 4096 {
          raw_fallback.push_str(&l);
        }
      }
      if out.is_empty() && !raw_fallback.trim().is_empty() {
        if let Ok(v) = serde_json::from_str::<Value>(&raw_fallback) {
          if let Some(t) = v["choices"][0]["message"]["content"].as_str() {
            out = t.to_string();
            on_delta(&out);
          } else if let Some(err) = v["error"]["message"].as_str().or(v["error"].as_str()) {
            return Err(err.to_string());
          }
        }
      }
      if out.is_empty() && !stop.load(Ordering::SeqCst) {
        Err("Réponse vide du serveur IA.".into())
      } else {
        Ok(out)
      }
    }
  }
}

/// Test rapide de connexion API : renvoie `(réponse, latence_ms)`.
pub fn test_connection(cfg: &Cfg) -> Result<(String, u128), String> {
  if cfg.s.provider != "custom" && cfg.s.model.trim().is_empty() {
    return Err("Choisissez ou saisissez un nom de modèle avant de tester.".into());
  }
  let t0 = Instant::now();
  let reply = chat_with_opts(
    cfg,
    "Réponds uniquement par « OK ».",
    &[Msg { role: "user".into(), text: "Test de connexion".into(), image: None }],
    Some(32),
    25,
  )?;
  Ok((reply.trim().to_string(), t0.elapsed().as_millis()))
}

pub const CHAT_SYSTEM: &str = r#"Tu es l'assistant IA intégré nativement au navigateur RustNav. Tu réponds toujours en français, de façon claire, directe et utile (Markdown autorisé). Quand une capture d'écran ou le texte de la page est fourni, appuie-toi dessus.

CONNAISSANCE COMPLÈTE DE RUSTNAV (tu connais le navigateur par cœur — quand l'utilisateur demande comment faire quelque chose dans RustNav, donne les étapes exactes ET un lien cliquable `rnav://...` vers la bonne page interne) :

1. Pages internes cliquables (utilise la syntaxe Markdown `[Nom](rnav://...)`) :
   - `[Paramètres généraux](rnav://settings)`
   - `[Apparence & Liquid Glass](rnav://settings#appearance)`
   - `[Moteurs de recherche](rnav://settings#search)`
   - `[Paramètres de l'IA](rnav://settings#ai)`
   - `[Confidentialité & bloqueur de pubs](rnav://settings#privacy)`
   - `[Gestionnaire de mots de passe](rnav://passwords)` (Vérification : `rnav://passwords#checkup`, Import Google CSV : `rnav://passwords#settings`)
   - `[Points de restauration & sessions](rnav://sessions)`
   - `[Favoris](rnav://bookmarks)`
   - `[Historique](rnav://history)`
   - `[Téléchargements](rnav://downloads)`
   - `[Extensions](rnav://extensions)`
   - `[À propos et mises à jour](rnav://about)`
   - `[Nouvel onglet](rnav://newtab)`

2. Apparence, Thèmes & Liquid Glass :
   - 9 thèmes intégrés : Système, Sombre, Clair, Émeraude, Rubis, Diamant, Saphir, Améthyste, Or.
   - Mode **Liquid Glass** (effet verre liquide avec flou, opacité, saturation, reflets et teinte personnalisables) : désactivé par défaut ; s'active et se règle dans `[Apparence](rnav://settings#appearance)` ou depuis le bouton « Personnaliser » en bas à droite du Nouvel onglet.

3. Page d'accueil (Nouvel onglet) :
   - Horloge de Paris en direct + date en français.
   - Raccourcis personnalisables : clic sur « + Ajouter » pour ajouter un raccourci, clic droit (ou bouton ⋮) sur une tuile pour modifier ou supprimer. Dans « Personnaliser », on peut aussi basculer entre « Mes raccourcis » et « Plus visités », changer le fond (dégradé, couleur, image), la barre de recherche et la taille de l'horloge.

4. Barre de favoris & gestion des favoris :
   - Afficher/masquer : `Ctrl+Maj+B` ou `[Apparence](rnav://settings#appearance)`.
   - Ajouter la page actuelle : `Ctrl+D` ou icône étoile dans la barre d'adresse.
   - Clic droit sur un favori ou un dossier dans la barre : modifier, renommer, copier le lien, supprimer, ajouter un dossier ; glisser-déposer pour réordonner.
   - Quand les favoris dépassent la largeur de la fenêtre, un bouton flèche `>>` apparaît à droite de la barre (comme Chrome) pour accéder au reste.
   - Import depuis Chrome, Edge, Firefox, Floorp… dans `[Importer des données](rnav://settings#import)`.

5. Données : tout reste sur cet ordinateur ; RustNav n'a ni compte, ni synchronisation, ni cloud.

6. Groupes d'onglets permanents, Gel RAM (Freeze/Unfreeze) & Points de restauration :
   - Clic droit sur un onglet → « Nouveau groupe permanent… », « Ajouter au groupe », ou « Geler l'onglet (libérer la RAM) ».
   - Réduire un groupe gèle automatiquement ses onglets inactifs pour libérer 100 % de leur RAM ; cliquer sur un onglet gelé le dégèle instantanément.
   - Les groupes permanents sont sauvegardés sur cet ordinateur.
   - Si RustNav ferme brusquement, une bannière propose de restaurer tous vos onglets au redémarrage. Vous pouvez aussi consulter et créer des points de restauration dans `[Points de restauration](rnav://sessions)`.

6. Moteurs de recherche & raccourcis de recherche :
   - Moteurs intégrés avec mots-clés : `g` (Google), `b` (Bing), `d` (DuckDuckGo), `q` (Qwant), `e` (Ecosia), `br` (Brave), `s` (Startpage), `y` (Yahoo), `w` (Wikipédia FR), `yt` (YouTube). Exemple : taper `yt musique` dans la barre d'adresse cherche directement sur YouTube.
   - Personnalisables dans `[Moteurs de recherche](rnav://settings#search)`.

7. Extensions & Bloqueur de publicités :
   - Bloqueur intégré **uBlock Origin Lite**, activable/désactivable en un clic via l'icône bouclier dans la barre d'outils ou dans `[Confidentialité](rnav://settings#privacy)`.
   - Compatible Chrome Web Store (Windows / WebView2) : ouvrir une fiche du store puis cliquer sur « Ajouter à RustNav ». Épinglage via l'icône puzzle.

8. IA intégrée & Mode Agent :
   - Ouvrir/fermer le panneau : `Ctrl+Maj+A` ou `Ctrl+E` ou icône étoile/étincelle en haut à droite.
   - Fournisseurs : OpenAI, Claude (Anthropic), DeepSeek, Ollama local, LM Studio, OpenRouter, Groq, Mistral, Gemini, xAI, toute API compatible OpenAI ou requête cURL.
   - Changement de modèle rapide depuis l'en-tête du panneau IA ou `[Paramètres de l'IA](rnav://settings#ai)` (sauvegarde automatique + bouton Tester l'API).
   - Mode Agent : contrôle réellement le navigateur (clic, saisie, défilement, navigation) avec flux d'écran en direct.

9. Raccourcis clavier utiles :
   - `Ctrl+T` nouvel onglet, `Ctrl+W` fermer, `Ctrl+Shift+T` rouvrir fermé, `Ctrl+Shift+N` onglet privé, `Ctrl+L` barre d'adresse, `Ctrl+D` favori, `Ctrl+Shift+B` barre de favoris, `Ctrl+H` historique, `Ctrl+J` téléchargements, `Ctrl+Shift+O` favoris, `Ctrl+Shift+A` panneau IA, `F11` plein écran, `F12` outils de développement."#;

pub const AGENT_SYSTEM: &str = r#"Tu es un agent qui contrôle le navigateur web RustNav pour accomplir la tâche de l'utilisateur.
À chaque étape tu reçois : l'URL, le titre, une capture d'écran de la page (les éléments interactifs y sont encadrés avec leur numéro), la liste des éléments interactifs visibles « [n] <tag> texte » et un extrait du texte de la page.
Réponds UNIQUEMENT avec un objet JSON, sans texte autour :
{"pensee":"raisonnement court","action":{...}}
Actions possibles :
- {"type":"click","index":n}
- {"type":"click_xy","x":px,"y":py}            (coordonnées CSS dans la fenêtre)
- {"type":"type","index":n,"text":"...","submit":false}
- {"type":"key","key":"Enter|Tab|Escape|ArrowDown|..."}
- {"type":"scroll","dy":600}                   (négatif = vers le haut)
- {"type":"navigate","url":"https://..."}
- {"type":"search","query":"..."}
- {"type":"back"} | {"type":"forward"} | {"type":"reload"}
- {"type":"new_tab","url":"https://..."}
- {"type":"wait","ms":1000}
- {"type":"done","answer":"réponse finale / compte rendu pour l'utilisateur"}
Règles : une seule action par réponse ; vérifie le résultat à l'étape suivante ; ne saisis jamais de mot de passe ni ne valide de paiement sans que la tâche le demande explicitement ; termine par "done" dès que la tâche est accomplie ou impossible."#;

pub struct Observation {
  pub url: String,
  pub title: String,
  pub elements: String,
  pub text: String,
  pub image: Option<String>,
}

pub enum AgentReq {
  Observe(Sender<Observation>),
  Act(Value, Sender<String>),
}

/// Boucle agent (thread dédié). `bridge` envoie les requêtes au thread UI,
/// `report` publie la progression dans le panneau IA.
pub fn run_agent(
  cfg: Cfg,
  task: String,
  stop: Arc<AtomicBool>,
  bridge: impl Fn(AgentReq) + Send + 'static,
  report: impl Fn(Value) + Send + 'static,
) {
  let max = cfg.s.max_steps.clamp(1, 200);
  let mut history: Vec<String> = vec![];
  let system = if cfg.s.system_prompt.trim().is_empty() {
    AGENT_SYSTEM.to_string()
  } else {
    format!("{}\n\nInstructions supplémentaires : {}", AGENT_SYSTEM, cfg.s.system_prompt)
  };
  for step in 1..=max {
    if stop.load(Ordering::SeqCst) {
      report(json!({"type":"agent_end","text":"Agent arrêté."}));
      return;
    }
    let (tx, rx) = channel();
    bridge(AgentReq::Observe(tx));
    let Ok(obs) = rx.recv_timeout(Duration::from_secs(20)) else {
      report(json!({"type":"agent_end","text":"Impossible d'observer la page (délai dépassé)."}));
      return;
    };
    let prompt = format!(
      "TÂCHE : {}\n\nÉtape {}/{}\nURL : {}\nTitre : {}\n\nHistorique des actions :\n{}\n\nÉléments interactifs visibles :\n{}\n\nTexte de la page (extrait) :\n{}",
      task,
      step,
      max,
      obs.url,
      obs.title,
      if history.is_empty() { "(aucune)".into() } else { history.join("\n") },
      obs.elements,
      obs.text
    );
    let msgs = vec![Msg { role: "user".into(), text: prompt, image: obs.image }];
    report(json!({"type":"agent_step","step":step,"status":"thinking"}));
    let reply = match chat(&cfg, &system, &msgs) {
      Ok(r) => r,
      Err(e) => {
        report(json!({"type":"agent_end","text": format!("Erreur IA : {}", e), "error": true}));
        return;
      }
    };
    if stop.load(Ordering::SeqCst) {
      report(json!({"type":"agent_end","text":"Agent arrêté."}));
      return;
    }
    let parsed = extract_json(&reply);
    let Some(v) = parsed else {
      history.push(format!("{}. (réponse invalide, réessaie en JSON strict)", step));
      report(json!({"type":"agent_step","step":step,"thought": reply.chars().take(300).collect::<String>(),"action":"(réponse non JSON)"}));
      continue;
    };
    let thought = v["pensee"].as_str().or(v["pensée"].as_str()).or(v["thought"].as_str()).unwrap_or("").to_string();
    let action = if v["action"].is_object() { v["action"].clone() } else { v.clone() };
    let kind = action["type"].as_str().unwrap_or("").to_string();
    report(json!({"type":"agent_step","step":step,"thought":thought,"action":action}));
    if kind == "done" {
      report(json!({"type":"agent_end","text": action["answer"].as_str().unwrap_or("Terminé.")}));
      return;
    }
    let (tx, rx) = channel();
    bridge(AgentReq::Act(action.clone(), tx));
    let result = rx.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| "délai dépassé".into());
    history.push(format!("{}. {} -> {}", step, action, result));
    if history.len() > 12 {
      history.remove(0);
    }
    let wait = if matches!(kind.as_str(), "navigate" | "search" | "back" | "forward" | "reload" | "new_tab") {
      1500
    } else if kind == "wait" {
      action["ms"].as_u64().unwrap_or(1000).min(10000)
    } else {
      600
    };
    std::thread::sleep(Duration::from_millis(wait));
  }
  report(json!({"type":"agent_end","text":"Nombre maximal d'étapes atteint."}));
}

pub fn extract_json(s: &str) -> Option<Value> {
  let start = s.find('{')?;
  let end = s.rfind('}')?;
  if end <= start {
    return None;
  }
  serde_json::from_str(&s[start..=end]).ok()
}

/// Liste les modèles disponibles (OpenAI-compatible /models, Anthropic /v1/models ou Ollama /api/tags).
pub fn list_models(cfg: &Cfg) -> Result<Vec<String>, String> {
  let s = &cfg.s;
  let ag = agent_with_timeout(20);
  let mut list: Vec<String> = match s.provider.as_str() {
    "ollama" => {
      let base = ollama_base(&s.base_url);
      let v = read_body(ag.get(&format!("{}/api/tags", base)).call().map_err(http_err)?)?;
      v["models"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| m["name"].as_str().map(String::from)).collect())
        .unwrap_or_default()
    }
    "anthropic" => {
      let base = anthropic_base(&s.base_url);
      let v = read_body(
        ag.get(&format!("{}/v1/models", base))
          .set("x-api-key", &cfg.key)
          .set("anthropic-version", "2023-06-01")
          .call()
          .map_err(http_err)?,
      )?;
      v["data"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| m["id"].as_str().map(String::from)).collect())
        .unwrap_or_default()
    }
    "custom" => return Err("Non disponible pour une requête personnalisée".into()),
    _ => {
      let base = if s.base_url.trim().is_empty() {
        "https://api.openai.com/v1".to_string()
      } else {
        s.base_url.trim().trim_end_matches('/').trim_end_matches("/chat/completions").to_string()
      };
      let mut req = ag.get(&format!("{}/models", base));
      if !cfg.key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", cfg.key));
      }
      let v = read_body(req.call().map_err(http_err)?)?;
      v["data"]
        .as_array()
        .or_else(|| v["models"].as_array())
        .map(|a| {
          a.iter()
            .filter_map(|m| m["id"].as_str().or(m["name"].as_str()).map(String::from))
            .collect()
        })
        .unwrap_or_default()
    }
  };
  list.sort();
  list.dedup();
  Ok(list)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn stream_parsers() {
    assert_eq!(
      parse_openai_sse_line(r#"data: {"choices":[{"delta":{"content":"Bonjour"}}]}"#).as_deref(),
      Some("Bonjour")
    );
    assert_eq!(parse_openai_sse_line("data: [DONE]"), None);
    assert_eq!(
      parse_anthropic_sse_line(r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"Salut"}}"#).as_deref(),
      Some("Salut")
    );
    assert_eq!(
      parse_ollama_ndjson_line(r#"{"message":{"role":"assistant","content":"Monde"},"done":false}"#).as_deref(),
      Some("Monde")
    );
  }
}
