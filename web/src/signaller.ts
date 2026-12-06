// The signaller in the page (decision 0060): two linked tabs meet through the owner's signaller,
// siggy, and its doorbell, with nothing passed between them but an invitation. Loaded only by a
// linked tab that asks for it (`?tabs=host&meet=signaller`, or an invitation): its module, the
// signaller's browser package and the packages that one imports are fetched then and never
// otherwise (the build maps them; `scripts/build.mjs`).
//
// - **Who negotiates: the signaller's SDK.** Its driver makes the `RTCPeerConnection` (with its own
//   `siggy-signaling` channel, negotiated, id 0), exchanges the offer, the answer and trickled
//   candidates sealed end to end through the relay, hands signalling over to its channel and
//   leaves the relay. The page adds its two channels to that connection as it is made
//   (`adopt`, the same as for its own exchange: `owner` id 1, `frames` id 2), so there is one
//   connection, and the short authentication string the SDK derives after handover is the
//   link's.
// - **The room** is a `pk` room made in the host tab when it starts, offline, valid for a day,
//   naming the one relay the page was built with. The host tab keeps the initiator's bundle in
//   memory and shows the responder's as an invitation: this page's address with
//   `?tabs=join&meet=signaller` and the bundle in the fragment, which never reaches a server.
//   The joining tab reads it, takes it out of the address bar, and keeps it in memory only.
// - **Waiting and ringing.** Both tabs follow the presence schedule with the relay's doorbell
//   beside it, each knowing the other rings: a tab that starts rings and makes an attempt at
//   once, a tab that waits holds one Listen and is rung awake, and the schedule bounds the wait if
//   every ring is lost. The SDK's timers and its proof of work run in Web Workers.

import {
  Binding,
  CredentialBundle,
  PowDifficultyError,
  PowProvider,
  SignalingDriver,
  SiggyError,
  createPkRoom,
  rtcPeerConnectionFactory,
  sameDeployment,
  workerTimers,
  type DriverEvent,
  type WorkerTimerPort,
} from '@siggy/client';

/** What the page was built with (decision 0060): the one relay it may use, and its STUN servers. */
export interface SignallerSettings {
  relay: string | null;
  stun: string[];
}

/** The build's settings, from the `<meta>` it wrote into the page. */
export function signallerSettings(): SignallerSettings {
  const meta = (name: string) => document.querySelector<HTMLMetaElement>(`meta[name="${name}"]`)?.content.trim() ?? '';
  return { relay: meta('bramble-relay') || null, stun: meta('bramble-stun').split(',').filter(Boolean) };
}

/** How long an invitation, and the host's own bundle, stay usable: a day (the capabilities' expiry). */
const ROOM_LIFETIME_S = 24 * 3600;

const loopbackHttp = (url: string) => /^http:\/\/(localhost|127\.\d+\.\d+\.\d+|\[::1\])(:\d+)?(\/|$)/.test(url);

/** A new room, made offline: the host's bundle, and the invitation that carries the other's. */
export function makeRoom(settings: SignallerSettings): { bundle: CredentialBundle; invitation: string } {
  if (!settings.relay) throw new Error('no relay');
  const room = createPkRoom({
    expiry: Math.floor(Date.now() / 1000) + ROOM_LIFETIME_S,
    relays: [{ binding: Binding.HttpsWs, baseUrl: settings.relay }],
  });
  const here = new URL(location.href);
  const invitation = `${here.origin}${here.pathname}?tabs=join&meet=signaller#${CredentialBundle.toText(room.responder)}`;
  return { bundle: room.initiator, invitation };
}

/** The joining tab's bundle from its invitation, or why it cannot be used. */
export function bundleFromInvitation(text: string, settings: SignallerSettings): CredentialBundle | string {
  let bundle: CredentialBundle;
  try {
    bundle = CredentialBundle.fromText(text.trim());
  } catch {
    return 'This invitation cannot be read: copy the whole link from the host tab.';
  }
  const relays = bundle.relays.map((r) => r.baseUrl);
  if (!settings.relay || relays.length === 0 || !relays.every((r) => sameDeployment(r, settings.relay!))) {
    return `This invitation names another relay (${relays.join(', ') || 'none'}) than the one this page uses (${settings.relay ?? 'none'}): it was made by another build of the page.`;
  }
  return bundle;
}

