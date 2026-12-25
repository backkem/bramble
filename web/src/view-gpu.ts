// `wasi:webgpu/webgpu` for a view in this Worker: wasi-gfx-shim's WebGPU half as published, with what it
// leaves to its host, gets wrong or does not have put right from outside (decision 0098, "The browser's
// half of `wasi:webgpu`"). The package's file is not edited; its classes' methods are replaced here, by
// name:
//
// - Whatever waits for the GPU is marked for the kit's event loop as work in the world outside, or
//   the loop takes a component that waits for an adapter for one that is stuck.
// - A refusal the WIT has a word for is answered in it. The shim lets the browser's exception
//   through, which would end the component.
// - `lost` and `on-uncaptured-error`, which the shim does not have: the browser's own promise, and
//   its event as a stream. Likewise the two pipelines made without waiting for them.
// - A mapped buffer's ranges: the shim keeps the first one and gives it for every other.
//
// This is the only file that knows the package.

import { external, patient, settle } from './codelib-web/dist/loop.js';
import webgpu, { GpuDevice, GpuError, GpuTexture, inner } from './gfx-shim/webgpu.js';

type Method = (this: unknown, ...args: unknown[]) => unknown;
type Class = (new (of: object) => unknown) & { prototype: Record<string, Method> };
const cls = (name: string): Class => webgpu[name] as Class;
const methods = (name: string): Record<string, Method> => cls(name).prototype;
/** What the browser has behind one of the shim's objects. */
const behind = <T>(of: unknown): T => (of as Record<symbol, T>)[inner]!;

/** The browser's device behind the one a view speaks of. */
export const deviceOf = (of: GpuDevice): GPUDevice => of[inner];
/** A texture of the browser's for a view. */
export const textureFor = (texture: GPUTexture): GpuTexture => new GpuTexture(texture);
export type { GpuDevice, GpuTexture };

/** How the translator is told the `err` of a `result`: a thrown value with a `payload`. */
const refuse = (kind: { tag: string; val?: string }, message: string): Error => Object.assign(new Error(message), { payload: { kind, message } });

/**
 * The kit runs a component's own tasks only while a call into it is open. What a view left running when
 * `start` answered goes on by this: when the GPU has answered it, it runs until it waits again.
 */
function carryOn<T>(answer: Promise<T>): Promise<T> {
  const on = (): void => void setTimeout(() => settle().catch(reportError));
  answer.then(on, on);
  return answer;
}

// ---- pipelines made without waiting for them ----
/** The browser's descriptor for one of the shim's: what its own conversion hands to the device. */
function converted(make: string, descriptor: unknown): object {
  let got: object = {};
  const listens = { [inner]: { [make]: (d: object) => ((got = d), {}) } };
  methods('GpuDevice')[make]!.call(listens, descriptor);
  return got;
}
for (const what of ['Compute', 'Render'] as const) {
  methods('GpuDevice')[`create${what}PipelineAsync`] = async function (descriptor) {
    const make = `create${what}Pipeline` as const;
    const made = await behind<Record<string, (d: object) => Promise<object>>>(this)[`${make}Async`]!(converted(make, descriptor));
    return new (cls(`Gpu${what}Pipeline`))(made);
  };
}
/** Why a pipeline was not made, in the browser's word: `validation` or `internal`. */
const reason = (err: Error): { tag: string; val: string } => ({ tag: 'gpu-pipeline-error', val: (err as { reason?: string }).reason ?? 'validation' });

// ---- the ranges of a mapped buffer ----
/** What is mapped of a buffer: from `start`, all of it, once it was asked for. */
interface Mapping {
  start: number;
  bytes: Uint8Array;
}
const mappings = new WeakMap<GPUBuffer, Mapping>();
/** The part `map-async` asked for; a buffer made mapped is mapped whole. */
const asked = new WeakMap<GPUBuffer, [offset: number, size: number]>();
const number = (n: unknown): number | undefined => (n === undefined || n === null ? undefined : Number(n));

