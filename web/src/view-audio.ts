// What a view plays and hears, on the page's side (`bramble:speaker`, `bramble:microphone`, decision 0112):
// the browser's sound, opened, stood still and closed here, where a view that hangs cannot stop it. The samples
// go between the Worker of the view and the thread for sound (view-worklet.ts) and not through here.
// Fetched when a view first asks.

/** An opened context costs a moment and a running one the battery: it is kept for as long as this. */
const REST = 5000;

const TROUBLES: Record<string, string> = {
  NotAllowedError: 'not-allowed',
  SecurityError: 'not-allowed',
  NotFoundError: 'not-found',
  OverconstrainedError: 'not-found',
  NotReadableError: 'not-readable',
  AbortError: 'not-readable',
  NotSupportedError: 'not-supported',
};
const trouble = (err: unknown, or: string): string => TROUBLES[(err as Error)?.name] ?? (console.warn('sound:', err), or);

const open = async (rate: number): Promise<AudioContext> => {
  const context = new AudioContext({ sampleRate: rate, latencyHint: 'interactive' });
  try {
    await context.audioWorklet.addModule(new URL('view-worklet.js', import.meta.url).href);
  } catch (err) {
    void context.close();
    throw err;
  }
  return context;
};

export interface Sounds {
  /** The one of this number is open: its port to the thread for sound, or none where it was closed meanwhile. */
  opened(id: number, port?: MessagePort): void;
  /** It could not be opened, in the contract's word for why. */
  refused(id: number, trouble: string): void;
  /** The microphone is closed, by us or by the system. */
  closed(id: number): void;
  /** Whether a microphone is open: to be seen for as long as it is. */
  hears(on: boolean): void;
}

export class Audio {
  private speaker: { rate: number; context: Promise<AudioContext> } | undefined;
  private mouth: { id: number; node?: AudioWorkletNode } | undefined;
  private rest: ReturnType<typeof setTimeout> | undefined;
  private ear: { id: number; close(): void } | undefined;
  private readonly watched = new AbortController();

  constructor(
    private readonly sounds: Sounds,
    private shown: boolean,
  ) {
    // Before the first touch a browser lets nothing sound, and after a call it wants another.
    for (const act of ['pointerdown', 'pointerup', 'keydown']) document.addEventListener(act, () => void this.run(), { signal: this.watched.signal, capture: true });
  }

  async play(id: number, rate: number, channels: number): Promise<void> {
    this.silence();
    const mine = (this.mouth = { id } as NonNullable<typeof this.mouth>);
    clearTimeout(this.rest);
    try {
      if (this.speaker?.rate !== rate) {
        this.quiet();
        this.speaker = { rate, context: open(rate) };
      }
      const context = await this.speaker!.context;
      if (this.mouth !== mine) return;
      mine.node = new AudioWorkletNode(context, 'mouth', {
        numberOfInputs: 0,
        outputChannelCount: [channels],
        processorOptions: { channels },
      });
      mine.node.connect(context.destination);
      void this.run();
      this.sounds.opened(id, mine.node.port);
    } catch (err) {
      if (this.mouth === mine) this.quiet();
      this.sounds.refused(id, trouble(err, 'not-found'));
    }
  }

  /** The sound of this number is at its end, or given up. */
  stop(id: number): void {
    if (this.mouth?.id !== id) return;
    this.silence();
    this.rest = setTimeout(() => this.quiet(), REST);
  }

  async listen(id: number, rate: number, voice: boolean): Promise<void> {
    this.deaf();
    let gone = false;
    const undo: (() => void)[] = [];
    const mine = {
      id,
      close: () => {
        gone = true;
        for (const one of undo.splice(0)) one();
      },
    };
    this.ear = mine;
    try {
      // Only a page that nobody on the way can have changed has one: at a name of this machine, or by https.
      if (!navigator.mediaDevices) throw new DOMException('this page is given no microphone', 'NotAllowedError');
      // Both at once: what is said before both are there is lost.
      const opens = open(rate);
      opens.then((context) => (gone ? void context.close() : undo.push(() => void context.close())), () => {});
      const sound = await navigator.mediaDevices.getUserMedia({
        audio: { channelCount: 1, echoCancellation: voice, noiseSuppression: voice, autoGainControl: voice },
      });
      undo.push(() => sound.getTracks().forEach((track) => track.stop()));
      const context = await opens;
      if (gone || !this.shown) {
        this.sounds.opened(id);
        if (this.ear === mine) this.deaf();
        else (mine.close(), this.sounds.closed(id));
        return;
      }
      const node = new AudioWorkletNode(context, 'ear', { numberOfOutputs: 0, channelCount: 1, channelCountMode: 'explicit' });
      context.createMediaStreamSource(sound).connect(node);
      void context.resume();
      sound.getAudioTracks()[0]!.addEventListener('ended', () => this.ear === mine && this.deaf());
      this.sounds.hears(true);
      undo.push(() => this.sounds.hears(false));
      this.sounds.opened(id, node.port);
    } catch (err) {
      mine.close();
      if (this.ear === mine) this.ear = undefined;
      this.sounds.refused(id, trouble(err, 'not-readable'));
    }
  }

  /** Closes the microphone, that of this number if one is given. */
  deaf(id = this.ear?.id): void {
    const { ear } = this;
    if (!ear || ear.id !== id) return;
    this.ear = undefined;
    ear.close();
    this.sounds.closed(ear.id);
  }

  /** Nothing sounds and nothing is heard while nobody sees the view. */
  show(shown: boolean): void {
    this.shown = shown;
    if (!shown) this.deaf();
    void this.run();
  }

  end(): void {
    this.watched.abort();
    this.silence();
    this.quiet();
    this.deaf();
  }

  private silence(): void {
    this.mouth?.node?.disconnect();
    this.mouth = undefined;
  }

  private quiet(): void {
    clearTimeout(this.rest);
    void this.speaker?.context.then((context) => context.close(), () => {});
    this.speaker = undefined;
  }

  private async run(): Promise<void> {
    const context = await this.speaker?.context.catch(() => undefined);
    if (!context || context.state === 'closed') return;
    await (this.shown ? context.resume() : context.suspend()).catch(() => {});
  }
}