/** The meeting through the signaller, as the page's line tells it. */
export interface SignallerState {
  /** The relay this tab uses. */
  relay: string;
  /** The SDK's session phase: `greeting`, `negotiating`, `handover`, `connected`, `closed`. */
  phase: string;
  /** The tab's connection to the relay, and its Listen on the doorbell. */
  relayState: 'idle' | 'connecting' | 'subscribed' | 'closed';
  doorbell: 'off' | 'connecting' | 'listening' | 'closed';
  /** Rings sent; whether the other tab rang this one. */
  rang: number;
  rung: boolean;
  /** What stands in the way, in words, or null: the relay unreachable or refusing, the clock, the invitation used elsewhere, the room expired. */
  problem: string | null;
  /** The short authentication string of the link, once both handovers are done (the same in both tabs). */
  sas: string | null;
  /** Wall ms from the page's start: the driver started, first subscribed on the relay, first contact with the other tab, both handovers done. */
  started: number | null;
  subscribed: number | null;
  contact: number | null;
  connected: number | null;
  /** The last protocol steps, for the curious and the checks (no secret in them). */
  steps: string[];
}

const now = () => Math.round(performance.now());
const KEEP_STEPS = 80;
/**
 * How long a connection to the relay may stay unopened before the page gives up on it and starts
 * again: well past an answer on any network and a proof of work at the most this page will solve
 * (the SDK's 24 bits, seconds in a Worker), and before a person gives up on the tab.
 */
const HANG_MS = 20_000;
/**
 * How long an answer of the relay (a refusal, unavailable, the clock) stands against a failure to
 * reach it: one attempt's failures (its refused request, and the WebSocket that then fails to
 * open) arrive well within this of each other, in either order. Past it, an attempt that got no
 * answer at all says the relay cannot be reached.
 */
const ANSWER_STANDS_MS = 10_000;

/**
 * One tab's side of the room: a driver at a time (a new one after each link, as the SDK asks),
 * every peer connection it makes handed to `adopt` before it negotiates.
 */
export class SignallerMeeting {
  readonly state: SignallerState;
  private driver: SignalingDriver | null = null;
  private timers: WorkerTimerPort | null = null;
  private problemSince = 0;
  /** When the relay last answered with what stands in the way ([`answer`]); never: -Infinity. */
  private answeredAt = -Infinity;

  constructor(
    /**
     * This tab's credentials for the room: an invitation's, fixed; or, for a room derived from a
     * passkey (decision 0061), minted afresh for each driver, so that no capability expires under
     * a tab that keeps waiting.
     */
    private readonly bundle: CredentialBundle | (() => CredentialBundle),
    private readonly settings: SignallerSettings,
    /** Adds the page's channels to a connection the SDK makes. */
    private readonly adopt: (pc: RTCPeerConnection) => void,
    private readonly changed: () => void,
    /**
     * Rings per attempt (the doorbell's `ringsPerAttempt`, at most 2, the default): fewer where
     * a tab rings often in one room (decision 0061), since the relay counts rings per room and
     * role (six a minute by default) and refuses the rest.
     */
    private readonly rings = 2,
  ) {
    this.state = { relay: settings.relay ?? '', phase: 'greeting', relayState: 'idle', doorbell: 'off', rang: 0, rung: false, problem: null, sas: null, started: null, subscribed: null, contact: null, connected: null, steps: [] };
  }

  /** Since when the driver has been connecting to the relay without an answer (wall ms), or null. */
  private connectingSince: number | null = null;
  private guard: ReturnType<typeof setInterval> | null = null;
  private gen = 0;

