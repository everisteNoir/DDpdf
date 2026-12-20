'use strict';
const $ = (id) => document.getElementById(id);
const worker = new Worker('worker.js');
const pending = new Map();
let seq = 0;
function call(type, data = {}, transfer = []) {
  return new Promise((resolve) => {
    const id = ++seq;
    pending.set(id, resolve);
    worker.postMessage({ type, seq: id, ...data }, transfer);
  });
}

const SUN = '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="5"/><path d="M12 1.5v3M12 19.5v3M1.5 12h3M19.5 12h3M4.6 4.6l2.1 2.1M17.3 17.3l2.1 2.1M4.6 19.4l2.1-2.1M17.3 6.7l2.1-2.1"/></svg>';
const SUN_FILLED = '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="5" fill="currentColor"/><path d="M12 1.5v3M12 19.5v3M1.5 12h3M19.5 12h3M4.6 4.6l2.1 2.1M17.3 17.3l2.1 2.1M4.6 19.4l2.1-2.1M17.3 6.7l2.1-2.1"/></svg>';
const PAGE_BG = ['#B9B9BE', '#0A0A0C', '#d9d3c0', '#000'];
const settings = Object.assign({ mode: 1, zoom: 0 }, JSON.parse(localStorage.getItem('ddpdf-web') || '{}'));
const save = () => localStorage.setItem('ddpdf-web', JSON.stringify(settings));

const GAP = 12;
let TOP = 64; // room under the floating bar (read from --top in layout)
let crop = { l: 0, r: 1 }; // the text block as shares of the page width, margins left out
let sizes = [];
let pageEls = [];
let tops = []; // where each page starts inside the scroll area
const rendered = new Map(); // page -> "width:mode" key of what its canvas shows
let visible = new Set();
let busy = false;
let generation = 0;
let searchSeq = 0;
let labels = []; // the label of each page (i, ii, 12L …), from the file
let attachments = []; // the files embedded in the document

// ---- layout -------------------------------------------------------------
// zoom 0 fits the text block to the screen, -1 fits the whole page, above 0 is
// a fixed width. The margins are only hidden (the page is cut by its frame);
// the canvas is the whole page, so nothing extra is drawn.
const shown = () => (settings.zoom === -1 ? { l: 0, r: 1 } : crop);
function cssWidth() {
  const room = $('scroll').clientWidth - (innerWidth <= 640 ? 8 : 24);
  if (!sizes.length) return room;
  const widest = Math.max(...sizes.map((s) => s[0]));
  const { l, r } = shown();
  const span = r - l;
  const fit = Math.min(room, widest * 1.5) / span;
  return Math.max(120, settings.zoom > 0 ? settings.zoom : fit);
}
// A page with something in the margins that were cut (a wide figure, a table, a
// full-bleed cover) keeps it: it gets a frame of its own, and if that is wider
// than the screen the whole page is drawn smaller to fit. Nothing is ever lost.
const wide = new Map(); // page -> { l, r }
function layout(reset = true) {
  TOP = parseInt(getComputedStyle(document.documentElement).getPropertyValue('--top'), 10) || 64;
  const width = cssWidth();
  const room = $('scroll').clientWidth - (innerWidth <= 640 ? 8 : 24);
  const widest = Math.max(...sizes.map((s) => s[0]));
  heights = [];
  sizes.forEach(([w, h], i) => {
    const el = pageEls[i];
    const { l, r } = settings.zoom === -1 ? { l: 0, r: 1 } : wide.get(i) || crop;
    let full = (width * w) / widest;
    let tall = (width * h) / widest;
    if (wide.has(i) && settings.zoom <= 0 && full * (r - l) > room) {
      const k = room / (full * (r - l));
      full *= k;
      tall *= k;
    }
    heights.push(tall);
    el.style.width = `${full * (r - l)}px`;
    el.style.height = `${tall}px`;
    const inner = el.firstChild;
    inner.style.width = `${full}px`;
    inner.style.height = `${tall}px`;
    inner.style.left = `${-full * l}px`;
    inner.style.setProperty('--k', full / w); // pixels to a point of the page
  });
  let y = TOP;
  tops = heights.map((tall) => {
    const top = y;
    y += tall + GAP;
    return top;
  });
  showZoom();
  if (reset) invalidate();
  else pump();
}
let heights = [];
// After a page is drawn: is there ink in the margins that are cut? Then that
// page alone shows them.
function keepMargins(page, canvas) {
  if (settings.zoom === -1 || wide.has(page)) return;
  const w = canvas.width;
  const h = canvas.height;
  const left = Math.floor(crop.l * w);
  const right = Math.ceil(crop.r * w);
  if (w < 100 || (left < 1 && right >= w)) return;
  const context = canvas.getContext('2d');
  const bg = (() => { const d = context.getImageData(0, 0, 1, 1).data; return d[0] * 0.3 + d[1] * 0.59 + d[2] * 0.11; })();
  const need = Math.max(2, Math.floor(h * 0.002));
  const inkIn = (x0, x1) => {
    if (x1 <= x0) return [];
    const band = x1 - x0;
    const d = context.getImageData(x0, 0, band, h).data;
    const cols = new Uint16Array(band);
    for (let y = 0; y < h; y += 2) {
      for (let x = 0; x < band; x++) {
        const i = (y * band + x) * 4;
        if (Math.abs(d[i] * 0.3 + d[i + 1] * 0.59 + d[i + 2] * 0.11 - bg) > 60) cols[x]++;
      }
    }
    return cols.map((c) => c >= need);
  };
  const leftInk = inkIn(0, left);
  const rightInk = inkIn(right, w);
  const first = leftInk.indexOf(1);
  const last = rightInk.lastIndexOf(1);
  if (first < 0 && last < 0) return;
  wide.set(page, {
    l: first < 0 ? crop.l : Math.max(0, first / w - 0.01),
    r: last < 0 ? crop.r : Math.min(1, (right + last + 1) / w + 0.01),
  });
  keepPage(() => layout(false));
}
function invalidate() {
  generation++;
  rendered.clear();
  pump();
}
function applyMode() {
  document.documentElement.style.setProperty('--canvas', PAGE_BG[settings.mode]);
  // Dark text on the light grounds (Original, Warm paper), the soft grey on the dark ones.
  document.documentElement.style.setProperty('--ink', settings.mode === 0 || settings.mode === 2 ? '#27272A' : '#A1A1AA');
  markMenu('modemenu', settings.mode);
  // A sun with rays: hollow centre while the page is shown dark, filled centre while light.
  $('modebtn').innerHTML = settings.mode === 1 || settings.mode === 3 ? SUN : SUN_FILLED;
  pageEls.forEach((el) => (el.style.background = settings.mode ? PAGE_BG[settings.mode] : '#fff'));
}

