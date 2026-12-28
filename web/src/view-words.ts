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

// Text (`bramble:text`, decision 0112).

/** In UTF-16 code units, as the browser counts. */
export interface Range {
  start: number;
  end: number;
}

export interface Place {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Field {
  id: number;
  label: string;
  text: string;
  selected: Range;
  taken: number;
  place: Place;
  caret: Place;
  lines: boolean;
  secret: boolean;
  corrected: boolean;
  mode: 'text' | 'decimal' | 'numeric' | 'tel' | 'search' | 'email' | 'url';
  enter: 'enter' | 'done' | 'go' | 'next' | 'previous' | 'search' | 'send';
}

export interface Edit {
  count: number;
  replaced: Range;
  text: string;
  selected: Range;
  composing: Range | undefined;
}

/** What the person wrote, or did with the field. */
export type Written = { tag: 'edit'; val: Edit } | { tag: 'entered' } | { tag: 'left' };

/** What a check asks of a host beside showing the view: the same round every time. */
export interface Trial {
  /** The seed of the view's randomness; without it, the browser's own. */
  seed?: bigint | undefined;
  /** Time stands still but for `tick`. */
  stepped?: boolean;
}

/** A view: its folder under components/ (scripts/build.mjs), or one that this page translated (supply.ts). */
export type Source = string | { url: string; modules: Record<string, WebAssembly.Module> };

/** To the Worker. */
export type ToView =
  /** `keeps`: where it finds what it kept the last time (view-keep.ts); `program`: where a terminal's is (view-tty.ts). */
  | { kind: 'start'; component: Source; canvas: OffscreenCanvas; setting: Setting; trial: Trial; keeps: string | undefined; program: string | undefined }
  | { kind: 'change'; setting: Setting }
  | { kind: 'input'; input: Input }
  /** Each of these is answered by the word of its name in `Answer`. */
  | { kind: 'back' }
  | { kind: 'close' }
  /** So much time passes and one frame is drawn. */
  | { kind: 'tick'; ms: number }
  /** Something was written in the field of this number. */
  | { kind: 'written'; field: number; word: Written }
  /** The sound or the microphone of this number is open, with its port to the thread for sound (view-worklet.ts). */
  | { kind: 'opened'; id: number; port: MessagePort | undefined }
  | { kind: 'refused'; id: number; trouble: string }
  /** The microphone of this number was closed here. */
  | { kind: 'closed'; id: number }
  | { kind: 'look' }
  /** What stands on a terminal's screen. */
  | { kind: 'read' };

/** Answers, in the order of what was asked. */
export type Answer =
  | { kind: 'back'; stays: boolean }
  | { kind: 'close' }
  /** `more`: whether the view asks for another frame. */
  | { kind: 'tick'; more: boolean }
  /** How many frames were drawn, and how much input of each kind the view was given. */
  | { kind: 'look'; frames: number; heard: Record<string, number> }
  /** The rows of a terminal, a line for each, and the addresses linked to there. */
  | { kind: 'read'; text: string; links: string[] };

/** What a view that takes text, sounds or hears asks for: of view-text.ts and view-audio.ts. */
export type FromSenses =
  | { kind: 'write'; field: Field }
  | { kind: 'leave' }
  | { kind: 'copy'; text: string }
  | { kind: 'paste' }
  | { kind: 'play'; id: number; rate: number; channels: number }
  /** The sound of this number is over, or given up. */
  | { kind: 'stop'; id: number }
  | { kind: 'listen'; id: number; rate: number; voice: boolean }
  | { kind: 'deaf'; id: number };

/** What a terminal's program is about, beside its screen (`bramble:tty`, decision 0116): of view-tty.ts. */
export type FromProgram =
  /** It is being joined, with a line on what keeps it. */
  | { kind: 'joins'; words: string }
  | { kind: 'joined' }
  /** It told the system around its terminal something: an operating system command, by its number. */
  | { kind: 'told'; number: number; text: string }
  /** The person follows a link that the program printed. The program chose the address. */
  | { kind: 'follow'; address: string };

/** From the Worker. */
export type FromView =
  /** All of it is loaded, and the view's own code runs from here on. */
  | { kind: 'begun' }
  /** What the start took, in milliseconds. */
  | { kind: 'started'; times: Record<string, number> }
  | { kind: 'say'; line: string }
  | { kind: 'uses'; uses: Uses }
  | FromSenses
  | FromProgram
  /** The view is at its end: `sentence` is for the person, `error` for who mends it. */
  | { kind: 'failed'; sentence: string; error: string }
  | Answer;
