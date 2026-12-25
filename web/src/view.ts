// The Worker of one view: a component of the world `bramble:screen/graphical` on one canvas (decision
// 0098). It makes the component's calls in the order the page sends what happened, asks for a frame
// only when the view has asked for one and somebody can see it, and is the view's host in WebAssembly.
// Nothing of it is fetched before a view is opened (view-host.ts).

import { instantiate } from './codelib-web/dist/load.js';
import { wasiImports } from './codelib-web/dist/wasi/index.js';
import { realWorld } from './codelib-web/dist/worlds.js';
import webgpu, { deviceOf, textureFor, type GpuDevice, type GpuTexture } from './view-gpu.js';
import type { FromView, Input, Setting, ToView, Trial, Uses } from './view-words.js';

const tell = (word: FromView): void => self.postMessage(word);

/** The exports of `bramble:screen/view` that are answered at once. */
interface View {
  change(setting: Setting): void;
  take(input: Input): void;
  frame(now: bigint, picture: GpuTexture): void;
  back(): boolean;
}

/** How long a view whose device was lost has to bring another, in milliseconds. */
const MOURNING = 3000;

let canvas: OffscreenCanvas;
let context: GPUCanvasContext;
let device: GPUDevice | undefined;
let setting: Setting;
let trial: Trial = {};
let view: View | undefined;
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
  const { component: name } = word;
  const component = await instantiate(new URL(`components/${name}/${name}.js`, self.location.href).href, {
    ...wasiImports(world),
    'wasi:webgpu/webgpu': webgpu,
    'bramble:screen/host': host,
  });
  const instantiated = performance.now();
  tell({ kind: 'begun' });
  await component.call('bramble:screen/view#start', given);
  const started = performance.now();
  // The kit's translator decides whether a plain export answers at once; for a view it must
  // (scripts/view.mjs refuses one whose calls do not).
  const call = (what: keyof View): never =>
    ((...args: unknown[]) => {
      const answer = component.exportFn(`bramble:screen/view#${what}`)(...args);
      if (answer instanceof Promise) throw new Error('a call into this build of the view does not answer at once');
      return answer;
    }) as never;
  view = { change: call('change'), take: call('take'), frame: call('frame'), back: call('back') };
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
      case 'back':
        tell({ kind: 'back', stays: view?.back() ?? false });
        break;
      case 'close':
        if (view) await end();
        view = undefined;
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
    }
    wake();
  } catch (err) {
    failed(err);
  }
};
