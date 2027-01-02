"use strict";
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { open, save, ask } = window.__TAURI__.dialog;

const $ = (id) => document.getElementById(id);
const REVIEW_BELOW = 0.6; // same default as the CLI's --review-below
const MIN_LINE_MS = 50;
const EDGE_PX = 6; // grab distance for line edges in the waveform
const SNAP_PX = 8; // CSS pixels at any waveform zoom

const state = {
  caps: null,
  audio: null, lyrics: null, outDir: null, stem: null,
  tl: null, jsonPath: null, peaks: null,
  sel: 0, undo: [], redo: [], dirty: false, busy: false,
  edited: new Set(), // lines timed by hand in this session (confidence stays the aligner's)
  preset: "fast", follow: true,
  wordMode: false, word: 0, // word editing: index of the selected word in the selected line
  editedWords: new Set(), // "line:word" timed by hand in this session
  view0: 0, // ms at the left edge of the zoomed waveform
  drag: null,
};
const player = new Player();

// Build elements without innerHTML: lyrics and file names are untrusted text.
function h(tag, props = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") el.className = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else el.setAttribute(k, v);
  }
  for (const kid of kids) el.append(kid);
  return el;
}

const basename = (p) => (p ? p.split(/[\\/]/).filter(Boolean).pop() : "");
const dirname = (p) => p.replace(/[\\/][^\\/]*$/, "");
const sep = (p) => (p.includes("\\") && !p.includes("/") ? "\\" : "/");

