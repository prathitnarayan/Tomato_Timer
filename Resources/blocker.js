// Watches the tabs of one browser and sends away any that show a blocked page.
// main.swift runs one copy per open browser, only while blocking is on:
//   osascript -l JavaScript blocker.js <browser id> '{"sites":["reels"],"extra":["x.com"]}'
// It looks at tab addresses (and pauses Instagram videos where the browser allows it).
// Nothing is stored or sent anywhere.
const SITES = {
  // Only the short videos. Instagram chats and YouTube itself stay open.
  reels: { name: 'Instagram Reels', hosts: ['instagram.com'], path: /(^|\/)reels?(\/|$)/, to: 'https://www.instagram.com/direct/inbox/', pause: true },
  shorts: { name: 'YouTube Shorts', hosts: ['youtube.com'], path: /^\/shorts(\/|$)/, to: 'https://www.youtube.com/' },
  more: [
    { name: 'Facebook Reels', hosts: ['facebook.com'], path: /(^|\/)reels?(\/|$)/, to: 'https://www.facebook.com/messages/' },
    { name: 'Snapchat Spotlight', hosts: ['snapchat.com'], path: /^\/spotlight(\/|$)/, to: 'https://www.snapchat.com/web' },
    { name: 'TikTok', hosts: ['tiktok.com'] },
  ],
  netflix: { name: 'Netflix', hosts: ['netflix.com'] },
  prime: { name: 'Prime Video', hosts: ['primevideo.com'], amazon: ['/gp/video', '/amazon-video', '/prime-video'] }, // shopping stays open
  hotstar: { name: 'JioHotstar', hosts: ['hotstar.com', 'jiohotstar.com'] },
};
// Stops any video playing in the page. Returns how many it stopped.
const PAUSE = "(()=>{let n=0;for(const v of document.querySelectorAll('video'))if(!v.paused){v.pause();n++}return n})()";

function parse(url) {
  const m = /^https?:\/\/(?:[^\/?#@]*@)?([^\/?#:]+)(?::\d+)?([^?#]*)/i.exec(url || '');
  return m && { host: m[1].toLowerCase(), path: m[2].toLowerCase() };
}

// What to do with a tab: { name, to } to send it away, { name, pause } to stop its videos, or null.
function verdict(url, rules) {
  const u = parse(url);
  if (!u) return null;
  const under = h => u.host === h || u.host.endsWith('.' + h);
  for (const key of rules.sites) {
    for (const s of [].concat(SITES[key] || [])) {
    if (s.hosts.some(under)) {
      if (!s.path || s.path.test(u.path)) return { name: s.name, to: s.to || 'about:blank' };
      if (s.pause && !u.path.startsWith('/direct')) return { name: 'Instagram videos', pause: true };
      continue;
    }
    if (s.amazon && /(^|\.)amazon\.[a-z.]+$/.test(u.host) && s.amazon.some(p => u.path.includes(p))) return { name: s.name, to: 'about:blank' };
    }
  }
  const site = rules.extra.find(under);
  return site ? { name: site, to: 'about:blank' } : null;
}

let jsOffUntil = 0, toldNoJs = false;
function pause(browser, isSafari, tab) {
  if (Date.now() < jsOffUntil) return 0;
  try {
    return (isSafari ? browser.doJavaScript(PAUSE, { in: tab }) : tab.execute({ javascript: PAUSE })) || 0;
  } catch (e) {
    if (e.errorNumber === -1743) throw e;
    jsOffUntil = Date.now() + 60000; // "Allow JavaScript from Apple Events" is off: try again in a minute
    if (!toldNoJs) { toldNoJs = true; console.log('nojs'); }
    return 0;
  }
}

function sweep(browser, isSafari, rules) {
  const hits = [];
  for (const win of browser.windows()) {
    let urls;
    try { urls = win.tabs.url(); } catch (e) {
      if (e.errorNumber === -1743) throw e;
      continue; // a window with no tabs, such as Settings
    }
    urls.forEach((url, i) => {
      const v = verdict(url, rules);
      if (!v) return;
      if (v.pause) { if (pause(browser, isSafari, win.tabs[i]) > 0) hits.push(v.name); return; }
      win.tabs[i].url = v.to;
      hits.push(v.name);
    });
  }
  return hits;
}

function run(argv) {
  const browser = Application(argv[0]), rules = JSON.parse(argv[1]), isSafari = /safari/i.test(argv[0]);
  ObjC.import('unistd');
  while (browser.running() && $.getppid() !== 1) { // stops if the browser or Tomato Timer closes
    try {
      for (const name of sweep(browser, isSafari, rules)) console.log('hit ' + name);
    } catch (e) {
      if (e.errorNumber === -1743) { console.log('denied'); return; } // permission was refused
    }
    delay(0.7);
  }
}
