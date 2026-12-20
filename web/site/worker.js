// Runs the engine off the page's thread: opens a PDF, draws pages, extracts
// and searches text. Requests are answered one at a time.
let wasm = null;
let file = null; // the bytes of the open document, kept to recover from a trap
let sizes = [];
const texts = new Map(); // page -> normalized text, for search
let searchId = 0;
let opened = 0; // counts documents, so an old background pass stops

async function load() {
  const response = await fetch('ddpdf.wasm');
  const { instance } = await WebAssembly.instantiateStreaming(response, {});
  wasm = instance.exports;
}

function readJson(ptr) {
  return JSON.parse(new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, ptr, wasm.json_len())));
}

// The password of the open file, kept here (and nowhere else) so a restart of
// the engine after a trap can open the file again.
let secret = '';

function openBytes(bytes) {
  const ptr = wasm.alloc(bytes.length);
  new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
  const word = new TextEncoder().encode(secret);
  const wordPtr = word.length ? wasm.alloc(word.length) : 0;
  if (word.length) new Uint8Array(wasm.memory.buffer, wordPtr, word.length).set(word);
  return wasm.open(ptr, bytes.length, wordPtr, word.length);
}

// After a trap the instance can be left half-way; start over with the file.
async function recover() {
  await load();
  if (file) openBytes(file);
}

// Lower case, without accents; "đ" becomes "d" so Vietnamese is found typed
// with or without marks.
function fold(text) {
  return text.normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/đ/g, 'd').replace(/Đ/g, 'D').toLowerCase();
}

// The text of a page, once as it is and once folded, with the map from each
// folded UTF-16 unit back to the character (code point) it came from.
function pageText(index, withBoxes) {
  const ptr = wasm.page_text(index);
  if (!ptr) return { raw: '', folded: '', map: new Int32Array(0), boxes: new Float32Array(0) };
  const raw = new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, ptr, wasm.text_len()));
  if (!withBoxes) return { raw, folded: fold(raw) }; // search needs no map
  let folded = '';
  const map = [];
  let cp = 0;
  for (const ch of raw) {
    const f = fold(ch);
    folded += f;
    for (let i = 0; i < f.length; i++) map.push(cp);
    cp++;
  }
  const boxes = withBoxes ? new Float32Array(wasm.memory.buffer, wasm.page_boxes(), wasm.box_count()).slice() : null;
  return { raw, folded, map, boxes };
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
  async open({ bytes, password }) {
    if (!wasm) await load();
    file = bytes;
    secret = password || '';
    texts.clear();
    const pages = openBytes(bytes);
    if (pages === -2) {
      secret = '';
      file = null;
      return { needsPassword: true, wrong: !!password };
    }
    if (pages < 0) return { error: 'Could not open this PDF.' };
    sizes = [];
    for (let i = 0; i < pages; i++) sizes.push([wasm.page_size(i, 0), wasm.page_size(i, 1)]);
    indexText(++opened);
    const labels = await guarded(() => readJson(wasm.page_labels()), []);
    const attachments = await guarded(() => readJson(wasm.attachments()), []);
    return { pages, sizes, labels, attachments };
  },
  // The outline: `{ t: title, p: page or null, d: depth }`.
  async outline() {
    return { outline: await guarded(() => readJson(wasm.outline()), []) };
  },
  // A file taken out of the PDF (an embedded one, or the icon `which` on `page`):
  // its bytes and a name that is safe to save it under.
  async file({ page, which }) {
    return guarded(() => {
      const ptr = wasm.attachment_file(page === undefined ? 0xffffffff : page, which);
      if (!ptr) return { error: 'file' };
      const bytes = wasm.memory.buffer.slice(ptr, ptr + wasm.file_len());
      return { name: readJson(wasm.json_ptr()), bytes };
    }, { error: 'file' });
  },
  // The text of a page as lines of words for the selectable text layer:
  // `{ b: [x0, y0, x1, y1], w: [[word, x0, x1], …] }`, page points, top-left origin.
  async lines({ page }) {
    const lines = await guarded(() => {
      const { raw, boxes } = pageText(page, true);
      const out = [];
      let line = null; // { w: words, y0, y1 }
      let word = null; // [text, x0, x1]
      let at = 0;
      const endWord = () => {
        if (word) line.w.push(word);
        word = null;
      };
      const endLine = () => {
        endWord();
        if (line) {
          out.push({ b: [Math.min(...line.w.map((x) => x[1])), line.y0, Math.max(...line.w.map((x) => x[2])), line.y1], w: line.w });
        }
        line = null;
      };
      for (const ch of raw) {
        const [x0, y0, x1, y1] = boxes.subarray(at * 4, at * 4 + 4);
        at++;
        if (ch === '\n') endLine();
        else if (/\s/.test(ch) || x1 <= x0 || y1 <= y0) endWord();
        else {
          if (!line) line = { w: [], y0, y1 };
          line.y0 = Math.min(line.y0, y0);
          line.y1 = Math.max(line.y1, y1);
          if (!word) word = ['', x0, x1];
          word[0] += ch;
          word[1] = Math.min(word[1], x0);
          word[2] = Math.max(word[2], x1);
        }
      }
      endLine();
      return out;
    }, []);
    return { lines };
  },
  // The text of pages `from..to` (0-based, inclusive) with a heading for each.
  async text({ from, to }) {
    const parts = [];
    for (let page = from; page <= to && page < sizes.length; page++) {
      const { raw } = await guarded(() => pageText(page, false), { raw: '' });
      parts.push(`===== Page ${page + 1} =====\n${raw}\n`);
    }
    return { text: parts.join('\n') };
  },
  async render({ page, width, mode }) {
    const pixels = await guarded(() => {
      const ptr = wasm.render(page, width, mode);
      if (!ptr) return null;
      return wasm.memory.buffer.slice(ptr, ptr + wasm.out_len());
    }, null);
    return pixels ? { pixels, width } : { error: 'render' };
  },
  // The links the PDF has on a page: `{ b: [x0, y0, x1, y1], p, t }` to a page
  // or `{ b, u }` to an address, boxes and `t` as shares of the page.
  async links({ page }) {
    const links = await guarded(() => {
      const ptr = wasm.page_links(page);
      if (!ptr) return [];
      return readJson(ptr);
    }, []);
    return { links };
  },
  // Where a link that names a height lands, by the app's own reading of the
  // page (the statement, entry, equation or figure there, and what goes on from
  // it on later pages): `{ k, parts: [[page, x0, y0, x1, y1], ...] }`, boxes as
  // shares of the page.
  async spot({ page, top }) {
    const spot = await guarded(() => readJson(wasm.peek_spot(page, top === undefined ? -1 : top)), null);
    return { spot };
  },
  // Where the text block lies, as shares of the page width, so the reader can
  // hide the margins: the median left and right edge over a sample of pages
  // that have text. Null when there is nothing worth cutting (a scan has no text).
  async content() {
    const lefts = [];
    const rights = [];
    const step = Math.max(1, Math.floor(sizes.length / 12));
    for (let page = 0; page < sizes.length && lefts.length < 12; page += step) {
      const edges = await guarded(() => {
        const { raw, boxes } = pageText(page, true);
        if (raw.trim().length < 200) return null;
        let l = Infinity;
        let r = -Infinity;
        for (let i = 0; i + 3 < boxes.length; i += 4) {
          if (boxes[i + 2] <= boxes[i] || boxes[i + 3] <= boxes[i + 1]) continue;
          l = Math.min(l, boxes[i]);
          r = Math.max(r, boxes[i + 2]);
        }
        return r > l ? [l / sizes[page][0], r / sizes[page][0]] : null;
      }, null);
      if (edges) {
        lefts.push(edges[0]);
        rights.push(edges[1]);
      }
    }
    if (lefts.length < 3) return { crop: null };
    const median = (list) => list.sort((a, b) => a - b)[list.length >> 1];
    const l = Math.max(0, median(lefts) - 0.015);
    const r = Math.min(1, median(rights) + 0.015);
    return { crop: r - l < 0.92 && r - l > 0.3 ? { l, r } : null };
  },
  // The boxes of every match of `query` on a page, one list of line boxes
  // (`[x0, y0, x1, y1]`, page points) for each match.
  async highlights({ page, query }) {
    const needle = fold(query.trim());
    const matches = await guarded(() => {
      const { folded, map, boxes } = pageText(page, true);
      const found = [];
      for (let at = folded.indexOf(needle); needle && at >= 0; at = folded.indexOf(needle, at + needle.length)) {
        found.push(lineBoxes(boxes, map[at], map[at + needle.length - 1]));
      }
      return found;
    }, []);
    return { matches };
  },
};