// ---- rendering (one request at a time, nearest to the viewport first) ----
function wanted() {
  const middle = $('scroll').scrollTop + $('scroll').clientHeight / 2;
  return [...visible].sort((a, b) => Math.abs(centre(a) - middle) - Math.abs(centre(b) - middle));
}
const centre = (i) => tops[i] + pageEls[i].offsetHeight / 2;

// Pages far from the screen give their pixels back, so a long document does
// not keep every page it has shown in memory.
function evict() {
  const middle = $('scroll').scrollTop + $('scroll').clientHeight / 2;
  const reach = $('scroll').clientHeight * 4;
  for (const page of [...rendered.keys()]) {
    if (Math.abs(centre(page) - middle) > reach) {
      pageEls[page].firstChild.firstChild.width = 0;
      rendered.delete(page);
    }
  }
}

async function pump() {
  for (const page of visible) {
    ensureHighlights(page);
    ensureLinks(page);
    ensureText(page);
  }
  if (busy) return;
  evict();
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  for (const page of wanted()) {
    const el = pageEls[page];
    const width = Math.min(Math.round(el.firstChild.clientWidth * dpr), 2400);
    const key = `${width}:${settings.mode}`;
    if (rendered.get(page) === key) continue;
    busy = true;
    const started = generation;
    const t0 = performance.now();
    const reply = await call('render', { page, width, mode: settings.mode });
    busy = false;
    if (reply.pixels && started === generation) {
      const canvas = el.firstChild.firstChild;
      canvas.width = reply.width;
      canvas.height = reply.pixels.byteLength / 4 / reply.width;
      canvas.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(reply.pixels), reply.width), 0, 0);
      rendered.set(page, key);
      sampleMargins(page, canvas);
      keepMargins(page, canvas);
      $('status').textContent = `page ${page + 1}: ${Math.round(performance.now() - t0)} ms`;
    }
    return pump();
  }
}

const observer = new IntersectionObserver(
  (entries) => {
    for (const entry of entries) {
      const i = pageEls.indexOf(entry.target);
      entry.isIntersecting ? visible.add(i) : visible.delete(i);
    }
    pump();
  },
  { root: $('scroll'), rootMargin: '150% 0px' },
);

