// What crosses between the page (main.ts) and the run (run.ts, a Worker), and how a line of the
// run is read. The run sends what its devices printed and what the simulator journalled; the
// page sends what the person did. Neither side decides what a box does.

import type { ComponentSource, Keep } from './network.js';
import type { EdgeDone, Injected } from './edge.js';
import type { TabsInit } from './tabs.js';
import type { Translated } from './supply.js';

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
  | { kind: 'move'; site: number }
  /**
   * A line typed to box `box`'s node, on its stdin, from the machine room's console: one the
   * page lets a visitor type (`typable`). A box started again and not yet `booted` gets it once
   * it is (run.ts, `booting`).
   */
  | { kind: 'type'; box: number; line: string }
  /**
   * The laptops made, one at each place (`t<s>`, decision 0039): the first time the Terminal tab
   * is opened, once its component is loaded. Their component reaches the run first (`component`).
   */
  | { kind: 'terminal' }
  /**
   * A line typed on the laptop at site `site`, to its shell. The page refuses nothing (the
   * owner's decision 19): a laptop on the LAN may do whatever any host there may. Since decision
   * 0052 that is to read the boxes' stores, not to write to them or change what runs: the
   * playground's mesh is rooted in the tab's owner key (decision 0064), which no device on the LAN
   * holds, so nothing there may write. A line holding an owner secret is not taken (`termLine`).
   */
  | { kind: 'term'; site: number; line: string }
  /** Ctrl-C on the laptop at site `site`: the shell's foreground program is interrupted. */
  | { kind: 'interrupt'; site: number }
  /**
   * A linked tab's host (decision 0058): the joining tab asked over the link for invites for
   * `boxes` boxes. Box 0 is asked for that many once it is a member, and its contact and the
   * invites go back over the link (`mesh`, run to page).
   */
  | { kind: 'invites'; boxes: number }
  /**
   * A linked tab that joins (decision 0058): the host's contact and an invite for each of its
   * boxes of the start, in order, as the link carried them. The boxes are made with that contact
   * and each joins with its invite.
   */
  | { kind: 'mesh'; contact: string; invites: string[] }
  /**
   * Box `box` entered by the tab's owner key (decision 0064): `enter <text>` typed to it, `text`
   * the admission the page made for its node id (`BRAMBLE-ADMISSION:…`), which names the box and
   * is no secret. The owner secret itself never reaches the run.
   */
  | { kind: 'enter'; box: number; text: string }
  /**
   * The tab is leaving (decision 0063's word of leaving, the page's seam): `leave` typed to every
   * box of the tab that is on, each to its own node, so that the other places cover for them at
   * once rather than 15 s later.
   */
  | { kind: 'leave' }
  /**
   * The owner puts objects through the node of a box of the tab, typed as the page types the owner's
   * other commands: an app's image as one object `_images/<hex>` (decisions 0070 and 0072), a site's
   * files. One of at most `OWNER_PUT_MAX` bytes is one `object-put`; a larger one, which must
   * name its SHA-256 (`sha256`, 64 lower-case hex), is `object-put-start` and its bytes in
   * `object-put-more` lines of `OWNER_PUT_MAX`. Keys printable ASCII.
   */
  | { kind: 'put'; objects: { key: string; bytes: Uint8Array; type?: string; sha256?: string }[] }
  /** The owner applies a Deployment (its JSON text) through the node of a box of the tab, as the page applies the noticeboard. */
  | { kind: 'apply'; text: string }
  /** The owner takes an app away (its Deployment), or an image (`sha256:<hex>`) out of the store (decision 0108). What the app keeps stays. */
  | { kind: 'remove'; app?: string; image?: string }
  /**
   * The visitor where the person stands asks app `app` for `path` at the way in of a box of its
   * place, by name (the layer 7 router's `Host`); its answer is the visitor's `response id=<id>`
   * line. The id starts with `i`, apart from the page's own visits. The answer's body is its first
   * 4 KiB, or as much as the visitor reports, 64 KiB, if `whole`; with `form`, the text of a form is
   * sent there and the status alone comes back.
   */
  | { kind: 'visit'; id: string; app: string; path: string; whole?: boolean; form?: string };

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
  /** What the simulator keeps of the run's records (frames.ts, decisions 0037 and 0041); none: the page's own, `RECORDS`. */
  records?: { keep: Keep; frameLog: Keep; journal: Keep; opStates: Keep; output: Keep; laptop: Keep };
  /** A linked tab (decision 0058): its role and its ground. None: the page's own world, alone. */
  tabs?: TabsInit;
  /** The page's wall clock when it started the run (ms since the epoch): the clock a run that meets signs by, so that the tab has one clock (decision 0067, section 11.13). */
  wall?: number;
  /** A replay of a linked tab: the frames its live run put in at its edge (`Done.edge.injected`). */
  injected?: Injected[];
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

