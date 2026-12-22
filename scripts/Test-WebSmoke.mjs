/*
 * Copyright 2026 Julien Bombled
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

// Headless smoke test of the web bundle. Usage: node scripts/Test-WebSmoke.mjs [distDir]
// CHROME overrides the browser path; SMOKE_SHOTS names a folder that receives the screenshots.
// Exit code 0 when the game loads, renders, starts and keeps the page contracts, 1 otherwise.

import { spawn, spawnSync } from "node:child_process";
import { createReadStream, existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join, normalize, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { inflateSync } from "node:zlib";

// Ceiling for the whole run. A cold CI runner renders in software and can be several times slower
// than a workstation, where a run takes well under a minute.
const TOTAL_TIMEOUT_MS = 180000;
// Limits of the single waits: every one of them has one, so that a hang is reported by name.
const STARTUP_TIMEOUT_MS = 60000;
const CONNECT_TIMEOUT_MS = 30000;
const COMMAND_TIMEOUT_MS = 30000;
const BOOT_TIMEOUT_MS = 45000;
const SCREEN_TIMEOUT_MS = 20000;
// A machine without an audio device can leave AudioContext.resume() pending for ever.
const AUDIO_RESUME_TIMEOUT_MS = 2000;
const POLL_MS = 100;
const SHUTDOWN_TIMEOUT_MS = 2000;
const PROFILE_REMOVE_ATTEMPTS = 20;
const PROFILE_PREFIX = "kinetix-smoke-";
const STALE_PROFILE_MS = 600000;
// Waits are counted in drawn frames, not in time: the game reads its input once per frame.
const KEY_FRAMES = 2;
const HOME_FRAMES = 10;
const ENTER_PRESSES = 3;
// A screen whose sampled pixels hold fewer distinct colours than this is considered flat.
const MIN_DISTINCT_COLORS = 8;
// Share of sampled pixels that must change between the home menu and the running game.
const MIN_STARTED_DIFF = 0.04;
const PIXEL_DIFF_THRESHOLD = 48;
const SAMPLE_STEP = 4;
const MISSING_IMPORT = /^(No \S+ function in gl\.js|Missed function:)/;
// Raises a page error before the game has started, as a browser extension script can.
// The page retries a failed download for about 1.5 s; the rest is room for a slow machine.
const LOAD_ERROR_TIMEOUT_MS = 15000;
const WASM_ATTEMPTS = 3;
// Chrome reports each failed request; these scenarios cause them on purpose.
const EXPECTED_LOAD_ERROR = /^(log: Failed to load resource|console: (TypeError|Error: HTTP))/;
// Counts the plugin registrations: a retried download must not register a plugin twice.
const COUNT_REGISTRATIONS = `document.addEventListener("load", (e) => {
  if (!e.target.src || !e.target.src.includes("gl.js")) return;
  const register = window.register_plugins;
  window.smokeRegistrations = 0;
  window.register_plugins = (plugins) => { window.smokeRegistrations++; register(plugins); };
}, true)`;
const EARLY_PAGE_ERROR = `document.addEventListener("load", (e) => {
  if (e.target.src && e.target.src.includes("gl.js")) window.dispatchEvent(new ErrorEvent("error"));
}, true)`;

// The sweeps the native synthesiser is tested against: the page must play exactly these.
const SOUND_REFERENCE = new URL("../crates/kinetix-app/src/synth/reference_sweeps.json", import.meta.url);
// What the reference must cover, so that a truncated file cannot pass.
const EFFECT_KINDS = 11;
const MUSIC_INTENSITIES = 4;
const MUSIC_STEPS = 16;
const SOUND_TOLERANCE = 1e-6;
// Distinct channel levels set during the check, to tell which one a sweep follows.
const PROBE_SFX_LEVEL = 0.25;
const PROBE_MUSIC_LEVEL = 0.75;
// The music sequencer is an anonymous interval: its callback is kept when the page registers it.
const CAPTURE_INTERVALS = `(() => {
  const register = window.setInterval.bind(window);
  window.smokeIntervals = [];
  window.setInterval = (handler, period, ...rest) => {
    window.smokeIntervals.push({ handler, period });
    return register(handler, period, ...rest);
  };
})()`;

const PROFILES = [
  { name: "desktop", width: 640, height: 360, touch: false },
  { name: "phone", width: 360, height: 640, touch: true }
];

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".wasm": "application/wasm",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".webmanifest": "application/manifest+json"
};

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const seconds = (since) => `${((Date.now() - since) / 1000).toFixed(1)} s`;

// The stage in progress, named by every failure report.
let current = { name: "setup", since: Date.now() };
const where = () => `in stage "${current.name}" after ${seconds(current.since)}`;

async function stage(name, work) {
  current = { name, since: Date.now() };
  const result = await work();
  console.log(`[${seconds(current.since)}] ${name}`);
  return result;
}

async function within(promise, ms, what) {
  let timer = null;
  const limit = new Promise((_, fail) => {
    timer = setTimeout(() => fail(new Error(`${what} timed out after ${ms / 1000} s`)), ms);
  });
  try {
    return await Promise.race([promise, limit]);
  } finally {
    clearTimeout(timer);
  }
}

function findChrome() {
  if (process.env.CHROME) return process.env.CHROME;
  const roots = [process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA];
  const candidates = [
    ...roots.filter(Boolean).map((root) => join(root, "Google", "Chrome", "Application", "chrome.exe")),
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser"
  ];
  const found = candidates.find((path) => existsSync(path));
  if (!found) throw new Error("Chrome not found: set the CHROME environment variable");
  return found;
}

function serve(root) {
  const server = createServer((request, response) => {
    const path = decodeURIComponent(new URL(request.url, "http://localhost").pathname);
    const file = normalize(join(root, path === "/" ? "index.html" : path));
    if (!file.startsWith(root + sep) || !existsSync(file) || !statSync(file).isFile()) {
      response.writeHead(404).end();
      return;
    }
    let fault = null;
    if (extname(file) === ".wasm") fault = server.wasmFault?.(++server.wasmRequests) ?? null;
    if (fault === "drop") {
      request.socket.destroy();
      return;
    }
    if (fault === "missing") {
      response.writeHead(404).end();
      return;
    }
    response.writeHead(200, {
      "Content-Type": MIME[extname(file)] ?? "application/octet-stream",
      "Content-Length": statSync(file).size
    });
    if (fault === "cut") {
      // Half of the announced length, then the connection is gone.
      const body = readFileSync(file);
      response.write(body.subarray(0, body.length >> 1), () => response.socket?.destroy());
      return;
    }
    createReadStream(file).pipe(response);
  });
  return new Promise((done) => server.listen(0, "127.0.0.1", () => done(server)));
}

function launchChrome(profileDir) {
  const child = spawn(findChrome(), [
    "--headless=new",
    "--remote-debugging-port=0",
    `--user-data-dir=${profileDir}`,
    "--no-first-run",
    "--no-default-browser-check",
    "--mute-audio",
    // Background work of a fresh profile competes with software rendering on a small machine.
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-default-apps",
    "--disable-extensions",
    "--disable-sync",
    "--disable-breakpad",
    "--lang=en-US",
    "--autoplay-policy=no-user-gesture-required",
    // Machines without a GPU (CI) need the software WebGL implementation.
    "--enable-unsafe-swiftshader",
    "--ignore-gpu-blocklist",
    "about:blank"
  ], { stdio: ["ignore", "ignore", "pipe"], detached: process.platform !== "win32" });
  const endpoint = new Promise((done, fail) => {
    let output = "";
    child.stderr.on("data", (chunk) => {
      output += chunk;
      const match = output.match(/DevTools listening on (ws:\S+)/);
      if (match) done(match[1]);
    });
    child.on("error", fail);
    child.on("exit", (code) => fail(new Error(`Chrome exited early (code ${code})`)));
  });
  endpoint.catch(() => {});
  return { child, endpoint };
}

async function connect(browserUrl) {
  const port = new URL(browserUrl).port;
  const list = await fetch(`http://127.0.0.1:${port}/json/list`, { signal: AbortSignal.timeout(CONNECT_TIMEOUT_MS) });
  const targets = await list.json();
  const socket = new WebSocket(targets.find((t) => t.type === "page").webSocketDebuggerUrl);
  await within(new Promise((done, fail) => {
    socket.onopen = done;
    socket.onerror = () => fail(new Error("DevTools connection failed"));
  }), CONNECT_TIMEOUT_MS, "DevTools connection");
  const pending = new Map();
  const problems = [];
  let lastId = 0;
  const send = (method, params = {}) => new Promise((done, fail) => {
    const id = ++lastId;
    const timer = setTimeout(() => fail(new Error(`${method} timed out after ${COMMAND_TIMEOUT_MS / 1000} s`)), COMMAND_TIMEOUT_MS);
    pending.set(id, { done, fail, timer });
    socket.send(JSON.stringify({ id, method, params }));
  });
  socket.onmessage = (message) => {
    const data = JSON.parse(message.data);
    if (data.id) {
      const waiter = pending.get(data.id);
      pending.delete(data.id);
      clearTimeout(waiter.timer);
      if (data.error) waiter.fail(new Error(data.error.message));
      else waiter.done(data.result);
      return;
    }
    const p = data.params;
    if (data.method === "Runtime.consoleAPICalled") {
      const text = p.args.map((a) => a.value ?? a.description).join(" ");
      // gl.js only warns when it replaces an import the page does not define.
      if (p.type === "error" || p.type === "assert" || MISSING_IMPORT.test(text)) {
        problems.push(`console: ${text}`);
      }
    } else if (data.method === "Runtime.exceptionThrown") {
      problems.push(`exception: ${p.exceptionDetails.exception?.description ?? p.exceptionDetails.text}`);
    } else if (data.method === "Log.entryAdded" && p.entry.level === "error") {
      problems.push(`log: ${p.entry.text} ${p.entry.url ?? ""}`);
    } else if (data.method === "Page.javascriptDialogOpening") {
      problems.push(`dialog: ${p.message}`);
      send("Page.handleJavaScriptDialog", { accept: false }).catch(() => {});
    }
  };
  const evaluate = async (expression) => {
    const reply = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (reply.exceptionDetails) {
      throw new Error(reply.exceptionDetails.exception?.description ?? reply.exceptionDetails.text);
    }
    return reply.result.value;
  };
  return { send, evaluate, problems, socket };
}

// Decodes the 8-bit, non-interlaced RGB or RGBA PNG that Chrome produces.
function decodePng(buffer) {
  let offset = 8;
  let header = null;
  const data = [];
  while (offset < buffer.length) {
    const length = buffer.readUInt32BE(offset);
    const type = buffer.toString("ascii", offset + 4, offset + 8);
    const body = buffer.subarray(offset + 8, offset + 8 + length);
    if (type === "IHDR") header = body;
    if (type === "IDAT") data.push(body);
    offset += length + 12;
  }
  const width = header.readUInt32BE(0);
  const height = header.readUInt32BE(4);
  const channels = { 2: 3, 6: 4 }[header[9]];
  if (header[8] !== 8 || !channels || header[12] !== 0) throw new Error("Unsupported PNG format");
  const raw = inflateSync(Buffer.concat(data));
  const stride = width * channels;
  const pixels = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    for (let x = 0; x < stride; x++) {
      const at = y * stride + x;
      const left = x >= channels ? pixels[at - channels] : 0;
      const up = y > 0 ? pixels[at - stride] : 0;
      const upLeft = x >= channels && y > 0 ? pixels[at - stride - channels] : 0;
      let predicted = 0;
      if (filter === 1) predicted = left;
      else if (filter === 2) predicted = up;
      else if (filter === 3) predicted = (left + up) >> 1;
      else if (filter === 4) {
        const p = left + up - upLeft;
        const pa = Math.abs(p - left);
        const pb = Math.abs(p - up);
        const pc = Math.abs(p - upLeft);
        predicted = pa <= pb && pa <= pc ? left : pb <= pc ? up : upLeft;
      }
      pixels[at] = (raw[y * (stride + 1) + 1 + x] + predicted) & 0xff;
    }
  }
  return { width, height, channels, pixels };
}

function sample(image) {
  const colors = [];
  for (let y = 0; y < image.height; y += SAMPLE_STEP) {
    for (let x = 0; x < image.width; x += SAMPLE_STEP) {
      const at = (y * image.width + x) * image.channels;
      colors.push([image.pixels[at], image.pixels[at + 1], image.pixels[at + 2]]);
    }
  }
  return colors;
}

const distinctColors = (colors) => new Set(colors.map(([r, g, b]) => (r << 16) | (g << 8) | b)).size;

function changedShare(before, after) {
  const changed = before.filter((c, i) =>
    Math.abs(c[0] - after[i][0]) + Math.abs(c[1] - after[i][1]) + Math.abs(c[2] - after[i][2]) > PIXEL_DIFF_THRESHOLD);
  return changed.length / before.length;
}

async function screenshot(page, label) {
  const reply = await page.send("Page.captureScreenshot", { format: "png" });
  const png = Buffer.from(reply.data, "base64");
  if (process.env.SMOKE_SHOTS) writeFileSync(join(process.env.SMOKE_SHOTS, `${label}.png`), png);
  return sample(decodePng(png));
}

// Resolves once the page has drawn `count` more frames; the game's own callback runs first.
function frames(page, count) {
  return page.evaluate(`new Promise((done) => {
    let left = ${count};
    const tick = () => (--left > 0 ? requestAnimationFrame(tick) : done(true));
    requestAnimationFrame(tick);
  })`);
}

// Held until a frame has seen it: a press shorter than a slow frame must not get lost.
async function pressEnter(page) {
  const key = { code: "Enter", key: "Enter", windowsVirtualKeyCode: 13 };
  await page.send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...key });
  await frames(page, KEY_FRAMES);
  await page.send("Input.dispatchKeyEvent", { type: "keyUp", ...key });
  await frames(page, KEY_FRAMES);
}

// Takes screenshots until `accept` likes one or the time is up; returns the last one.
async function screenshotUntil(page, label, accept) {
  const deadline = Date.now() + SCREEN_TIMEOUT_MS;
  let shot = await screenshot(page, label);
  while (!accept(shot) && Date.now() < deadline && page.problems.length === 0) {
    await sleep(POLL_MS);
    shot = await screenshot(page, label);
  }
  return shot;
}

// Loads the game in a fresh document and waits for the loading screen to leave.
async function loadGame(page, origin, expected = null) {
  // The mark tells the previous document, still showing a running game, from the new one.
  await page.evaluate("window.smokePreviousDocument = true");
  await page.send("Page.navigate", { url: `${origin}/` });
  const deadline = Date.now() + BOOT_TIMEOUT_MS;
  while (Date.now() < deadline) {
    // Stop at once on an error: the loading screen then never leaves.
    if (page.problems.some((p) => !expected?.test(p))) break;
    const booted = await page.evaluate("(() => { const b = document.getElementById('kinetix-boot');"
      + " return !window.smokePreviousDocument && !!b && b.hidden; })()");
    if (booted) return;
    await sleep(POLL_MS);
  }
  const shown = await page.evaluate("document.getElementById('kinetix-boot-error')?.textContent ?? ''");
  throw new Error(`loading screen still present${shown ? `: "${shown}"` : ""}`);
}

// Which WebGL implementation draws, and how fast: the first thing to know about a slow run.
async function renderingSpeed(page) {
  const renderer = await page.evaluate(`(() => {
    const gl = document.createElement("canvas").getContext("webgl");
    const info = gl.getExtension("WEBGL_debug_renderer_info");
    const name = gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER);
    gl.getExtension("WEBGL_lose_context")?.loseContext();
    return name;
  })()`);
  const since = Date.now();
  await frames(page, HOME_FRAMES);
  return `${Math.round((Date.now() - since) / HOME_FRAMES)} ms per frame, ${renderer}`;
}

// Behaviours of the page glue, evaluated in the page once the game runs. Returns the broken ones.
const PAGE_CONTRACTS = `(async () => {
  const broken = [];
  const notes = [];
  const check = (ok, name) => { if (!ok) broken.push(name); };
  const env = importObject.env;
  const pause = () => new Promise((done) => setTimeout(done, 100));

  localStorage.setItem("kinetix_hs", "500");
  localStorage.setItem("kinetix_unlocked", "7");
  env.kinetix_save_state(100, 2, 1, 1);
  check(localStorage.getItem("kinetix_hs") === "500", "a lower high score overwrote a better one");
  check(localStorage.getItem("kinetix_unlocked") === "7", "a lower unlocked sector overwrote a better one");
  check(localStorage.getItem("kinetix_theme") === "1", "the theme was not written as given");
  env.kinetix_save_state(900, 9, 0, 0);
  check(localStorage.getItem("kinetix_hs") === "900", "a better high score was not saved");
  check(localStorage.getItem("kinetix_unlocked") === "9", "a better unlocked sector was not saved");
  check(localStorage.getItem("kinetix_lang") === "0", "the language was not written as given");

  const getItem = Storage.prototype.getItem;
  check(env.kinetix_store_len(0, 0) === -1, "store_len of a missing key is not -1");
  Storage.prototype.getItem = () => { throw new Error("blocked"); };
  check(env.kinetix_store_len(0, 0) === -2, "store_len of unreadable storage is not -2");
  Storage.prototype.getItem = getItem;

  openModal("import", "message", "", "", "ok", "close");
  const input = document.getElementById("kinetix-modal-input");
  let reached = [];
  const spy = (e) => reached.push(e.type);
  for (const type of ["paste", "copy", "cut", "contextmenu"]) {
    window.addEventListener(type, spy);
    const event = type === "contextmenu"
      ? new MouseEvent(type, { bubbles: true, cancelable: true })
      : new ClipboardEvent(type, { bubbles: true, cancelable: true, clipboardData: new DataTransfer() });
    input.dispatchEvent(event);
    window.removeEventListener(type, spy);
    check(!event.defaultPrevented && !reached.includes(type), type + " is cancelled on the import field");
  }
  closeModal();

  const hide = (hidden) => {
    Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
    document.dispatchEvent(new Event("visibilitychange"));
  };
  const ctx = ensureAudio();
  const reaches = async (state) => {
    for (let i = 0; i < 20 && ctx.state !== state; i++) await pause();
    return ctx.state === state;
  };
  await Promise.race([
    ctx.resume().catch(() => {}),
    new Promise((done) => setTimeout(done, ${AUDIO_RESUME_TIMEOUT_MS}))
  ]);
  const ran = ctx.state === "running";
  // Without a running context only the page's reaction can be checked: report it as running.
  if (!ran) Object.defineProperty(ctx, "state", { configurable: true, get: () => "running" });
  hide(true);
  if (ran) {
    check(await reaches("suspended"), "audio keeps running while the page is hidden");
  } else {
    delete ctx.state;
    notes.push("audio never ran (no output device?): suspension on a hidden page not checked");
  }
  // Only the request is checked: a headless audio device can take seconds to start again.
  let resumeRequested = false;
  const resume = ctx.resume.bind(ctx);
  ctx.resume = () => {
    resumeRequested = true;
    return resume();
  };
  hide(false);
  check(resumeRequested, "audio is not resumed when the page is visible again");
  ctx.resume = resume;
  delete document.hidden;

  for (const kind of [9, 10, 11]) env.kinetix_synth_sfx(kind, 0);

  env.kinetix_set_volumes(50, 200);
  check(sfxLevel === 0.5 && musicLevel === 1, "the volumes are not applied as percentages");
  env.kinetix_set_volumes(100, 100);

  // All synchronous: the running game consumes a pending fragment on its next frame.
  const fragment = "#level=abc";
  history.replaceState(history.state, "", fragment);
  captureFragment();
  check(env.kinetix_fragment_len() === fragment.length, "the fragment is not offered to the game");
  check(env.kinetix_fragment_read(0, 0) === -1, "a fragment larger than the buffer is not refused");
  check(env.kinetix_fragment_len() === 0, "the fragment is offered twice");
  check(window.location.hash === "", "a fragment that was read stays in the address bar");

  const address = window.location.href.split("#")[0].split("?")[0];
  check(env.kinetix_address_len() === new TextEncoder().encode(address).length, "wrong page address length");
  check(env.kinetix_address_read(0, 0) === -1, "an address larger than the buffer is not refused");

  openModal("share", "message", "first\\nsecond", "", "copy", "close");
  check(input.value === "first | second", "a shared text does not fit the one line field");
  check(modalShareText === "first\\nsecond", "a shared text loses its line breaks");
  closeModal();
  Object.defineProperty(navigator, "share", { configurable: true, value: undefined });
  check(env.kinetix_share_text(0, 0, 0, 0, 0, 0, 0, 0) === 2, "share without a share sheet does not copy");
  check(document.getElementById("kinetix-modal-input").readOnly, "the shared text dialog did not open");
  closeModal();
  // A share sheet is offered on touch devices only.
  let sheets = 0;
  Object.defineProperty(navigator, "share", { configurable: true, value: () => { sheets++; return Promise.resolve(); } });
  const code = env.kinetix_share_text(0, 0, 0, 0, 0, 0, 0, 0);
  const touch = env.kinetix_is_touch_device() === 1;
  check(code === (touch ? 1 : 2) && sheets === (touch ? 1 : 0), "wrong way of sharing for this device");
  closeModal();
  delete navigator.share;
  return { broken, notes };
})()`;

// Plays every effect and music step of the reference through the page, with a recorder in place of
// `playSweep`. Returns the first difference, or null. Synchronous: the running game sets the music
// between frames, and nothing here may let one run. The body of `playSweep` is therefore not
// covered: the end gain of 0.001, the 20 Hz floor and the product of the gain with the level.
function soundParity(reference, limits) {
  const sequencers = window.smokeIntervals.filter((i) => String(i.handler).includes("musicStep"));
  if (sequencers.length !== 1) return `${sequencers.length} music sequencers captured, expected 1`;
  const [sequencer] = sequencers;
  if (sequencer.period !== reference.music_step_ms) {
    return `music step: expected ${reference.music_step_ms} ms, got ${sequencer.period} ms`;
  }
  for (let kind = 1; kind <= limits.kinds; kind++) {
    if (!reference.effects.some((e) => e.kind === kind)) return `the reference has no effect of kind ${kind}`;
  }
  for (let intensity = 0; intensity < limits.intensities; intensity++) {
    const entry = reference.music.find((m) => m.intensity === intensity);
    if (entry?.steps.length !== limits.steps) return `the reference lacks the steps of intensity ${intensity}`;
  }

  const ctx = ensureAudio();
  if (!ctx) return "the page has no audio context";
  const saved = { playSweep, musicEnabled, musicIntensity, musicStep, sfxLevel, musicLevel };
  let played = [];
  const record = (play) => {
    played = [];
    play();
    return played;
  };
  const differs = (expected, got) => typeof expected === "number"
    ? !(Math.abs(expected - got) <= limits.tolerance * Math.abs(expected))
    : expected !== got;
  const compare = (where, expected, got, level) => {
    if (got.length !== expected.length) return `${where}: expected ${expected.length} sweeps, got ${got.length}`;
    for (let i = 0; i < expected.length; i++) {
      const wanted = { ...expected[i], level };
      for (const [field, value] of Object.entries(wanted)) {
        if (differs(value, got[i][field])) {
          return `${where}, sweep ${i}, ${field}: expected ${value}, got ${got[i][field]}`;
        }
      }
    }
    return null;
  };

  try {
    sfxLevel = limits.sfxLevel;
    musicLevel = limits.musicLevel;
    playSweep = (wave, from, to, seconds, gain, delay, level = sfxLevel) => {
      played.push({ wave, from, to, seconds, gain, delay: delay || 0, level });
    };
    for (const { kind, param, sweeps } of reference.effects) {
      const got = record(() => importObject.env.kinetix_synth_sfx(kind, param));
      const found = compare(`effect kind ${kind}, param ${param}`, sweeps, got, limits.sfxLevel);
      if (found) return found;
    }
    // The sequencer is silent unless the context runs; a headless one may not.
    Object.defineProperty(ctx, "state", { configurable: true, get: () => "running" });
    for (const { intensity, steps } of reference.music) {
      musicEnabled = 1;
      musicIntensity = intensity;
      musicStep = 0;
      for (let step = 0; step < steps.length; step++) {
        const got = record(sequencer.handler);
        const found = compare(`music intensity ${intensity}, step ${step}`, steps[step], got, limits.musicLevel);
        if (found) return found;
      }
    }
    return null;
  } finally {
    delete ctx.state;
    ({ playSweep, musicEnabled, musicIntensity, musicStep, sfxLevel, musicLevel } = saved);
  }
}

async function runProfile(page, origin, profile, soundReference) {
  const { name } = profile;
  await stage(`${name}: boot`, async () => {
    await page.send("Emulation.setDeviceMetricsOverride", {
      width: profile.width, height: profile.height, deviceScaleFactor: 1, mobile: profile.touch
    });
    await page.send("Emulation.setTouchEmulationEnabled", { enabled: profile.touch, maxTouchPoints: 5 });
    await page.send("Storage.clearDataForOrigin", { origin, storageTypes: "local_storage" });
    await loadGame(page, origin);
  });
  const home = await stage(`${name}: home screen`, async () => {
    console.log(`${name}: ${await renderingSpeed(page)}`);
    const shot = await screenshotUntil(page, `${name}-home`, (s) => distinctColors(s) >= MIN_DISTINCT_COLORS);
    if (distinctColors(shot) < MIN_DISTINCT_COLORS) throw new Error("the canvas is one flat colour");
    return shot;
  });
  const share = await stage(`${name}: start the game`, async () => {
    for (let i = 0; i < ENTER_PRESSES; i++) await pressEnter(page);
    const game = await screenshotUntil(page, `${name}-game`, (s) => changedShare(home, s) >= MIN_STARTED_DIFF);
    const changed = changedShare(home, game);
    if (changed < MIN_STARTED_DIFF) {
      throw new Error(`the game did not start after Enter x${ENTER_PRESSES} (${(changed * 100).toFixed(1)}% changed)`);
    }
    return changed;
  });
  await stage(`${name}: page contracts`, async () => {
    const { broken, notes } = await page.evaluate(PAGE_CONTRACTS);
    for (const note of notes) console.log(`${name}: note: ${note}`);
    if (broken.length > 0) throw new Error(`page contracts broken: ${broken.join("; ")}`);
  });
  await stage(`${name}: sound parity`, async () => {
    const limits = {
      kinds: EFFECT_KINDS, intensities: MUSIC_INTENSITIES, steps: MUSIC_STEPS, tolerance: SOUND_TOLERANCE,
      sfxLevel: PROBE_SFX_LEVEL, musicLevel: PROBE_MUSIC_LEVEL
    };
    const difference = await page.evaluate(
      `(${soundParity})(${JSON.stringify(soundReference)}, ${JSON.stringify(limits)})`);
    if (difference) throw new Error(`the page sound differs from the reference: ${difference}`);
  });
  console.log(`${name}: ok (${(share * 100).toFixed(1)}% of the screen changed on start)`);
}

// A page error before the first draw must not leave the loading screen over a running game.
// The server cuts, drops or refuses the game download; see `serve`.
async function runDownloadFaults(page, server, origin) {
  await page.send("Network.enable");
  await page.send("Network.setCacheDisabled", { cacheDisabled: true });
  const script = await page.send("Page.addScriptToEvaluateOnNewDocument", { source: COUNT_REGISTRATIONS });

  await stage("download cut once", async () => {
    server.wasmRequests = 0;
    server.wasmFault = (request) => (request === 1 ? "cut" : null);
    await loadGame(page, origin, EXPECTED_LOAD_ERROR);
    const registrations = await page.evaluate("window.smokeRegistrations");
    if (server.wasmRequests < 2) throw new Error("the download was not retried");
    if (registrations !== 1) throw new Error(`plugins registered ${registrations} times`);
  });
  for (const [fault, attempts] of [["drop", WASM_ATTEMPTS], ["missing", 1]]) {
    await stage(`download always ${fault}`, async () => {
      server.wasmRequests = 0;
      server.wasmFault = () => fault;
      await page.evaluate("window.smokePreviousDocument = true");
      await page.send("Page.navigate", { url: `${origin}/` });
      const deadline = Date.now() + LOAD_ERROR_TIMEOUT_MS;
      const shown = "!window.smokePreviousDocument"
        + " && document.getElementById('kinetix-boot-error')?.hidden === false";
      while (!(await page.evaluate(shown))) {
        if (Date.now() > deadline) throw new Error("no error screen");
        await sleep(POLL_MS);
      }
      // Chrome may resend a dropped request by itself, but never an answered one.
      const count = server.wasmRequests;
      if (fault === "missing" ? count !== attempts : count < attempts) {
        throw new Error(`${count} requests for the game, expected ${attempts}`);
      }
    });
  }

  server.wasmFault = null;
  await page.send("Page.removeScriptToEvaluateOnNewDocument", { identifier: script.identifier });
  await page.send("Network.setCacheDisabled", { cacheDisabled: false });
  page.problems.splice(0, page.problems.length, ...page.problems.filter((p) => !EXPECTED_LOAD_ERROR.test(p)));
  if (page.problems.length > 0) throw new Error("download faults: page errors");
}

async function runEarlyError(page, origin) {
  await stage("early page error", async () => {
    await page.send("Page.addScriptToEvaluateOnNewDocument", { source: EARLY_PAGE_ERROR });
    await loadGame(page, origin);
  });
}

// Kills the whole process tree while its root is still alive: killing the root alone leaves the
// renderer processes of this run behind. The profile is temporary, so no graceful exit is needed.
async function closeChrome(child) {
  if (child.exitCode !== null || child.signalCode !== null) return;
  const exited = new Promise((done) => child.once("exit", done));
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore", timeout: SHUTDOWN_TIMEOUT_MS });
  } else {
    try {
      process.kill(-child.pid, "SIGKILL");
    } catch (_) {
      child.kill("SIGKILL");
    }
  }
  await Promise.race([exited, sleep(SHUTDOWN_TIMEOUT_MS)]);
}

// Chrome child processes release the profile shortly after the main one exits. A leftover
// temporary folder must not turn a passing run into a failure.
async function removeProfile(profileDir) {
  for (let attempt = 0; attempt < PROFILE_REMOVE_ATTEMPTS; attempt++) {
    try {
      rmSync(profileDir, { recursive: true, force: true });
      return;
    } catch (_) {
      await sleep(POLL_MS);
    }
  }
  console.warn(`could not remove ${profileDir}`);
}

// Folders an earlier run could not remove; recent ones may belong to a run still in progress.
async function removeStaleProfiles() {
  for (const name of readdirSync(tmpdir())) {
    const path = join(tmpdir(), name);
    try {
      if (name.startsWith(PROFILE_PREFIX) && Date.now() - statSync(path).mtimeMs > STALE_PROFILE_MS) {
        rmSync(path, { recursive: true, force: true });
      }
    } catch (_) {
      // Still held by a process: a later run removes it.
    }
  }
}

async function main() {
  if (typeof WebSocket !== "function") throw new Error("Node 22 or later is required");
  const scriptDir = fileURLToPath(new URL(".", import.meta.url));
  const root = resolve(process.argv[2] ?? join(scriptDir, "..", "dist"));
  if (!existsSync(join(root, "index.html"))) throw new Error(`no index.html in ${root}`);

  const soundReference = JSON.parse(readFileSync(SOUND_REFERENCE, "utf8"));
  await removeStaleProfiles();
  const profileDir = mkdtempSync(join(tmpdir(), PROFILE_PREFIX));
  let server = null;
  let chrome = null;
  let page = null;
  let watchdog = null;
  const started = Date.now();
  try {
    const run = async () => {
      server = await stage("web server", () => serve(root));
      const origin = `http://127.0.0.1:${server.address().port}`;
      const endpoint = await stage("chrome start", () => {
        chrome = launchChrome(profileDir);
        return within(chrome.endpoint, STARTUP_TIMEOUT_MS, "Chrome start");
      });
      await stage("devtools connection", async () => {
        page = await connect(endpoint);
        for (const domain of ["Page", "Runtime", "Log"]) await page.send(`${domain}.enable`);
        await page.send("Page.addScriptToEvaluateOnNewDocument", { source: CAPTURE_INTERVALS });
      });
      for (const profile of PROFILES) {
        await runProfile(page, origin, profile, soundReference);
        if (page.problems.length > 0) throw new Error(`${profile.name}: page errors`);
      }
      await runDownloadFaults(page, server, origin);
      await runEarlyError(page, origin);
    };
    try {
      await Promise.race([
        run(),
        new Promise((_, fail) => {
          watchdog = setTimeout(() => fail(new Error(`global timeout of ${TOTAL_TIMEOUT_MS / 1000} s`)), TOTAL_TIMEOUT_MS);
        })
      ]);
    } catch (error) {
      const details = (page?.problems ?? []).map((p) => `\n  ${p}`).join("");
      throw new Error(`${error.message}, ${where()}${details}`);
    }
  } finally {
    clearTimeout(watchdog);
    page?.socket.close();
    if (chrome) await closeChrome(chrome.child);
    server?.closeAllConnections();
    server?.close();
    await removeProfile(profileDir);
    console.log(`total: ${seconds(started)}`);
  }
}

main().then(
  () => {
    console.log("Web smoke test passed");
    process.exit(0);
  },
  (error) => {
    console.error(`Web smoke test FAILED: ${error.message}`);
    process.exit(1);
  }
);
