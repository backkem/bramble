// What a page is built with for the signaller (decision 0060), and the lines of its <head> that
// follow from it: the content security policy, the two settings, the import map. Used by
// scripts/build.mjs, and checked by test/signaller.mjs against every kind of setting.

/**
 * The settings from the environment the page is built in:
 *
 * - `BRAMBLE_RELAY`: the relay's base URL, `https://host[:port][/prefix]` (plain `http:` only on
 *   loopback, for the checks). None by default: a page built without it has no signaller.
 * - `BRAMBLE_STUN`: STUN servers for the link's `RTCPeerConnection` (`stun:host[:port]`, comma
 *   separated), for two tabs on two networks. None by default.
 * - `BRAMBLE_MEETING`: `device` makes a tab that expands meet through its own node (decision 0067,
 *   section 13.4: its meeting device and HTTP edge device, the page serving their imports) instead
 *   of the page's own door. Off by default.
 *
 * Answers `{ relay, sources, stun }`, where `sources` are what `connect-src` allows besides the
 * page itself: the relay's origin and its WebSocket origin (`https:` and `wss:`, or on loopback
 * `http:` and `ws:`), since Chromium lets neither stand for the other. Throws on anything else.
 */
export function linkSettings(env) {
  const relay = (env.BRAMBLE_RELAY ?? '').trim().replace(/\/$/, '');
  const sources = [];
  if (relay) {
    let u;
    try {
      u = new URL(relay);
    } catch {
      throw new Error(`BRAMBLE_RELAY is not a URL: ${relay}`);
    }
    const loopback = u.hostname === 'localhost' || u.hostname === '[::1]' || /^127\.\d+\.\d+\.\d+$/.test(u.hostname);
    if (!(u.protocol === 'https:' || (u.protocol === 'http:' && loopback)) || u.username || u.password || u.search || u.hash || /[?#]/.test(relay)) {
      throw new Error(`BRAMBLE_RELAY must be https://host[:port][/prefix] (plain http: only on loopback): ${relay}`);
    }
    sources.push(u.origin, `${u.protocol === 'https:' ? 'wss:' : 'ws:'}//${u.host}`);
  }
  const stun = (env.BRAMBLE_STUN ?? '').split(/[\s,]+/).filter(Boolean);
  for (const s of stun) {
    if (!/^stuns?:[A-Za-z0-9.-]+(:\d{1,5})?$/.test(s) && !/^stuns?:\[[0-9a-fA-F:]+\](:\d{1,5})?$/.test(s)) throw new Error(`BRAMBLE_STUN takes stun:host[:port], comma separated: ${s}`);
  }
  const meeting = (env.BRAMBLE_MEETING ?? '').trim();
  if (meeting && meeting !== 'device') throw new Error(`BRAMBLE_MEETING takes device, or nothing: ${meeting}`);
  return { relay: relay || null, sources, stun, meeting: meeting === 'device' };
}

const attr = (s) => s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');

/** The policy's value: the page itself, and the relay's two origins when there is one. Nothing else is set. */
export const policy = (settings) => ['connect-src', "'self'", ...settings.sources].join(' ');

/** The lines the build puts after the viewport `<meta>`. */
export function pageHead(settings, imports) {
  return [
    `<meta http-equiv="Content-Security-Policy" content="${attr(policy(settings))}">`,
    ...(settings.relay ? [`<meta name="bramble-relay" content="${attr(settings.relay)}">`] : []),
    ...(settings.stun.length ? [`<meta name="bramble-stun" content="${attr(settings.stun.join(','))}">`] : []),
    ...(settings.meeting ? ['<meta name="bramble-meeting" content="device">'] : []),
    `<script type="importmap">${JSON.stringify({ imports })}</script>`,
  ].join('\n');
}
