"use strict";
// Playback on the Web Audio clock. An <audio> element reports a guessed position before the sound starts, then stalls
// until the sound catches up (up to 0.35 s in WebKit), which also shifted every tap. Here the position follows the
// samples that were really played.

// Slows audio down without changing its pitch (WSOLA): short pieces are overlapped, each taken from where it
// continues the previous one best, within SEARCH of its exact place, so timing errors never add up.
class Stretcher {
  constructor(channels, sampleRate, offset, rate) {
    this.ch = channels;
    this.rate = rate;
    this.hop = Math.round(sampleRate * 0.02);
    this.search = Math.round(sampleRate * 0.01);
    this.offset = offset; // first source sample
    this.next = offset; // where the previous piece would go on
    this.block = 0;
  }

  // The next `blocks` * hop output samples per channel; null after the end.
  render(blocks) {
    const { ch, hop } = this;
    const len = ch[0].length;
    if (this.offset + this.block * hop * this.rate >= len) return null;
    const out = ch.map(() => new Float32Array(blocks * hop));
    for (let b = 0; b < blocks; b++) {
      const from = this.next;
      const to = this.block === 0 ? from : this.#match(Math.round(this.offset + this.block * hop * this.rate));
      ch.forEach((src, c) => {
        for (let n = 0; n < hop; n++) {
          const w = 0.5 - 0.5 * Math.cos((Math.PI * n) / hop);
          out[c][b * hop + n] = (src[from + n] || 0) * (1 - w) + (src[to + n] || 0) * w;
        }
      });
      this.next = to + hop;
      this.block++;
    }
    return out;
  }

  // The start near `center` whose samples look most like the continuation at this.next.
  #match(center) {
    const score = (pos, step) => {
      let dot = 0, energy = 1e-9;
      for (const src of this.ch) {
        for (let n = 0; n < this.hop; n += step) {
          const a = src[this.next + n] || 0, b = src[pos + n] || 0;
          dot += a * b;
          energy += b * b;
        }
      }
      return dot / Math.sqrt(energy);
    };
    const best = (lo, hi, by, step) => {
      let at = center, top = -Infinity;
      for (let p = Math.max(0, lo); p <= hi; p += by) {
        const s = score(p, step);
        if (s > top) [at, top] = [p, s];
      }
      return at;
    };
    const rough = best(center - this.search, center + this.search, 4, 4);
    return best(rough - 3, rough + 3, 1, 2);
  }
}

const AHEAD_S = 2; // slowed-down audio prepared in advance
const IDLE_MS = 5 * 60 * 1000; // the audio device stays open this long after a pause, so the next start is immediate

// The parts of HTMLMediaElement the editor uses. Events: play, pause, seeked, loadedmetadata.
class Player extends EventTarget {
  paused = true;
  duration = 0;
  #ctx = null;
  #channels = null;
  #buffer = null;
  #rate = 1;
  #pos = 0; // seconds, while nothing is sounding
  #run = null; // what is sounding now
  #loads = 0;
  #idle = 0;

  // `data` resolves to what the `pcm` command returns: u32 rate, u32 frames, then i16 left and right, little endian.
  async load(data) {
    const id = ++this.#loads;
    this.pause();
    this.#buffer = this.#channels = null;
    this.duration = this.#pos = 0;
    try {
      const raw = await data;
      if (id !== this.#loads) return; // another song was opened meanwhile
      const bytes = raw instanceof ArrayBuffer ? raw : new Uint8Array(raw).buffer;
      const [sampleRate, frames] = new Uint32Array(bytes, 0, 2);
      if (!frames) throw new Error("the file has no audio");
      // The context runs at the song's rate, so pieces of slowed-down audio join exactly.
      if (this.#ctx?.sampleRate !== sampleRate) {
        this.#ctx?.close();
        this.#ctx = new AudioContext({ sampleRate });
      }
      const buffer = this.#ctx.createBuffer(2, frames, sampleRate);
      this.#channels = [0, 1].map((c) => {
        const pcm = new Int16Array(bytes, 8 + c * frames * 2, frames), out = buffer.getChannelData(c);
        for (let i = 0; i < frames; i++) out[i] = pcm[i] / 32768;
        return out;
      });
      this.#buffer = buffer;
      this.duration = buffer.duration;
      this.#pos = Math.min(this.#pos, this.duration);
      this.#wake();
      if (this.paused) this.#sleepLater();
      else this.#start();
      this.#emit("loadedmetadata");
    } catch (e) {
      if (id !== this.#loads) return;
      this.pause();
      throw e;
    }
  }

