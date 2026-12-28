// "Add an app" (decision 0108): a `.wasm` file opened here. An app goes into the mesh's store by its hash
// and is applied with the tab's key, through the node of one of the tab's boxes, as the noticeboard is;
// the mesh runs it where it runs images, and its page is the tab beside the noticeboard's, asked for as
// any visitor asks, by the app's name. A view is no app of the mesh: this page shows it, here.
//
// What may be done is the boxes' to say: the page sends what it was asked for and shows their words. It
// looks into a file only to tell the two kinds apart and to say what is neither.

import { type Game, placeFor, viewPlace } from './game.js';
import { APP_NAME, FORM_MAX, type Action, type Line, appsOf } from './protocol.js';
import { make } from './supply.js';
import { addedDeployment } from './world.js';
import type { Tab, WinTabs } from './wintabs.js';

/** How long a box has to answer, in ms of the wall clock: storing a large file takes its time. */
const ANSWER_MS = 120_000;
/** How long the visitor has for a page: it gives up by itself before that. */
const PAGE_MS = 30_000;
/** A page asked for just after its app came up may still find nobody: asked again so often, so many ms apart. */
const TRIES = 4;
const AGAIN_MS = 1_000;
/** The calls of a view that must answer at once (decision 0098), by their names in a translated one. */
const LATE = /async function (?:change|take|frame|back|hear)\(/;

const $ = <T extends HTMLElement = HTMLElement>(id: string): T => document.getElementById(id) as T;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Record<string, unknown> = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  Object.assign(e, props);
  e.append(...kids);
  return e;
}

/** What a file is, or why it is nothing for here, in words. */
export function kindOf(file: Uint8Array): 'app' | 'view' | { not: string } {
  const head = [...file.subarray(0, 8)].join();
  if (head === '0,97,115,109,1,0,0,0') return { not: 'This is a plain module, not an app yet: the workshop wraps one when it deploys it.' };
  if (head !== '0,97,115,109,13,0,1,0') return { not: 'This is not a WebAssembly component.' };
  // A view says so among its own exports: the sections of a component, one after the other.
  for (let at = 8; at < file.length; ) {
    const section = file[at++];
    let size = 0;
    for (let shift = 1; ; shift *= 128) {
      const byte = file[at++];
      if (byte === undefined || shift > 2 ** 28) return { not: 'This file is damaged: it ends too early.' };
      size += (byte & 127) * shift;
      if (byte < 128) break;
    }
    if (at + size > file.length) return { not: 'This file is damaged: it ends too early.' };
    if (section === 11 && new TextDecoder('latin1').decode(file.subarray(at, at + size)).includes('bramble:screen/view@')) return 'view';
    at += size;
  }
  return 'app';
}

/** A name for an app from its file's. */
export const nameFrom = (file: string): string =>
  file.toLowerCase().replace(/\.wasm$/, '').replace(/[^a-z0-9]+/g, '-').slice(0, 40).replace(/^-|-$/g, '');

/** An app of the mesh, as its tab shows it. */
interface App {
  tab: Tab;
  ready: boolean;
  image?: string;
  /** Why it does not run, as a box said last. */
  why?: string;
  /** Its line is about the app, not about its page. */
  stood?: boolean;
  /** The page on show, by its path at the app. */
  path?: string;
  /** Its page is asked for: a later asking counts alone. */
  turn: number;
  frame: HTMLIFrameElement;
  address: HTMLElement;
  line: HTMLElement;
}

/** What the page gives: how to have something done, and whether a box of the tab takes the owner's word now. */
export interface Hooks {
  act(action: Action): void;
  member(): boolean;
  /** The noticeboard's name in the mesh. */
  board: string;
}

interface Waiting {
  hear(line: Line): void;
  drop(why: Error): void;
}

export class Apps {
  private readonly apps = new Map<string, App>();
  private readonly views = new Map<string, { tab: Tab; place: ReturnType<typeof viewPlace>; url: string }>();
  /** What was added here, by name: a run that starts again in the same mesh is given it again, as it is the notes. */
  private readonly mine = new Map<string, Uint8Array>();
  private waiting = new Set<Waiting>();
  private asked = 0;
  /** How often the boxes were started. */
  private runs = 0;
  private readonly dialog: HTMLDialogElement;
  private readonly file = el('input', { type: 'file', accept: '.wasm,application/wasm', id: 'addFile' });
  private readonly name = el('input', { type: 'text', id: 'addName', maxLength: 40, autocomplete: 'off', spellcheck: false, autocapitalize: 'none' });
  private readonly add = el('button', { type: 'submit', className: 'primary', id: 'addGo', textContent: 'Add' });
  private readonly said = el('p', { className: 'said', id: 'addSaid', role: 'status' });
  private chosen: { bytes: Uint8Array<ArrayBuffer>; kind: ReturnType<typeof kindOf> } | undefined;
  private busy = false;