// Joins the boxes of characters `first..last` into one box for each line.
function lineBoxes(boxes, first, last) {
  const lines = [];
  for (let c = first; c <= last; c++) {
    const [x0, y0, x1, y1] = boxes.subarray(c * 4, c * 4 + 4);
    if (x1 <= x0 || y1 <= y0) continue; // a space or a break the text added
    const line = lines[lines.length - 1];
    const sameLine = line && Math.abs((line[1] + line[3]) / 2 - (y0 + y1) / 2) < (y1 - y0) / 2 && x0 < line[2] + (y1 - y0);
    if (sameLine) {
      line[0] = Math.min(line[0], x0);
      line[1] = Math.min(line[1], y0);
      line[2] = Math.max(line[2], x1);
      line[3] = Math.max(line[3], y1);
    } else lines.push([x0, y0, x1, y1]);
  }
  return lines;
}

// Reads the text of every page in the background, one page at a time between
// other requests, so the first search finds it ready.
async function indexText(id) {
  for (let page = 0; page < sizes.length; page++) {
    await new Promise((resolve) => setTimeout(resolve));
    if (id !== opened) return;
    if (texts.has(page)) continue;
    const { raw, folded } = await guarded(() => pageText(page, false), { raw: '', folded: '' });
    texts.set(page, { raw, folded });
  }
}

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
      const { raw, folded } = await guarded(() => pageText(page, false), { raw: '', folded: '' });
      text = { raw, folded };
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
  const transfer = reply.pixels ? [reply.pixels] : reply.bytes ? [reply.bytes] : [];
  postMessage({ type: 'reply', seq, ...reply }, transfer);
};