  get currentTime() {
    const r = this.#run;
    if (!r) return this.#pos;
    // What is heard now, not what was handed to the device. Until the sound starts the position waits.
    const heard = this.#ctx.currentTime - (this.#ctx.outputLatency || 0) - r.at;
    return Math.min(this.duration, r.from + Math.max(0, heard) * r.rate);
  }

  set currentTime(s) {
    const sounding = this.#run;
    this.#stop();
    this.#pos = Math.max(0, this.duration ? Math.min(s, this.duration) : s);
    if (sounding) this.#start();
    this.#emit("seeked");
  }

  set playbackRate(rate) {
    const sounding = this.#run;
    this.#stop();
    this.#rate = rate;
    if (sounding) this.#start();
  }

  // While the song is still loading, playback starts as soon as it is there.
  play() {
    if (!this.paused) return;
    this.paused = false;
    if (this.#buffer) {
      if (this.#pos >= this.duration) this.#pos = 0;
      this.#start();
    }
    this.#emit("play");
  }

  pause() {
    if (this.paused) return;
    this.#stop();
    this.paused = true;
    this.#sleepLater();
    this.#emit("pause");
  }

  #emit(name) { this.dispatchEvent(new Event(name)); }

  #wake() {
    clearTimeout(this.#idle);
    this.#ctx.resume().catch(() => {}); // refused before the first click or key; play() asks again
  }

  #sleepLater() {
    clearTimeout(this.#idle);
    this.#idle = setTimeout(() => this.#ctx?.suspend(), IDLE_MS);
  }

  #start() {
    this.#wake();
    const ctx = this.#ctx;
    const gain = ctx.createGain();
    gain.connect(ctx.destination);
    const run = { from: this.#pos, at: ctx.currentTime + 0.02, rate: this.#rate, gain, sources: new Set(), timer: 0 };
    this.#run = run;
    if (run.rate === 1) this.#sound(run, this.#buffer, run.at, run.from, true);
    else {
      const st = new Stretcher(this.#channels, ctx.sampleRate, Math.round(run.from * ctx.sampleRate), run.rate);
      this.#pump(run, st, run.at);
    }
  }

  #sound(run, buffer, at, offset, last) {
    const src = this.#ctx.createBufferSource();
    src.buffer = buffer;
    src.connect(run.gain);
    run.sources.add(src);
    src.onended = () => {
      run.sources.delete(src);
      if (last && this.#run === run) {
        this.#stop();
        this.#pos = this.duration;
        this.pause();
      }
    };
    src.start(at, offset);
  }

  // Keep AHEAD_S of slowed-down audio scheduled, one quarter of a second at a time.
  #pump(run, st, at) {
    if (this.#run !== run) return;
    const ctx = this.#ctx;
    while (at < ctx.currentTime + AHEAD_S) {
      const part = st.render(12);
      if (!part) {
        this.#sound(run, ctx.createBuffer(1, 1, ctx.sampleRate), at, 0, true);
        return;
      }
      const buffer = ctx.createBuffer(part.length, part[0].length, ctx.sampleRate);
      part.forEach((p, c) => buffer.copyToChannel(p, c));
      this.#sound(run, buffer, at, 0, false);
      at += buffer.duration;
    }
    run.timer = setTimeout(() => this.#pump(run, st, at), 250);
  }

  #stop() {
    const run = this.#run;
    if (!run) return;
    this.#pos = this.currentTime;
    this.#run = null;
    clearTimeout(run.timer);
    // A few milliseconds of fade, or stopping would click.
    const now = this.#ctx.currentTime;
    run.gain.gain.setTargetAtTime(0, now, 0.003);
    for (const src of run.sources) src.stop(now + 0.02);
  }
}