  constructor(
    private readonly tabs: WinTabs,
    private readonly hooks: Hooks,
  ) {
    const close = el('button', { type: 'button', className: 'close', textContent: '×', ariaLabel: 'Close' });
    const form = el('form', {}, el('label', { htmlFor: 'addFile', textContent: 'File' }), this.file, el('label', { htmlFor: 'addName', textContent: 'Name' }), this.name, this.said, el('div', { className: 'btns' }, this.add));
    this.dialog = el('dialog', { className: 'meshdlg appdlg', id: 'addDialog', ariaLabel: 'Add an app' }, el('div', { className: 'dlghead' }, el('h2', { textContent: 'Add an app' }), close), form);
    document.body.append(this.dialog);
    close.addEventListener('click', () => this.dialog.close());
    $('addApp').hidden = false;
    $('addApp').addEventListener('click', () => {
      if (!this.busy) {
        form.reset();
        this.chosen = undefined;
        this.draw();
      }
      this.dialog.showModal();
    });
    this.file.addEventListener('change', async () => {
      const file = this.file.files?.[0];
      this.chosen = undefined;
      if (file) {
        const bytes = new Uint8Array(await file.arrayBuffer());
        // Another was chosen meanwhile.
        if (this.file.files?.[0] !== file) return;
        this.chosen = { bytes, kind: kindOf(bytes) };
        this.name.value = nameFrom(file.name);
      }
      this.draw();
    });
    this.name.addEventListener('input', () => this.draw());
    form.addEventListener('submit', (e) => {
      e.preventDefault();
      void this.submit();
    });
  }

  /** The button says what it will do, and the line why it cannot. */
  private draw(): void {
    const { chosen } = this;
    const name = this.name.value;
    const kind = chosen?.kind;
    const there = kind === 'view' ? this.views.has(name) : this.apps.has(name);
    const why = !chosen
      ? ''
      : typeof kind === 'object'
        ? kind.not
        : name === this.hooks.board
          ? 'That is the noticeboard’s name.'
          : name && !APP_NAME.test(name)
            ? 'A name is made of a to z, 0 to 9 and -.'
            : '';
    this.said.textContent = why || (kind === 'view' ? 'It opens in this tab alone. The mesh does not run it.' : '');
    this.add.textContent = there ? 'Replace' : kind === 'view' ? 'Open' : 'Add';
    this.add.disabled = this.busy || !chosen || !!why || !name;
    this.file.disabled = this.name.disabled = this.busy;
  }

  private async submit(): Promise<void> {
    const { chosen } = this;
    const name = this.name.value;
    if (!chosen || this.add.disabled) return;
    this.busy = true;
    this.draw();
    let failed = '';
    try {
      const say = (words: string): void => void (this.said.textContent = words);
      this.tabs.show(chosen.kind === 'view' ? await this.open(name, chosen.bytes, say) : await this.put(name, chosen.bytes, say));
      this.dialog.close();
    } catch (err) {
      failed = (err as Error).message;
    }
    this.busy = false;
    this.draw();
    if (failed) this.said.textContent = failed;
  }

  // ---- what the boxes say ----

  /** Lines of the tab's boxes and its visitor, as the run reports them. */
  lines(lines: Line[]): void {
    for (const line of lines) {
      for (const waiting of this.waiting) waiting.hear(line);
      const { kind, f } = line;
      const app = this.apps.get(f['app'] ?? '');
      if (kind === 'reply' && f['command'] === 'overview') this.list(appsOf(f));
      else if (kind === 'reply' && f['command'] === 'app-status' && app && f['image']) app.image = f['image'];
      else if (kind === 'replica-failed' && app && line.rec === 'out') app.why = f['why'] ?? f['reason'] ?? '';
      else if (kind === 'app-cannot-run' && app) app.why = 'no device of this mesh runs apps from files';
      else if (kind === 'replica-ready' && app) delete app.why;
      else continue;
      if (app) this.stand(app);
    }
  }

