// What crosses between the page (main.ts) and the run (run.ts, a Worker), and how a line of the
// run is read. The run sends what its devices printed and what the simulator journalled; the
// page sends what the person did. Neither side decides what a box does.

import type { ComponentSource } from './network.js';

/** Something the person does, carried out by the run as an operator event or a client's request. */
export type Action =
  /**
   * Add a note to the noticeboard: the visitor where the person stands sends `PUT /notes/<id>`
   * to the app's LAN name. The id is the page's choice (32 lower-case hex digits), so sending the
   * note again names the same note (decision 0028).
   */
  | { kind: 'note'; id: string; text: string }
  /**
   * Stop box `box`, the replicas it runs and its front, and take its cable and its router's
   * uplink down (the harness's `power`).
   */
  | { kind: 'unplug'; box: number }
  /** Put the cables back up and start box `box` again, on the disks it had. */
  | { kind: 'plug'; box: number }
  /**
   * Box `box`'s network cable taken down or put back; the box keeps power. The cable is every
   * link from the box to its place's switch: its own, its router's and its front's, and a front
   * it makes while the cable is out is cut off at the end of the step it appeared in.
   */
  | { kind: 'cable'; box: number; up: boolean }
  /** Site `site`'s home router's cable to the Internet taken down (the place cut off) or put back. */
  | { kind: 'uplink'; site: number; up: boolean }
  /** Box `box` (one of the world's `added` boxes) made and started: it boots, not yet a member. */
  | { kind: 'add'; box: number }
  /** Box 0 asked for an invite, and box `box` given `join <invite>` once it is there. */
  | { kind: 'invite'; box: number }
  /** The visitor stands at site `site` from now: its requests go from that place's visitor device, by the app's LAN name. */
  | { kind: 'move'; site: number };

/** An action and the step at whose end the run carried it out. */
export interface Applied {
  step: number;
  action: Action;
}

export interface Init {
  seed: string;
  simulator: WebAssembly.Module;
  components: Record<string, ComponentSource>;
  /** Virtual seconds per wall second; 0 runs as fast as it can (a replay). */
  speed: number;  /** Actions to carry out at given steps (a replay); the run takes no others. */
  script?: Applied[];
  /** End after this step (a replay); none: run until stopped. */
  untilStep?: number;
  /** What the simulator keeps of the frames (frames.ts, decision 0037); none: the page's own, `RECORDS`. */
  records?: { keep: number | null; frameLog: number | null };
}

/** One line of the run: a device's stdout line read as `<kind> <key>=<value> ...`, or a journal event. */
export interface Line {
  /** Virtual time, ms. */
  at: number;
  device: string;
  /** `out`: a device's stdout line; `event`: an event the simulator journalled (`device-stopped`, ...). */
  rec: 'out' | 'event';
  kind: string;
  f: Record<string, string>;
}

/** The run's memory now. */
export interface Memory {
  /** The simulator module's own linear memory (journal, captures, disks, queues), bytes. */
  simulator: number;
  /** Every device's linear memory, summed, bytes. */
  devices: number;
  /** Each device: its memory, and the calls and polls the simulator counted for it so far. */
  each: { name: string; memory: number; calls: number; polls: number }[];
  /** Journal entries so far. */
  entries: number;
  /** Capture bytes the run read for the tail so far (frames.ts), and in its last read. */
  frames: { total: number; last: number; reads: number };
}

/** A frame on a cable the page draws, read from its capture and decoded as far as is honest (frames.ts). */
export interface Frame {
  /** Virtual time it was sent, ms. */
  at: number;
  /** The cable: its link name, and the shelf's name for it (`visitor:<k>`, `box:<i>`, `router:<s>`, `uplink:<s>`). */
  link: string;
  cable: string;
  /** Who sent it and to whom, by name where an address is known (`visitor`, `the way in`, `barn`, `barn’s noticeboard`), else the address. */
  from: string;
  to: string;
  /** `HTTP`, `TCP`, `link` (TCP to a node's link port), `tunnel` (Geneve), `ARP`, `ND`, `ICMP`, `UDP`, `IPv4`, `IPv6`, `frame`. */
  proto: string;
  /** What was decoded of it, and nothing more. */
  info: string;
  /** Sent but not received at the other end of the cable (outbound only in the capture). */
  lost: boolean;
  /** The visit it belongs to (`v<n>`), when it is one of a visit's frames. */
  visit?: string;
}

/** One visit's frames, cable by cable, once its answer (or its end) is in. */
export interface Trip {
  id: string;
  /** The place the visitor stood at, and the box its place's front relayed to (-1: none seen). */
  site: number;
  entry: number;
  frames: Frame[];
  /** The shelf's cables any of its frames crossed, in the order first crossed. */
  cables: string[];
  /**
   * Who did not answer a connection asked of them during the visit, by name: a replica the box
   * asked that never answered, or the way in while no box held it (a SYN sent again).
   */
  unanswered: string[];
  status: number;
}

/** Run to page. */
export type FromRun =
  | { type: 'started'; seed: string; stepMs: number; devices: number }
  | { type: 'step'; step: number; ms: number; lines: Line[]; /** Frames read since the last step, and visits whose frames are complete. */ frames: { tail: Frame[]; trips: Trip[] }; /** When it was posted: epoch ms. */ sent: number }
  | { type: 'applied'; applied: Applied }
  | { type: 'memory'; step: number; memory: Memory }
  | { type: 'digest'; step: number; digest: string; entries: number }
  | { type: 'pace'; speed: number; paused: boolean }
  /** A step has taken longer than two seconds of wall time: where the simulator is, and the costs so far. */
  | { type: 'slow'; step: number; virtualMs: number; wallMs: number; memory: Memory };

/** Page to run. */
export type ToRun =
  | { type: 'act'; action: Action }
  | { type: 'pause'; paused: boolean }
  | { type: 'speed'; speed: number }
  | { type: 'digest' }
  /** Whether the packet tail is on the person's screen: the run reads the captures while it is (frames.ts). */
  | { type: 'tail'; want: boolean }
  /** Read the captures at the end of the next step (a visit is being followed). */
  | { type: 'frames' }
  | { type: 'stop' };

/** The run's value when it ends (stopped, or a replay at its last step). */
export interface Done {
  step: number;
  digest: string;
  entries: number;
  applied: Applied[];
  memory: Memory;
}

/** The length of one step of virtual time: the run's grain, in ms. Actions apply at its end. */
export const STEP_MS = 50;

/**
 * Reads `<kind> <key>=<value> ...`, a line as the node and the client print them: values have
 * every byte outside printable ASCII, and every backslash, as `\xNN`.
 */
export function readLine(line: string): { kind: string; f: Record<string, string> } {
  const [kind = '', ...words] = line.split(' ');
  const f: Record<string, string> = {};
  for (const w of words) {
    const i = w.indexOf('=');
    if (i > 0) f[w.slice(0, i)] = w.slice(i + 1).replace(/\\x([0-9a-f]{2})/g, (_, h: string) => String.fromCharCode(parseInt(h, 16)));
  }
  return { kind, f };
}
