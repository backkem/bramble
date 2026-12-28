"use strict";
// Joins a terminal to the workbench's console: its output from `GET /screen`, which never ends; keys by
// `POST /keys`, one request at a time, so that they stay in order; the window's size by `POST /size`.
//
// The terminal is xterm.js, or with `?view` in the address the view `bramble-vt-view`, which draws itself through
// WebGPU, by the page's host of a view (`view/`); where that cannot be, xterm.js stays the way.
const away = document.getElementById("away");
const notice = document.getElementById("notice");
const copiedEl = document.getElementById("copied");
copiedEl.onclick = () => { copiedEl.hidden = true; };
const said = (element, words) => {
  element.textContent = words;
  element.hidden = !words;
};

// What the workbench tells beside the console, by a control sequence of its own: a home getting full.
const NOTICE = 7770;
// And that a program there listens, or tries whether it could: the view opens the microphone for it.
const LISTENS = 7771;

const hearsEl = document.getElementById("hears");

/** Where what is said goes, for who is about to speak: once in this browser. */
async function warns() {
  const known = "workbench-microphone";
  if (localStorage.getItem(known)) return;
  const answer = await fetch("hears").catch(() => null);
  if (!answer?.ok) return;
  said(notice, await answer.text());
  notice.onclick = () => { notice.hidden = true; };
  localStorage.setItem(known, "told");
}

// The last text a program put on the clipboard (OSC 52), bounded: it comes from whatever runs there. Shown too, since the
// browser may refuse it.
const MAX_COPY = 64 * 1024;
let copied = null;
function copies(data) {
  const b64 = data.slice(data.indexOf(";") + 1);
  if (b64 === "?" || b64.length > MAX_COPY) return false;
  try {
    copied = new TextDecoder().decode(Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)));
  } catch {
    return false;
  }
  said(copiedEl, copied);
  return true;
}

/** The view on a canvas over the whole page, or nothing where it does not start. */
async function drawn() {
  const { ViewHost, missing } = await import("./view/view-host.js");
  if (missing()) throw new Error(`no view ${missing()}`);
  const canvas = document.createElement("canvas");
  canvas.tabIndex = 0;
  canvas.setAttribute("aria-label", "Terminal");
  document.getElementById("term").replaceWith(canvas);
  let connected = false;
  let on = false;
  const started = Promise.withResolvers();
  const host = new ViewHost(canvas, "terminal", {
    say: (words) => said(away, words),
    state: (is, sentence) => {
      if (is === "on") on = true;
      if (is !== "failed") return started.resolve();
      if (on) said(away, `${sentence} Reload the page.`);
      started.reject(new Error(sentence));
    },
    // Seen for as long as it is open, and closed by a press.
    hears: (on) => { hearsEl.hidden = !on; },
    out() {},
    program(word) {
      connected = word.kind === "joins" ? false : word.kind === "joined" || connected;
      if (word.kind === "joins") said(away, word.words);
      if (word.kind === "joined") said(away, "");
      if (word.kind === "told" && word.number === NOTICE) said(notice, word.text);
      if (word.kind === "told" && word.number === LISTENS && word.text) warns();
      if (word.kind === "told" && word.number === 52) copies(word.text);
      // The program chooses the target, and the page must not open a `javascript:` or `data:` one for it.
      if (word.kind === "follow" && /^https?:/i.test(word.address)) window.open(word.address, "_blank", "noopener");
    },
  }, {}, undefined, new URL("./", location.href).href);
  hearsEl.onclick = () => { host.deaf(); canvas.focus(); };
  canvas.focus();
  try {
    await started.promise;
  } catch (e) {
    const term = document.createElement("div");
    term.id = "term";
    canvas.replaceWith(term);
    throw e;
  }
  // A paste may be the first thing done here. A phone's keyboard waits for a touch.
  if (!matchMedia("(pointer: coarse)").matches) host.keyed();
  return {
    host,
    connected: () => connected,
    screen: async () => (await host.ask({ kind: "read" })).text.split("\n"),
    links: async () => (await host.ask({ kind: "read" })).links,
    type: (text) => fetch("keys", { method: "POST", body: text }),
    copied: () => copied,
    // As the browser does it, into the field that has the keyboard.
    paste: (text) => document.execCommand("insertText", false, text),
  };
}