  /** The mesh's apps as a box sees them now: each but the noticeboard has a tab. */
  private list(all: ReturnType<typeof appsOf>): void {
    const before = [...this.apps.keys()].join();
    for (const { name, ready } of all) {
      if (name === this.hooks.board) continue;
      const app = this.apps.get(name) ?? this.tabFor(name);
      if (app.ready === ready) continue;
      app.ready = ready;
      this.stand(app);
      if (ready && app.path === undefined && !app.tab.panel.hidden) void this.go(name, '/');
    }
    for (const name of [...this.apps.keys()]) if (!all.some((a) => a.name === name)) this.forget(name);
    // The button says whether it would replace one.
    if (this.dialog.open && !this.busy && before !== [...this.apps.keys()].join()) this.draw();
  }

  /** The first line that `pick` answers for; it fails with the words `pick` throws. */
  private hear<T>(pick: (line: Line) => T | undefined, within = ANSWER_MS): Promise<T> {
    return new Promise((yes, no) => {
      const over = (): void => {
        clearTimeout(timer);
        this.waiting.delete(waiting);
      };
      const waiting: Waiting = {
        hear: (line) => {
          try {
            const got = pick(line);
            if (got === undefined) return;
            yes(got);
          } catch (err) {
            no(err);
          }
          over();
        },
        drop: (why) => (over(), no(why)),
      };
      const timer = setTimeout(() => waiting.drop(new Error('No box answered in time.')), within);
      this.waiting.add(waiting);
    });
  }

  /** The run starts again. In the same mesh what was added here is added again; another mesh has its own apps. */
  async fresh(same: boolean): Promise<void> {
    const run = (this.runs += 1);
    for (const waiting of [...this.waiting]) waiting.drop(new Error('The boxes started again.'));
    for (const name of [...this.apps.keys()]) this.forget(name);
    if (!same) return this.mine.clear();
    const mine = [...this.mine];
    while (mine.length && run === this.runs && !this.hooks.member()) await this.hear((l) => (l.kind === 'reply' && l.f['command'] === 'overview') || undefined).catch(() => {});
    for (const [name, bytes] of mine) if (run === this.runs) await this.put(name, bytes, () => {}).catch((err) => console.warn(`${name} was not added again:`, err));
  }

  // ---- apps of the mesh ----

  /** Puts the app into the store and has the mesh run it; its tab. */
  private async put(name: string, bytes: Uint8Array, say: (words: string) => void): Promise<Tab> {
    if (!this.hooks.member()) throw new Error('No box of this tab is in the mesh yet.');
    const sha256 = await hash(bytes);
    const image = `sha256:${sha256}`;
    const before = this.apps.get(name)?.image;
    const key = `_images/${sha256}`;
    say('Storing it.');
    const stored = this.hear((l) => {
      if (l.f['key'] !== key) return undefined;
      if (l.f['refused']) throw new Error(`The box did not store it: ${l.f['refused']}`);
      return l.kind === 'stored' || l.kind === 'safe' || undefined;
    });
    this.hooks.act({ kind: 'put', objects: [{ key, bytes, type: 'application/wasm', sha256 }] });
    await stored;
    const applied = this.hear((l) => {
      if (l.kind !== 'reply' || l.f['command'] !== 'app-apply' || (l.f['app'] || name) !== name) return undefined;
      if (l.f['refused']) throw new Error(`The box did not take it: ${l.f['refused']}`);
      return true;
    });
    this.hooks.act({ kind: 'apply', text: addedDeployment(name, image) });
    await applied;
    this.mine.set(name, bytes);
    const app = this.apps.get(name) ?? this.tabFor(name);
    delete app.why;
    if (before && before !== image) {
      // The version before has served its time once every replica is of the new one.
      void this.hear((l) => (l.f['command'] === 'app-status' && l.f['app'] === name && l.f['image'] === image && l.f['ready'] && !l.f['older']) || undefined).then(
        () => (this.drop(before), this.go(name, app.path ?? '/')),
        () => {},
      );
    }
    app.image = image;
    return app.tab;
  }

  /** Takes an image out of the store, if no app is made of it. */
  private drop(image: string): void {
    if (![...this.apps.values()].some((a) => a.image === image)) this.hooks.act({ kind: 'remove', image });
  }

