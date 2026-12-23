// A join code's QR code (decision 0090, "Drawn"): the modules from `bramble-qr-modules`, the
// component of `bramble-qr`'s encoder that the page's main thread instantiates as it does the
// admission component (it imports nothing), and drawn here as one SVG path. Dark on white in
// every theme, with the quiet zone of 4 modules a scanner wants: nothing of the page's colours.

/** A code's modules: its size a side, its rows from the top, a byte a module, 1 dark. */
export interface QrModules {
  size: number;
  dark: Uint8Array;
}

/** The code of a text, or a throw in the encoder's words (which never repeat the text). */
export type QrEncode = (text: string) => QrModules;

/** A translated component's module, as the host kit writes it: jco's `instantiate`. */
interface Translated {
  instantiate(getCoreModule: (path: string) => Promise<WebAssembly.Module>, imports: Record<string, unknown>): Promise<Record<string, unknown>>;
}

/** The QR component instantiated from its translated module at `url` and its compiled core modules by file name. */
export async function qrComponent(url: string, modules: Record<string, WebAssembly.Module>): Promise<QrEncode> {
  const mod = (await import(/* @vite-ignore */ url)) as Translated;
  const exports = await mod.instantiate((path) => {
    const m = modules[path];
    return m ? Promise.resolve(m) : Promise.reject(new Error(`the QR component has no core module ${path}`));
  }, {});
  const code = (exports['code'] ?? exports['bramble:qr/code@0.1.0']) as Record<string, (...args: unknown[]) => unknown> | undefined;
  const encode = code?.['encode'];
  if (typeof encode !== 'function') throw new Error('the QR component does not export bramble:qr/code');
  return (text) => {
    try {
      const m = encode(text) as { size: number; dark: unknown };
      return { size: m.size, dark: m.dark instanceof Uint8Array ? m.dark : Uint8Array.from(m.dark as ArrayLike<number>) };
    } catch (e) {
      const words = (e as { payload?: unknown }).payload;
      throw new Error(typeof words === 'string' ? words : String(e));
    }
  };
}

/** The quiet zone, in modules, on every side. */
export const QUIET = 4;

/** The code as an SVG: white, its quiet zone, its dark modules one path; `label` its accessible name. */
export function qrSvg(m: QrModules, label: string): SVGSVGElement {
  const NS = 'http://www.w3.org/2000/svg';
  const side = m.size + 2 * QUIET;
  const svg = document.createElementNS(NS, 'svg');
  svg.setAttribute('viewBox', `0 0 ${side} ${side}`);
  svg.setAttribute('role', 'img');
  svg.setAttribute('aria-label', label);
  svg.setAttribute('shape-rendering', 'crispEdges');
  svg.dataset.modules = String(m.size);
  const ground = document.createElementNS(NS, 'rect');
  ground.setAttribute('width', String(side));
  ground.setAttribute('height', String(side));
  ground.setAttribute('fill', '#fff');
  let d = '';
  for (let y = 0; y < m.size; y++)
    for (let x = 0; x < m.size; x++) if (m.dark[y * m.size + x] === 1) d += `M${x + QUIET} ${y + QUIET}h1v1h-1z`;
  const path = document.createElementNS(NS, 'path');
  path.setAttribute('d', d);
  path.setAttribute('fill', '#000');
  svg.append(ground, path);
  return svg;
}
