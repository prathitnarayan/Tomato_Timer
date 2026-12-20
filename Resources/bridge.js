// Runs before the page loads. It gives the page the Mac features it asks for
// (window, menu bar, alerts, shortcuts) by passing messages to main.swift.
(() => {
  const calls = new Map(); let n = 0;
  const post = (name, arg) => webkit.messageHandlers.mac.postMessage({ id: 0, name, arg: JSON.stringify(arg ?? null) });
  const ask = (name, arg) => new Promise((ok, no) => {
    const id = ++n; calls.set(id, { ok, no });
    webkit.messageHandlers.mac.postMessage({ id, name, arg: JSON.stringify(arg ?? null) });
  });
  const clicks = {}; let onBlock = null;
  // Menu items carry functions. Keep those here and send Swift only an id.
  const pack = (items, key) => items.map((m, i) => {
    const id = key + '.' + i, { click, submenu, ...rest } = m;
    if (click) clicks[id] = click;
    return { ...rest, id, submenu: submenu && pack(submenu, id) };
  });
  window.mac = {
    reply(id, value, error) { const c = calls.get(id); calls.delete(id); if (c) error ? c.no(new Error(error)) : c.ok(value); },
    click(id) { clicks[id]?.(); },
    blocked(kind, name) { onBlock?.(kind, name); },
    tick() { worker?.onmessage?.(); },
  };
  // Swift drives the clock, so it keeps going while the window is hidden.
  let worker = null;
  window.Worker = function () { worker = this; };

  // Saved data lives in a JSON file. Load it into the page, then mirror each change back.
  try {
    for (const [k, v] of Object.entries(window.__saved || {})) localStorage.setItem(k, v);
    const set = Storage.prototype.setItem;
    Storage.prototype.setItem = function (k, v) { post('save', { key: String(k), value: String(v) }); return set.call(this, k, v); };
  } catch {}

  // Drag the window by its bar, or by anywhere on the glass widget.
  addEventListener('mousedown', e => {
    if (e.button === 0 && e.target.closest?.('.bar,#mini') && !e.target.closest('button,input,a')) { e.preventDefault(); post('drag'); }
  }, true);
  addEventListener('contextmenu', e => { if (!/INPUT/.test(e.target.tagName)) e.preventDefault(); });

  const granted = { overlay: 'granted', 'menu-bar': 'granted', notifications: 'granted', shortcuts: 'granted' };
  const desktop = {
    permissions: { state: async () => granted, request: async () => granted, manage: () => ask('manage') },
    window: {
      setOptions: o => ask('options', o), place: p => ask('place', p), getBounds: () => ask('bounds'),
      setBounds: b => ask('setBounds', b), show: () => ask('show'), hide: () => ask('hide'),
      setVisibleOnAllWorkspaces: (all, o) => ask('spaces', { full: !!o?.visibleOnFullScreen }),
    },
    Menu: { setApplicationMenu: t => ask('menu', pack(t, 'app')) },
    app: { dock: { setIcon: async () => ({ written: true }) } },
    globalShortcut: { register: (keys, fn) => { clicks['key.' + keys] = fn; return ask('shortcut', keys); } },
    notification: { show: o => ask('notify', o.body) },
    music: { state: () => ask('music'), cmd: (app, action) => ask('musicCmd', { app, action }), open: id => ask('musicOpen', id) },
    blocker: { set: o => ask('block', o), listen: fn => { onBlock = fn; } },
    tray: { set: t => ask('tray', { ...t, menu: pack(t.menu || [], 'tray') }) },
  };
  window.claude = { use: async name => name === 'desktop' ? desktop : name === 'downloads' ? { save: f => ask('export', f) } : null };
})();
