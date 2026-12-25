// What a view's Worker uses of the WebGPU half of wasi-gfx-shim, which ships no declarations. The build
// puts the package's own `dist/webgpu.js` beside this file's place in dist/, unedited.

/** The key each wrapper holds its browser object under. */
export declare const inner: unique symbol;
export declare class GpuTexture {
  constructor(texture: GPUTexture);
}
export declare class GpuDevice {
  readonly [inner]: GPUDevice;
}
export declare class GpuError {
  constructor(error: GPUError);
}
/** The interface `wasi:webgpu/webgpu` as jco takes it: its classes and `getGpu`. */
declare const webgpu: Record<string, unknown>;
export default webgpu;