/** xterm.js, whose files the owner brings beside the image. */
async function xterm() {
  const load = (name, src) => new Promise((resolve, reject) => {
    const part = Object.assign(document.createElement(name), { onload: resolve, onerror: () => reject(new Error(`${src} is missing`)) });
    document.head.append(Object.assign(part, name === "link" ? { rel: "stylesheet", href: src } : { src }));
  });
  await load("link", "xterm.css");
  for (const src of ["xterm.js", "addon-fit.js", "addon-webgl.js"]) await load("script", src);
  const term = new Terminal({
    cursorBlink: true,
    fontFamily: "Consolas, 'DejaVu Sans Mono', Menlo, monospace",
    fontSize: 15,
    scrollback: 5000,
    theme: { background: "#111111" },
    // A link a program prints (OSC 8) opens on a click, web addresses only: the program chooses the
    // target, and the page must not open a `javascript:` or `data:` one for it.
    linkHandler: {
      activate: (_event, uri) => {
        if (/^https?:/i.test(uri)) window.open(uri, "_blank", "noopener");
      },
    },
  });
  const fit = new FitAddon.FitAddon();
  term.loadAddon(fit);
  term.open(document.getElementById("term"));
  // The WebGL renderer draws block and box-drawing characters cell to cell; where it is missing or
  // its context is lost, the default stays.
  try {
    const gl = new WebglAddon.WebglAddon();
    gl.onContextLoss(() => gl.dispose());
    term.loadAddon(gl);
  } catch (e) {
    console.warn("the terminal keeps its default renderer:", e);
  }
  fit.fit();

  // The links programs printed, bounded: they come from whatever runs there.
  const MAX_LINKS = 64;
  const links = [];
  term.parser.registerOscHandler(8, (data) => {
    const uri = data.slice(data.indexOf(";") + 1);
    if (uri) {
      links.push(uri);
      if (links.length > MAX_LINKS) links.shift();
    }
    return false; // xterm.js draws the link as well
  });
  // A program sets the clipboard (OSC 52): put there when the browser allows it, and shown.
  term.parser.registerOscHandler(52, (data) => {
    if (copies(data)) navigator.clipboard?.writeText(copied).catch(() => {});
    return true;
  });

  // What the workbench tells beside the console (its own control sequence): a home getting full.
  term.parser.registerOscHandler(NOTICE, (data) => {
    said(notice, data);
    return true;
  });

  let connected = false;

  // What is typed, waiting for the request before it. A request that fails is sent again once the
  // console answers: nothing typed is dropped, nothing is typed twice unless its answer was lost.
  let typed = [];
  let sending = false;
  const PIECE = 32 * 1024;
  async function send() {
    if (sending || !connected || !typed.length) return;
    sending = true;
    // Taken before the wait: what is typed during it is for the next.
    const all = typed;
    typed = [];
    let bytes = new Uint8Array(await new Blob(all).arrayBuffer());
    while (bytes.length) {
      const answer = await fetch("keys", { method: "POST", body: bytes.slice(0, PIECE) }).catch(() => null);
      if (!answer || !answer.ok) break;
      bytes = bytes.slice(PIECE);
    }
    if (bytes.length) typed.unshift(bytes);
    sending = false;
    if (typed.length) setTimeout(send, bytes.length ? 500 : 0);
  }
  const enc = new TextEncoder();
  term.onData((d) => { typed.push(enc.encode(d)); send(); });
  term.onBinary((d) => { typed.push(Uint8Array.from(d, (c) => c.charCodeAt(0) & 0xff)); send(); });

  const size = (columns, rows) =>
    fetch("size", { method: "POST", body: `${columns} ${rows}` }).catch(() => null);
  let resizing = Promise.resolve();
  term.onResize(({ cols, rows }) => { if (connected) resizing = resizing.then(() => size(cols, rows)); });
  window.addEventListener("resize", () => fit.fit());

  async function follow() {
    for (;;) {
      let words = "Connecting";
      try {
        const answer = await fetch("screen");
        if (!answer.ok) {
          // The box answers for a workbench that does not.
          words = (await answer.text()).trim() || words;
          throw new Error(words);
        }
        term.reset();
        connected = true;
        away.hidden = true;
        // One row less and back: what runs there draws its screen whole, whatever the first bytes
        // of the output kept began in the middle of.
        resizing = resizing.then(() => size(term.cols, term.rows - 1)).then(() => size(term.cols, term.rows));
        term.focus();
        send();
        const from = answer.body.getReader();
        for (;;) {
          const { done, value } = await from.read();
          if (done) break;
          term.write(value);
        }
      } catch (e) {
        console.warn("the console:", e);
      }
      connected = false;
      away.textContent = words;
      away.hidden = false;
      await new Promise((r) => setTimeout(r, 1000));
    }
  }
  follow();

  return {
    connected: () => connected,
    screen() {
      const b = term.buffer.active;
      return Array.from({ length: term.rows }, (_, y) => {
        const line = b.getLine(b.viewportY + y);
        return line ? line.translateToString(true) : "";
      });
    },
    type: (text) => { typed.push(enc.encode(text)); send(); },
    links: () => links.slice(),
    copied: () => copied,
    paste: (text) => term.paste(text),
  };
}

(async () => {
  let terminal;
  if (new URLSearchParams(location.search).has("view")) {
    terminal = await drawn().catch((e) => console.warn("the terminal is xterm.js:", e));
  }
  // What a check reads, and drives.
  window.workbench = terminal ?? await xterm();
})();