// ---- opening ------------------------------------------------------------
let saved = null; // the open file, for the Save button
// A file that needs a password: ask for it here. It goes to the engine in this
// page and nowhere else, and is not kept.
let asking = null; // { blob, name }
function askPassword(blob, name, wrong) {
  asking = { blob, name };
  $('passmsg').textContent = wrong ? 'That password did not work. Try again.' : `“${name}” is password-protected.`;
  $('passbox').hidden = false;
  $('passinput').value = '';
  $('passinput').focus();
}
function closePassword() {
  asking = null;
  $('passbox').hidden = true;
  $('passinput').value = '';
}
$('passbox').onsubmit = async (e) => {
  e.preventDefault();
  if (!asking) return;
  const { blob, name } = asking;
  const word = $('passinput').value;
  closePassword();
  openBytes(new Uint8Array(await blob.arrayBuffer()), name, word);
};
$('passcancel').onclick = () => { closePassword(); $('status').textContent = 'No password, no PDF.'; };
async function openBytes(bytes, name, password) {
  $('status').textContent = 'opening…';
  // The engine takes the bytes over, so keep the file as a Blob first.
  const blob = new Blob([bytes], { type: 'application/pdf' });
  const reply = await call('open', { bytes, password }, [bytes.buffer]);
  if (reply.needsPassword) {
    $('status').textContent = '';
    askPassword(blob, name, reply.wrong);
    return;
  }
  if (reply.error) {
    $('status').textContent = reply.error;
    return;
  }
  saved = { blob, name: /\.pdf$/i.test(name) ? name : `${name}.pdf` };
  $('save').disabled = false;
  observer.disconnect();
  visible.clear();
  linkPages.clear();
  textPages.clear();
  trail.length = 0;
  $('back').disabled = true;
  $('pages').replaceChildren();
  $('welcome').style.display = 'none';
  sizes = reply.sizes;
  pageEls = sizes.map((_, i) => {
    const el = document.createElement('div');
    el.className = 'page';
    // The frame cuts the margins off; `inner` is the whole page, moved left.
    const inner = document.createElement('div');
    inner.className = 'inner';
    inner.appendChild(document.createElement('canvas'));
    const layer = document.createElement('div');
    layer.className = 'hl';
    inner.appendChild(layer);
    const text = document.createElement('div');
    text.className = 'text';
    inner.appendChild(text);
    const links = document.createElement('div');
    links.className = 'links';
    inner.appendChild(links);
    el.appendChild(inner);
    $('pages').appendChild(el);
    observer.observe(el);
    return el;
  });
  labels = reply.labels || [];
  attachments = reply.attachments || [];
  tocLoaded = false;
  renamingFav = -1;
  peekCache.clear();
  hidePeek();
  $('tfrom').value = '1';
  $('tto').value = String(reply.pages);
  renderFavs();
  closeDrawer();
  $('tocbtn').disabled = false;
  $('goto').value = pageLabel(0);
  $('total').textContent = reply.pages;
  $('query').disabled = false;
  $('scroll').scrollTop = 0;
  document.title = `${name} – DDpdf web reader`;
  $('status').textContent = '';
  closeResults();
  applyMode();
  crop = { l: 0, r: 1 };
  edges.length = 0;
  wide.clear();
  sampled.clear();
  needPixels = false;
  layout();
  const doc = ++opening;
  call('content').then((reply) => {
    if (doc !== opening) return;
    if (reply.crop) {
      crop = reply.crop;
      layout();
    } else needPixels = true; // no text to go by (a scan): look at the pages as drawn
  });
}
let opening = 0;
// Without text, the margins are found from the pixels of the first pages drawn.
let needPixels = false;
const edges = [];
const sampled = new Set();
function inkEdges(canvas) {
  const w = canvas.width;
  const h = canvas.height;
  if (w < 100 || h < 100) return null;
  const d = canvas.getContext('2d').getImageData(0, 0, w, h).data;
  const lum = (i) => d[i] * 0.3 + d[i + 1] * 0.59 + d[i + 2] * 0.11;
  const bg = lum(0);
  const need = Math.max(2, Math.floor(h * 0.002));
  const cols = new Uint16Array(w);
  for (let y = 0; y < h; y += 2) for (let x = 0; x < w; x++) if (Math.abs(lum((y * w + x) * 4) - bg) > 60) cols[x]++;
  let first = 0;
  while (first < w && cols[first] < need) first++;
  let last = w - 1;
  while (last > first && cols[last] < need) last--;
  return last > first ? [first / w, (last + 1) / w] : null;
}
function sampleMargins(page, canvas) {
  if (!needPixels || sampled.has(page) || sampled.size >= 6) return;
  sampled.add(page);
  const e = inkEdges(canvas);
  if (e) edges.push(e);
  if (sampled.size < 6) return;
  needPixels = false;
  if (edges.length < 4) return;
  const median = (i) => edges.map((x) => x[i]).sort((a, b) => a - b)[edges.length >> 1];
  const l = Math.max(0, median(0) - 0.02);
  const r = Math.min(1, median(1) + 0.02);
  if (r - l < 0.92 && r - l > 0.3) {
    crop = { l, r };
    layout();
  }
}
async function openFile(file) {
  openBytes(new Uint8Array(await file.arrayBuffer()), file.name);
}
$('open').onclick = () => $('file').click();
$('save').onclick = () => {
  if (!saved) return;
  const link = document.createElement('a');
  link.href = URL.createObjectURL(saved.blob);
  link.download = saved.name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 10000);
};
$('file').onchange = () => $('file').files[0] && openFile($('file').files[0]);
addEventListener('dragover', (e) => { e.preventDefault(); document.body.classList.add('drop'); });
addEventListener('dragleave', () => document.body.classList.remove('drop'));
addEventListener('drop', (e) => {
  e.preventDefault();
  document.body.classList.remove('drop');
  const file = e.dataTransfer.files[0];
  if (file) openFile(file);
});
// ---- opening from a link ---------------------------------------------------
// Only https addresses (or this same site), only when the reader presses Open,
// without cookies or a referrer. The site must allow other pages to read the
// file (CORS); many do not, and then the file has to be downloaded and opened.
const MAX_LINK_BYTES = 300 << 20;
// Sites whose `?url=` links open at once, without pressing Open (the owner's own
// site, which sends its PDFs here). Anything else only fills the box.
const TRUSTED_ORIGINS = ['https://senpainotes.vercel.app'];
const isTrustedLink = (text) => { try { return TRUSTED_ORIGINS.includes(new URL(text).origin); } catch { return false; } };
const say = (text) => { $('linkmsg').textContent = text; };
function showLinkBox(value) {
  $('linkbox').hidden = false;
  if (value !== undefined) $('linkurl').value = value;
  $('linkurl').focus();
}
const hideLinkBox = () => { $('linkbox').hidden = true; say(''); };
$('linkbtn').onclick = (e) => { e.stopPropagation(); $('linkbox').hidden ? showLinkBox() : hideLinkBox(); };
$('welcomelink').onclick = () => showLinkBox();
$('linkcancel').onclick = hideLinkBox;
$('linkbox').onsubmit = (e) => { e.preventDefault(); openUrl($('linkurl').value); };
async function openUrl(raw) {
  let u;
  try { u = new URL(raw.trim()); } catch { return say('That is not a web address.'); }
  if (u.origin !== location.origin && u.protocol !== 'https:') return say('Only https:// addresses can be opened.');
  if (u.username || u.password) return say('Addresses with a user name or password are not opened.');
  say('Downloading…');
  try {
    const response = await fetch(u, { credentials: 'omit', referrerPolicy: 'no-referrer' });
    if (!response.ok) return say(`The server answered ${response.status}.`);
    if (+response.headers.get('content-length') > MAX_LINK_BYTES) return say('That file is too large to open here.');
    const chunks = [];
    let total = 0;
    const reader = response.body.getReader();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.length;
      if (total > MAX_LINK_BYTES) { reader.cancel(); return say('That file is too large to open here.'); }
      chunks.push(value);
      say(`Downloading… ${(total / 1048576).toFixed(1)} MB`);
    }
    const bytes = new Uint8Array(total);
    let at = 0;
    for (const chunk of chunks) { bytes.set(chunk, at); at += chunk.length; }
    if (!new TextDecoder('latin1').decode(bytes.subarray(0, 1024)).includes('%PDF-')) return say('That address is not a PDF.');
    hideLinkBox();
    let name = 'document.pdf';
    try { name = decodeURIComponent(u.pathname.split('/').filter(Boolean).pop() || name); } catch { /* keep the default */ }
    openBytes(bytes, name);
  } catch {
    say('Could not download it. The address may be wrong, or the site does not let other pages read its files: download the PDF and use Open PDF.');
  }
}
// ?url=/path.pdf opens a PDF from this same site (a development aid). Any other
// address is only put in the box: a link cannot make the page fetch by itself.
const url = new URLSearchParams(location.search).get('url');
const sameSite = (u) => { try { return new URL(u, location.href).origin === location.origin && u.startsWith('/') && !u.startsWith('//'); } catch { return false; } };
if (url && sameSite(url)) fetch(url).then((r) => r.arrayBuffer()).then((b) => openBytes(new Uint8Array(b), url.split('/').pop()));
else if (url && isTrustedLink(url)) { $('linkurl').value = url; openUrl(url); }
else if (url) { showLinkBox(url); say('A link asked to open this file. Press Open to download it.'); }

