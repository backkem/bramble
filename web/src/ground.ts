// A tab's ground (decision 0058): what makes one tab's boxes other boxes than another tab's. A
// page that is not linked to another tab has no ground of its own and is the world of world.ts as
// it always was; a linked tab draws one when it starts, or is given its seed, from which the rest
// follows, so a run is still decided by its seed and its inputs.
//
// What is drawn, and why each:
//
// - the simulator's seed: the boxes' keys come from it, so two tabs at two seeds are two sets of
//   node ids;
// - each place's home router's outside address and MAC: the two tabs' Internets are joined into
//   one segment (the edge), on which every home router must have an address and a MAC no other
//   has. Drawn in 198.18.0.0/15 (RFC 2544's range, 131,070 hosts) rather than 203.0.113.0/24's 254;
// - each box's system address (decision 0019), in the system prefix: links between nodes go there,
//   and a mesh's boxes must not share one. 48 drawn bits in the /48, the box’s number after them, as
//   the glossary says a real host's is drawn once at install;
// - each place's site label: replicas, copies and fronts are spread and held per label (decisions
//   0026 and 0030), so two tabs' homes must not be one site.
//
// Everything else stays as world.ts has it: every LAN's addresses (each place's LAN is behind its
// own home router, as at the two places of one tab, which already share 10.0.0.0/24 and
// fd00:1a::/64), the boxes' and visitors' MACs (never on one segment with another tab's), the
// devices' names (each tab is its own simulator), the latencies and the app.

/** A tab's own values, by place (`s`) and by box (`i`). */
export interface Ground {
  /** The simulator's seed, as text (a u64). */
  seed: string;
  /** Each place's home router's outside address, and the Internet's prefix length. */
  outer: string[];
  prefix: number;
  /** Each place's home router's MAC (its ports' base). */
  gwMac: string[];
  /** Each box's system address. */
  system: string[];
  /** Each place's site label. */
  labels: string[];
}

const M = (1n << 64n) - 1n;
/** splitmix64 from `seed`: the n-th word. A ground is a function of its seed alone. */
function words(seed: bigint, n: number): bigint[] {
  let x = seed & M;
  const out: bigint[] = [];
  for (let k = 0; k < n; k++) {
    x = (x + 0x9e3779b97f4a7c15n) & M;
    let z = x;
    z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & M;
    z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & M;
    out.push(z ^ (z >> 31n));
  }
  return out;
}
const hex2 = (n: number) => n.toString(16).padStart(2, '0');
/** 4 hex digits that never start with 0, so the address's text is the same however it is written. */
const group = (w: bigint, k: number) => (0x1000 + Number((w >> BigInt(16 * k)) & 0xffffn) % 0xf000).toString(16);

/** The Internet's range for linked tabs: 198.18.0.0/15. */
const INTERNET = 0xc6120000;
export const INTERNET_PREFIX = 15;

/**
 * The ground of a tab at `seed`, for a world of `sites` places (their labels `labels`) and
 * `boxes` boxes. Two tabs at two seeds collide on an outside address with a chance of about 1 in
 * 16,000, on the system addresses with about 1 in 10^14, on a label with about 1 in 16,000 (four hex
 * digits). Nothing checks across tabs yet: a collision is a run that does not join (the node says
 * `system-conflict` for a system address).
 */
export function drawGround(seed: string, sites: number, boxes: number, labels: string[]): Ground {
  const [a, b, c, d] = words(BigInt(seed), 4) as [bigint, bigint, bigint, bigint];
  // Each place's outside address: a pair of hosts from an odd base, so a tab's places are neighbours.
  const base = 1 + Number(a % 65_533n) * 2;
  const outer = Array.from({ length: sites }, (_, s) => {
    const ip = INTERNET + base + s;
    return [ip >>> 24, (ip >>> 16) & 255, (ip >>> 8) & 255, ip & 255].join('.');
  });
  const mac = [0, 1, 2].map((k) => hex2(Number((b >> BigInt(8 * k)) & 0xffn)));
  const gwMac = Array.from({ length: sites }, (_, s) => `02:${mac.join(':')}:04:${hex2(s + 1)}`);
  const net = `fd62:7261:6d00:${group(c, 0)}:${group(c, 1)}:${group(c, 2)}`;
  // No group is 0, so the text is the one every writer of an IPv6 address gives (RFC 5952).
  const system = Array.from({ length: boxes }, (_, i) => `${net}:1:${(i + 1).toString(16)}`);
  const tag = group(d, 0);
  return { seed, outer, prefix: INTERNET_PREFIX, gwMac, system, labels: labels.map((l) => `${l}-${tag}`) };
}

/** A seed drawn from the browser's random bytes: 64 bits, as decimal text. */
export function drawSeed(): string {
  const [hi, lo] = crypto.getRandomValues(new Uint32Array(2)) as unknown as [number, number];
  return ((BigInt(hi) << 32n) | BigInt(lo)).toString();
}
