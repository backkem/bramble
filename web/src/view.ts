// The Worker of one view: a component of the world `bramble:screen/graphical` on one canvas (decision
// 0098). It makes the component's calls in the order the page sends what happened, asks for a frame
// only when the view has asked for one and somebody can see it, and is the view's host in WebAssembly.
// Nothing of it is fetched before a view is opened (view-host.ts).

import { instantiate } from './codelib-web/dist/load.js';
import { settle } from './codelib-web/dist/loop.js';
import { wasiImports } from './codelib-web/dist/wasi/index.js';
import { realWorld } from './codelib-web/dist/worlds.js';
import webgpu, { deviceOf, textureFor, type GpuDevice, type GpuTexture } from './view-gpu.js';
import { find, store, written } from './view-keep.js';
import { sound } from './view-sound.js';
import { program } from './view-tty.js';
import type { Field, FromView, Input, Setting, ToView, Trial, Uses, Written } from './view-words.js';

const tell = (word: FromView): void => self.postMessage(word);

/** The exports of `bramble:screen/view` that are answered at once. */
interface View {
  change(setting: Setting): void;
  take(input: Input): void;
  frame(now: bigint, picture: GpuTexture): void;
  back(): boolean;
}

/** That of `bramble:text/typing`, in a view that takes text (decision 0112). */
type Hear = (field: number, word: Written) => void;

/** How long a view whose device was lost has to bring another, in milliseconds. */
const MOURNING = 3000;

let canvas: OffscreenCanvas;
let context: GPUCanvasContext;
let device: GPUDevice | undefined;
let setting: Setting;
let trial: Trial = {};
let view: View | undefined;
let hear: Hear | undefined;
/** `bramble:tty/seen`, in a terminal. */
let seen: { text(): string; links(): string[] } | undefined;
let end: () => Promise<unknown> = async () => {};
/** The picture is no longer right. */
let wanted = false;
/** A frame is on its way. */
let coming = false;
let frames = 0;
const heard: Record<string, number> = {};
/** The time of a stepped view, in milliseconds. */
let time = 0;

function failed(err: unknown): void {
  view = undefined;
  const error = err as Error & { payload?: unknown };
  const said = typeof error?.payload === 'string' ? error.payload : undefined;
  const sentence = said ?? 'It stopped: ' + String(error?.message ?? err).split('\n')[0]!;
  tell({ kind: 'failed', sentence, error: said ?? String(error?.stack ?? err) });
}

/** `bramble:screen/host`: what the view asks of us. */
const host = {
  drawWith(of: GpuDevice): void {
    const mine = deviceOf(of);
    device = mine;
    context.configure({ device: mine, format: navigator.gpu.getPreferredCanvasFormat(), alphaMode: 'opaque' });
    void mine.lost.then(({ message }) => {
      const left = (): void => {
        if (device === mine && view) failed(Object.assign(new Error(message), { payload: 'The GPU was lost, and the view with it.' }));
      };
      if (device === mine) setTimeout(left, MOURNING);
    });
    ask();
  },
  askFrame: (): void => ask(),
  useInput: (uses: Uses): void => tell({ kind: 'uses', uses }),
  say: (line: string): void => tell({ kind: 'say', line }),
};

/** `bramble:text/host`. */
const text = {
  write: (field: Field): void => tell({ kind: 'write', field }),
  leave: (): void => tell({ kind: 'leave' }),
  copy: (text: string): void => tell({ kind: 'copy', text }),
  paste: (): void => tell({ kind: 'paste' }),
};

const sounds = sound(tell, turn);

/** Where the program is that a terminal shows, if this view is one. */
let programAt: string | undefined;
const tty = program(() => programAt, turn, tell);

let turning = false;
let again = false;
/**
 * Lets what the view's `start` left running go on: a sound it writes, a microphone it reads. The kit turns its
 * event loop only while somebody waits for a call, so it is turned here after whatever may have moved them.
 */
function turn(): void {
  again = true;
  if (turning || !view) return;
  turning = true;
  void (async () => {
    try {
      while (again) {
        again = false;
        await settle();
      }
    } catch (err) {
      failed(err);
    } finally {
      turning = false;
    }
  })();
}

function ask(): void {
  wanted = true;
  wake();
}

/** Has a frame drawn with the screen's next picture, if one is wanted and somebody can see it. */
function wake(): void {
  if (coming || !wanted || !view || !setting.shown || trial.stepped) return;
  coming = true;
  requestAnimationFrame((now) => {
    coming = false;
    if (!wanted || !view || !setting.shown) return;
    try {
      draw(now);
    } catch (err) {
      failed(err);
    }
  });
}