// ---- controls -----------------------------------------------------------
// Small drop-down menus: [label, value] items that call back with the value.
const menus = {};
function makeMenu(id, items, choose) {
  const box = $(id);
  const list = box.lastElementChild;
  menus[id] = items;
  items.forEach(([label, value]) => {
    const b = document.createElement('button');
    b.textContent = label;
    b.dataset.value = value;
    b.onclick = () => { box.classList.remove('open'); choose(value); };
    list.appendChild(b);
  });
  box.firstElementChild.onclick = (e) => {
    e.stopPropagation();
    document.querySelectorAll('.menu.open').forEach((m) => m !== box && m.classList.remove('open'));
    box.classList.toggle('open');
  };
}
function markMenu(id, value) {
  document.querySelectorAll(`#${id} > div button`).forEach((b) => b.classList.toggle('cur', b.dataset.value === String(value)));
}
addEventListener('click', () => document.querySelectorAll('.menu.open').forEach((m) => m.classList.remove('open')));
makeMenu('modemenu', [['Original', 0], ['Smart dark', 1], ['Warm paper', 2], ['Full invert', 3]], (v) => {
  settings.mode = +v; save(); applyMode(); invalidate();
});
// 100% is the widest page at 96 dpi (1 pt = 4/3 px).
const widestPx = () => (sizes.length ? Math.max(...sizes.map((s) => s[0])) * (4 / 3) : 1);
makeMenu('zoommenu', [['Fit text', 0], ['Fit page', -1], ...[50, 75, 100, 125, 150, 200, 300].map((p) => [`${p}%`, p])], (v) => {
  settings.zoom = +v > 0 ? Math.round((+v / 100) * widestPx()) : +v; save(); keepPage(layout);
});
function showZoom() { $('zoombtn').textContent = `${Math.round((cssWidth() / widestPx()) * 100)}% ▾`; }
const zoomBy = (factor) => { settings.zoom = Math.round(cssWidth() * factor); save(); keepPage(layout); };
$('zoom-in').onclick = () => zoomBy(1.2);
$('zoom-out').onclick = () => zoomBy(1 / 1.2);
addEventListener('resize', () => sizes.length && settings.zoom <= 0 && keepPage(layout));
function currentPage() {
  const top = $('scroll').scrollTop + $('scroll').clientHeight / 3;
  let low = 0;
  let high = tops.length - 1;
  while (low < high) {
    const mid = (low + high + 1) >> 1;
    tops[mid] <= top ? (low = mid) : (high = mid - 1);
  }
  return low;
}
function keepPage(change) {
  const page = currentPage();
  const el = pageEls[page];
  const into = el ? ($('scroll').scrollTop - tops[page]) / el.offsetHeight : 0;
  change();
  if (el) $('scroll').scrollTop = tops[page] + into * el.offsetHeight;
}
function goTo(page) {
  const i = Math.min(Math.max(page, 0), pageEls.length - 1);
  if (pageEls[i]) $('scroll').scrollTop = tops[i] - TOP + 8;
}
// A page is found by its label (iii, 12L) first, then by its number.
$('goto').onchange = () => {
  const typed = $('goto').value.trim();
  const byLabel = labels.findIndex((label) => label.toLowerCase() === typed.toLowerCase());
  goTo(byLabel >= 0 ? byLabel : (parseInt(typed, 10) || 1) - 1);
  $('goto').value = pageLabel(currentPage());
};
let lastTop = 0;
$('scroll').addEventListener('scroll', () => {
  if (pageEls.length && document.activeElement !== $('goto')) $('goto').value = pageLabel(currentPage());
  // On a phone the bar slides away going down and comes back going up.
  const now = $('scroll').scrollTop;
  if (now > lastTop + 6 && now > TOP && !document.body.classList.contains('searching')) $('header').classList.add('hide');
  else if (now < lastTop - 6 || now < TOP) $('header').classList.remove('hide');
  lastTop = now;
  pump();
}, { passive: true });
// On a phone the search box opens in place of the other buttons.
$('searchbtn').onclick = () => {
  const on = document.body.classList.toggle('searching');
  if (on) $('query').focus();
  else closeResults();
};