const buffers = methods('GpuBuffer');
const { mapAsync, unmap } = buffers as { mapAsync: Method; unmap: Method };
buffers['mapAsync'] = async function (mode, offset, size) {
  const of = behind<GPUBuffer>(this);
  const from = number(offset) ?? 0;
  await mapAsync.call(this, mode, offset, size);
  mappings.delete(of);
  asked.set(of, [from, number(size) ?? of.size - from]);
};
buffers['unmap'] = function () {
  const of = behind<GPUBuffer>(this);
  mappings.delete(of);
  asked.delete(of);
  return unmap.call(this);
};
/**
 * One range, as WebGPU would give it, but that it may be asked for again or lie across another: the
 * interface copies, so ranges do not get in each other's way. The browser gives a byte out once, so it
 * is asked once, for all that is mapped.
 */
function range(of: GPUBuffer, offset: unknown, size: unknown): Uint8Array {
  const from = number(offset) ?? 0;
  const long = number(size) ?? Math.max(0, of.size - from);
  const wrong = (why: string): Error => refuse({ tag: 'operation-error' }, `the range from ${from}, ${long} bytes long, ${why}`);
  if (of.mapState !== 'mapped') throw wrong('is of a buffer that is not mapped');
  if (from % 8 !== 0 || long % 4 !== 0) throw wrong('does not begin at a multiple of 8, or is no multiple of 4 long');
  const [start, all] = asked.get(of) ?? [0, of.size];
  if (from < start || from + long > start + all) throw wrong(`is not within what is mapped: from ${start}, ${all} bytes`);
  let mapping = mappings.get(of);
  if (!mapping) mappings.set(of, (mapping = { start, bytes: new Uint8Array(of.getMappedRange(start, all)) }));
  return mapping.bytes.subarray(from - start, from - start + long);
}
buffers['getMappedRangeGetWithCopy'] = function (offset, size) {
  return range(behind(this), offset, size);
};
buffers['getMappedRangeSetWithCopy'] = function (data, offset, size) {
  const [bytes, to] = [data as Uint8Array, range(behind(this), offset, size)];
  if (bytes.length > to.length) throw refuse({ tag: 'range-error' }, `${bytes.length} bytes do not go into a range of ${to.length}`);
  to.set(bytes);
};

// ---- what waits for the GPU, and what the WIT calls its refusal ----
const WAITS: [cls: string, method: string, refusal?: (err: Error) => { tag: string; val?: string }][] = [
  ['Gpu', 'requestAdapter'],
  ['GpuAdapter', 'requestDevice', ({ name }) => ({ tag: name === 'TypeError' ? 'type-error' : 'operation-error' })],
  ['GpuBuffer', 'mapAsync', ({ name }) => ({ tag: name === 'AbortError' ? 'abort-error' : name === 'RangeError' ? 'range-error' : 'operation-error' })],
  ['GpuDevice', 'popErrorScope', () => ({ tag: 'operation-error' })],
  ['GpuDevice', 'createComputePipelineAsync', reason],
  ['GpuDevice', 'createRenderPipelineAsync', reason],
  ['GpuQueue', 'onSubmittedWorkDone'],
  ['GpuShaderModule', 'getCompilationInfo'],
];
for (const [name, method, refusal] of WAITS) {
  const proto = methods(name);
  const call = proto[method]!;
  proto[method] = function (...args) {
    const answer = external(
      (async () => {
        try {
          return await call.apply(this, args);
        } catch (err) {
          throw refusal ? refuse(refusal(err as Error), (err as Error).message) : err;
        }
      })(),
    );
    return carryOn(answer);
  };
}
// A name the shim cannot pass on: said not to be there, so that no view asks for it.
const { has } = methods('GpuSupportedFeatures') as { has: Method };
methods('GpuSupportedFeatures')['has'] = function (name) {
  return name !== 'texture-compression-astc-sliced3d' && has.call(this, name);
};

// ---- a device's loss, and the errors nobody caught ----
const device = methods('GpuDevice');
// A device may live as long as the view: waited for, but never work that holds the loop.
device['lost'] = function () {
  return carryOn(patient(behind<GPUDevice>(this).lost.then((info) => new (cls('GpuDeviceLostInfo'))(info))));
};
device['onUncapturedError'] = function () {
  const gpu = behind<GPUDevice>(this);
  const heard: GPUError[] = [];
  let wake = (): void => {};
  gpu.addEventListener('uncapturederror', (e) => {
    heard.push(e.error);
    wake();
  });
  return (async function* () {
    for (;;) {
      const error = heard.shift();
      if (error) yield new GpuError(error);
      else await carryOn(patient(new Promise<void>((w) => (wake = w))));
    }
  })();
};

export default webgpu;
