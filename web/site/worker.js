// Runs the engine off the page's thread: opens a PDF, draws pages, extracts
// and searches text. Requests are answered one at a time.
let wasm = null;
let file = null; // the bytes of the open document, kept to recover from a trap
let sizes = [];
const texts = new Map(); // page -> normalized text, for search
let searchId = 0;

async function load() {
  const response = await fetch('ddpdf.wasm');
  const { instance } = await WebAssembly.instantiateStreaming(response, {});
  wasm = instance.exports;
}

function openBytes(bytes) {
  const ptr = wasm.alloc(bytes.length);
  new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
  return wasm.open(ptr, bytes.length);
}

// After a trap the instance can be left half-way; start over with the file.
async function recover() {
  await load();
  if (file) openBytes(file);
}

// Lower case, without accents; "đ" becomes "d" so Vietnamese is found typed
// with or without marks.
function fold(text) {
  return text.normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/đ/g, 'd').replace(/Đ/g, 'D').toLowerCase();
}

function pageText(index) {
  const ptr = wasm.page_text(index);
  if (!ptr) return '';
  return new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, ptr, wasm.text_len()));
}

async function guarded(action, fallback) {
  try {
    return action();
  } catch (error) {
    await recover();
    return fallback;
  }
}

const handlers = {
  async open({ bytes }) {
    if (!wasm) await load();
    file = bytes;
    texts.clear();
    const pages = openBytes(bytes);
    if (pages < 0) return { error: 'Could not open this PDF.' };
    sizes = [];
    for (let i = 0; i < pages; i++) sizes.push([wasm.page_size(i, 0), wasm.page_size(i, 1)]);
    return { pages, sizes };
  },
  async render({ page, width, mode }) {
    const pixels = await guarded(() => {
      const ptr = wasm.render(page, width, mode);
      if (!ptr) return null;
      return wasm.memory.buffer.slice(ptr, ptr + wasm.out_len());
    }, null);
    return pixels ? { pixels, width } : { error: 'render' };
  },
  async text({ page }) {
    return { text: await guarded(() => pageText(page), '') };
  },
};

// Search runs in slices so a new query can interrupt it.
async function search({ id, query }) {
  searchId = id;
  const needle = fold(query.trim());
  const hits = [];
  if (!needle) return postMessage({ type: 'search-done', id, hits });
  for (let page = 0; page < sizes.length; page++) {
    if (searchId !== id) return;
    let text = texts.get(page);
    if (text === undefined) {
      const raw = await guarded(() => pageText(page), '');
      // Folding keeps lengths for the letters we meet, so offsets map back.
      text = { raw, folded: fold(raw) };
      texts.set(page, text);
    }
    let from = 0;
    let count = 0;
    let first = -1;
    for (;;) {
      const at = text.folded.indexOf(needle, from);
      if (at < 0) break;
      if (first < 0) first = at;
      count++;
      from = at + needle.length;
    }
    if (count) {
      const start = Math.max(0, first - 30);
      const snippet = text.raw.slice(start, first + needle.length + 50).replace(/\s+/g, ' ');
      hits.push({ page, count, snippet });
      postMessage({ type: 'search-hit', id, page, count, snippet });
    }
    if (page % 8 === 7) {
      postMessage({ type: 'search-progress', id, done: page + 1, total: sizes.length });
      await new Promise((resolve) => setTimeout(resolve));
    }
  }
  postMessage({ type: 'search-done', id, hits });
}

onmessage = async ({ data }) => {
  const { type, seq } = data;
  if (type === 'search') return search(data);
  if (type === 'cancel-search') {
    searchId = -1;
    return;
  }
  const handler = handlers[type];
  const reply = handler ? await handler(data) : { error: 'unknown request' };
  const transfer = reply.pixels ? [reply.pixels] : [];
  postMessage({ type: 'reply', seq, ...reply }, transfer);
};