/**
 * A line a box printed, or a line typed to its node, as it was: what the machine room's console
 * shows. `out`: its stdout; `err`: its stderr; `in`: typed to its stdin, by the page playing the
 * owner (`page`) or by the person (`you`), `held` while the box has not said `booted` since it
 * started again (run.ts, `booting`).
 */
export interface Said {
  at: number;
  box: number;
  rec: 'out' | 'err' | 'in';
  text: string;
  by?: 'page' | 'you';
  held?: boolean;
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
  /** Journal entries the simulator's ring dropped before the run read them (0: the run read every one). */
  journalLost: number;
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
  /** `HTTP`, `TCP`, `link` (TCP to a node's link port), `tunnel` (Geneve), `STUN` (on the tunnel port), `ARP`, `ND`, `ICMP`, `UDP`, `IPv4`, `IPv6`, `frame`. */
  proto: string;
  /** What was decoded of it, and nothing more. */
  info: string;
  /** Sent but not received at the other end of the cable (outbound only in the capture). */
  lost: boolean;
  /** The visit it belongs to (`v<n>`), when it is one of a visit's frames. */
  visit?: string;
  /** Its link's index, and its number in the link's capture (counting the packets the ring dropped before the first it keeps): where its bytes are asked for. */
  li: number;
  n: number;
}

