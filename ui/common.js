window.rn = window.rn || {};
(function (rn) {
  let seq = 0;
  const cbs = {};
  rn.handlers = rn.handlers || {};
  rn.post = (o) => { try { window.ipc.postMessage(JSON.stringify(o)); } catch (e) { console.warn(e); } };
  rn.call = (cmd, o = {}) => new Promise((res) => { const req = ++seq; cbs[req] = res; rn.post(Object.assign({}, o, { cmd, req })); });
  rn.on = (m) => {
    if (m.type === 'reply') { const f = cbs[m.req]; if (f) { delete cbs[m.req]; f(m.data); } return; }
    const h = rn.handlers[m.type]; if (h) h(m);
  };
  rn.esc = (s) => String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  rn.host = (u) => { try { return new URL(u).host; } catch (e) { return u; } };
  rn.favicon = (u) => { try { const x = new URL(u); return (x.protocol === 'http:' || x.protocol === 'https:') && x.hostname !== 'rnav.localhost' ? '/favicon/' + encodeURIComponent(x.origin) : ''; } catch (e) { return ''; } };

  // ------------------------------------------------------------ Icônes (style Lucide, trait 2, currentColor)
  const I = {
    back: '<path d="M19 12H5"/><path d="m12 19-7-7 7-7"/>',
    forward: '<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>',
    reload: '<path d="M21 12a9 9 0 1 1-2.64-6.36L21 8"/><path d="M21 3v5h-5"/>',
    close: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
    home: '<path d="M3 10.5 12 3l9 7.5"/><path d="M5 9.5V20a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V9.5"/><path d="M10 21v-6h4v6"/>',
    star: '<path d="M12 2.5 14.9 8.5l6.6.9-4.8 4.6 1.2 6.5L12 17.4l-5.9 3.1 1.2-6.5-4.8-4.6 6.6-.9z"/>',
    'star-filled': '<path fill="currentColor" d="M12 2.5 14.9 8.5l6.6.9-4.8 4.6 1.2 6.5L12 17.4l-5.9 3.1 1.2-6.5-4.8-4.6 6.6-.9z"/>',
    key: '<circle cx="7.5" cy="15.5" r="4.5"/><path d="M10.7 12.3 21 2"/><path d="m17 6 3 3"/><path d="m14 9 2.5 2.5"/>',
    puzzle: '<path d="M20 12h-1.5a2 2 0 1 0 0 4H20v4h-4v-1.5a2 2 0 1 0-4 0V20H8v-4H6.5a2 2 0 1 1 0-4H8V8h4V6.5a2 2 0 1 1 4 0V8h4z"/>',
    download: '<path d="M12 3v12"/><path d="m7 10 5 5 5-5"/><path d="M5 21h14"/>',
    upload: '<path d="M12 21V9"/><path d="m7 14 5-5 5 5"/><path d="M5 3h14"/>',
    menu: '<circle cx="12" cy="5" r="1" fill="currentColor"/><circle cx="12" cy="12" r="1" fill="currentColor"/><circle cx="12" cy="19" r="1" fill="currentColor"/>',
    sparkle: '<path d="M12 3l2 5.6L19.5 10.5l-5.5 2L12 18l-2-5.5-5.5-2L10 8.6z"/><path d="M19 15.5l.8 2 2 .8-2 .8-.8 2-.8-2-2-.8 2-.8z"/>',
    plus: '<path d="M12 5v14"/><path d="M5 12h14"/>',
    minus: '<path d="M5 12h14"/>',
    folder: '<path d="M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v9.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18.5z"/>',
    'folder-open': '<path d="M3 18.5v-12A1.5 1.5 0 0 1 4.5 5H9l2 2.5h7A1.5 1.5 0 0 1 19.5 9v1.5"/><path d="m3 18.5 2.6-6.9A1.5 1.5 0 0 1 7 10.5h14l-3 8.5a1.5 1.5 0 0 1-1.4 1H4.5A1.5 1.5 0 0 1 3 18.5z"/>',
    'folder-plus': '<path d="M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v9.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18.5z"/><path d="M12 11v6"/><path d="M9 14h6"/>',
    globe: '<circle cx="12" cy="12" r="10"/><path d="M2 12h20"/><path d="M12 2a15.3 15.3 0 0 1 0 20 15.3 15.3 0 0 1 0-20z"/>',
    lock: '<rect x="4" y="11" width="16" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/>',
    unlock: '<rect x="4" y="11" width="16" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 7.8-1.2"/>',
    search: '<circle cx="11" cy="11" r="7"/><path d="m21 21-4.3-4.3"/>',
    settings: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>',
    history: '<path d="M3 12a9 9 0 1 0 2.64-6.36L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l3.5 2"/>',
    bookmark: '<path d="M19 21 12 16l-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z"/>',
    trash: '<path d="M3 6h18"/><path d="M8 6V4h8v2"/><path d="m19 6-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/><path d="M10 11v6"/><path d="M14 11v6"/>',
    edit: '<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>',
    copy: '<rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>',
    eye: '<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>',
    'eye-off': '<path d="M9.9 4.24A10 10 0 0 1 12 4c6.5 0 10 8 10 8a17.6 17.6 0 0 1-2.16 3.19"/><path d="M6.6 6.6A17.4 17.4 0 0 0 2 12s3.5 8 10 8a9.7 9.7 0 0 0 5.4-1.6"/><path d="M14.1 14.1a3 3 0 1 1-4.2-4.2"/><path d="m2 2 20 20"/>',
    check: '<path d="M20 6 9 17l-5-5"/>',
    x: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
    warning: '<path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
    info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
    shield: '<path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/>',
    'shield-off': '<path d="M19.7 14a7 7 0 0 0 .3-2V5l-8-3-3.2 1.2"/><path d="M4.7 4.7 4 5v7c0 6 8 10 8 10a20.3 20.3 0 0 0 5.6-4.4"/><path d="m2 2 20 20"/>',
    camera: '<path d="M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3z"/><circle cx="12" cy="13" r="3.5"/>',
    live: '<circle cx="12" cy="12" r="2"/><path d="M16.24 7.76a6 6 0 0 1 0 8.49"/><path d="M7.76 16.24a6 6 0 0 1 0-8.49"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/><path d="M4.93 19.07a10 10 0 0 1 0-14.14"/>',
    send: '<path d="M22 2 11 13"/><path d="M22 2 15 22l-4-9-9-4z"/>',
    stop: '<rect x="6" y="6" width="12" height="12" rx="2"/>',
    pause: '<path d="M8 5v14"/><path d="M16 5v14"/>',
    play: '<path d="M6 3.5v17l14-8.5z"/>',
    user: '<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>',
    external: '<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>',
    minimize: '<path d="M5 12h14"/>',
    maximize: '<rect x="4" y="4" width="16" height="16" rx="1.5"/>',
    restore: '<rect x="4" y="8" width="12" height="12" rx="1.5"/><path d="M8 8V5.5A1.5 1.5 0 0 1 9.5 4h9A1.5 1.5 0 0 1 20 5.5v9a1.5 1.5 0 0 1-1.5 1.5H16"/>',
    pin: '<path d="M12 17v5"/><path d="M9 10.8V6H8a2 2 0 0 1 0-4h8a2 2 0 0 1 0 4h-1v4.8a2 2 0 0 0 1.1 1.8l1.8.9a2 2 0 0 1 1.1 1.8V17H5v-1.7a2 2 0 0 1 1.1-1.8l1.8-.9A2 2 0 0 0 9 10.8z"/>',
    'chevron-right': '<path d="m9 18 6-6-6-6"/>',
    'chevron-down': '<path d="m6 9 6 6 6-6"/>',
    'chevron-left': '<path d="m15 18-6-6 6-6"/>',
    'chevron-up': '<path d="m18 15-6-6-6 6"/>',
    'chevrons-right': '<path d="m6 17 5-5-5-5"/><path d="m13 17 5-5-5-5"/>',
    sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/>',
    moon: '<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9z"/>',
    palette: '<circle cx="13.5" cy="6.5" r="1" fill="currentColor"/><circle cx="17.5" cy="10.5" r="1" fill="currentColor"/><circle cx="8.5" cy="7.5" r="1" fill="currentColor"/><circle cx="6.5" cy="12.5" r="1" fill="currentColor"/><path d="M12 2a10 10 0 0 0 0 20 2 2 0 0 0 2-2v-.5a2 2 0 0 1 2-2h1.5A4.5 4.5 0 0 0 22 13 10 10 0 0 0 12 2z"/>',
    image: '<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.1-3.1a2 2 0 0 0-2.8 0L6 21"/>',
    update: '<circle cx="12" cy="12" r="10"/><path d="m16 12-4-4-4 4"/><path d="M12 16V8"/>',
    'zoom-in': '<circle cx="11" cy="11" r="7"/><path d="m21 21-4.3-4.3"/><path d="M11 8v6"/><path d="M8 11h6"/>',
    'zoom-out': '<circle cx="11" cy="11" r="7"/><path d="m21 21-4.3-4.3"/><path d="M8 11h6"/>',
    print: '<path d="M6 9V2h12v7"/><path d="M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2"/><rect x="6" y="14" width="12" height="8"/>',
    code: '<path d="m16 18 6-6-6-6"/><path d="m8 6-6 6 6 6"/>',
    link: '<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>',
    file: '<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6"/>',
    grip: '<circle cx="9" cy="5" r="1" fill="currentColor"/><circle cx="15" cy="5" r="1" fill="currentColor"/><circle cx="9" cy="12" r="1" fill="currentColor"/><circle cx="15" cy="12" r="1" fill="currentColor"/><circle cx="9" cy="19" r="1" fill="currentColor"/><circle cx="15" cy="19" r="1" fill="currentColor"/>',
    filter: '<path d="M22 3H2l8 9.46V19l4 2v-8.54z"/>',
    import: '<path d="M12 3v12"/><path d="m8 11 4 4 4-4"/><path d="M8 5H4a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-4"/>',
    export: '<path d="M12 15V3"/><path d="m8 7 4-4 4 4"/><path d="M8 9H4a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-8a2 2 0 0 0-2-2h-4"/>',
    wand: '<path d="M15 4V2"/><path d="M15 16v-2"/><path d="M8 9h2"/><path d="M20 9h2"/><path d="M17.8 11.8 19 13"/><path d="M15 9h.01"/><path d="M17.8 6.2 19 5"/><path d="m3 21 9-9"/><path d="M12.2 6.2 11 5"/>',
    cpu: '<rect x="4" y="4" width="16" height="16" rx="2"/><rect x="9" y="9" width="6" height="6"/><path d="M15 2v2M15 20v2M2 15h2M2 9h2M20 15h2M20 9h2M9 2v2M9 20v2"/>',
    chat: '<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>',
    bot: '<rect x="3" y="8" width="18" height="12" rx="2"/><path d="M12 8V4"/><path d="M9 4h6"/><circle cx="9" cy="14" r="1" fill="currentColor"/><circle cx="15" cy="14" r="1" fill="currentColor"/>',
    text: '<path d="M4 6h16"/><path d="M4 12h16"/><path d="M4 18h10"/>',
    translate: '<path d="m5 8 6 6"/><path d="m4 14 6-6 2-3"/><path d="M2 5h12"/><path d="M7 2h1"/><path d="m22 22-5-10-5 10"/><path d="M14 18h6"/>',
    fullscreen: '<path d="M8 3H5a2 2 0 0 0-2 2v3"/><path d="M21 8V5a2 2 0 0 0-2-2h-3"/><path d="M3 16v3a2 2 0 0 0 2 2h3"/><path d="M16 21h3a2 2 0 0 0 2-2v-3"/>',
    incognito: '<path d="M2 12h20"/><path d="m5 12 1.5-6.3a1 1 0 0 1 1.3-.7L12 6.3l4.2-1.3a1 1 0 0 1 1.3.7L19 12"/><circle cx="7" cy="17" r="3"/><circle cx="17" cy="17" r="3"/><path d="M10 17h4"/>',
    undo: '<path d="M3 7v6h6"/><path d="M21 17a9 9 0 0 0-15-6.7L3 13"/>',
    reset: '<path d="M3 12a9 9 0 1 0 2.64-6.36L3 8"/><path d="M3 3v5h5"/>',
    cookie: '<path d="M12 2a10 10 0 1 0 10 10 4 4 0 0 1-5-5 4 4 0 0 1-5-5"/><path d="M8.5 8.5h.01"/><path d="M16 15.5h.01"/><path d="M12 12h.01"/><path d="M11 17h.01"/><path d="M7 14h.01"/>',
    store: '<path d="M6 2 3 6v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V6l-3-4z"/><path d="M3 6h18"/><path d="M16 10a4 4 0 0 1-8 0"/>',
    'panel-right': '<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M15 3v18"/>',
    power: '<path d="M12 2v10"/><path d="M18.4 6.6a9 9 0 1 1-12.8 0"/>',
    clock: '<circle cx="12" cy="12" r="10"/><path d="M12 6v6l4 2"/>',
    grid: '<rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><rect x="14" y="14" width="7" height="7" rx="1"/>',
    type: '<path d="M4 7V4h16v3"/><path d="M9 20h6"/><path d="M12 4v16"/>',
    tabs: '<rect x="3" y="7" width="18" height="14" rx="2"/><path d="M7 7V5a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>',
    'tab-x': '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="m9.5 9.5 5 5"/><path d="m14.5 9.5-5 5"/>',
    dot: '<circle cx="12" cy="12" r="4" fill="currentColor" stroke="none"/>',
    cloud: '<path d="M17.5 19H9a7 7 0 1 1 6.7-9h1.8a4.5 4.5 0 1 1 0 9z"/>',
    'cloud-off': '<path d="m2 2 20 20"/><path d="M5.78 5.78A7 7 0 0 0 9 19h8.5a4.5 4.5 0 0 0 1.3-.19"/><path d="M21.15 15.5A4.5 4.5 0 0 0 17.5 10h-1.8a7 7 0 0 0-8.1-5.4"/>',
    monitor: '<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8"/><path d="M12 17v4"/>',
    laptop: '<path d="M20 16V7a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v9m16 0H4m16 0 1.3 2.6a1 1 0 0 1-.9 1.4H3.6a1 1 0 0 1-.9-1.4L4 16"/>',
    'log-out': '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><path d="m16 17 5-5-5-5"/><path d="M21 12H9"/>',
    'log-in': '<path d="M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4"/><path d="m10 17 5-5-5-5"/><path d="M15 12H3"/>',
    'user-plus': '<circle cx="9" cy="8" r="4"/><path d="M2 21a7 7 0 0 1 14 0"/><path d="M19 8v6"/><path d="M16 11h6"/>',
    droplet: '<path d="M12 2.7 5.6 10.6a7.5 7.5 0 1 0 12.8 0z"/>',
    sliders: '<path d="M4 21v-7"/><path d="M4 10V3"/><path d="M12 21v-9"/><path d="M12 8V3"/><path d="M20 21v-5"/><path d="M20 12V3"/><path d="M2 14h4"/><path d="M10 8h4"/><path d="M18 16h4"/>',
    zap: '<path d="M13 2 3 14h9l-1 8 10-12h-9z"/>',
    snowflake: '<path d="M12 2v20"/><path d="M2 12h20"/><path d="m4.9 4.9 14.2 14.2"/><path d="m19.1 4.9-14.2 14.2"/><path d="m9 4 3 3 3-3"/><path d="m9 20 3-3 3 3"/><path d="m4 9 3 3-3 3"/><path d="m20 9-3 3 3 3"/>',
    layers: '<polygon points="12 2 2 7 12 12 22 7 12 2"/><polyline points="2 17 12 22 22 17"/><polyline points="2 12 12 17 22 12"/>',
    archive: '<rect x="2" y="4" width="20" height="5" rx="1"/><path d="M4 9v9a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9"/><path d="M10 13h4"/>',
    discord: '<path d="M18.9 5.3a15.8 15.8 0 0 0-3.9-1.2l-.5 1a14.4 14.4 0 0 0-5 0l-.5-1a15.8 15.8 0 0 0-3.9 1.2C2.6 9 1.9 12.6 2.2 16.2a16 16 0 0 0 4.8 2.4l1-1.6a10 10 0 0 1-1.6-.8l.4-.3a11.3 11.3 0 0 0 10.4 0l.4.3a10 10 0 0 1-1.6.8l1 1.6a16 16 0 0 0 4.8-2.4c.4-4.2-.7-7.8-2.9-10.9z"/><circle cx="9" cy="13" r="1.2" fill="currentColor"/><circle cx="15" cy="13" r="1.2" fill="currentColor"/>',
    refresh: '<path d="M3 12a9 9 0 0 1 15-6.7L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-15 6.7L3 16"/><path d="M3 21v-5h5"/>',
    rnav: '<circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="4"/><path d="M12 2v6"/><path d="m20.7 17-5.2-3"/><path d="m3.3 17 5.2-3"/>',
  };
  rn.ICONS = I;
  rn.icon = (name, size = 16) => {
    const p = I[name] || I.dot;
    return '<svg class="rn-ic" xmlns="http://www.w3.org/2000/svg" width="' + size + '" height="' + size + '" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">' + p + '</svg>';
  };
  /** Data-URL d'une icône (pour <img>), couleur explicite. */
  rn.iconUrl = (name, color = '#9aa0a6') => 'data:image/svg+xml,' + encodeURIComponent(rn.icon(name, 24).replace('currentColor', color).replace(/currentColor/g, color));
  /** Icône d'une page interne rnav://… */
  rn.pageIcon = (u) => {
    const m = String(u || '').match(/^(?:rnav:\/\/|http:\/\/rnav\.localhost\/)(?:localhost\/)?([a-z-]*)/);
    const p = m ? m[1] : '';
    return ({ settings: 'settings', history: 'history', sessions: 'archive', bookmarks: 'bookmark', passwords: 'key', downloads: 'download', extensions: 'puzzle', about: 'info', 'ai-settings': 'sparkle' })[p] || 'rnav';
  };
  function paint(el) {
    const n = el.getAttribute('data-icon');
    if (el.__rnIc === n + (el.getAttribute('data-size') || '')) return;
    el.__rnIc = n + (el.getAttribute('data-size') || '');
    el.innerHTML = rn.icon(n, +el.getAttribute('data-size') || 16);
  }
  rn.paintIcons = (root) => {
    root = root || document;
    if (root.nodeType === 1 && root.hasAttribute('data-icon')) paint(root);
    if (root.querySelectorAll) root.querySelectorAll('[data-icon]').forEach(paint);
  };
  function watch() {
    rn.paintIcons(document);
    new MutationObserver((ms) => {
      for (const m of ms) {
        if (m.type === 'attributes') paint(m.target);
        else m.addedNodes.forEach((n) => { if (n.nodeType === 1) rn.paintIcons(n); });
      }
    }).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['data-icon', 'data-size'] });
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', watch); else watch();

  /** Pastille colorée avec l'initiale du site, quand il n'a pas d'icône. */
  rn.letterIcon = (u) => {
    let h = String(u || '');
    try { h = new URL(h).hostname; } catch (e) {}
    h = h.replace(/^www\./, '');
    let n = 0;
    for (const ch of h) n = (n * 31 + ch.charCodeAt(0)) >>> 0;
    const l = (h.match(/[a-z0-9]/i) || ['?'])[0].toUpperCase();
    return 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24" rx="6" fill="hsl(' + (n % 360) + ',62%,46%)"/><text x="12" y="16.5" font-family="Segoe UI,sans-serif" font-size="13" font-weight="700" text-anchor="middle" fill="#fff">' + l + '</text></svg>');
  };

  // ------------------------------------------------------------ Thèmes
  rn.THEMES = [
    { id: 'system', name: 'Système', mode: 'auto', colors: ['#202124', '#ffffff', '#8ab4f8'] },
    { id: 'dark', name: 'Sombre', mode: 'dark', colors: ['#1c1d21', '#2c2e34', '#a8c7fa'] },
    { id: 'light', name: 'Clair', mode: 'light', colors: ['#dde3ed', '#ffffff', '#0b57d0'] },
    { id: 'emerald', name: 'Émeraude', mode: 'dark', colors: ['#0a1c15', '#12291f', '#34d399'] },
    { id: 'ruby', name: 'Rubis', mode: 'dark', colors: ['#1f0a10', '#2c1018', '#fb7185'] },
    { id: 'diamond', name: 'Diamant', mode: 'light', colors: ['#dfe9f3', '#f7fbff', '#1f6fae'] },
    { id: 'sapphire', name: 'Saphir', mode: 'dark', colors: ['#0a1530', '#102044', '#60a5fa'] },
    { id: 'amethyst', name: 'Améthyste', mode: 'dark', colors: ['#170c2a', '#23143d', '#c084fc'] },
    { id: 'gold', name: 'Or', mode: 'dark', colors: ['#0b0a07', '#16140e', '#e5b647'] },
  ];
  const mq = window.matchMedia ? matchMedia('(prefers-color-scheme: light)') : null;
  // Couleur au choix : « c:#rrggbb:d » ou « c:#rrggbb:l ».
  rn.CUSTOM = /^c:(#[0-9a-f]{6}):([dl])$/i;
  rn.COLORS = ['#1a73e8', '#00897b', '#2e7d32', '#f9a825', '#ef6c00', '#d93025', '#c2185b', '#8e24aa', '#5e35b1', '#546e7a', '#795548', '#111111'];
  function customVars(c, light) {
    const mix = (p, base) => 'color-mix(in srgb,' + c + ' ' + p + '%,' + base + ')';
    const b = light ? '#ffffff' : '#101114';
    return {
      frame: mix(light ? 26 : 34, b), toolbar: mix(light ? 9 : 19, b), 'tab-active': mix(light ? 9 : 19, b),
      'tab-hover': mix(light ? 17 : 27, b), omni: mix(light ? 17 : 9, b), 'omni-focus': mix(light ? 3 : 13, b),
      text: light ? '#202124' : '#eef0f3', muted: light ? '#54585e' : mix(18, '#b4b9c0'),
      accent: light ? mix(72, '#000000') : mix(52, '#ffffff'), 'accent-text': light ? '#ffffff' : '#111214',
      border: mix(light ? 30 : 42, b), hover: light ? 'rgba(0,0,0,.07)' : 'rgba(255,255,255,.09)',
      card: mix(light ? 5 : 21, b), card2: mix(light ? 13 : 28, b), input: mix(light ? 14 : 10, b),
      scroll: mix(45, b), danger: light ? '#d93025' : '#f28b82', ok: light ? '#188038' : '#81c995',
      shadow: light ? '0 4px 16px rgba(0,0,0,.18)' : '0 4px 16px rgba(0,0,0,.5)',
    };
  }
  let customKeys = [];
  rn.themePref = 'dark';
  rn.resolveTheme = (t) => {
    if (rn.CUSTOM.test(t || '')) return 'custom';
    if (t === 'system') return mq && mq.matches ? 'light' : 'dark';
    return rn.THEMES.some((x) => x.id === t && x.id !== 'system') ? t : 'dark';
  };
  rn.theme = (t) => {
    rn.themePref = t || 'dark';
    const id = rn.resolveTheme(rn.themePref);
    const custom = rn.CUSTOM.exec(rn.themePref);
    const mode = custom ? (custom[2].toLowerCase() === 'l' ? 'light' : 'dark') : (rn.THEMES.find((x) => x.id === id) || {}).mode || 'dark';
    const el = document.documentElement;
    customKeys.forEach((k) => el.style.removeProperty(k));
    customKeys = [];
    if (custom) {
      for (const [k, v] of Object.entries(customVars(custom[1], mode === 'light'))) {
        el.style.setProperty('--' + k, v);
        customKeys.push('--' + k);
      }
    }
    el.setAttribute('data-theme', id);
    el.setAttribute('data-mode', mode);
    el.style.colorScheme = mode;
    rn.themeMode = mode;
    if (rn.glassPref) rn.glass(rn.glassPref);
    if (rn.onTheme) try { rn.onTheme(id, mode); } catch (e) {}
  };
  if (mq && mq.addEventListener) mq.addEventListener('change', () => { if (rn.themePref === 'system') rn.theme('system'); });

  // ------------------------------------------------------------ Liquid Glass
  const GLASS_TINT = {
    dark: '36,38,44', light: '255,255,255', emerald: '14,42,30', ruby: '46,16,25',
    diamond: '240,248,255', sapphire: '15,32,68', amethyst: '34,19,62', gold: '28,24,14',
  };
  function hexToRgb(h) {
    if (!/^#[0-9a-f]{6}$/i.test(h || '')) return '';
    const v = h.slice(1);
    return [parseInt(v.slice(0, 2), 16), parseInt(v.slice(2, 4), 16), parseInt(v.slice(4, 6), 16)].join(',');
  }
  /** Sélecteur « couleur du navigateur » (pastilles, couleur libre, clair/sombre). */
  rn.colorPicker = (box, current, onPick) => {
    let [, color, m] = rn.CUSTOM.exec(current || '') || [null, '', 'd'];
    const sel = color.toLowerCase();
    const dot = 'width:28px;height:28px;border-radius:50%;cursor:pointer;padding:0;border:2px solid transparent;';
    box.textContent = '';
    const row = document.createElement('div');
    row.style.cssText = 'display:flex;flex-wrap:wrap;gap:8px;align-items:center';
    const pick = (c, md) => onPick('c:' + c.toLowerCase() + ':' + md);
    rn.COLORS.forEach((c) => {
      const b = document.createElement('button');
      b.type = 'button'; b.title = c;
      b.style.cssText = dot + 'background:' + c + (sel === c ? ';border-color:var(--text);box-shadow:0 0 0 2px var(--accent)' : '');
      b.onclick = () => pick(c, m);
      row.appendChild(b);
    });
    const free = document.createElement('input');
    free.type = 'color'; free.title = 'Autre couleur'; free.value = color || '#1a73e8';
    free.style.cssText = 'width:36px;height:30px;padding:0;border:0;background:none;cursor:pointer';
    free.onchange = () => pick(free.value, m);
    row.appendChild(free);
    box.appendChild(row);
    const modes = document.createElement('div');
    modes.style.cssText = 'display:flex;gap:6px;margin-top:8px';
    [['d', 'Sombre'], ['l', 'Clair']].forEach(([id, name]) => {
      const b = document.createElement('button');
      b.type = 'button'; b.className = 'btn' + (sel && m === id ? ' primary' : ''); b.textContent = name;
      b.onclick = () => pick(color || '#1a73e8', id);
      modes.appendChild(b);
    });
    box.appendChild(modes);
  };

  rn.glassPref = null;
  rn.glass = (g) => {
    rn.glassPref = g && typeof g === 'object' ? g : { enabled: false };
    const el = document.documentElement;
    if (!rn.glassPref.enabled) {
      el.removeAttribute('data-glass');
      return;
    }
    const id = rn.resolveTheme(rn.themePref || 'dark');
    const op = Math.max(20, Math.min(95, +(rn.glassPref.opacity ?? 72))) / 100;
    const blur = Math.max(4, Math.min(40, +(rn.glassPref.blur ?? 22)));
    const sat = Math.max(100, Math.min(220, +(rn.glassPref.saturation ?? 165)));
    const glow = Math.max(0, Math.min(60, +(rn.glassPref.border_glow ?? 26))) / 100;
    const rgb = hexToRgb(rn.glassPref.tint) || GLASS_TINT[id] || '36,38,44';
    el.setAttribute('data-glass', 'on');
    el.style.setProperty('--g-op', op.toFixed(2));
    el.style.setProperty('--g-blur', blur + 'px');
    el.style.setProperty('--g-sat', sat + '%');
    el.style.setProperty('--g-glow', glow.toFixed(2));
    el.style.setProperty('--g-tint-rgb', rgb);
  };

  /** Copie dans le presse-papiers (API moderne puis repli). */
  rn.copy = async (text) => {
    try { await navigator.clipboard.writeText(text); return true; } catch (e) {}
    const t = document.createElement('textarea');
    t.value = text; t.style.cssText = 'position:fixed;left:-9999px;top:0';
    document.body.appendChild(t); t.select();
    let ok = false; try { ok = document.execCommand('copy'); } catch (e) {}
    t.remove(); return ok;
  };

  document.addEventListener('keydown', (e) => {
    const k = (e.ctrlKey ? 'Ctrl+' : '') + (e.shiftKey ? 'Shift+' : '') + (e.altKey ? 'Alt+' : '') + (e.ctrlKey && /^Digit[1-9]$/.test(e.code) ? e.code.slice(5) : e.key.length === 1 ? e.key.toUpperCase() : e.key);
    const keys = ['Ctrl+T','Ctrl+W','Ctrl+Shift+T','Ctrl+Tab','Ctrl+Shift+Tab','Ctrl+L','Alt+D','F6','Ctrl+D','Ctrl+H','Ctrl+J','Ctrl+Shift+B','Ctrl+Shift+N','Ctrl+N','Alt+ArrowLeft','Alt+ArrowRight','F11','Ctrl+Shift+A','Ctrl+E','Ctrl+Shift+O','Ctrl+Shift+Delete','Alt+Home','Ctrl+PageDown','Ctrl+PageUp','Ctrl+1','Ctrl+2','Ctrl+3','Ctrl+4','Ctrl+5','Ctrl+6','Ctrl+7','Ctrl+8','Ctrl+9'];
    if (rn.noShortcuts && rn.noShortcuts(e, k)) return;
    if (keys.includes(k)) { e.preventDefault(); rn.post({ cmd: 'key', k }); }
  }, true);
})(window.rn);