// ---- the links the PDF already has -----------------------------------------
const linkPages = new Set();
const trail = []; // scroll positions to go back to after following a link
// Only web and mail addresses are ever put on a link, whatever the file says.
function safeLink(u) {
  try { return ['http:', 'https:', 'mailto:'].includes(new URL(u).protocol); } catch { return false; }
}
async function ensureLinks(page) {
  if (linkPages.has(page)) return;
  linkPages.add(page);
  const { links } = await call('links', { page });
  const layer = pageEls[page] && pageEls[page].querySelector('.links');
  if (!layer) return;
  for (const link of links) {
    const [x0, y0, x1, y1] = link.b;
    const a = document.createElement('a');
    a.style.cssText = `left:${x0 * 100}%;top:${y0 * 100}%;width:${(x1 - x0) * 100}%;height:${(y1 - y0) * 100}%`;
    if (link.u && !safeLink(link.u)) continue; // the engine filters too; this is the second check
    if (link.a !== undefined) {
      // A file-attachment icon: its file is taken out of the PDF only when clicked.
      a.href = '#';
      a.title = `Attached file: ${link.n}`;
      a.onclick = (e) => { e.preventDefault(); saveFile(page, link.a); };
    } else if (link.u) {
      a.href = link.u;
      a.target = '_blank';
      a.rel = 'noopener noreferrer';
      a.title = link.u;
    } else {
      a.href = '#';
      a.title = `Page ${link.p + 1}`;
      a.onclick = (e) => { e.preventDefault(); hidePeek(); followLink(link.p, link.t); };
      a.onmouseenter = () => showPeek(a, link.p, link.t);
      a.onmouseleave = hidePeek;
    }
    layer.appendChild(a);
  }
}
// Goes where the peek showed: the statement, entry, equation or figure at the
// height the link names (else that height, else the top of the page), and marks it.
async function followLink(page, top) {
  trail.push($('scroll').scrollTop);
  $('back').disabled = false;
  let into = top === undefined ? 0 : top;
  let marked = null;
  if (top !== undefined) {
    const { spot } = await call('spot', { page, top });
    if (spot && spot.k) {
      marked = spot.parts[0];
      into = marked[2];
    }
  }
  $('scroll').scrollTop = Math.max(0, tops[page] + into * pageEls[page].offsetHeight - (top === undefined ? TOP - 8 : TOP + 20));
  if (marked) markSpot(page, marked.slice(1));
}
// A box round the place a link landed on, for a moment.
function markSpot(page, [x0, y0, x1, y1]) {
  const layer = pageEls[page].querySelector('.links');
  layer.querySelectorAll('.spot').forEach((old) => old.remove());
  const box = document.createElement('div');
  box.className = 'spot';
  box.style.cssText = `left:${x0 * 100}%;top:${y0 * 100}%;width:${(x1 - x0) * 100}%;height:${(y1 - y0) * 100}%`;
  layer.appendChild(box);
  setTimeout(() => box.remove(), 2600);
}
function goBack() {
  if (!trail.length) return;
  $('scroll').scrollTop = trail.pop();
  $('back').disabled = !trail.length;
}
$('back').onclick = goBack;
addEventListener('keydown', (e) => { if (e.altKey && e.key === 'ArrowLeft') { e.preventDefault(); goBack(); } });

// ---- search and highlights ---------------------------------------------
let query = '';
let hits = []; // { page, count } in page order
let hitPages = new Set();
const marks = new Map(); // page -> matches, each a list of line boxes
const asked = new Set();
let current = null; // { page, k }

function resetSearch() {
  query = '';
  hits = [];
  hitPages = new Set();
  marks.clear();
  asked.clear();
  current = null;
  document.querySelectorAll('.hl').forEach((layer) => layer.replaceChildren());
  $('matchinfo').textContent = '';
  worker.postMessage({ type: 'cancel-search' });
}
function closeResults() { $('results').classList.remove('open'); $('query').value = ''; resetSearch(); }

async function ensureHighlights(page) {
  if (!hitPages.has(page) || marks.has(page) || asked.has(page)) return;
  asked.add(page);
  const asking = query;
  const reply = await call('highlights', { page, query: asking });
  if (asking !== query) return;
  marks.set(page, reply.matches);
  drawHighlights(page);
}
function drawHighlights(page) {
  const layer = pageEls[page].querySelector('.hl');
  layer.replaceChildren();
  const [w, h] = sizes[page];
  (marks.get(page) || []).forEach((lines, k) => {
    for (const [x0, y0, x1, y1] of lines) {
      const box = document.createElement('div');
      box.className = current && current.page === page && current.k === k ? 'mark now' : 'mark';
      box.style.cssText = `left:${(x0 / w) * 100}%;top:${(y0 / h) * 100}%;width:${((x1 - x0) / w) * 100}%;height:${((y1 - y0) / h) * 100}%`;
      layer.appendChild(box);
    }
  });
}
async function showMatch(page, k) {
  await ensureHighlightsNow(page);
  const before = current;
  current = { page, k };
  if (before && before.page !== page && marks.has(before.page)) drawHighlights(before.page);
  drawHighlights(page);
  const [, h] = sizes[page];
  const lines = (marks.get(page) || [])[k];
  const y = lines && lines.length ? lines[0][1] : 0;
  $('scroll').scrollTop = tops[page] + (y / h) * pageEls[page].offsetHeight - $('scroll').clientHeight / 3;
  updateInfo();
}
async function ensureHighlightsNow(page) {
  if (marks.has(page)) return;
  asked.add(page);
  const asking = query;
  const reply = await call('highlights', { page, query: asking });
  if (asking === query) marks.set(page, reply.matches);
}
function updateInfo() {
  const all = hits.reduce((sum, hit) => sum + hit.count, 0);
  if (!current) return ($('matchinfo').textContent = all ? `${all} found` : '');
  let before = 0;
  for (const hit of hits) {
    if (hit.page === current.page) break;
    before += hit.count;
  }
  $('matchinfo').textContent = `${before + current.k + 1} / ${all}`;
}
async function step(direction) {
  if (!hits.length) return;
  $('results').classList.remove('open');
  let index = current ? hits.findIndex((hit) => hit.page === current.page) : -1;
  let k = current ? current.k + direction : direction > 0 ? 0 : -1;
  if (index < 0) {
    // Start from the page being read.
    const from = currentPage();
    index = direction > 0 ? hits.findIndex((hit) => hit.page >= from) : hits.findLastIndex((hit) => hit.page <= from);
    if (index < 0) index = direction > 0 ? 0 : hits.length - 1;
    k = direction > 0 ? 0 : hits[index].count - 1;
  } else if (k >= hits[index].count) {
    index = (index + 1) % hits.length;
    k = 0;
  } else if (k < 0) {
    index = (index - 1 + hits.length) % hits.length;
    k = hits[index].count - 1;
  }
  showMatch(hits[index].page, k);
}
$('next').onclick = () => step(1);
$('prev').onclick = () => step(-1);
$('query').onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); step(e.shiftKey ? -1 : 1); } };