  private async remove(name: string, app: App): Promise<void> {
    if (!confirm(`Remove ${name} from the mesh? What it has kept stays, for an app of its name.`)) return;
    const gone = this.hear((l) => {
      if (l.kind !== 'reply' || l.f['command'] !== 'app-delete') return undefined;
      if (l.f['refused']) throw new Error(l.f['refused']);
      return true;
    });
    this.hooks.act({ kind: 'remove', app: name });
    try {
      await gone;
      this.mine.delete(name);
      this.forget(name);
      if (app.image) this.drop(app.image);
    } catch (err) {
      app.line.textContent = `It was not removed: ${(err as Error).message}`;
    }
  }

  private forget(name: string): void {
    const app = this.apps.get(name);
    this.apps.delete(name);
    if (app) this.tabs.remove(app.tab);
  }

  private tabFor(name: string): App {
    const reload = el('button', { type: 'button', className: 'appreload', title: 'Reload', ariaLabel: `Reload ${name}` });
    reload.append($('reload').firstElementChild!.cloneNode(true));
    const remove = el('button', { type: 'button', className: 'appremove', textContent: 'Remove' });
    const address = el('span', { className: 'addr', textContent: `http://${name}/` });
    const frame = el('iframe', { className: 'appframe', title: name, hidden: true });
    // Nothing of an app's runs in this page: no scripts, nothing fetched. The page itself hears what is
    // pressed in it, which is why it shares the page's origin.
    frame.setAttribute('sandbox', 'allow-same-origin allow-forms');
    const line = el('p', { className: 'appline', role: 'status' });
    const panel = el('div', {}, el('div', { className: 'winbar' }, reload, address, remove), el('div', { className: 'loadtrack' }), frame, line);
    const app: App = {
      tab: this.tabs.add(name, panel, { shown: () => app.ready && app.path === undefined && void this.go(name, '/') }),
      ready: false,
      turn: 0,
      frame,
      address,
      line,
    };
    reload.addEventListener('click', () => void this.go(name, app.path ?? '/'));
    remove.addEventListener('click', () => void this.remove(name, app));
    frame.addEventListener('load', () => this.wire(name, app));
    this.apps.set(name, app);
    this.stand(app);
    return app;
  }

  /** What its line says of the app, if there is anything: what it says of the page stays otherwise. */
  private stand(app: App): void {
    const words = app.why ? `${app.ready ? 'Its newest version' : 'It'} does not run: ${app.why}` : app.ready ? '' : app.path === undefined ? 'Starting.' : 'It is not answering.';
    if (words || app.stood) app.line.textContent = words;
    app.stood = words !== '';
  }

  /** A visitor's request, and its answer. */
  private async ask(app: string, path: string, more: { whole?: boolean; form?: string }): Promise<Record<string, string>> {
    const id = `iapp${(this.asked += 1)}`;
    const answer = this.hear((l) => (l.kind === 'response' && l.f['id'] === id ? l.f : undefined), PAGE_MS);
    this.hooks.act({ kind: 'visit', id, app, path, ...more });
    return answer;
  }

  /** Shows the app's page at `path`; with `form`, that is sent to `to` first. */
  private async go(name: string, path: string, form?: { to: string; text: string }): Promise<void> {
    const app = this.apps.get(name);
    if (!app) return;
    const turn = (app.turn += 1);
    app.path = path;
    app.address.textContent = `http://${name}${path}`;
    app.line.textContent = 'Loading.';
    app.stood = false;
    let words = '';
    try {
      if (form) {
        const { status = '0' } = await this.ask(name, form.to, { form: form.text });
        if (!/^[23]/.test(status)) words = status === '0' ? 'It did not answer: nothing may have been sent.' : `It answered ${status} to that.`;
      }
      let got = await this.ask(name, path, { whole: true });
      for (let i = 1; i < TRIES && /^(0|502|503)$/.test(got['status'] ?? '0') && turn === app.turn; i += 1) {
        await new Promise((r) => setTimeout(r, AGAIN_MS));
        got = await this.ask(name, path, { whole: true });
      }
      // Asked for something else meanwhile, or gone.
      if (turn !== app.turn) return;
      if (got['status'] !== '200') throw new Error(!got['status'] || got['status'] === '0' ? 'It did not answer.' : `It answered ${got['status']}.`);
      const type = got['type'] ?? '';
      const body = new TextDecoder().decode(Uint8Array.from(got['body'] ?? '', (c) => c.charCodeAt(0)));
      const html = type.startsWith('text/html');
      if (got['body-cut'] === 'yes' || !/^(text\/|application\/json|$)/.test(type)) throw new Error('This page is too much for here: open it on a phone or a box.');
      // The app's own scripts would be the only ones: it shows without what they do.
      if (html && /<script\b/i.test(body)) words ||= 'It runs a program in its page: open it on a phone or a box.';
      app.frame.hidden = false;
      app.frame.srcdoc = pageOf(html ? body : `<pre>${body.replace(/&/g, '&amp;').replace(/</g, '&lt;')}</pre>`);
    } catch (err) {
      if (turn !== app.turn) return;
      words = (err as Error).message;
      app.frame.hidden = true;
    }
    app.line.textContent = words;
    this.stand(app);
  }