function draw(ms: number): void {
  if (!view || !device) return;
  wanted = false;
  frames += 1;
  // The browser shows what was drawn on it by itself, at the end of the turn.
  view.frame(BigInt(Math.round(ms * 1e6)), textureFor(context.getCurrentTexture()));
  turn();
}

async function start(word: ToView & { kind: 'start' }): Promise<void> {
  const t0 = performance.now();
  ({ canvas, setting, trial } = word);
  const given = setting;
  size();
  const got = canvas.getContext('webgpu') as GPUCanvasContext | null;
  if (!got) throw new Error('this canvas gives no WebGPU context');
  context = got;
  const world = realWorld();
  if (trial.seed !== undefined) world.randomU64 = () => trial.seed!;
  await find(word.keeps);
  programAt = word.program;
  const { component: from } = word;
  const [glue, modules] = typeof from === 'string' ? [new URL(`components/${from}/${from}.js`, self.location.href).href, {}] : [from.url, from.modules];
  const component = await instantiate(glue, {
    ...wasiImports(world),
    'wasi:webgpu/webgpu': webgpu,
    'bramble:screen/host': host,
    'wasi:keyvalue/store': store,
    'bramble:text/host': text,
    'bramble:speaker/speaker': sounds.speaker,
    'bramble:microphone/microphone': sounds.microphone,
    'bramble:tty/program': tty.program,
    'bramble:tty/hearing': tty.hearing,
  }, { modules });
  const instantiated = performance.now();
  tell({ kind: 'begun' });
  await component.call('bramble:screen/view#start', given);
  const started = performance.now();
  // The kit's translator decides whether a plain export answers at once; for a view it must
  // (scripts/view.mjs refuses one whose calls do not).
  const call = (what: string): never =>
    ((...args: unknown[]) => {
      const answer = component.exportFn(what)(...args);
      if (answer instanceof Promise) throw new Error('a call into this build of the view does not answer at once');
      return answer;
    }) as never;
  const mine = (what: keyof View): never => call(`bramble:screen/view#${what}`);
  view = { change: mine('change'), take: mine('take'), frame: mine('frame'), back: mine('back') };
  if (component.exportNames('bramble:text/typing').length) hear = call('bramble:text/typing#hear');
  if (component.exportNames('bramble:tty/seen').length) seen = { text: call('bramble:tty/seen#text'), links: call('bramble:tty/seen#links') };
  end = () => component.call('bramble:screen/view#close');
  // What changed while it started.
  if (setting !== given) view.change(setting);
  // Its first picture, at the moment nought; from here on `tick` lets time pass.
  if (trial.stepped) draw(0);
  tell({ kind: 'started', times: { instantiate: instantiated - t0, start: started - instantiated } });
}

/** The pictures are of the setting's size from now on. */
function size(): boolean {
  const { width, height } = setting;
  if (canvas.width === width && canvas.height === height) return false;
  canvas.width = width;
  canvas.height = height;
  return true;
}

function change(next: Setting): void {
  const shown = next.shown && !setting.shown;
  setting = next;
  if (size() || shown) wanted = true;
  view?.change(setting);
}

self.onmessage = async ({ data: word }: MessageEvent<ToView>) => {
  try {
    switch (word.kind) {
      case 'start':
        await start(word);
        break;
      case 'change':
        change(word.setting);
        break;
      case 'input':
        // One that is not ready yet hears nothing of it.
        if (!view) return;
        heard[word.input.tag] = (heard[word.input.tag] ?? 0) + 1;
        view.take(word.input);
        break;
      case 'written':
        if (view) hear?.(word.field, word.word);
        break;
      case 'opened':
        sounds.opened(word.id, word.port);
        break;
      case 'refused':
        sounds.refused(word.id, word.trouble);
        break;
      case 'closed':
        sounds.closed(word.id);
        break;
      case 'back':
        tell({ kind: 'back', stays: view?.back() ?? false });
        break;
      case 'close':
        if (view) await end();
        view = undefined;
        await written();
        tell({ kind: 'close' });
        break;
      case 'tick':
        draw((time += word.ms));
        await device?.queue.onSubmittedWorkDone();
        tell({ kind: 'tick', more: wanted });
        break;
      case 'look':
        tell({ kind: 'look', frames, heard: { ...heard } });
        break;
      case 'read':
        tell({ kind: 'read', text: seen?.text() ?? '', links: seen?.links() ?? [] });
        break;
    }
    wake();
    turn();
  } catch (err) {
    failed(err);
  }
};
