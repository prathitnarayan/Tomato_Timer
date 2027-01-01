// Runs just before Resources/bridge.js, which is shared with the Mac app.
// It gives bridge.js the message pipe it expects and adds what Windows needs in the page:
// window edges you can pull, Ctrl shortcuts, and the countdown drawn on the tray icon.
(() => {
  const send = o => window.ipc.postMessage(JSON.stringify(o));
  const post = (name, arg) => send({ id: 0, name, arg: JSON.stringify(arg ?? null) });
  const keys = {};
  window.webkit = { messageHandlers: { mac: { postMessage(o) {
    if (o.name === 'menu') { // no menu bar on Windows, so keep only its shortcuts
      for (const g of JSON.parse(o.arg)) for (const m of g.submenu || []) if (m.accelerator) keys[m.accelerator.replace('CmdOrCtrl+', '').toLowerCase()] = m.id;
      setTimeout(() => window.mac.reply(o.id, null)); return;
    }
    if (o.name === 'tray') { const t = JSON.parse(o.arg); t.icon = trayIcon(t.title); o = { ...o, arg: JSON.stringify(t) }; }
    send(o);
  } } } };

  addEventListener('keydown', e => {
    if (!e.ctrlKey || e.altKey || e.metaKey || e.repeat) return;
    const id = keys[(e.shiftKey ? 'shift+' : '') + (e.key === 'Enter' ? 'return' : e.key.toLowerCase())];
    if (id) { e.preventDefault(); e.stopImmediatePropagation(); window.mac.click(id); }
  }, true);

  // The tray has no room for text, so the minutes left go on the icon (seconds in the last minute).
  let last = '', pixels = null;
  function trayIcon(title) {
    const [m, s] = (title || '').split(':').map(Number), n = title ? String(m || s) : '';
    const skin = getComputedStyle(document.documentElement).getPropertyValue('--skin').trim() || '#d93220', key = n + skin;
    if (key === last) return null; // unchanged
    last = key;
    const c = document.createElement('canvas'), x = c.getContext('2d'); c.width = c.height = 32;
    x.save(); x.scale(32 / 54, 32 / 54); x.translate(-3, n ? -5 : -1);
    x.fillStyle = skin; x.fill(new Path2D('M30 11C14 6 3 16 4 31c1 15 12 22 26 22s25-7 26-22C57 16 46 6 30 11z'));
    if (!n) { x.fillStyle = '#2f6b2a'; x.fill(new Path2D('M30 13c-4-5-9-5-13-3 4 0 6 2 7 6 3-1 5-1 6 3 1-4 3-4 6-3 1-4 3-6 7-6-4-2-9-2-13 3 0-4 1-7 3-9l-3-1c-2 3-1 6 0 10z')); }
    x.restore();
    if (n) {
      x.fillStyle = document.documentElement.dataset.mode === 'long' ? '#33210a' : '#fff'; x.textAlign = 'center'; x.textBaseline = 'alphabetic';
      x.font = `700 ${n.length > 2 ? 16 : 22}px "Segoe UI", Gabarito, sans-serif`; x.fillText(n, 16, n.length > 2 ? 22 : 24);
    }
    let out = ''; for (const b of x.getImageData(0, 0, 32, 32).data) out += String.fromCharCode(b);
    return btoa(out);
  }

  // The window has no frame, so the page watches its own edges.
  const EDGE = 6, root = document.documentElement;
  const edge = e => (e.clientY < EDGE ? 'n' : e.clientY >= innerHeight - EDGE ? 's' : '') + (e.clientX < EDGE ? 'w' : e.clientX >= innerWidth - EDGE ? 'e' : '');
  addEventListener('mousemove', e => { const d = e.buttons ? '' : edge(e); if (root.dataset.edge !== d) root.dataset.edge = d; }, true);
  addEventListener('mouseout', e => { if (!e.relatedTarget) root.dataset.edge = ''; }, true);
  addEventListener('mousedown', e => {
    const d = edge(e);
    if (e.button === 0 && d) { e.preventDefault(); e.stopImmediatePropagation(); post('resize', d); }
  }, true);
  addEventListener('dragover', e => e.preventDefault()); addEventListener('drop', e => e.preventDefault());

  addEventListener('DOMContentLoaded', () => {
    const s = document.createElement('style');
    s.textContent = `*{app-region:none!important;-webkit-app-region:none!important}
html.glass:not(.mini) .bar{padding:8px 12px 0 16px}
html.glass:not(.mini) #bMini:not([hidden]),html.glass:not(.mini) #bHide:not([hidden]){display:grid!important}
html[data-edge=n] *,html[data-edge=s] *{cursor:ns-resize!important}html[data-edge=e] *,html[data-edge=w] *{cursor:ew-resize!important}
html[data-edge=nw] *,html[data-edge=se] *{cursor:nwse-resize!important}html[data-edge=ne] *,html[data-edge=sw] *{cursor:nesw-resize!important}`;
    document.head.append(s);
  });
})();