  /** The links and forms of the page on show lead to the app, by way of the visitor. */
  private wire(name: string, app: App): void {
    const doc = app.frame.contentDocument;
    if (!doc) return;
    const at = new URL(app.path ?? '/', `http://${name}.localhost`);
    const to = (where: string | null): URL | null => {
      const url = URL.canParse(where ?? '', at) ? new URL(where ?? '', at) : null;
      return url?.origin === at.origin ? url : null;
    };
    doc.addEventListener('click', (e) => {
      const link = (e.target as Element | null)?.closest?.('a[href]');
      if (!link) return;
      const href = link.getAttribute('href')!;
      e.preventDefault();
      // Followed, it would lead the frame to this page: a frame's page without an address has this one's.
      if (href.startsWith('#')) return doc.getElementById(href.slice(1))?.scrollIntoView();
      const url = to(href);
      if (url) void this.go(name, url.pathname + url.search);
      else app.line.textContent = 'That leads out of the app.';
    });
    doc.addEventListener('submit', (e) => {
      e.preventDefault();
      const form = e.target as HTMLFormElement;
      const pressed = (e as SubmitEvent).submitter;
      const url = to(pressed?.getAttribute('formaction') ?? form.getAttribute('action'));
      if (!url) return void (app.line.textContent = 'That leads out of the app.');
      const fields = [...new FormData(form, pressed)].filter((f): f is [string, string] => typeof f[1] === 'string');
      const text = new URLSearchParams(fields).toString();
      if (text.length > FORM_MAX) return void (app.line.textContent = 'That is too long to send from here.');
      if ((pressed?.getAttribute('formmethod') ?? form.method).toLowerCase() === 'post') void this.go(name, app.path ?? '/', { to: url.pathname + url.search, text });
      else void this.go(name, `${url.pathname}${text && `?${text}`}`);
    });
  }

  // ---- views, of this tab alone ----

  private async open(name: string, bytes: Uint8Array<ArrayBuffer>, say: (words: string) => void): Promise<Tab> {
    say('Preparing it.');
    const made = await make({ name: 'view', digest: `sha256:${await hash(bytes)}`, bytes: bytes.slice().buffer }).catch((err: Error) => {
      throw new Error(`It could not be prepared: ${err.message}`);
    });
    if (LATE.test(made.glue)) throw new Error('This view was built so that it cannot answer a browser at once.');
    await this.shut(name);
    const box = placeFor(name);
    const place = viewPlace(box, { label: name, called: name, name, source: async () => made, keeps: `file:${name}` });
    const remove = el('button', { type: 'button', className: 'viewremove', textContent: 'Remove' });
    box.querySelector('.gamebar')!.append(remove);
    const tab = this.tabs.add(name, el('div', {}, box), { shown: place.open, left: place.left });
    remove.addEventListener('click', () => void this.shut(name));
    this.views.set(name, { tab, place, url: made.url });
    return tab;
  }

  private async shut(name: string): Promise<void> {
    const view = this.views.get(name);
    if (!view) return;
    this.views.delete(name);
    await view.place.end();
    this.tabs.remove(view.tab);
    URL.revokeObjectURL(view.url);
  }

  /** For the checks: the view opened under `name`. */
  view(name: string): Game | undefined {
    return this.views.get(name)?.place;
  }
}

const hash = async (bytes: Uint8Array): Promise<string> =>
  [...new Uint8Array(await crypto.subtle.digest('SHA-256', bytes as Uint8Array<ArrayBuffer>))].map((b) => b.toString(16).padStart(2, '0')).join('');

/** An app's page as the frame takes it: its styles and what lies in it, and nothing from elsewhere. */
const pageOf = (html: string): string => {
  const rule = `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:">`;
  // Before anything of the app's, and after its doctype, or the browser takes the page for one of the old times.
  const doctype = /^\s*<!doctype[^>]*>/i.exec(html)?.[0] ?? '<!doctype html>';
  return doctype + rule + html.slice(html.startsWith(doctype) ? doctype.length : 0);
};
