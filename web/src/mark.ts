// The replication mark (decision 0062) and the close rules (decision 0064): its words, for both
// ways a tab meets, and the facts it is weighed from when the tab meets through its own node
// (decision 0067, `BRAMBLE_MEETING=device`).
//
// On that way, what each linked place holds comes from the meeting device's `meeting-held` lines,
// which link is open from its door's words (`door <phase> keeper=<name> links=<name>:<via>,...`),
// and what this tab's boxes hold from their own lines. The page tells the meeting what its boxes
// hold by the `held` key of the meeting's disk (`heldText`, written by the run). A stopgap
// (decision 0067, section 11.11): a place that says nothing (a box, today) counts as holding
// nothing, so the mark undercounts and never says replicated wrongly.

import { encodeLine } from './lines.js';
import type { Line } from './protocol.js';

/** What the mark weighs: every object this tab holds has a copy in another open place, or some are only here, and why. */
export interface Replication {
  state: 'replicated' | 'starved';
  mine: number;
  only: number;
  why: 'alone' | 'closed' | 'moving' | null;
}

/** The replication indicator's words (decision 0062): its mark, and what it means in full. */
export function replicationWords(d: { replication: Replication | null }): { mark: string; detail: string } | null {
  const r = d.replication;
  if (!r) return null;
  const objects = (n: number) => `${n} ${n === 1 ? 'object' : 'objects'}`;
  if (r.state === 'replicated') return { mark: 'replicated', detail: `Every object this tab holds (${objects(r.mine)}) has a copy in another open tab: closing it takes nothing with it.` };
  const why =
    r.why === 'alone'
      ? 'no other tab of this key is open; once one is, copies usually follow within seconds of its link'
      : r.why === 'closed'
        ? 'a tab that held copies closed; its share moves to another tab within seconds if it said it was leaving, or about 15 s after it went silent'
        : 'the copies are on their way, usually within seconds';
  return { mark: `replication starved: ${objects(r.only)} only in this tab`, detail: `${starvedWords(r.only)} (${r.mine} held in all): ${why}.` };
}

/** What closing a starved tab loses, in the page's words (decision 0064). */
export function starvedWords(only: number): string {
  return `${only} ${only === 1 ? 'object is' : 'objects are'} only in this tab; closing now loses ${only === 1 ? 'it' : 'them'}`;
}

/** The most hashes a `held` value carries (`bramble_door::MAX_HELD`). */
const MAX_HELD = 1_000;
/** How long after a place that held copies closed its share is said to be moving (as `door.ts`). */
const CLOSED_SHARE_MS = 20_000;

/** The `held` value of the meeting's disk for these hashes (`bramble_meeting::encode_held`). */
export function heldText(held: string[]): string | null {
  const line = encodeLine({ held: held.slice(0, MAX_HELD) });
  return line === null ? null : `bramble-held/1\n${line}`;
}

/** The door's state as the meeting device says it, and the mark weighed from it. */
export interface MeetingDoor {
  phase: 'calling' | 'keeping' | 'checking' | 'in' | null;
  keeper: string | null;
  /** The open links, by the other place's name at the door (`?` while unnamed). */
  links: { name: string; other: string; via: string; state: 'open' }[];
  /** This tab's name at the door (`at the door as <name>`), once it is there. */
  tab: string | null;
  mesh: 'founder' | 'joined' | null;
  replication: Replication | null;
  /** What stands in the way, in the meeting's words (a clock the relay refuses), or null. */
  problem: string | null;
}

/** Reads the meeting device's lines (`m0`) and weighs the mark, as `door.ts` does for the page's own door. */
export class MeetingMark {
  /** What each open link's place last said it holds, by link (`meeting-held`'s `link`). */
  private heard = new Map<string, Set<string>>();
  /** The open links as the door says them: (name, via), unnamed ones each their own. */
  private open: [string, string][] = [];
  private phase: MeetingDoor['phase'] = null;
  private keeper: string | null = null;
  private closedAt: number | null = null;
  private problem: string | null = null;
  private name: string | null = null;

  /** Whether the meeting device is at the door: it holds the key's root, so it can keep a join room. */
  atDoor(): boolean {
    return this.name !== null;
  }

  /** Takes lines of the run, as they come. */
  read(lines: readonly Line[]): void {
    for (const l of lines) {
      if (l.device !== 'm0') continue;
      if (l.kind === 'meeting-held' && l.f.link) {
        // By link, never by name: two places the door has not named yet are two links.
        if (l.f.open === 'no') {
          if ((this.heard.get(l.f.link)?.size ?? 0) > 0) this.closedAt = performance.now();
          this.heard.delete(l.f.link);
        } else this.heard.set(l.f.link, new Set((l.f.hashes ?? '').split(',').filter(Boolean)));
      } else if (l.kind === 'meeting-say' && /^at the door as \S+$/.test(l.f.words ?? '')) {
        this.name = (l.f.words ?? '').slice('at the door as '.length);
      } else if (l.kind === 'meeting-say' && /clock is .* the relay's.*: set the clock right$/.test(l.f.words ?? '')) {
        // The meeting's own words, without its meeting's number: what the box says too.
        const w = (l.f.words ?? '').replace(/^meeting \d+: /, '');
        this.problem = w.charAt(0).toUpperCase() + w.slice(1) + '.';
      } else if (l.kind === 'meeting-say') {
        const m = /^door (\w+) keeper=(\S+) links=(\S+)$/.exec(l.f.words ?? '');
        if (!m) continue;
        this.phase = (['calling', 'keeping', 'checking', 'in'] as const).find((p) => p === m[1]) ?? null;
        this.keeper = m[2] === 'none' ? null : m[2]!;
        this.open = m[3] === 'none' ? [] : m[3]!.split(',').map((x) => x.split(':') as [string, string]);
        // Linked: whatever stood in the way did not stop it.
        if (this.open.length > 0) this.problem = null;
      }
    }
  }

  /** The door and the mark, with what this tab's boxes hold now (`mine`, ascending). */
  state(mine: string[]): MeetingDoor {
    const links = [...this.open].map(([name, via]) => ({ name, other: name, via, state: 'open' as const }));
    const kept = this.phase === 'keeping' || this.phase === 'checking';
    const mesh = this.phase === null ? null : this.phase === 'in' ? 'joined' : kept ? 'founder' : null;
    let replication: Replication | null = null;
    if (mine.length > 0) {
      const there = new Set<string>();
      for (const held of this.heard.values()) for (const h of held) there.add(h);
      const only = mine.filter((h) => !there.has(h)).length;
      const closedLately = this.closedAt !== null && performance.now() - this.closedAt < CLOSED_SHARE_MS;
      const why = only === 0 ? null : this.open.length === 0 ? 'alone' : closedLately ? 'closed' : 'moving';
      replication = { state: only === 0 ? 'replicated' : 'starved', mine: mine.length, only, why };
    }
    return { phase: this.phase, keeper: this.keeper, links, mesh, replication, problem: this.problem, tab: this.name };
  }
}