  /**
   * Starts meeting, or starts again after a link ended (the SDK's session is over once it handed
   * over). `keep` keeps what the line says stands in the way (a restart by the guard).
   */
  start(keep = false): void {
    this.stop();
    const s = this.state;
    Object.assign(s, { phase: 'greeting', relayState: 'idle', doorbell: 'off', rang: 0, rung: false, problem: keep ? s.problem : null, sas: null, started: now(), subscribed: null, contact: null, connected: null });
    this.connectingSince = null;
    // The page's guard, until the SDK has its own (decision 0060): its Connect waits for the
    // WebSocket to open or close, and one that does neither (a relay that accepts and never
    // answers; a socket the browser blocks without closing it) would hold the tab in
    // "connecting" for good. Past HANG_MS the line says so and the driver starts again.
    this.guard = setInterval(() => {
      if (this.connectingSince === null || this.state.phase !== 'greeting' || now() - this.connectingSince < HANG_MS) return;
      this.step('guard: the relay did not answer; starting again');
      this.unreached(`The relay at ${this.settings.relay} does not answer: its connection has not opened in ${HANG_MS / 1000} seconds; trying again.`);
      this.start(true);
    }, 1_000);
    // Events of a driver stopped since (the guard's restart) are not this one's.
    const gen = ++this.gen;
    this.timers = workerTimers();
    this.driver = SignalingDriver.fromBundle(typeof this.bundle === 'function' ? this.bundle() : this.bundle, {
      peerConnections: rtcPeerConnectionFactory({
        configuration: { iceServers: this.settings.stun.length ? [{ urls: this.settings.stun }] : [] },
        onCreate: (pc) => gen === this.gen && this.adopt(pc),
      }),
      presence: { mode: 'schedule' },
      // Both tabs run this page, so each knows the other rings (specs/doorbell.md §8).
      doorbell: { config: { peerRings: true, ringsPerAttempt: this.rings } },
      admission: new PowProvider({ mode: 'worker' }),
      timers: this.timers,
      relaySelection: { bindings: [Binding.HttpsWs], webSocket: { allowPlain: loopbackHttp(this.settings.relay ?? '') } },
      onEvent: (e) => gen === this.gen && this.heard(e),
    });
    this.driver.start();
    this.changed();
  }

  /** Stops the driver and its workers; the peer connection, if any, stays (the link closes it). */
  stop(): void {
    if (this.guard) clearInterval(this.guard);
    this.guard = null;
    this.driver?.stop();
    this.driver = null;
    this.timers?.dispose();
    this.timers = null;
  }

  private step(text: string): void {
    this.state.steps.push(`${now()} ${text}`);
    if (this.state.steps.length > KEEP_STEPS) this.state.steps.splice(0, this.state.steps.length - KEEP_STEPS);
  }

  private problem(text: string | null): void {
    // A refusal said once is not taken back by the next attempt's "connecting".
    if (text === null && now() - this.problemSince < 1_000) return;
    if (text !== null) this.problemSince = now();
    else this.answeredAt = -Infinity;
    this.state.problem = text;
  }

  /** What the relay answered stands in the way: it outranks a failure to reach it ([`unreached`]). */
  private answer(text: string): void {
    this.answeredAt = now();
    this.problem(text);
  }

  /**
   * The relay was not reached (no answer, a WebSocket that did not open, the guard): said only when
   * the relay has not answered within `ANSWER_STANDS_MS`, so that the less exact of one attempt's
   * two failures never overwrites the answer, whichever arrives last.
   */
  private unreached(text: string): void {
    if (now() - this.answeredAt < ANSWER_STANDS_MS) {
      this.step('not reached, after an answer of the relay: the answer stands');
      return;
    }
    this.problem(text);
  }