let timer;
$('query').oninput = () => {
  clearTimeout(timer);
  timer = setTimeout(() => {
    const text = $('query').value;
    $('results-list').replaceChildren();
    resetSearch();
    if (!text.trim()) { $('results').classList.remove('open'); return; }
    query = text;
    $('results').classList.add('open');
    $('results-title').textContent = 'Searching…';
    worker.postMessage({ type: 'search', id: ++searchSeq, query: text });
  }, 250);
};
function onSearch(m) {
  if (m.id !== searchSeq) return;
  if (m.type === 'search-hit') {
    hits.push({ page: m.page, count: m.count });
    hitPages.add(m.page);
    if (visible.has(m.page)) ensureHighlights(m.page);
    updateInfo();
    const b = document.createElement('button');
    b.innerHTML = '<div class="where"></div><div class="snip"></div>';
    b.firstChild.textContent = `Page ${m.page + 1} · ${m.count} match${m.count > 1 ? 'es' : ''}`;
    b.lastChild.textContent = m.snippet;
    b.onclick = () => { showMatch(m.page, 0); $('results').classList.remove('open'); };
    $('results-list').appendChild(b);
    $('results-title').textContent = `${hits.length} pages…`;
  } else if (m.type === 'search-progress') {
    $('results-title').textContent = `Searching… ${m.done}/${m.total}`;
  } else if (m.type === 'search-done') {
    $('results-title').textContent = m.hits.length ? `${m.hits.length} pages with the text` : 'Not found';
    if (!m.hits.length) $('matchinfo').textContent = 'not found';
  }
}
worker.onmessage = ({ data }) => {
  if (data.type === 'reply') {
    const resolve = pending.get(data.seq);
    pending.delete(data.seq);
    resolve(data);
  } else onSearch(data);
};
applyMode();

// ---- page labels, contents and attached files ---------------------------------
const pageLabel = (page) => labels[page] || String(page + 1);

// A file taken out of the PDF and saved; a PDF can also be opened here.
async function takeFile(page, which) {
  const reply = await call('file', { page, which });
  if (reply.error) { $('status').textContent = 'Could not take that file out of the PDF.'; return null; }
  return reply;
}
async function saveFile(page, which) {
  const file = await takeFile(page, which);
  if (!file) return;
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([file.bytes]));
  link.download = file.name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 10000);
}
async function openFileHere(which) {
  const file = await takeFile(undefined, which);
  if (file) openBytes(new Uint8Array(file.bytes), file.name);
}

// The text layer: one block for each line and one span for each word, laid on
// the page, so the browser selects a word (double click) or a line (triple
// click) and copies text with the app's own spaces and line breaks.
const textPages = new Set();
async function ensureText(page) {
  if (textPages.has(page)) return;
  textPages.add(page);
  const { lines } = await call('lines', { page });
  const layer = pageEls[page] && pageEls[page].querySelector('.text');
  if (!layer) return;
  const [w, h] = sizes[page];
  const spans = [];
  const fragment = document.createDocumentFragment();
  for (const line of lines) {
    const [x0, y0, x1, y1] = line.b;
    const block = document.createElement('div');
    block.className = 'line';
    block.style.cssText = `left:${(x0 / w) * 100}%;top:${(y0 / h) * 100}%;width:${((x1 - x0) / w) * 100}%;height:${((y1 - y0) / h) * 100}%;font-size:calc(${y1 - y0} * var(--k) * 1px)`;
    line.w.forEach(([word, wx0, wx1], i) => {
      if (i) block.appendChild(document.createTextNode(' '));
      const span = document.createElement('span');
      span.textContent = word;
      span.style.left = `${((wx0 - x0) / (x1 - x0 || 1)) * 100}%`;
      span.dataset.width = wx1 - wx0;
      block.appendChild(span);
      spans.push(span);
    });
    fragment.appendChild(block);
  }
  layer.appendChild(fragment);
  // Each word is stretched to the width the page gives it, so the selection
  // lines up with the letters.
  const k = parseFloat(getComputedStyle(layer.parentNode).getPropertyValue('--k')) || 1;
  const widths = spans.map((span) => span.getBoundingClientRect().width);
  spans.forEach((span, i) => {
    const want = span.dataset.width * k;
    if (widths[i] > 0 && want > 0) span.style.transform = `scaleX(${want / widths[i]})`;
  });
}

