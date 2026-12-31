(function () {
// Trusted Types : certains sites (Google, Web Store…) refusent innerHTML sans politique.
const rnTT = (() => { try { return window.trustedTypes && trustedTypes.createPolicy ? trustedTypes.createPolicy('rustnav-icons', { createHTML: (x) => x }) : null; } catch (e) { return null; } })();
function rnSetHTML(el, html) { try { el.innerHTML = rnTT ? rnTT.createHTML(html) : html; } catch (e) { /* icône omise si la page interdit le HTML */ } }
  if (window.__rn) return;
  const TOKEN = '__RN_TOKEN__';
  const ipcPost = window.ipc && window.ipc.postMessage ? window.ipc.postMessage.bind(window.ipc) : null;
  // Fonctions capturées avant les scripts de la page : elle ne peut pas lire le jeton en les remplaçant.
  const stringify = JSON.stringify, assign = Object.assign, create = Object.create;
  const post = (o) => { try { const msg = assign(create(null), o); msg.token = TOKEN; (ipcPost || window.ipc.postMessage.bind(window.ipc))(stringify(msg)); } catch (e) {} };
  const INTERNAL = location.host === 'rnav.localhost' || location.protocol === 'rnav:';

  // ---------------------------------------------------------------- Raccourcis clavier globaux
  const KEYS = new Set(['Ctrl+T','Ctrl+W','Ctrl+Shift+T','Ctrl+Tab','Ctrl+Shift+Tab','Ctrl+L','Alt+D','F6','Ctrl+D','Ctrl+H','Ctrl+J','Ctrl+Shift+B','Ctrl+Shift+N','Ctrl+N','Alt+ArrowLeft','Alt+ArrowRight','F11','Ctrl+Shift+A','Ctrl+E','Ctrl+Shift+O','Ctrl+Shift+Delete','Alt+Home','Ctrl+PageDown','Ctrl+PageUp','Ctrl+1','Ctrl+2','Ctrl+3','Ctrl+4','Ctrl+5','Ctrl+6','Ctrl+7','Ctrl+8','Ctrl+9','BrowserBack','BrowserForward']);
  if (!INTERNAL) {
    window.addEventListener('keydown', (e) => {
      if (!e.isTrusted) return;
      const k = (e.ctrlKey ? 'Ctrl+' : '') + (e.shiftKey ? 'Shift+' : '') + (e.altKey ? 'Alt+' : '') + (e.ctrlKey && /^Digit[1-9]$/.test(e.code) ? e.code.slice(5) : e.key && e.key.length === 1 ? e.key.toUpperCase() : e.key);
      if (KEYS.has(k)) { e.preventDefault(); e.stopPropagation(); post({ cmd: 'key', k }); }
    }, true);
  }
  window.addEventListener('mousedown', () => post({ cmd: 'mousedown' }), true);
  // Économiseur de mémoire : une saisie ou des notifications autorisées empêchent la mise en veille.
  let kept = false;
  const keep = () => { if (!kept) { kept = true; post({ cmd: 'keep' }); } };
  window.addEventListener('input', keep, true);
  if (!INTERNAL && window.Notification && Notification.permission === 'granted') keep();
  // En jeu (curseur capturé ou plein écran), les boutons latéraux appartiennent à la page.
  window.addEventListener('mouseup', (e) => { if (!e.isTrusted || document.pointerLockElement || document.fullscreenElement) return; if (e.button === 3) post({ cmd: 'key', k: 'BrowserBack' }); if (e.button === 4) post({ cmd: 'key', k: 'BrowserForward' }); }, true);

  // ---------------------------------------------------------------- URL (SPA) et favicon
  let lastUrl = location.href;
  const checkUrl = () => { if (location.href !== lastUrl) { lastUrl = location.href; post({ cmd: 'urlchange', url: lastUrl }); setTimeout(cws, 300); } };
  for (const m of ['pushState', 'replaceState']) {
    const o = history[m];
    history[m] = function () { const r = o.apply(this, arguments); setTimeout(checkUrl, 0); return r; };
  }
  window.addEventListener('popstate', checkUrl);
  window.addEventListener('hashchange', checkUrl);
  function sendIcon() {
    const l = document.querySelector('link[rel~="icon"][href],link[rel="shortcut icon"][href],link[rel="apple-touch-icon"][href]');
    const href = l ? l.href : (/^https?:$/.test(location.protocol) ? location.origin + '/favicon.ico' : '');
    if (href) post({ cmd: 'meta', icon: href });
  }

  // ---------------------------------------------------------------- Chrome Web Store
  function cws() {
    const m = location.host === 'chromewebstore.google.com' && location.pathname.match(/\/detail\/(?:[^/]+\/)?([a-p]{32})/);
    let b = document.getElementById('__rn_cws');
    if (!m) { if (b) b.remove(); return; }
    if (!b) {
      b = document.createElement('button');
      b.id = '__rn_cws';
      // Pas d'innerHTML : le Web Store impose les Trusted Types (l'affectation lèverait une exception).
      const NS = 'http://www.w3.org/2000/svg', svg = document.createElementNS(NS, 'svg'), path = document.createElementNS(NS, 'path');
      for (const [k, v] of Object.entries({ width: 16, height: 16, viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': 2.4, 'stroke-linecap': 'round', style: 'vertical-align:-3px;margin-right:8px' })) svg.setAttribute(k, v);
      svg.appendChild(path);
      b.append(svg, document.createElement('span'));
      b.style.cssText = 'position:fixed;z-index:2147483647;right:24px;bottom:24px;color:#fff;border:0;border-radius:24px;padding:14px 22px;font:600 15px system-ui,sans-serif;box-shadow:0 6px 20px rgba(0,0,0,.35);cursor:pointer';
      document.documentElement.appendChild(b);
    }
    if (b.dataset.id !== m[1]) { b.dataset.id = m[1]; cwsState(m[1], false); post({ cmd: 'cws_query', id: m[1] }); }
    b.onclick = () => post({ cmd: 'cws_install', id: m[1] });
    if (!window.__rnCwsHook) {
      window.__rnCwsHook = true;
      document.addEventListener('click', (e) => {
        const mm = location.host === 'chromewebstore.google.com' && location.pathname.match(/\/detail\/(?:[^/]+\/)?([a-p]{32})/);
        const btn = mm && e.target.closest && e.target.closest('button');
        // \s : le libellé du Store contient des espaces insécables (« Google&nbsp;Chrome »).
        // « Supprimer de Chrome » aussi : la suppression native de WebView2 désynchroniserait RustNav.
        if (btn && /(Ajouter\s+à|Add\s+to)\s+(Google\s+)?Chrome|Ajouter\s+l.extension|Add\s+extension|(Supprimer\s+de|Remove\s+from)\s+(Google\s+)?Chrome/i.test(btn.textContent || '')) {
          e.preventDefault(); e.stopPropagation(); post({ cmd: 'cws_install', id: mm[1] });
        }
      }, true);
    }
  }
  // Bouton « Ajouter à RustNav » / « Installée dans RustNav » selon l'état réel (réponse de RustNav).
  function cwsState(id, installed) {
    const b = document.getElementById('__rn_cws');
    if (!b || b.dataset.id !== id) return;
    b.querySelector('span').textContent = installed ? 'Installée dans RustNav' : 'Ajouter à RustNav';
    b.querySelector('path').setAttribute('d', installed ? 'M5 12l5 5L20 7' : 'M12 5v14M5 12h14');
    b.style.background = installed ? '#188038' : '#1a73e8';
  }

  // ---------------------------------------------------------------- Mots de passe
  let pwList = null, pwAsked = false, dropdown = null, activeField = null;
  const visible = (el) => { const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== 'hidden'; };
  function userFieldFor(pw) {
    const form = pw.form || document;
    const inputs = Array.from(form.querySelectorAll('input')).filter((i) => visible(i) && /^(text|email|tel|)$/.test(i.type) && i !== pw);
    const before = inputs.filter((i) => i.compareDocumentPosition(pw) & Node.DOCUMENT_POSITION_FOLLOWING);
    return before.pop() || inputs[0] || null;
  }
  function capture(form) {
    const root = form || document;
    const pws = Array.from(root.querySelectorAll('input[type=password]')).filter((p) => p.value);
    if (!pws.length) return;
    const pw = pws[pws.length - 1];
    const u = userFieldFor(pw);
    post({ cmd: 'pw_submit', username: u ? u.value : '', password: pw.value });
  }
  document.addEventListener('submit', (e) => capture(e.target), true);
  document.addEventListener('click', (e) => {
    const b = e.target.closest && e.target.closest('button,input[type=submit],[role=button]');
    if (b && document.querySelector('input[type=password]')) setTimeout(() => capture(b.form || null), 0);
  }, true);
  document.addEventListener('keydown', (e) => { if (e.key === 'Enter' && e.target && e.target.type === 'password') capture(e.target.form); }, true);

  function closeDrop() { if (dropdown) { dropdown.remove(); dropdown = null; } }
  function genPassword() {
    const cs = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%&*-_?';
    const a = new Uint32Array(18); crypto.getRandomValues(a);
    return Array.from(a, (x) => cs[x % cs.length]).join('');
  }
  function setVal(el, v) {
    const proto = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
    proto.set.call(el, v);
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  }
  const SV = (p) => '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">' + p + '</svg>';
  const ICO = {
    key: SV('<circle cx="7.5" cy="15.5" r="4.5"/><path d="M10.7 12.3 21 2"/><path d="m17 6 3 3"/><path d="m14 9 2.5 2.5"/>'),
    wand: SV('<path d="M15 4V2"/><path d="M15 16v-2"/><path d="M8 9h2"/><path d="M20 9h2"/><path d="M17.8 11.8 19 13"/><path d="M17.8 6.2 19 5"/><path d="m3 21 9-9"/><path d="M12.2 6.2 11 5"/>'),
  };
  function showDrop(field) {
    closeDrop();
    const isPw = field.type === 'password';
    const isNew = isPw && (field.autocomplete === 'new-password' || document.querySelectorAll('input[type=password]').length >= 2);
    const items = (pwList || []).map((c) => ({ icon: 'key', label: c.username || '(sans nom)', fn: () => post({ cmd: 'pw_fill', id: c.id }) }));
    if (isNew) items.push({ icon: 'wand', label: 'Suggérer un mot de passe fort', fn: () => { const p = genPassword(); document.querySelectorAll('input[type=password]').forEach((x) => setVal(x, p)); } });
    if (!items.length) return;
    const host = document.createElement('div');
    const sh = host.attachShadow({ mode: 'closed' });
    const r = field.getBoundingClientRect();
    host.style.cssText = 'position:fixed;z-index:2147483647;left:' + r.left + 'px;top:' + (r.bottom + 2) + 'px;width:' + Math.max(240, r.width) + 'px';
    { const st = document.createElement('style'); st.textContent = 'div{background:#fff;color:#202124;font:13px system-ui,sans-serif;border-radius:8px;box-shadow:0 4px 18px rgba(0,0,0,.3);overflow:hidden}b{display:flex;align-items:center;gap:10px;padding:9px 14px;cursor:pointer;font-weight:400}svg{flex:none;color:#5f6368}b:hover{background:#e8f0fe}i{display:block;padding:6px 14px;color:#5f6368;font-size:11px;border-top:1px solid #eee}'; sh.appendChild(st); sh.appendChild(document.createElement('div')); }
    const box = sh.querySelector('div');
    items.forEach((it) => { const b = document.createElement('b'); rnSetHTML(b, ICO[it.icon] || ''); b.appendChild(document.createTextNode(it.label)); b.onmousedown = (e) => { e.preventDefault(); it.fn(); closeDrop(); }; box.appendChild(b); });
    const i = document.createElement('i'); i.textContent = 'Gestionnaire de mots de passe RustNav'; box.appendChild(i);
    document.documentElement.appendChild(host);
    dropdown = host;
  }
  // focus() appelé par un script ne suffit pas : clic ou frappe réels requis.
  const activation = navigator.userActivation;
  const isActive = activation && Object.getOwnPropertyDescriptor(Object.getPrototypeOf(activation), 'isActive').get.bind(activation);
  document.addEventListener('focusin', (e) => {
    if (isActive && !isActive()) return;
    const f = e.target;
    if (INTERNAL || !(f instanceof HTMLInputElement)) return;
    const isPw = f.type === 'password';
    const isUser = /^(text|email|tel)$/.test(f.type) && document.querySelector('input[type=password]') && /user|mail|login|ident|name|account|compte/i.test((f.name || '') + (f.id || '') + (f.autocomplete || '') + (f.placeholder || ''));
    if (!isPw && !isUser) return;
    activeField = f;
    if (!pwAsked) { pwAsked = true; post({ cmd: 'pw_query' }); } else showDrop(f);
  }, true);
  document.addEventListener('focusout', () => setTimeout(closeDrop, 150), true);

  // ---------------------------------------------------------------- Outils pour l'agent IA
  const SEL = 'a[href],button,input:not([type=hidden]),textarea,select,summary,label[for],[role=button],[role=link],[role=tab],[role=menuitem],[role=checkbox],[role=option],[role=combobox],[role=searchbox],[role=textbox],[contenteditable=""],[contenteditable=true],[onclick],[tabindex]:not([tabindex="-1"])';
  let marks = null, elems = [];
  function label(el) {
    const t = (el.getAttribute('aria-label') || el.innerText || el.value || el.placeholder || el.title || el.alt || el.name || '').replace(/\s+/g, ' ').trim();
    return t.slice(0, 80);
  }
  function observe(mark) {
    unmark();
    elems = [];
    const vw = innerWidth, vh = innerHeight;
    const lines = [];
    document.querySelectorAll(SEL).forEach((el) => {
      if (elems.length >= 150) return;
      const r = el.getBoundingClientRect();
      if (r.width < 3 || r.height < 3 || r.bottom < 0 || r.right < 0 || r.top > vh || r.left > vw) return;
      const st = getComputedStyle(el);
      if (st.visibility === 'hidden' || st.display === 'none' || +st.opacity === 0) return;
      const cx = Math.min(vw - 1, Math.max(0, r.left + r.width / 2)), cy = Math.min(vh - 1, Math.max(0, r.top + r.height / 2));
      const top = document.elementFromPoint(cx, cy);
      if (top && top !== el && !el.contains(top) && !top.contains(el)) return; // masqué
      const i = elems.length;
      elems.push(el);
      const tag = el.tagName.toLowerCase();
      const extra = tag === 'input' ? ' type=' + (el.type || 'text') + (el.value && el.type !== 'password' ? ' valeur="' + el.value.slice(0, 40) + '"' : '') : tag === 'a' ? ' -> ' + (el.getAttribute('href') || '').slice(0, 60) : '';
      lines.push('[' + i + '] <' + tag + extra + '> ' + label(el) + ' @(' + Math.round(cx) + ',' + Math.round(cy) + ')');
    });
    if (mark) {
      marks = document.createElement('div');
      marks.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:2147483646';
      const colors = ['#e8453c', '#1a73e8', '#188038', '#f9ab00', '#9334e6', '#e52592'];
      elems.forEach((el, i) => {
        const r = el.getBoundingClientRect(), c = colors[i % colors.length];
        const b = document.createElement('div');
        b.style.cssText = 'position:fixed;left:' + r.left + 'px;top:' + r.top + 'px;width:' + r.width + 'px;height:' + r.height + 'px;outline:2px solid ' + c + ';';
        const l = document.createElement('span');
        l.textContent = i;
        l.style.cssText = 'position:absolute;left:-2px;top:-14px;background:' + c + ';color:#fff;font:bold 10px/12px monospace;padding:1px 3px;border-radius:2px';
        if (r.top < 14) l.style.top = '0';
        b.appendChild(l); marks.appendChild(b);
      });
      document.documentElement.appendChild(marks);
    }
    const text = (document.body ? document.body.innerText : '').replace(/\n{3,}/g, '\n\n').slice(0, 6000);
    return { elements: lines.join('\n') || '(aucun)', text, scroll: Math.round(scrollY) + '/' + Math.round(document.documentElement.scrollHeight - vh) };
  }
  function unmark() { if (marks) { marks.remove(); marks = null; } }
  function fire(el, x, y) {
    const o = { bubbles: true, cancelable: true, view: window, clientX: x, clientY: y, button: 0 };
    ['pointerover', 'pointerenter', 'mouseover', 'pointerdown', 'mousedown', 'pointerup', 'mouseup'].forEach((t) => el.dispatchEvent(new (t.startsWith('pointer') ? PointerEvent : MouseEvent)(t, o)));
    if (el.focus) el.focus({ preventScroll: true });
    el.click();
  }
  function act(a) {
    const t = a.type;
    if (t === 'click' || t === 'type') {
      const el = elems[a.index];
      if (!el || !el.isConnected) return 'élément ' + a.index + ' introuvable (réobserve la page)';
      el.scrollIntoView({ block: 'center', behavior: 'instant' });
      const r = el.getBoundingClientRect();
      if (t === 'click') { fire(el, r.left + r.width / 2, r.top + r.height / 2); return 'clic sur [' + a.index + '] ' + label(el); }
      if (!el.isContentEditable && !(el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement)) {
        fire(el, r.left + r.width / 2, r.top + r.height / 2);
        return 'élément [' + a.index + '] non saisissable (<' + el.tagName.toLowerCase() + '>) : clic effectué à la place, réobserve pour trouver le champ';
      }
      el.focus();
      const text = String(a.text || '');
      if (el.isContentEditable) { document.execCommand('selectAll'); document.execCommand('insertText', false, text); }
      else if ('value' in el) {
        const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : el instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
        Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, text);
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
      }
      if (a.submit) {
        ['keydown', 'keypress', 'keyup'].forEach((k) => el.dispatchEvent(new KeyboardEvent(k, { key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true })));
        if (el.form) { if (el.form.requestSubmit) el.form.requestSubmit(); else el.form.submit(); }
      }
      return 'texte saisi dans [' + a.index + ']' + (a.submit ? ' + Entrée' : '');
    }
    if (t === 'click_xy') {
      const el = document.elementFromPoint(a.x, a.y);
      if (!el) return 'rien à ces coordonnées';
      fire(el, a.x, a.y); return 'clic en (' + a.x + ',' + a.y + ') sur <' + el.tagName.toLowerCase() + '> ' + label(el);
    }
    if (t === 'key') {
      const el = document.activeElement || document.body;
      const key = String(a.key || 'Enter');
      ['keydown', 'keypress', 'keyup'].forEach((k) => el.dispatchEvent(new KeyboardEvent(k, { key, code: key, bubbles: true, cancelable: true, keyCode: key === 'Enter' ? 13 : key === 'Tab' ? 9 : key === 'Escape' ? 27 : 0 })));
      if (key === 'Enter' && el.form) { if (el.form.requestSubmit) el.form.requestSubmit(); else el.form.submit(); }
      return 'touche ' + key;
    }
    if (t === 'scroll') { scrollBy({ top: +a.dy || 600, behavior: 'instant' }); return 'défilement ' + (a.dy || 600) + ' px (position ' + Math.round(scrollY) + ')'; }
    return 'action inconnue : ' + t;
  }

  Object.defineProperty(window, '__rn', { value: { observe, unmark, act }, enumerable: false });

  // ---------------------------------------------------------------- Messages de RustNav
  if (!INTERNAL) {
    const handler = function (m) {
      if (m.type === 'cws_state') { cwsState(m.id, !!m.installed); return; }
      if (m.type === 'pw_list') { pwList = m.items || []; if (activeField) showDrop(activeField); return; }
      if (m.type === 'pw_fill') {
        const pw = (activeField && activeField.type === 'password') ? activeField : Array.from(document.querySelectorAll('input[type=password]')).find(visible);
        if (pw) { setVal(pw, m.password); const u = userFieldFor(pw); if (u && m.username) setVal(u, m.username); }
        else if (activeField) setVal(activeField, m.username);
      }
    };
    Object.defineProperty(window, '__rnc', { value: Object.freeze({ on: handler }), enumerable: false });
  }
  const ready = () => { sendIcon(); cws(); };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', ready); else ready();
})();