/** One frame's bytes as its link's capture keeps them (the first SNAP_LEN of each), read on demand. */
export interface FrameBytes {
  link: string;
  n: number;
  /** Virtual time, ns, as text; the interface (`<device>.<port>`) that recorded it, and which way. */
  at: string;
  iface: string;
  dir: 'in' | 'out' | null;
  /** Its length on the wire, and the bytes kept. */
  orig: number;
  bytes: Uint8Array;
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
  | {
      type: 'step';
      step: number;
      ms: number;
      lines: Line[];
      /** The boxes' lines as they printed them, and the lines typed to them, in this step. */
      said: Said[];
      /** Frames read since the last step, and visits whose frames are complete; for the machine room's Packets, the newest frames (of the box they are filtered to). */
      frames: { tail: Frame[]; trips: Trip[]; packets: Frame[] };
      /** When it was posted: epoch ms. */
      sent: number;
    }
  /** Every link of the network, by index, when that changed (the boxes' fabric wires links while the run goes on). */
  | { type: 'links'; links: string[] }
  /** What the page asked: a frame's bytes (null: the ring no longer keeps it), or a link's whole capture. */
  | { type: 'frame'; id: number; frame: FrameBytes | null }
  | { type: 'pcap'; id: number; link: string; bytes: Uint8Array }
  | { type: 'applied'; applied: Applied }
  | { type: 'memory'; step: number; memory: Memory }
  | { type: 'digest'; step: number; digest: string; entries: number }
  | { type: 'pace'; speed: number; paused: boolean }
  /** A step has taken longer than two seconds of wall time: where the simulator is, and the costs so far. */
  | { type: 'slow'; step: number; virtualMs: number; wallMs: number; memory: Memory }
  /**
   * The laptop's screen at site `site`: the bytes its console wrote from offset `from` on, while the
   * Terminal tab is on screen (`screen`); `total` is its whole output so far.
   */
  | { type: 'screen'; site: number; from: number; bytes: Uint8Array; total: number }
  /**
   * What the run did about a laptop, at virtual time `at` (ms): the guard interrupted a program that
   * ran too long or printed too much (`stopped`), or the laptop crashed (`crashed`, with why).
   */
  | { type: 'laptop'; site: number; at: number; what: 'stopped' | 'crashed' | 'restarted'; why: string }
  /** A start of a box (`box`) or a laptop (`site`) that the simulator refused, in its words: it is off. */
  | { type: 'start-failed'; box: number | null; site: number | null; at: number; why: string }
  /** A linked tab (decision 0058): the frames its network sent towards the other tab in the step so far, for the link. */
  | { type: 'edge'; frames: Uint8Array[] }
  /** A linked tab's host: its box 0's contact and the invites the joining tab asked for, for the link. */
  | { type: 'mesh'; contact: string; invites: string[] }
  /** Box `box` booted as `node` and is to be entered by the tab's owner key (decision 0064): the page answers with `enter`. */
  | { type: 'node'; box: number; node: string }
  /** The join room's lines on the meeting device's disk (`join-said`), when they changed (decision 0090). */
  | { type: 'join-said'; text: string }
  /** The meeting device asks for peer connection `id` (decision 0067, `meet.ts`): the page carries it out with its own `RTCPeerConnection` (`peers.ts`). */
  | { type: 'peer'; id: number; op: PeerOp }
  /** An image the boxes' nodes supplied, translated (or not) for the run (decision 0071, supply.ts). */
  | { type: 'translated'; translated: Translated };

/**
 * What the meeting device asks of one peer connection (`bramble:meeting/peers`, decision 0067,
 * section 11.8): make it, describe it (an offer or an answer), set the other end's description,
 * add a candidate of the other end's (the empty text ends them), send on a channel, close it.
 */
export type PeerOp =
  | { kind: 'make' }
  | { kind: 'describe'; offer: boolean }
  | { kind: 'remote'; offer: boolean; sdp: string }
  | { kind: 'candidate'; candidate: string }
  | { kind: 'send'; channel: number; text: boolean; data: Uint8Array }
  | { kind: 'close' };

/** An event of a peer connection, as `bramble:meeting/peers` gives it (jco's form of a variant). */
export type PeerEvent =
  | { tag: 'description'; val: [boolean, string] }
  | { tag: 'candidate'; val: string }
  | { tag: 'channel-open'; val: number }
  | { tag: 'message'; val: [number, boolean, Uint8Array] };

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
  /** Whether the machine room's Packets are on screen (the run reads the captures while they are, as for the tail), and the box they are filtered to (null: every cable). */
  | { type: 'packets'; want: boolean; box: number | null }
  /** A frame's bytes (its link's index and packet number), or a link's whole capture: answered between steps. */
  | { type: 'frame'; id: number; li: number; n: number }
  | { type: 'pcap'; id: number; li: number }
  /** A component loaded after the run began (the terminal's, fetched when its tab is first opened), by its key. */
  | { type: 'component'; key: string; source: ComponentSource }
  /** Whether the Terminal tab is on screen, the place whose laptop it shows, and the offset of its screen the page has read to. */
  | { type: 'screen'; want: boolean; site: number; from: number }
  /** A linked tab: frames the other tab sent, put in at the end of the step they reach the run in. */
  | { type: 'edge'; frames: Uint8Array[] }
  /** What peer connection `id` did, for the meeting device; null: it failed or closed. */
  | { type: 'peer'; id: number; event: PeerEvent | null }
  /** What this tab's boxes hold, for the meeting device's disk (`mark.ts`'s `heldText`): it tells the linked places. */
    /** The join room (decision 0090): keys for the meeting device's disk (`join`, `join-answer`), put between steps. */
  | { type: 'join'; put: Record<string, string> }
| { type: 'held'; text: string }
  | { type: 'stop' };

/** The run's value when it ends (stopped, or a replay at its last step). */
export interface Done {
  step: number;
  digest: string;
  entries: number;
  applied: Applied[];
  memory: Memory;
  /**
   * Each place's laptop's console output (null: none was made) (decisions 0039 and 0041): the
   * newest bytes the simulator keeps, as text; how many it wrote in all; and a SHA-256 chained over
   * all of it, read step by step, so a replay can be compared with everything it printed.
   */
  laptops: ({ kept: string; total: number; digest: string } | null)[];
  /** A linked tab: what crossed its edge, and the frames it put in while it kept them all (decision 0058). */
  edge?: EdgeDone | null;
}

/**
 * What a visitor may type to a node from the machine room (decision 0038). It is the node's own
 * command line, not a shell: the node answers every line itself. The commands that only read are
 * passed on, and so is a word the node does not know (it answers with its own list of commands).
 * The commands that change the mesh, the shared map, the store or the apps are the owner's, and
 * the page plays the owner: they are refused before they reach the run, so the run stays the one
 * the page tells.
 */
export const READ_COMMANDS = ['map', 'get', 'objects', 'object-list', 'object-get', 'appnet', 'front', 'app-status', 'stats', 'memory'] as const;
export const OWNER_COMMANDS = ['invite', 'join', 'enter', 'remove', 'records', 'put', 'delete', 'fill', 'object-put', 'object-put-start', 'object-put-more', 'object-make', 'object-delete', 'endpoint-put', 'endpoint-delete', 'front-set', 'front-delete', 'app-apply', 'app-delete'] as const;
/** The longest line the console takes. */
export const TYPED_MAX = 200;
/**
 * The largest object the owner puts through box 0's node in one line (`put`), and the bytes of
 * each `object-put-more` of a larger one: a line to the node is at most 64 KiB, and a byte takes
 * up to three characters in the node's text (`%XX`).
 */
export const OWNER_PUT_MAX = 16 * 1024;
/** An app's name: a DNS label. */
export const APP_NAME = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/;
/** The longest text of a form, in characters: with the request around it it stays within a line of the visitor's. */
export const FORM_MAX = 4_000;

/** The mesh's apps as a box's `overview` line lists them (`<name>/<label>/<replicas>/<ready on>/<placed on>`): each with whether a replica of it answers. */
export function appsOf(f: Record<string, string>): { name: string; ready: boolean }[] {
  if (!f.apps || f.apps === 'none') return [];
  return f.apps.split(',').map((a) => a.split('/')).map(([name = '', , , ready = '']) => ({ name, ready: ready !== '' }));
}

/** A typed line as the run takes it (one line of printable ASCII, trimmed), or why it is not taken. */
export function typable(line: string): { line: string } | { refused: string } {
  const t = line.trim();
  if (!t) return { refused: 'nothing typed' };
  // An owner secret is never typed to a box, and never kept in the run's actions (decision 0064).
  if (t.includes('BRAMBLE-OWNER-SECRET')) return { refused: 'an owner secret is never typed to a box; this page brings its boxes in itself' };
  if (t.length > TYPED_MAX || !/^[\x20-\x7e]+$/.test(t)) return { refused: `one line of printable ASCII, at most ${TYPED_MAX} characters` };
  const word = t.split(' ')[0]!;
  if ((OWNER_COMMANDS as readonly string[]).includes(word)) return { refused: `${word} changes the mesh: it is the owner’s, and the page plays the owner here` };
  return { line: t };
}

/** The longest line the terminal takes. */
export const TERM_MAX = 1000;
/**
 * A line for the laptop's shell (one line of printable ASCII, at most `TERM_MAX` characters), or
 * null. Nothing else is refused: the laptop is a host on the LAN (the owner's decision 19).
 */
export function termLine(line: string): string | null {
  const t = line.replace(/\s+$/, '');
  // But an owner secret, which would be kept in the run's actions (decision 0064).
  if (t.includes('BRAMBLE-OWNER-SECRET')) return null;
  return t.length <= TERM_MAX && /^[\x20-\x7e]*$/.test(t) ? t : null;
}

/** The length of one step of virtual time: the run's grain, in ms. Actions apply at its end. */
export const STEP_MS = 50;

const utf8 = new TextDecoder();

/**
 * Reads `<kind> <key>=<value> ...`, a line as the node and the client print them: values are UTF-8 with
 * every byte outside printable ASCII, and every backslash, as `\xNN`. Bytes that are no UTF-8 become U+FFFD.
 */
export function readLine(line: string): { kind: string; f: Record<string, string> } {
  const [kind = '', ...words] = line.split(' ');
  const f: Record<string, string> = {};
  for (const w of words) {
    const i = w.indexOf('=');
    // A character's bytes stand side by side, so each run of them is text by itself.
    if (i > 0) f[w.slice(0, i)] = w.slice(i + 1).replace(/(?:\\x[0-9a-f]{2})+/g, (run) => utf8.decode(Uint8Array.from(run.slice(2).split('\\x'), (h) => parseInt(h, 16))));
  }
  return { kind, f };
}