// The drawer: the outline (by keyboard: Tab and Enter) and the attached files.
let tocLoaded = false;
function closeDrawer() { $('drawer').classList.remove('open'); }
async function fillDrawer() {
  tocLoaded = true;
  const { outline: raw } = await call('outline');
  const outline = tidyTitles(raw);
  const toc = $('toc');
  toc.replaceChildren();
  if (!outline.length) {
    const none = document.createElement('div');
    none.className = 'none';
    none.textContent = 'This document has no contents (bookmarks).';
    toc.appendChild(none);
  }
  for (const entry of outline) {
    const b = document.createElement('button');
    b.textContent = entry.t;
    b.style.paddingLeft = `${10 + Math.min(entry.d, 8) * 14}px`;
    if (entry.p === null) b.disabled = true;
    else b.onclick = () => { followLink(entry.p); if (innerWidth <= 640) closeDrawer(); };
    toc.appendChild(b);
  }
  $('files-title').hidden = !attachments.length;
  const files = $('files');
  files.replaceChildren();
  for (const file of attachments) {
    const row = document.createElement('div');
    row.className = 'file';
    const name = document.createElement('span');
    name.textContent = file.n;
    row.appendChild(name);
    if (/\.pdf$/i.test(file.n)) {
      const open = document.createElement('button');
      open.textContent = 'Open';
      open.onclick = () => openFileHere(file.i);
      row.appendChild(open);
    }
    const saveButton = document.createElement('button');
    saveButton.textContent = 'Save';
    saveButton.onclick = () => saveFile(undefined, file.i);
    row.appendChild(saveButton);
    files.appendChild(row);
  }
}
$('tocbtn').onclick = async () => {
  const open = $('drawer').classList.toggle('open');
  if (open && !tocLoaded) await fillDrawer();
};
// A triple click selects the whole line (the words are positioned apart, so the
// browser would take one word as a paragraph).
$('pages').addEventListener('mousedown', (e) => {
  const line = e.detail === 3 && e.target.closest && e.target.closest('.line');
  if (!line) return;
  e.preventDefault();
  const range = document.createRange();
  range.selectNodeContents(line);
  const selection = getSelection();
  selection.removeAllRanges();
  selection.addRange(range);
});

// ---- link hints (F), a peek at where an internal link goes ----------------------
// F puts a two-letter hint on every link on screen; typing it follows the link.
let hinting = false;
let typedHint = '';
const hintLabel = (n) => String.fromCharCode(97 + Math.floor(n / 26) % 26) + String.fromCharCode(97 + (n % 26));
function endHints() {
  document.querySelectorAll('.links a .hint').forEach((badge) => badge.remove());
  hinting = false;
  typedHint = '';
}
function startHints() {
  const view = $('scroll').getBoundingClientRect();
  const shown = [...document.querySelectorAll('.links a')].filter((a) => {
    const r = a.getBoundingClientRect();
    return r.width > 0 && r.bottom > view.top + TOP && r.top < view.bottom && r.right > view.left && r.left < view.right;
  });
  if (!shown.length) { $('status').textContent = 'No links on screen'; return; }
  shown.forEach((a, i) => {
    const badge = document.createElement('span');
    badge.className = 'hint';
    badge.textContent = hintLabel(i);
    a.appendChild(badge);
  });
  hinting = true;
  $('status').textContent = 'Type the letters of a link, Esc to cancel';
}
addEventListener('keydown', (e) => {
  const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName);
  if (hinting) {
    e.preventDefault();
    if (e.key === 'Escape') return endHints();
    if (!/^[a-z]$/i.test(e.key)) return;
    typedHint += e.key.toLowerCase();
    document.querySelectorAll('.links a .hint').forEach((badge) => {
      badge.style.display = badge.textContent.startsWith(typedHint) ? '' : 'none';
    });
    if (typedHint.length === 2) {
      const badge = [...document.querySelectorAll('.links a .hint')].find((b) => b.textContent === typedHint);
      const target = badge && badge.parentNode;
      endHints();
      if (target) target.click();
    }
  } else if (e.key === 'f' && !typing && !e.ctrlKey && !e.metaKey && !e.altKey && pageEls.length) {
    e.preventDefault();
    startHints();
  }
});

