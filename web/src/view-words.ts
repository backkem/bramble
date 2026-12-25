// What the page and the Worker of a view tell each other (view-host.ts, view.ts). What is the
// contract's (`bramble:screen`, decision 0098) has the shape the translator gives it, so the Worker
// passes it on as it came.

export interface Edges {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** All a view knows of its screen. */
export interface Setting {
  width: number;
  height: number;
  scale: number;
  covered: Edges;
  shown: boolean;
  focused: boolean;
  dark: boolean;
  calm: boolean;
}

export type Button = 'main' | 'second' | 'middle';
export type Deed = { tag: 'move' } | { tag: 'down'; val: Button } | { tag: 'up'; val: Button } | { tag: 'gone' };

export type Input =
  | { tag: 'pointer'; val: { id: number; tool: 'finger' | 'pen' | 'mouse'; deed: Deed; x: number; y: number } }
  | { tag: 'scroll'; val: { x: number; y: number; right: number; down: number } }
  | { tag: 'key'; val: { press: 'down' | 'again' | 'up'; place: string; text?: string | undefined } };

export interface Uses {
  keys: { tag: 'none' } | { tag: 'these'; val: string[] } | { tag: 'all' };
  scroll: boolean;
}

/** What a check asks of a host beside showing the view: the same round every time. */
export interface Trial {
  /** The seed of the view's randomness; without it, the browser's own. */
  seed?: bigint | undefined;
  /** Time stands still but for `tick`. */
  stepped?: boolean;
}

/** To the Worker. */
export type ToView =
  | { kind: 'start'; component: string; canvas: OffscreenCanvas; setting: Setting; trial: Trial }
  | { kind: 'change'; setting: Setting }
  | { kind: 'input'; input: Input }
  /** Each of these is answered by the word of its name in `Answer`. */
  | { kind: 'back' }
  | { kind: 'close' }
  /** So much time passes and one frame is drawn. */
  | { kind: 'tick'; ms: number }
  | { kind: 'look' };

/** Answers, in the order of what was asked. */
export type Answer =
  | { kind: 'back'; stays: boolean }
  | { kind: 'close' }
  /** `more`: whether the view asks for another frame. */
  | { kind: 'tick'; more: boolean }
  /** How many frames were drawn, and how much input of each kind the view was given. */
  | { kind: 'look'; frames: number; heard: Record<string, number> };

/** From the Worker. */
export type FromView =
  /** All of it is loaded, and the view's own code runs from here on. */
  | { kind: 'begun' }
  /** What the start took, in milliseconds. */
  | { kind: 'started'; times: Record<string, number> }
  | { kind: 'say'; line: string }
  | { kind: 'uses'; uses: Uses }
  /** The view is at its end: `sentence` is for the person, `error` for who mends it. */
  | { kind: 'failed'; sentence: string; error: string }
  | Answer;