  private heard(e: DriverEvent): void {
    const s = this.state;
    switch (e.type) {
      case 'relay':
        s.relayState = e.state;
        if (e.state === 'connecting') this.connectingSince ??= now();
        else this.connectingSince = null;
        if (e.state === 'subscribed') {
          s.subscribed ??= now();
          this.problem(null);
        }
        if (e.state === 'closed' && e.close && !e.close.local && e.close.error) this.answer(refusal(e.close.error));
        break;
      case 'protocol': {
        const p = e.event;
        if (p.kind === 'listenConnecting') s.doorbell = 'connecting';
        else if (p.kind === 'listenSubscribed') s.doorbell = 'listening';
        else if (p.kind === 'listenClosed') s.doorbell = 'closed';
        else if (p.kind === 'ringSent') s.rang += 1;
        else if (p.kind === 'attempt' && p.reason === 'ring') s.rung = true;
        else if (p.kind === 'doorbellInfo' && p.state === 'notOffered') this.step('the relay offers no doorbell: waiting on the schedule alone');
        else if (p.kind === 'fallbackSchedule' && p.level !== undefined) this.step(`no doorbell for five minutes: on the schedule at level ${p.level}`);
        this.step(p.kind === 'sent' || p.kind === 'received' ? `${p.kind} ${p.message}` : p.kind);
        break;
      }
      case 'session':
        if (e.event.type === 'phase') {
          s.phase = e.event.phase;
          this.step(`phase ${e.event.phase}`);
        } else if (e.event.type === 'contact') s.contact ??= now();
        break;
      case 'connected':
        s.connected = now();
        this.problem(null);
        break;
      case 'sas':
        s.sas = e.code;
        break;
      case 'sasFailed':
        s.sas = null;
        this.step(`sas failed: ${e.reason}`);
        break;
      case 'roleContention':
        this.answer(`Another tab seems to hold this invitation too; trying again at ${new Date(e.backOffUntil).toLocaleTimeString()}. An invitation is for one tab.`);
        break;
      case 'clockSkew':
        this.answer(
          e.offset === undefined
            ? 'The relay refuses this device’s requests: its clock seems off. Set the clock right and reload.'
            : `This device’s clock is ${minutes(Math.abs(e.offset))} ${e.offset > 0 ? 'ahead of' : 'behind'} the relay’s, and the relay refuses its requests: set the clock right and reload.`,
        );
        break;
      case 'expired':
        // A bundle minted from a passkey is minted again; an invitation's cannot be.
        if (typeof this.bundle === 'function') {
          this.step('the capability expired: minting a new one');
          const g = this.gen;
          queueMicrotask(() => {
            if (g === this.gen && this.driver) this.start();
          });
          return;
        }
        this.answer('The invitation has expired: make a new one in a new host tab.');
        break;
      case 'error':
        this.step(`error ${e.context}: ${e.error instanceof Error ? `${e.error.name} ${e.error.message}` : String(e.error)}`);
        if (e.error instanceof PowDifficultyError) this.answer('The relay asks more proof of work than this page will do: it is refusing work it cannot pay for; try later.');
        else if (e.error instanceof SiggyError && e.error.name !== 'HandshakeError') this.answer(refusal(e.error.code));
        else if (e.context === 'info' || e.context === 'connect' || e.context === 'listen') this.unreached(`The relay at ${this.settings.relay} cannot be reached; trying again.`);
        break;
      default:
        break;
    }
    this.changed();
  }
}

const minutes = (s: number) => (s >= 90 ? `about ${Math.round(s / 60)} minutes` : `${s} seconds`);

/** The relay's refusal, in words. */
function refusal(code: string): string {
  switch (code) {
    case 'unavailable':
    case 'internal':
      return 'The relay is unavailable (refusing for now, or over what it serves in a day); trying again.';
    case 'rate_limited':
      return 'The relay is limiting this address; trying again.';
    case 'admission_required':
    case 'admission_rejected':
    case 'admission_unavailable':
      return `The relay did not admit this tab (${code.replace(/_/g, ' ')}); trying again.`;
    case 'clock_skew':
      return 'The relay refuses this device’s requests: its clock seems off. Set the clock right and reload.';
    case 'unauthorized':
    case 'forbidden':
      return `The relay refuses this invitation (${code}): make a new one in a new host tab.`;
    default:
      return `The relay refused (${code.replace(/_/g, ' ')}); trying again.`;
  }
}