function fmtMs(ms) {
  ms = Math.max(0, Math.round(ms));
  const m = Math.floor(ms / 60000), s = Math.floor(ms / 1000) % 60, r = ms % 1000;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}.${String(r).padStart(3, "0")}`;
}

// "1:02.5", "62.5", "01:02.500" → ms; null when invalid.
function parseMs(text) {
  const t = text.trim();
  const m = /^(?:(\d+):)?(\d+(?:\.\d*)?)$/.exec(t);
  if (!m) return null;
  return Math.round(((m[1] ? Number(m[1]) * 60 : 0) + Number(m[2])) * 1000);
}

function showError(msg) {
  $("error").textContent = msg || "";
  $("error-box").hidden = !msg;
}

// The start view ("setup") and the lyric sheet ("sheet") take turns; the sheet needs a timeline.
function showView(name) {
  const sheet = name === "sheet";
  $("setup").hidden = sheet;
  $("editor").hidden = $("edit-actions").hidden = $("to-setup").hidden = !sheet;
  $("to-sheet").hidden = sheet || !state.tl || state.busy;
  if (!sheet) player.pause();
  closePops();
  draw();
}

// Popovers: one open at a time, closed by Escape or a click elsewhere.
const POPS = { "export-toggle": "export-box", "settings-toggle": "settings", "keys-toggle": "keys" };

function closePops(except) {
  for (const [btn, pop] of Object.entries(POPS)) {
    if (btn === except) continue;
    $(pop).hidden = true;
    $(btn).setAttribute("aria-expanded", "false");
  }
}

function setupPops() {
  for (const [btn, pop] of Object.entries(POPS)) {
    $(btn).addEventListener("click", () => {
      closePops(btn);
      $(pop).hidden = !$(pop).hidden;
      $(btn).setAttribute("aria-expanded", String(!$(pop).hidden));
    });
  }
  document.addEventListener("pointerdown", (e) => {
    if (!e.target.closest(".pop") && !POPS[e.target.closest("button")?.id]) closePops();
  });
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    const open = Object.keys(POPS).find((btn) => !$(POPS[btn]).hidden);
    if (!open) return;
    closePops();
    $(open).focus();
  });
}

// The picture on the start view: rows of "words", filled up to `part` (0 to 1) of the way.
const ART = [[90, 150, 60], [190, 80, 120, 70], [70, 110, 210], [240, 90], [120, 60, 170, 100], [80, 200, 110], [160, 130, 70, 90], [210, 100, 140]];

function drawArt(part) {
  const art = $("art");
  if (!art.children.length) {
    art.append(...ART.map((row) => h("div", {}, ...row.map((w) => h("i", { style: `width:${w}px` })))));
  }
  const words = [...art.querySelectorAll("i")];
  const cur = Math.min(words.length - 1, Math.floor(part * words.length));
  words.forEach((w, k) => { w.className = k < cur ? "on" : k === cur ? "cur" : ""; });
}
const ART_IDLE = 0.5;

const nowMs = () => player.currentTime * 1000;
const durationMs = () => (state.tl ? state.tl.audio.duration_ms : 0) || (player.duration || 0) * 1000;

// ------------------------------------------------------------------ loading

async function setAudio(path) {
  const src = await invoke("source", { audio: path });
  state.audio = src.audio;
  state.outDir = src.out_dir;
  state.stem = src.stem;
  if (src.lyrics && !state.lyrics) state.lyrics = src.lyrics;
  player.load(invoke("pcm", { path: src.audio })).catch((e) => showError(`playback: ${e}`));
  state.peaks = null;
  invoke("peaks", { path: src.audio, buckets: 60000 })
    .then((p) => { state.peaks = p; draw(); })
    .catch((e) => showError(`waveform: ${e}`));
  refreshSource();
}

function refreshSource() {
  for (const [id, path] of [["src-audio", state.audio], ["src-lyrics", state.lyrics]]) {
    $(id).textContent = path ? basename(path) : "Not chosen yet";
    $(id).title = path || "";
    $(id).classList.toggle("none", !path);
  }
  $("align-box").hidden = !state.audio;
  $("run").disabled = state.busy || !state.audio || !state.lyrics;
  $("out-dir").textContent = state.outDir || "";
}

async function openTimeline(path) {
  const tl = await invoke("load_timeline", { path });
  const audio = await invoke("locate_audio", { json: path, file: tl.audio.file });
  if (audio) await setAudio(audio);
  else showError(`Audio ${tl.audio.file} not found next to the timeline; choose the song under "Change song or align again".`);
  state.jsonPath = path;
  state.outDir = dirname(path);
  setTimeline(tl);
}

async function loadPaths(paths) {
  showError("");
  if (!(await confirmDiscard())) return;
  for (const p of paths) {
    const kind = await invoke("kind", { path: p });
    if (kind === "audio") await setAudio(p);
  }
  for (const p of paths) {
    const kind = await invoke("kind", { path: p });
    if (kind === "lyrics") state.lyrics = p;
    else if (kind === "timeline") return openTimeline(p);
    else if (kind === "other") showError(`Unsupported file: ${basename(p)}`);
  }
  refreshSource();
  showView("setup");
}

async function confirmDiscard() {
  if (!state.dirty) return true;
  return ask("The timeline has unsaved edits. Discard them?", { title: "LyricQ", kind: "warning" });
}

// ------------------------------------------------------------------ align

async function runAlign() {
  showError("");
  if (!(await confirmDiscard())) return;
  state.busy = true;
  refreshSource();
  showView("setup");
  $("progress").hidden = false;
  $("bar").value = 0;
  $("status").textContent = "Starting…";
  drawArt(0);
  try {
    state.skipped = "";
    const tl = await invoke("align", {
      req: {
        audio: state.audio,
        lyrics: state.lyrics,
        preset: state.preset,
        gpu: $("gpu").checked,
        parts: $("parts").checked,
        level: "syllable",
      },
    });
    state.jsonPath = null;
    setTimeline(tl);
    if (state.skipped) $("sheet-note").textContent += ` · not aligned (performance notes): ${state.skipped}`;
    state.caps = await invoke("capabilities");
    fillPresets();
  } catch (e) {
    showError(String(e));
  } finally {
    state.busy = false;
    $("progress").hidden = true;
    drawArt(ART_IDLE);
    $("to-sheet").hidden = $("setup").hidden || !state.tl;
    refreshSource();
  }
}

const STAGE_LABEL = { download: "Downloading", decode: "Decoding", separate: "Separating vocals", recognize: "Recognizing", align: "Aligning" };

function meanConf(tl) {
  return tl.lines.length ? tl.lines.reduce((a, l) => a + l.confidence, 0) / tl.lines.length : 0;
}

function fillPresets() {
  $("presets").replaceChildren(...state.caps.presets.map((p) => {
    const input = h("input", { type: "radio", name: "preset", value: p.name, onchange: () => { state.preset = p.name; } });
    input.checked = p.name === state.preset;
    const notes = [`Model ${p.model}`, p.separate ? "listens to the separated vocals" : "listens to the full mix"];
    if (!p.installed) notes.push(`first run downloads ${p.download_mb} MB`);
    return h("label", {}, input, h("span", {}, h("b", {}, p.name === "fast" ? "Fast" : "Accurate"), notes.join(", ")));
  }));
}

// ------------------------------------------------------------------ editing

function setTimeline(tl) {
  state.tl = tl;
  state.undo = [];
  state.redo = [];
  state.sel = 0;
  state.view0 = 0;
  state.word = 0;
  state.edited = new Set();
  state.editedWords = new Set();
  setDirty(false);
  $("out-dir").textContent = state.outDir || "";
  $("written").replaceChildren();
  $("song").textContent = tl.meta?.title || state.stem || tl.audio.file;
  $("sheet-note").textContent = `${tl.meta?.artist ? `${tl.meta.artist} · ` : ""}${tl.lines.length} lines · mean confidence ${meanConf(tl).toFixed(2)}`;
  renderLines();
  $("sheet").scrollTop = 0;
  showView("sheet");
}

function setDirty(d) {
  state.dirty = d;
  $("saved").textContent = d ? "Unsaved edits" : "";
  $("undo").disabled = !state.undo.length;
  $("redo").disabled = !state.redo.length;
}

// Undo state: the lines plus the hand-edited marks, so an undone edit is up for review again.
const packState = () => JSON.stringify([state.tl.lines, [...state.edited], [...state.editedWords]]);

function snapshot() {
  state.undo.push(packState());
  if (state.undo.length > 200) state.undo.shift();
  state.redo = [];
}

function restore(from, to) {
  if (!from.length) return;
  to.push(packState());
  const [lines, edited, editedWords] = JSON.parse(from.pop());
  state.tl.lines = lines;
  state.edited = new Set(edited);
  state.editedWords = new Set(editedWords);
  state.word = Math.max(0, Math.min(state.word, selWords().length - 1));
  setDirty(true);
  renderLines();
  draw();
}

// Move a word to [start, end], remapping its syllables linearly.
function placeWord(w, start, end) {
  const os = w.start_ms, oe = w.end_ms;
  const map = (t) => (oe > os ? Math.round(start + ((t - os) * (end - start)) / (oe - os)) : start);
  for (const s of w.syllables || []) {
    s.start_ms = map(s.start_ms);
    s.end_ms = map(s.end_ms);
  }
  w.start_ms = start;
  w.end_ms = end;
}

// Move a line to [start, end], remapping its words and syllables linearly. `manual` marks the line
// as checked by hand for this session; the saved confidence stays the aligner's.
function setLine(i, start, end, manual = true) {
  const l = state.tl.lines[i];
  const dur = durationMs() || Infinity;
  start = Math.max(0, Math.min(Math.round(start), dur - MIN_LINE_MS));
  end = Math.max(start + MIN_LINE_MS, Math.min(Math.round(end), dur));
  const os = l.start_ms, oe = l.end_ms;
  const map = (t) => (oe > os ? Math.round(start + ((t - os) * (end - start)) / (oe - os)) : start);
  for (const w of l.words || []) placeWord(w, map(w.start_ms), map(w.end_ms));
  l.start_ms = start;
  l.end_ms = end;
  if (manual) state.edited.add(i);
}

// End line i at t. Only the part after its last word is cut when that is enough, so word times
// (possibly fixed by hand) stay put.
function trimLineEnd(i, t) {
  const l = state.tl.lines[i];
  const last = l.words && l.words[l.words.length - 1];
  const end = Math.max(l.start_ms + MIN_LINE_MS, Math.round(t));
  if (last && last.end_ms <= end) l.end_ms = end;
  else setLine(i, l.start_ms, end, false);
}

const selWords = () => state.tl?.lines[state.sel]?.words || [];
const wordEditing = () => state.wordMode && selWords().length > 0;

// Move word k of line i to [start, end]. Neighbours in the line stay in order: a word in the way is
// pushed (keeping its length), an overlapped end is cut, and a previous word that ended where this
// one started keeps touching it. The line's start and end follow its first and last words.
function setWord(i, k, start, end) {
  const lines = state.tl.lines;
  const l = lines[i], ws = l.words, w = ws[k], n = ws.length;
  const dur = durationMs() || Infinity;
  const prevLine = lines[i - 1], nextLine = lines[i + 1];
  const tail = Math.max(0, l.end_ms - ws[n - 1].end_ms);
  const glued = k > 0 && ws[k - 1].end_ms >= w.start_ms;
  const linesApart = prevLine && prevLine.end_ms <= l.start_ms;
  start = Math.max(k * MIN_LINE_MS, Math.min(Math.round(start), dur - (n - k) * MIN_LINE_MS));
  end = Math.max(start + MIN_LINE_MS, Math.min(Math.round(end), dur));
  placeWord(w, start, end);
  const push = (j, to) => placeWord(ws[j], to, Math.min(dur, to + (ws[j].end_ms - ws[j].start_ms)));
  for (let j = k + 1; j < n && ws[j].start_ms < ws[j - 1].start_ms + MIN_LINE_MS; j++) push(j, ws[j - 1].start_ms + MIN_LINE_MS);
  for (let j = k - 1; j >= 0 && ws[j].start_ms > ws[j + 1].start_ms - MIN_LINE_MS; j--) push(j, ws[j + 1].start_ms - MIN_LINE_MS);
  if (glued) placeWord(ws[k - 1], ws[k - 1].start_ms, w.start_ms);
  for (let j = 0; j < n - 1; j++) {
    if (ws[j].end_ms > ws[j + 1].start_ms) placeWord(ws[j], ws[j].start_ms, ws[j + 1].start_ms);
  }
  const lastEnd = ws[n - 1].end_ms;
  l.start_ms = ws[0].start_ms;
  l.end_ms = Math.max(lastEnd, Math.min(lastEnd + tail, dur, nextLine ? nextLine.start_ms : Infinity));
  if (linesApart && prevLine.end_ms > l.start_ms) trimLineEnd(i - 1, l.start_ms);
  state.edited.add(i);
  state.editedWords.add(`${i}:${k}`);
}

const needsReview = (i) => state.tl.lines[i].confidence < REVIEW_BELOW && !state.edited.has(i);

// Keep lines in order after line i moved: later lines that now start too early are pushed back
// (keeping their length), earlier lines that now end too late are cut. Pushed lines keep their
// confidence: they still need a look.
function keepOrder(i) {
  const lines = state.tl.lines;
  for (let j = i + 1; j < lines.length; j++) {
    const min = lines[j - 1].start_ms + MIN_LINE_MS;
    if (lines[j].start_ms >= min) break;
    setLine(j, min, min + (lines[j].end_ms - lines[j].start_ms), false);
  }
  for (let j = i - 1; j >= 0; j--) {
    const max = lines[j + 1].start_ms - MIN_LINE_MS;
    if (lines[j].start_ms <= max) break;
    setLine(j, max, max + (lines[j].end_ms - lines[j].start_ms), false);
  }
}

function edit(fn) {
  snapshot();
  fn();
  keepOrder(state.sel);
  setDirty(true);
  renderLines();
  draw();
}

// Selected word starts at the playhead, then the next word (of the next line, if needed) is selected.
function tapWord() {
  const i = state.sel, k = state.word, w = selWords()[k], t = nowMs();
  const end = w.end_ms > t + MIN_LINE_MS ? w.end_ms : t + (w.end_ms - w.start_ms);
  edit(() => setWord(i, k, t, end));
  stepWord(1, false);
}

// Select the word `d` places away, moving on to the neighbouring line at either end.
function stepWord(d, seek) {
  const k = state.word + d;
  if (k >= 0 && k < selWords().length) selectWord(state.sel, k, seek);
  else {
    const to = state.sel + d;
    if (to < 0 || to >= state.tl.lines.length) return;
    selectWord(to, d < 0 ? (state.tl.lines[to].words || []).length - 1 : 0, seek);
  }
}

function selectWord(i, k, seek) {
  select(i, false);
  state.word = Math.max(0, k);
  renderWords();
  const w = selWords()[state.word];
  if (seek && w) {
    player.currentTime = w.start_ms / 1000;
    ensureVisible(w.start_ms);
  }
  draw();
}

function setWordMode(on) {
  state.wordMode = on;
  $("word-mode").setAttribute("aria-pressed", String(on));
  renderWords();
  draw();
}

// Selected line starts at the playhead; the previous line ends there if it overlapped.
function tap() {
  if (wordEditing()) return tapWord();
  const lines = state.tl.lines;
  const i = state.sel;
  if (i >= lines.length) return;
  const t = nowMs();
  edit(() => {
    const l = lines[i];
    let end = l.end_ms;
    if (end <= t + MIN_LINE_MS) {
      const next = lines[i + 1];
      end = Math.min(next ? Math.max(next.start_ms, t + MIN_LINE_MS) : durationMs(), t + (l.end_ms - l.start_ms));
    }
    setLine(i, t, end);
    keepOrder(i);
    const prev = lines[i - 1];
    if (prev && prev.end_ms > t) trimLineEnd(i - 1, t);
  });
  select(Math.min(i + 1, lines.length - 1), false);
}

function endHere() {
  const l = state.tl.lines[state.sel];
  if (!l) return;
  const t = nowMs();
  if (wordEditing()) {
    const w = selWords()[state.word];
    if (t > w.start_ms) edit(() => setWord(state.sel, state.word, w.start_ms, t));
    return;
  }
  if (t <= l.start_ms) return;
  edit(() => setLine(state.sel, l.start_ms, t));
}

// Move the selected line or word by `deltaMs`: its "start", its "end" or the "whole" of it.
function nudge(deltaMs, what) {
  const l = state.tl.lines[state.sel];
  if (!l) return;
  const word = wordEditing() ? selWords()[state.word] : null;
  const s = word || l;
  const start = s.start_ms + (what === "end" ? 0 : deltaMs);
  let end = s.end_ms + (what === "start" ? 0 : deltaMs);
  if (what === "end") {
    // The end stops at the shortest length, the next word and the end of the song; then there is nothing to undo.
    const next = word && selWords()[state.word + 1];
    const max = next ? next.start_ms : durationMs() || Infinity;
    end = Math.max(start + MIN_LINE_MS, Math.min(end, Math.max(max, s.end_ms)));
    if (end === s.end_ms) return;
  }
  edit(() => (word ? setWord(state.sel, state.word, start, end) : setLine(state.sel, start, end)));
  if (player.paused) {
    ensureVisible(what === "end" ? s.end_ms : s.start_ms);
    draw();
  }
}

function select(i, seek) {
  const n = state.tl.lines.length;
  const sel = Math.max(0, Math.min(i, n - 1));
  if (sel !== state.sel) state.word = 0;
  state.sel = sel;
  const rows = $("lines").children;
  for (const r of rows) r.classList.toggle("sel", Number(r.dataset.i) === state.sel);
  rows[state.sel]?.scrollIntoView({ block: "nearest" });
  if (seek) {
    player.currentTime = state.tl.lines[state.sel].start_ms / 1000;
    ensureVisible(state.tl.lines[state.sel].start_ms);
  }
  renderWords();
  draw();
}

// The next line to check after the selected one, starting over at the end.
function nextReview() {
  const n = state.tl.lines.length;
  for (let d = 1; d <= n; d++) {
    const i = (state.sel + d) % n;
    if (needsReview(i)) return select(i, true);
  }
}

// ------------------------------------------------------------------ lyric sheet

function renderLines() {
  const lines = state.tl.lines;
  const timeInput = (i, key) => {
    const inp = h("input", { type: "text", value: fmtMs(lines[i][key]), "aria-label": `Line ${i + 1} ${key === "start_ms" ? "start" : "end"}` });
    inp.addEventListener("click", (e) => e.stopPropagation());
    inp.addEventListener("change", () => {
      const v = parseMs(inp.value);
      const l = lines[i];
      let start = l.start_ms, end = l.end_ms;
      if (key === "start_ms" && v !== null) {
        // A start past the end moves the whole line.
        if (v >= end) end = v + (l.end_ms - l.start_ms);
        start = v;
      } else if (v !== null) end = v;
      if (v === null || end <= start) {
        inp.classList.add("invalid");
        return;
      }
      if (state.sel !== i) state.word = 0;
      state.sel = i;
      edit(() => setLine(i, start, end));
    });
    inp.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === "Escape") inp.blur();
    });
    return inp;
  };
  const rows = lines.map((l, i) => {
    const byHand = state.edited.has(i), low = needsReview(i);
    const conf = h("span", { class: "conf", title: byHand ? "edited by hand" : "aligner confidence" },
      `${low ? "Check " : ""}${l.confidence.toFixed(2)}${byHand ? " ✓" : ""}`);
    const text = h("span", { class: "text" }, ...(l.singer ? [h("span", { class: "singer" }, l.singer)] : []),
      h("span", { class: "lyric" }, ...lineSpans(l)));
    const li = h("li", { "data-i": String(i) },
      h("span", { class: "times" }, timeInput(i, "start_ms"), timeInput(i, "end_ms")), text, conf);
    li.classList.toggle("stanza", i > 0 && l.stanza !== lines[i - 1].stanza);
    li.classList.toggle("low", low);
    li.classList.toggle("manual", byHand);
    li.classList.toggle("sel", i === state.sel);
    li.addEventListener("click", (e) => {
      const k = e.target.closest(".w")?.dataset.k;
      if (state.wordMode && k !== undefined) selectWord(i, Number(k), true);
      else select(i, true);
    });
    return li;
  });
  $("lines").replaceChildren(...rows);
  const review = lines.filter((_, i) => needsReview(i)).length;
  $("next-review").disabled = !review;
  $("next-review").textContent = review ? `Next of ${review} to check` : "Nothing left to check";
  lastNow = -2; // the rows are new
  renderWords();
  updateNow();
}

// Word mode: show the words of the selected line as blocks, and the times of the selected word.
function renderWords() {
  for (const li of $("lines").querySelectorAll(".words")) {
    li.classList.remove("words");
    for (const el of li.querySelectorAll(".w")) {
      el.className = "w";
      el.removeAttribute("title");
    }
  }
  const info = $("word-info");
  info.hidden = !state.wordMode || !state.tl;
  if (info.hidden) return;
  const ws = selWords();
  const w = ws[state.word];
  info.textContent = w ? `${fmtMs(w.start_ms)} – ${fmtMs(w.end_ms)}` : "No word times in this line";
  info.title = w ? "Selected word" : "Align the song again to get word times. Until then the keys edit the line.";
  if (!ws.length) return;
  const li = $("lines").children[state.sel];
  li.classList.add("words");
  for (const el of li.querySelectorAll(".w")) {
    const k = Number(el.dataset.k), word = ws[k];
    const byHand = state.editedWords.has(`${state.sel}:${k}`);
    el.classList.add("edit");
    el.classList.toggle("hand", byHand);
    el.classList.toggle("doubt", !byHand && word.confidence < REVIEW_BELOW);
    el.classList.toggle("picked", k === state.word);
    el.title = `${fmtMs(word.start_ms)} – ${fmtMs(word.end_ms)} · ${byHand ? "edited by hand" : `confidence ${word.confidence.toFixed(2)}`}`;
  }
}

function currentLine(t) {
  const lines = state.tl.lines;
  let idx = -1;
  for (let i = 0; i < lines.length; i++) {
    if (lines[i].start_ms <= t) idx = i;
    else break;
  }
  return idx;
}

let lastNow = -2;
function updateNow() {
  if (!state.tl) return;
  const t = nowMs();
  const i = currentLine(t);
  const lines = state.tl.lines;
  const rows = $("lines").children;
  if (i !== lastNow) {
    rows[lastNow]?.classList.remove("now");
    rows[i]?.classList.add("now");
    if (i >= 0 && !player.paused) rows[i]?.scrollIntoView({ block: "nearest" });
    lastNow = i;
  }
  if (i >= 0) {
    const l = lines[i];
    for (const el of rows[i].querySelectorAll(".w")) {
      const s = el.dataset.k === undefined ? l : l.words[Number(el.dataset.k)];
      const p = Math.max(0, Math.min(1, (t - s.start_ms) / Math.max(1, s.end_ms - s.start_ms)));
      el.style.setProperty("--p", `${(p * 100).toFixed(1)}%`);
    }
  }
  $("clock").textContent = fmtMs(t);
  $("total").textContent = `/ ${fmtMs(durationMs())}`;
}

// The line text as one span per word (data-k: its index), or a single span without word times.
// Words split the line text; the original spacing is kept by locating each word in order.
function lineSpans(l) {
  if (!l.words?.length) return [h("span", { class: "w" }, l.text)];
  const out = [];
  let pos = 0;
  let found = true;
  l.words.forEach((w, k) => {
    const at = found ? l.text.indexOf(w.text, pos) : -1;
    if (at < 0) found = false;
    if (at > pos) out.push(l.text.slice(pos, at));
    else if (!found && out.length) out.push(" ");
    out.push(h("span", { class: "w", "data-k": String(k) }, w.text));
    if (at >= 0) pos = at + w.text.length;
  });
  if (found && pos < l.text.length) out.push(l.text.slice(pos));
  return out;
}

// ------------------------------------------------------------------ waveform

const css = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
const spanMs = () => Number($("zoom").value) * 1000;

function fitCanvas(c) {
  const dpr = window.devicePixelRatio || 1;
  const w = Math.round(c.clientWidth * dpr), hh = Math.round(c.clientHeight * dpr);
  if (c.width !== w || c.height !== hh) {
    c.width = w;
    c.height = hh;
  }
  return dpr;
}

// Peaks between the heights `top` and `bottom`.
function drawPeaks(ctx, w, top, bottom, t0, t1) {
  const p = state.peaks;
  if (!p || !p.duration_ms) return;
  const n = p.max.length;
  ctx.fillStyle = css("--dock-ink");
  ctx.globalAlpha = 0.6;
  const half = (bottom - top) / 2, mid = top + half;
  for (let x = 0; x < w; x++) {
    const a = Math.floor(((t0 + ((t1 - t0) * x) / w) / p.duration_ms) * n);
    const b = Math.max(a + 1, Math.floor(((t0 + ((t1 - t0) * (x + 1)) / w) / p.duration_ms) * n));
    if (a >= n || b <= 0) continue;
    let lo = 0, hi = 0;
    for (let k = Math.max(0, a); k < Math.min(n, b); k++) {
      if (p.min[k] < lo) lo = p.min[k];
      if (p.max[k] > hi) hi = p.max[k];
    }
    ctx.fillRect(x, mid - hi * half * 0.95, 1, Math.max(1, (hi - lo) * half * 0.95));
  }
  ctx.globalAlpha = 1;
}

function draw() {
  drawWave();
  drawOverview();
}

const canvasFont = (px, weight) => `${weight} ${px}px ${css("--font")}`;

// Text inside [x0, x1], cut at the edge.
function clipText(ctx, text, x0, x1, y, pad) {
  ctx.save();
  ctx.beginPath();
  ctx.rect(x0, 0, Math.max(0, x1 - x0 - pad / 2), ctx.canvas.height);
  ctx.clip();
  ctx.fillText(text, Math.max(x0, 0) + pad, y);
  ctx.restore();
}

// From the top: a tab with the text of each line, the waveform, the words being edited, the seconds.
function drawWave() {
  const c = $("wave");
  if (c.offsetParent === null) return;
  const dpr = fitCanvas(c);
  const ctx = c.getContext("2d");
  const w = c.width, hh = c.height;
  const t0 = state.view0, t1 = t0 + spanMs();
  const X = (t) => ((t - t0) / (t1 - t0)) * w;
  const ink = css("--dock-ink"), mark = css("--dock-mark"), onMark = css("--dock-on-mark"), dock = css("--dock");
  const tab = 26 * dpr, foot = hh - 20 * dpr, wordH = 24 * dpr;
  ctx.clearRect(0, 0, w, hh);
  const lines = state.tl ? state.tl.lines : [];
  ctx.font = canvasFont(13 * dpr, 600);
  lines.forEach((l, i) => {
    if (l.end_ms < t0 || l.start_ms > t1) return;
    const x0 = X(l.start_ms), x1 = X(l.end_ms);
    const low = needsReview(i), sel = i === state.sel;
    ctx.fillStyle = low ? mark : ink;
    ctx.globalAlpha = sel ? 0.26 : 0.1;
    ctx.fillRect(x0, tab, x1 - x0, foot - tab);
    ctx.globalAlpha = sel || low ? 1 : 0.24;
    ctx.fillRect(x0, 0, x1 - x0, tab);
    ctx.globalAlpha = 1;
    ctx.fillRect(x0 - dpr, 0, 2 * dpr, foot);
    ctx.globalAlpha = 0.6;
    ctx.fillRect(x1 - dpr / 2, 0, dpr, foot);
    if (!(sel && wordEditing())) {
      for (const wd of l.words || []) ctx.fillRect(X(wd.start_ms), foot - 9 * dpr, dpr, 9 * dpr);
    }
    ctx.globalAlpha = 1;
    ctx.fillStyle = low ? onMark : sel ? dock : ink;
    clipText(ctx, l.text, x0, x1, 18 * dpr, 8 * dpr);
  });
  const editing = wordEditing();
  drawPeaks(ctx, w, tab, editing ? foot - wordH : foot, t0, t1);
  if (editing) {
    selWords().forEach((wd, k) => {
      const xw = X(wd.start_ms), xe = X(wd.end_ms), picked = k === state.word;
      ctx.fillStyle = ink;
      if (picked) {
        ctx.globalAlpha = 0.3;
        ctx.fillRect(xw, tab, xe - xw, foot - tab);
      }
      ctx.globalAlpha = picked ? 1 : 0.28;
      ctx.fillRect(xw, foot - wordH, xe - xw, wordH);
      ctx.globalAlpha = 1;
      ctx.fillRect(xw - dpr / 2, tab, dpr, foot - tab);
      ctx.fillRect(xe - dpr / 2, foot - wordH, dpr, wordH);
      ctx.fillStyle = picked ? dock : ink;
      clipText(ctx, wd.text, xw, xe, foot - 7 * dpr, 6 * dpr);
    });
  }
  // time ticks every second
  ctx.fillStyle = ink;
  ctx.font = canvasFont(11 * dpr, 500);
  for (let s = Math.ceil(t0 / 1000); s * 1000 <= t1; s++) {
    const x = X(s * 1000);
    ctx.fillRect(x, foot, dpr, 5 * dpr);
    if (s % (spanMs() > 20000 ? 5 : 1) === 0) ctx.fillText(fmtMs(s * 1000).slice(0, 5), x + 4 * dpr, hh - 6 * dpr);
  }
  if (state.drag?.snap != null) {
    const x = X(state.drag.snap);
    ctx.save();
    ctx.strokeStyle = ink;
    ctx.lineWidth = 3 * dpr;
    ctx.setLineDash([4 * dpr, 3 * dpr]);
    ctx.beginPath();
    ctx.moveTo(x, tab);
    ctx.lineTo(x, foot);
    ctx.stroke();
    ctx.restore();
  }
  // playhead
  const px = X(nowMs());
  ctx.fillStyle = ink;
  // Thicker while a dragged edge is stuck to it.
  const bar = state.drag?.snap != null && state.drag.snap === snapPlayhead() ? 5 * dpr : 2 * dpr;
  ctx.fillRect(px - bar / 2, 0, bar, hh);
  ctx.beginPath();
  ctx.moveTo(px - 7 * dpr, hh);
  ctx.lineTo(px + 7 * dpr, hh);
  ctx.lineTo(px, hh - 10 * dpr);
  ctx.fill();
}

function drawOverview() {
  const c = $("overview");
  if (c.offsetParent === null) return;
  const dpr = fitCanvas(c);
  const ctx = c.getContext("2d");
  const w = c.width, hh = c.height;
  const d = durationMs() || 1;
  const ink = css("--dock-ink"), mark = css("--dock-mark");
  ctx.clearRect(0, 0, w, hh);
  ctx.globalAlpha = 0.22;
  ctx.fillStyle = ink;
  ctx.fillRect((state.view0 / d) * w, 0, (spanMs() / d) * w, hh);
  ctx.globalAlpha = 1;
  drawPeaks(ctx, w, 6 * dpr, hh, 0, d);
  // Only lines to check are marked: the rest are in the waveform below.
  ctx.fillStyle = mark;
  (state.tl ? state.tl.lines : []).forEach((l, i) => {
    if (needsReview(i)) ctx.fillRect((l.start_ms / d) * w, 0, Math.max(3 * dpr, ((l.end_ms - l.start_ms) / d) * w), 6 * dpr);
  });
  ctx.fillStyle = ink;
  ctx.fillRect((nowMs() / d) * w - dpr, 0, 2 * dpr, hh);
}

function ensureVisible(t) {
  const span = spanMs();
  if (t < state.view0 || t > state.view0 + span) state.view0 = Math.max(0, t - span * 0.25);
}

function waveTime(e) {
  const r = $("wave").getBoundingClientRect();
  return state.view0 + ((e.clientX - r.left) / r.width) * spanMs();
}

function edgeAt(e) {
  if (!state.tl) return null;
  const r = $("wave").getBoundingClientRect();
  const pxPerMs = r.width / spanMs();
  const t = waveTime(e);
  let best = null;
  // In word mode only the selected line's words can be dragged.
  const editing = wordEditing();
  const spans = editing ? selWords() : state.tl.lines;
  spans.forEach((l, j) => {
    for (const edge of ["start_ms", "end_ms"]) {
      const time = l[edge];
      const d = Math.abs(time - t) * pxPerMs;
      if (d > EDGE_PX) continue;
      // Prefer starts, except at a shared line boundary: grab the edge on the pointer's side.
      const score = d - (edge === "start_ms" ? 0.5 : 0);
      const shared = !editing && best && best.i !== j && best.time === time && best.edge !== edge;
      const preferred = t < time ? "end_ms" : "start_ms";
      if (shared ? edge === preferred : !best || score < best.score) {
        best = { i: editing ? state.sel : j, k: editing ? j : null, edge, score, time };
      }
    }
  });
  return best;
}

// Dragging never pushes other words or lines: the edge stops at its neighbours.
function dragWord({ i, k, edge }, t) {
  const ws = state.tl.lines[i].words, w = ws[k];
  if (edge === "start_ms") {
    const before = k > 0 ? ws[k - 1] : state.tl.lines[i - 1];
    const min = before ? before.start_ms + MIN_LINE_MS : 0;
    setWord(i, k, Math.max(min, Math.min(t, w.end_ms - MIN_LINE_MS)), w.end_ms);
  } else {
    const max = k < ws.length - 1 ? ws[k + 1].start_ms : durationMs() || Infinity;
    setWord(i, k, w.start_ms, Math.min(max, Math.max(t, w.start_ms + MIN_LINE_MS)));
  }
}

// The playhead as a place for a dragged edge to snap to; not while it is moving.
const snapPlayhead = () => (player.paused ? Math.round(nowMs()) : null);

function dragLine(drag, t, snapMs) {
  const { i, edge } = drag;
  const lines = state.tl.lines, l = lines[i];
  const start = edge === "start_ms";
  const dur = durationMs() || Infinity;
  const neighbour = start ? lines[i - 1]?.end_ms : lines[i + 1]?.start_ms;
  const min = start ? 0 : l.start_ms + MIN_LINE_MS;
  const max = start ? Math.min(l.end_ms, dur) - MIN_LINE_MS : dur;
  // The nearest of the neighbour and the playhead; the neighbour when both are equally near.
  drag.snap = [neighbour, snapPlayhead()]
    .filter((s) => s != null && s >= min && s <= max && Math.abs(s - t) <= snapMs)
    .sort((a, b) => Math.abs(a - t) - Math.abs(b - t))[0] ?? null;
  t = Math.max(min, Math.min(drag.snap ?? t, max));
  if (start) setLine(i, t, l.end_ms);
  else setLine(i, l.start_ms, t);
}

function setupWave() {
  const c = $("wave");
  c.addEventListener("pointermove", (e) => {
    if (state.drag) {
      const t = waveTime(e);
      const snapMs = (SNAP_PX / c.getBoundingClientRect().width) * spanMs();
      if (state.drag.k !== null) {
        const head = snapPlayhead();
        const near = head !== null && Math.abs(head - t) <= snapMs;
        dragWord(state.drag, near ? head : t);
        // Words stop at their neighbours, so the edge may not have reached the playhead.
        state.drag.snap = near && selWords()[state.drag.k][state.drag.edge] === head ? head : null;
        renderWords();
      } else {
        dragLine(state.drag, t, snapMs);
      }
      draw();
      return;
    }
    c.style.cursor = edgeAt(e) ? "ew-resize" : "crosshair";
  });
  c.addEventListener("pointerdown", (e) => {
    if (!state.tl) return;
    const edge = edgeAt(e);
    if (edge) {
      snapshot();
      state.drag = edge;
      if (edge.k === null) select(edge.i, false);
      else selectWord(edge.i, edge.k, false);
      c.setPointerCapture(e.pointerId);
      return;
    }
    const t = waveTime(e);
    player.currentTime = Math.max(0, t / 1000);
    const i = state.tl.lines.findIndex((l) => l.start_ms <= t && t < l.end_ms);
    if (i >= 0) {
      const k = (state.tl.lines[i].words || []).findIndex((w) => w.start_ms <= t && t < w.end_ms);
      selectWord(i, k >= 0 ? k : i === state.sel ? state.word : 0, false);
    }
    draw();
    updateNow();
  });
  const end = () => {
    if (!state.drag) return;
    keepOrder(state.drag.i);
    state.drag = null;
    setDirty(true);
    renderLines();
    draw();
  };
  c.addEventListener("pointerup", end);
  c.addEventListener("pointercancel", end);
  c.addEventListener("wheel", (e) => {
    e.preventDefault();
    const d = e.deltaX || e.deltaY;
    state.view0 = Math.max(0, Math.min(durationMs() - spanMs() / 2, state.view0 + (d / c.clientWidth) * spanMs()));
    draw();
  }, { passive: false });
  setupOverview();
}

// Press to jump, keep dragging to move through the song.
function setupOverview() {
  const c = $("overview");
  let drag = null; // { resume }: playback was on before the drag
  const seek = (e) => {
    const r = c.getBoundingClientRect();
    const at = Math.max(0, Math.min(1, (e.clientX - r.left) / r.width));
    const t = at * durationMs();
    player.currentTime = t / 1000;
    state.view0 = Math.max(0, t - spanMs() / 2);
    draw();
    updateNow();
  };
  c.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || !durationMs()) return;
    drag = { resume: false };
    c.setPointerCapture(e.pointerId);
    seek(e);
  });
  c.addEventListener("pointermove", (e) => {
    if (!drag) return;
    // Silent while dragging: restarting the sound at every move would stutter.
    if (!player.paused) {
      drag.resume = true;
      player.pause();
    }
    seek(e);
  });
  const end = () => {
    if (!drag) return;
    const { resume } = drag;
    drag = null;
    // At the very end play() would start the song over.
    if (resume && player.currentTime < player.duration) player.play();
  };
  c.addEventListener("pointerup", end);
  c.addEventListener("pointercancel", end);
}

function tick() {
  if (!player.paused && state.follow) {
    const t = nowMs(), span = spanMs();
    if (t > state.view0 + span * 0.85 || t < state.view0) state.view0 = Math.max(0, t - span * 0.25);
  }
  draw();
  updateNow();
  if (!player.paused) requestAnimationFrame(tick);
}

// ------------------------------------------------------------------ save / export

async function saveJson(as) {
  let path = state.jsonPath;
  if (!path || as) {
    const def = state.outDir ? `${state.outDir}${sep(state.outDir)}${state.stem || "lyrics"}.json` : undefined;
    path = await save({ defaultPath: def, filters: [{ name: "LyricQ timeline", extensions: ["json"] }] });
    if (!path) return;
  }
  await invoke("save_timeline", { path, timeline: state.tl });
  state.jsonPath = path;
  setDirty(false);
  $("saved").textContent = `Saved ${basename(path)}`;
}

async function doExport() {
  $("export-error").hidden = true;
  $("written").replaceChildren();
  const formats = [...document.querySelectorAll("#formats input:checked")].map((i) => i.value);
  try {
    const written = await invoke("export", {
      req: {
        timeline: state.tl,
        dir: state.outDir,
        stem: state.stem || "lyrics",
        formats,
        level: $("level").value || null,
        parts: $("exp-parts").checked,
        frames: $("frames").checked,
        fps: Number($("fps").value),
        overwrite: $("overwrite").checked,
      },
    });
    $("written").replaceChildren(...written.map((p) => h("li", {}, `✓ ${basename(p)}`)));
  } catch (e) {
    $("export-error").hidden = false;
    $("export-error").textContent = (String(e) + (String(e).includes("exists") ? "\nTick \"Overwrite existing files\" to replace it." : ""));
  }
}

// ------------------------------------------------------------------ command line tool

async function cliTool(action) {
  $("cli-install").disabled = $("cli-remove").disabled = true;
  try {
    const s = await invoke("cli_tool", { action });
    state.cli = s;
    renderCli(s);
  } catch (e) {
    showError(`command line tool: ${e}`);
  } finally {
    $("cli-install").disabled = $("cli-remove").disabled = false;
  }
}

function renderCli(s) {
  const v = (x) => (x ? ` ${x}` : "");
  const text = {
    missing: s.bundled_version
      ? `Use lyricq${v(s.bundled_version)} in a terminal, for batches and scripts. It will be installed as ${s.dest}.`
      : "This build of the app does not include the command line tool.",
    current: `lyricq${v(s.installed_version)} is installed: ${s.dest}`,
    outdated: `lyricq${v(s.installed_version)} is installed: ${s.dest}. This app includes ${s.bundled_version === s.installed_version ? "a different build of it" : `version${v(s.bundled_version)}`}.`,
    foreign: `${s.dest} exists${s.installed_version ? ` (version ${s.installed_version})` : ""}, but LyricQ did not install it.`,
  };
  $("cli-status").textContent = text[s.state];
  const label = { missing: "Install", current: "", outdated: "Update", foreign: "Replace…" }[s.state];
  $("cli-install").textContent = label;
  $("cli-install").hidden = !label || !s.bundled_version;
  $("cli-remove").hidden = s.state !== "current" && s.state !== "outdated";
  const there = s.state !== "missing";
  $("cli-path").hidden = !there || s.on_path;
  // Windows has no one-line command that is safe for every PATH: name the folder instead.
  $("cli-path-cmd").textContent = s.path_command || `Add to the user variable "Path": ${dirname(s.dest)}`;
  $("cli-other").hidden = !s.other;
  if (s.other) {
    $("cli-other").textContent = there
      ? s.other_first
        ? `Your terminal runs another lyricq first: ${s.other}`
        : `Another lyricq is also installed: ${s.other}. Your terminal runs the one from LyricQ first.`
      : `lyricq is already available in your terminal: ${s.other}`;
  }
}

async function cliInstall() {
  showError("");
  if (state.cli.state !== "foreign") return cliTool("install");
  if (await ask(`Replace ${state.cli.dest}? LyricQ did not install it, and the current file will be lost.`, { title: "LyricQ", kind: "warning" })) {
    return cliTool("replace");
  }
}

// ------------------------------------------------------------------ updates

const AUTO_UPDATE_KEY = "lyricq.check-updates"; // "off" when the user opted out

async function initUpdates() {
  const s = await invoke("update_check", { look: false });
  $("update-box").hidden = !s.supported;
  if (!s.supported) return;
  $("update-auto").checked = localStorage.getItem(AUTO_UPDATE_KEY) !== "off";
  // At start, being offline is not worth an error message.
  if ($("update-auto").checked) await checkUpdate(true);
}

async function checkUpdate(quiet) {
  $("update-check").disabled = true;
  $("update-status").textContent = quiet ? "" : "Checking…";
  try {
    const s = await invoke("update_check", { look: true });
    $("update-status").textContent = s.version ? `Version ${s.version} is available.` : `Version ${s.current} is the latest.`;
    $("update-banner").hidden = !s.version;
    if (s.version) {
      $("update-title").textContent = `LyricQ ${s.version} is available (you have ${s.current}).`;
      $("update-notes").textContent = s.notes || "";
      $("update-notes-box").hidden = !s.notes;
    }
  } catch (e) {
    $("update-status").textContent = quiet ? "" : `Could not check: ${e}`;
  } finally {
    $("update-check").disabled = false;
  }
}

async function installUpdate() {
  const buttons = [$("update-go"), $("update-later"), $("update-check")];
  showError("");
  buttons.forEach((b) => { b.disabled = true; });
  $("update-bar").removeAttribute("value"); // moving bar until the size is known
  $("update-bar").hidden = false;
  try {
    await invoke("update_download");
    // Asked after the download: the timeline may have been edited meanwhile.
    if (state.dirty && !(await ask("Restart without saving the timeline edits?", { title: "LyricQ", kind: "warning" }))) return;
    await invoke("update_install"); // restarts the app
  } catch (e) {
    showError(`update: ${e}`);
  } finally {
    $("update-bar").hidden = true;
    buttons.forEach((b) => { b.disabled = false; });
  }
}

// ------------------------------------------------------------------ keys

function onKey(e) {
  if (!state.tl || $("editor").hidden) return;
  const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement;
  const mod = e.metaKey || e.ctrlKey;
  if (mod && e.key.toLowerCase() === "s") {
    e.preventDefault();
    saveJson(e.shiftKey).catch((x) => showError(String(x)));
    return;
  }
  if (typing || e.target.closest?.(".pop")) return;
  // A button reached with the keyboard keeps its own keys (clicked ones lose the focus, see init).
  if ((e.key === " " || e.key === "Enter") && e.target instanceof HTMLButtonElement) return;
  if (mod && e.key.toLowerCase() === "z") {
    e.preventDefault();
    if (e.shiftKey) restore(state.redo, state.undo);
    else restore(state.undo, state.redo);
    return;
  }
  if (mod && e.key.toLowerCase() === "y") {
    e.preventDefault();
    restore(state.redo, state.undo);
    return;
  }
  const step = e.shiftKey ? 10 : 50;
  if (mod && !e.altKey && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
    e.preventDefault();
    nudge(e.key === "ArrowLeft" ? -step : step, "end");
    return;
  }
  if (mod) return;
  // By position, so it also works with a Korean or Japanese input method on.
  if (e.code === "KeyW") {
    e.preventDefault();
    setWordMode(!state.wordMode);
    return;
  }
  switch (e.key) {
    case " ": e.preventDefault(); togglePlay(); break;
    case "Enter": e.preventDefault(); tap(); break;
    case "]": e.preventDefault(); endHere(); break;
    case ",": if (wordEditing()) { e.preventDefault(); stepWord(-1, player.paused); } break;
    case ".": if (wordEditing()) { e.preventDefault(); stepWord(1, player.paused); } break;
    case "ArrowLeft": e.preventDefault(); nudge(-step, e.altKey ? "whole" : "start"); break;
    case "ArrowRight": e.preventDefault(); nudge(step, e.altKey ? "whole" : "start"); break;
    case "ArrowUp": e.preventDefault(); select(state.sel - 1, player.paused); break;
    case "ArrowDown": e.preventDefault(); select(state.sel + 1, player.paused); break;
    default: break;
  }
}

function togglePlay() {
  if (!state.audio) return;
  if (player.paused) player.play();
  else player.pause();
}

// ------------------------------------------------------------------ init

async function pickFile(name, exts) {
  const p = await open({ multiple: false, filters: [{ name, extensions: exts }] });
  return typeof p === "string" ? p : null;
}

async function init() {
  state.caps = await invoke("capabilities");
  $("version").textContent = `v${state.caps.version}`;
  fillPresets();
  $("gpu-wrap").hidden = !state.caps.gpu_build;
  $("formats").replaceChildren(...state.caps.formats.map((f) =>
    h("label", {}, h("input", { type: "checkbox", value: f, ...(f === "lrc" || f === "json" ? { checked: "" } : {}) }), h("span", {}, f.toUpperCase()))));

  refreshSource();
  drawArt(ART_IDLE);
  setupPops();
  // After a mouse click Space and Enter must play and tap again, not press the button once more.
  document.addEventListener("click", (e) => { if (e.detail) e.target.closest("button")?.blur(); });
  $("to-setup").addEventListener("click", () => showView("setup"));
  $("to-sheet").addEventListener("click", () => showView("sheet"));
  $("error-dismiss").addEventListener("click", () => showError(""));
  $("next-review").addEventListener("click", nextReview);
  $("tap").addEventListener("click", tap);
  $("end-here").addEventListener("click", endHere);
  $("follow").addEventListener("click", () => {
    state.follow = !state.follow;
    $("follow").setAttribute("aria-pressed", String(state.follow));
  });
  $("open-audio").addEventListener("click", async () => {
    const p = await pickFile("Audio", state.caps.audio_exts);
    if (p) loadPaths([p]).catch((e) => showError(String(e)));
  });
  $("open-lyrics").addEventListener("click", async () => {
    const p = await pickFile("Lyrics", state.caps.lyrics_exts);
    if (p) { state.lyrics = p; refreshSource(); }
  });
  $("open-timeline").addEventListener("click", async () => {
    const p = await pickFile("LyricQ timeline", ["json"]);
    if (p && (await confirmDiscard())) openTimeline(p).catch((e) => showError(String(e)));
  });
  $("run").addEventListener("click", runAlign);
  $("play").addEventListener("click", togglePlay);
  $("speed").addEventListener("change", () => { player.playbackRate = Number($("speed").value); });
  $("zoom").addEventListener("change", () => { ensureVisible(nowMs()); draw(); });
  $("word-mode").addEventListener("click", () => setWordMode(!state.wordMode));
  $("undo").addEventListener("click", () => restore(state.undo, state.redo));
  $("redo").addEventListener("click", () => restore(state.redo, state.undo));
  $("save").addEventListener("click", () => saveJson(false).catch((e) => showError(String(e))));
  $("export").addEventListener("click", doExport);
  $("cli-install").addEventListener("click", cliInstall);
  $("cli-remove").addEventListener("click", () => { showError(""); cliTool("remove"); });
  cliTool("status"); // not awaited: asking the shell for its PATH can take a second
  $("update-check").addEventListener("click", () => checkUpdate(false));
  $("update-go").addEventListener("click", installUpdate);
  $("update-later").addEventListener("click", () => { $("update-banner").hidden = true; });
  $("update-auto").addEventListener("change", (e) => localStorage.setItem(AUTO_UPDATE_KEY, e.target.checked ? "on" : "off"));
  $("pick-out").addEventListener("click", async () => {
    const d = await open({ directory: true, multiple: false });
    if (typeof d === "string") { state.outDir = d; $("out-dir").textContent = d; }
  });

  player.addEventListener("play", () => { $("play").textContent = "Pause"; requestAnimationFrame(tick); });
  player.addEventListener("pause", () => { $("play").textContent = "Play"; draw(); updateNow(); });
  player.addEventListener("seeked", () => { ensureVisible(nowMs()); draw(); updateNow(); });
  player.addEventListener("loadedmetadata", () => { draw(); updateNow(); });
  document.addEventListener("keydown", onKey);
  window.addEventListener("resize", draw);
  // The canvases take their colors and font from the page.
  new MutationObserver(draw).observe(document.documentElement, { attributeFilter: ["data-theme"] });
  document.fonts.ready.then(draw);
  setupWave();

  await listen("align://progress", (e) => {
    const { stage, pct, detail } = e.payload;
    if (stage === "skipped") {
      state.skipped = detail;
      return;
    }
    $("bar").value = pct;
    drawArt(pct / 100);
    $("status").textContent = `${STAGE_LABEL[stage] || stage}${detail ? ` ${detail}` : ""} ${Math.round(pct)}%`;
  });
  await listen("update://progress", (e) => {
    if (e.payload !== null) $("update-bar").value = e.payload;
  });
  initUpdates().catch(() => {}); // not awaited: it may wait for the network
  const hint = (on) => { $("drop-hint").hidden = !on; };
  await listen("tauri://drag-enter", () => hint(true));
  await listen("tauri://drag-leave", () => hint(false));
  await listen("tauri://drag-drop", (e) => {
    hint(false);
    const paths = e.payload.paths || [];
    if (paths.length) loadPaths(paths).catch((x) => showError(String(x)));
  });

  // Ask before closing with unsaved edits.
  const win = window.__TAURI__.window.getCurrentWindow();
  await win.onCloseRequested(async (ev) => {
    if (state.dirty && !(await ask("Quit without saving the timeline edits?", { title: "LyricQ", kind: "warning" }))) ev.preventDefault();
  });
}

init().catch((e) => showError(String(e)));
