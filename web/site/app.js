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

const PAGE_BG = ['#e9e9e9', '#14161a', '#d9d3c0', '#000'];
const settings = Object.assign({ mode: 1, zoom: 0 }, JSON.parse(localStorage.getItem('ddpdf-web') || '{}'));
const save = () => localStorage.setItem('ddpdf-web', JSON.stringify(settings));

let sizes = [];
let pageEls = [];
const rendered = new Map(); // page -> "width:mode" key of what its canvas shows
let visible = new Set();
let busy = false;
let generation = 0;
let searchSeq = 0;

// ---- layout -------------------------------------------------------------
function cssWidth() {
  const room = $('scroll').clientWidth - 24;
  if (!sizes.length) return room;
  const widest = Math.max(...sizes.map((s) => s[0]));
  const fit = Math.min(room, widest * 1.5);
  return Math.max(120, settings.zoom ? settings.zoom : fit);
}
function layout() {
  const width = cssWidth();
  const widest = Math.max(...sizes.map((s) => s[0]));
  sizes.forEach(([w, h], i) => {
    const el = pageEls[i];
    el.style.width = `${(width * w) / widest}px`;
    el.style.height = `${(width * h) / widest}px`;
  });
  invalidate();
}
function invalidate() {
  generation++;
  rendered.clear();
  pump();
}
function applyMode() {
  document.documentElement.style.setProperty('--canvas', PAGE_BG[settings.mode]);
  $('mode').value = settings.mode;
  pageEls.forEach((el) => (el.style.background = settings.mode ? PAGE_BG[settings.mode] : '#fff'));
}

// ---- rendering (one request at a time, nearest to the viewport first) ----
function wanted() {
  const middle = $('scroll').scrollTop + $('scroll').clientHeight / 2;
  return [...visible].sort((a, b) => Math.abs(centre(a) - middle) - Math.abs(centre(b) - middle));
}
const centre = (i) => pageEls[i].offsetTop + pageEls[i].offsetHeight / 2;

async function pump() {
  if (busy) return;
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  for (const page of wanted()) {
    const el = pageEls[page];
    const width = Math.round(el.clientWidth * dpr);
    const key = `${width}:${settings.mode}`;
    if (rendered.get(page) === key) continue;
    busy = true;
    const started = generation;
    const t0 = performance.now();
    const reply = await call('render', { page, width, mode: settings.mode });
    busy = false;
    if (reply.pixels && started === generation) {
      const canvas = el.firstChild;
      canvas.width = reply.width;
      canvas.height = reply.pixels.byteLength / 4 / reply.width;
      canvas.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(reply.pixels), reply.width), 0, 0);
      rendered.set(page, key);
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
async function openBytes(bytes, name) {
  $('status').textContent = 'opening…';
  const reply = await call('open', { bytes }, [bytes.buffer]);
  if (reply.error) {
    $('status').textContent = reply.error;
    return;
  }
  observer.disconnect();
  visible.clear();
  $('pages').replaceChildren();
  $('welcome').style.display = 'none';
  sizes = reply.sizes;
  pageEls = sizes.map((_, i) => {
    const el = document.createElement('div');
    el.className = 'page';
    el.appendChild(document.createElement('canvas'));
    $('pages').appendChild(el);
    observer.observe(el);
    return el;
  });
  $('total').textContent = reply.pages;
  $('query').disabled = false;
  $('scroll').scrollTop = 0;
  document.title = `${name} – DDpdf web reader`;
  $('status').textContent = '';
  closeResults();
  applyMode();
  layout();
}
async function openFile(file) {
  openBytes(new Uint8Array(await file.arrayBuffer()), file.name);
}
$('open').onclick = () => $('file').click();
$('file').onchange = () => $('file').files[0] && openFile($('file').files[0]);
addEventListener('dragover', (e) => { e.preventDefault(); document.body.classList.add('drop'); });
addEventListener('dragleave', () => document.body.classList.remove('drop'));
addEventListener('drop', (e) => {
  e.preventDefault();
  document.body.classList.remove('drop');
  const file = e.dataTransfer.files[0];
  if (file) openFile(file);
});
// Development aid: ?url=/path/to.pdf opens a PDF from the same server.
const url = new URLSearchParams(location.search).get('url');
if (url) fetch(url).then((r) => r.arrayBuffer()).then((b) => openBytes(new Uint8Array(b), url.split('/').pop()));

// ---- controls -----------------------------------------------------------
$('mode').onchange = () => { settings.mode = +$('mode').value; save(); applyMode(); invalidate(); };
const zoomBy = (factor) => { settings.zoom = Math.round(cssWidth() * factor); save(); keepPage(layout); };
$('zoom-in').onclick = () => zoomBy(1.2);
$('zoom-out').onclick = () => zoomBy(1 / 1.2);
$('fit').onclick = () => { settings.zoom = 0; save(); keepPage(layout); };
addEventListener('resize', () => sizes.length && !settings.zoom && keepPage(layout));
function currentPage() {
  const top = $('scroll').scrollTop + $('scroll').clientHeight / 3;
  let best = 0;
  pageEls.forEach((el, i) => { if (el.offsetTop <= top) best = i; });
  return best;
}
function keepPage(change) {
  const page = currentPage();
  const el = pageEls[page];
  const into = el ? ($('scroll').scrollTop - el.offsetTop) / el.offsetHeight : 0;
  change();
  if (el) $('scroll').scrollTop = el.offsetTop + into * el.offsetHeight;
}
function goTo(page) {
  const i = Math.min(Math.max(page, 0), pageEls.length - 1);
  if (pageEls[i]) $('scroll').scrollTop = pageEls[i].offsetTop - 8;
}
$('goto').onchange = () => goTo((parseInt($('goto').value, 10) || 1) - 1);
$('scroll').addEventListener('scroll', () => { if (pageEls.length) $('goto').value = currentPage() + 1; pump(); }, { passive: true });

// ---- search -------------------------------------------------------------
function closeResults() { $('results').classList.remove('open'); $('query').value = ''; worker.postMessage({ type: 'cancel-search' }); }
let timer;
$('query').oninput = () => {
  clearTimeout(timer);
  timer = setTimeout(() => {
    const query = $('query').value;
    $('results-list').replaceChildren();
    if (!query.trim()) { $('results').classList.remove('open'); worker.postMessage({ type: 'cancel-search' }); return; }
    $('results').classList.add('open');
    $('results-title').textContent = 'Searching…';
    worker.postMessage({ type: 'search', id: ++searchSeq, query });
  }, 250);
};
let total = 0;
function onSearch(m) {
  if (m.id !== searchSeq) return;
  if (m.type === 'search-hit') {
    total += m.count;
    const b = document.createElement('button');
    b.innerHTML = '<div class="where"></div><div class="snip"></div>';
    b.firstChild.textContent = `Page ${m.page + 1} · ${m.count} match${m.count > 1 ? 'es' : ''}`;
    b.lastChild.textContent = m.snippet;
    b.onclick = () => { goTo(m.page); $('results').classList.remove('open'); };
    $('results-list').appendChild(b);
    $('results-title').textContent = `${$('results-list').children.length} pages…`;
  } else if (m.type === 'search-progress') {
    $('results-title').textContent = `Searching… ${m.done}/${m.total}`;
  } else if (m.type === 'search-done') {
    $('results-title').textContent = m.hits.length ? `${m.hits.length} pages with the text` : 'Not found';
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