const peekCache = new Map(); // "page:mode" -> canvas of the whole page, kept for a few links
let peekTimer = 0;
let peekFor = 0;
function hidePeek() {
  clearTimeout(peekTimer);
  peekFor++;
  $('peek').hidden = true;
}
async function peekPage(page) {
  const key = `${page}:${settings.mode}`;
  let whole = peekCache.get(key);
  if (!whole) {
    const reply = await call('render', { page, width: 700, mode: settings.mode });
    if (!reply.pixels) return null;
    whole = document.createElement('canvas');
    whole.width = reply.width;
    whole.height = reply.pixels.byteLength / 4 / reply.width;
    whole.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(reply.pixels), reply.width), 0, 0);
    peekCache.set(key, whole);
    if (peekCache.size > 12) peekCache.delete(peekCache.keys().next().value);
  }
  return whole;
}
// What the app shows for a link: the statement, entry, equation or figure the
// link lands on (not a band of the page), and what goes on from it overleaf.
function showPeek(anchor, page, top) {
  clearTimeout(peekTimer);
  const token = ++peekFor;
  peekTimer = setTimeout(async () => {
    const { spot } = await call('spot', { page, top });
    const parts = spot ? spot.parts : [[page, 0, 0, 1, 0.25]];
    const box = $('peek');
    const pieces = [];
    for (const [at, x0, y0, x1, y1] of parts) {
      const whole = await peekPage(at);
      if (token !== peekFor) return;
      if (!whole) return;
      const pad = 0.01;
      const left = Math.max(0, x0 - pad) * whole.width;
      const upper = Math.max(0, y0 - pad) * whole.height;
      const width = Math.max(1, Math.min(1, x1 + pad) * whole.width - left);
      const height = Math.max(1, Math.min(1, y1 + pad) * whole.height - upper);
      const canvas = document.createElement('canvas');
      canvas.width = width;
      canvas.height = height;
      canvas.getContext('2d').drawImage(whole, left, upper, width, height, 0, 0, width, height);
      if (pieces.length) {
        const note = document.createElement('div');
        note.className = 'peeknote';
        note.textContent = `… goes on on p. ${pageLabel(at)}`;
        pieces.push(note);
      }
      pieces.push(canvas);
    }
    const foot = document.createElement('div');
    foot.className = 'peeknote';
    foot.textContent = `p. ${pageLabel(page)} · click to go there`;
    pieces.push(foot);
    box.replaceChildren(...pieces);
    box.hidden = false;
    const r = anchor.getBoundingClientRect();
    const w = box.offsetWidth;
    const h = box.offsetHeight;
    box.style.left = `${Math.max(4, Math.min(innerWidth - w - 4, r.left))}px`;
    box.style.top = `${r.bottom + h + 8 < innerHeight ? r.bottom + 6 : Math.max(4, r.top - h - 6)}px`;
  }, 350);
}

// ---- favorites (kept in this browser, for this file) ----------------------------
const FAV_KEY = 'ddpdf-web-fav';
const fileKey = () => (saved ? `${saved.name}:${saved.blob.size}` : '');
const readFavs = () => { try { return JSON.parse(localStorage.getItem(FAV_KEY) || '{}'); } catch { return {}; } };
const favList = () => readFavs()[fileKey()] || [];
function writeFavs(list) {
  const all = readFavs();
  if (list.length) all[fileKey()] = list; else delete all[fileKey()];
  localStorage.setItem(FAV_KEY, JSON.stringify(all));
  renderFavs();
}
let renamingFav = -1;
function renderFavs() {
  const box = $('favs');
  box.replaceChildren();
  const list = favList();
  if (!list.length) {
    const none = document.createElement('div');
    none.className = 'none';
    none.textContent = 'No favorites yet.';
    box.appendChild(none);
  }
  list.forEach((fav, i) => {
    const row = document.createElement('div');
    row.className = 'fav';
    if (renamingFav === i) {
      const input = document.createElement('input');
      input.value = fav.name;
      input.maxLength = 120;
      const done = (keep) => {
        renamingFav = -1;
        const name = input.value.trim();
        if (keep && name) { list[i] = { ...fav, name }; writeFavs(list); } else renderFavs();
      };
      input.onkeydown = (e) => { if (e.key === 'Enter') done(true); else if (e.key === 'Escape') done(false); };
      input.onblur = () => done(true);
      row.appendChild(input);
      box.appendChild(row);
      input.focus();
      input.select();
      return;
    }
    const go = document.createElement('button');
    go.textContent = fav.name;
    go.onclick = () => { goTo(fav.page); if (innerWidth <= 640) closeDrawer(); };
    const rename = document.createElement('button');
    rename.textContent = 'Rename';
    rename.onclick = () => { renamingFav = i; renderFavs(); };
    const remove = document.createElement('button');
    remove.textContent = '×';
    remove.title = 'Remove';
    remove.onclick = () => { list.splice(i, 1); writeFavs(list); };
    row.append(go, rename, remove);
    box.appendChild(row);
  });
}
$('favadd').onclick = () => {
  if (!saved) return;
  const page = currentPage();
  const list = favList();
  if (!list.some((fav) => fav.page === page)) list.push({ page, name: `Page ${pageLabel(page)}` });
  writeFavs(list);
};

// ---- the text of a range of pages, saved as a .txt -----------------------------
$('textform').onsubmit = async (e) => {
  e.preventDefault();
  if (!saved) return;
  const total = pageEls.length;
  const a = parseInt($('tfrom').value, 10) || 1;
  const b = parseInt($('tto').value, 10) || total;
  const from = Math.min(a, b);
  const to = Math.max(a, b);
  if (from < 1 || to > total) { $('status').textContent = `Pages are 1 to ${total}`; return; }
  $('status').textContent = 'Reading the text…';
  const { text } = await call('text', { from: from - 1, to: to - 1 });
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }));
  link.download = `${saved.name.replace(/\.pdf$/i, '').replace(/[\\/:*?"<>|]/g, '_').slice(0, 100)}-pages-${from}-${to}.txt`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 10000);
  $('status').textContent = '';
};

// Some files store damaged bookmark text: the dash of "Cayley–Hamilton" kept only
// as replacement characters, or a section sign that became "to" ("to12. Rings").
// A run of replacement characters between letters is shown as a dash, other
// replacement characters are dropped, and a leading "to" before a section number
// is dropped when several bookmarks of the file have it. The text is shown in the
// page's own system font, so nothing depends on a font being present.
function tidyTitles(entries) {
  const damaged = entries.filter((entry) => /^to\d+\./.test(entry.t)).length >= 3;
  return entries.map((entry) => {
    let title = entry.t.replace(/(?<=[\p{L}\p{N}])�+(?=[\p{L}\p{N}])/gu, '–').replace(/�+/g, '');
    if (damaged) title = title.replace(/^to(?=\d+\.)/, '');
    return { ...entry, t: title.trim() || entry.t };
  });
}
