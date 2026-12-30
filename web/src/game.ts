// What the page owes a view (decision 0098): its place, the whole screen and the way out of it, the words
// beside it. The page's own is a game; the others are files somebody opened here (apps.ts). A view, its
// host and all it needs are fetched when its tab is first opened, and not before.

import type { ViewHost } from './view-host.js';
import type { Source, Trial } from './view-words.js';
import type { WinTabs } from './wintabs.js';

const $ = <T extends HTMLElement = HTMLElement>(id: string): T => document.getElementById(id) as T;

/** A view's place: what `window.bramble` has of the game's, for the checks. */
export interface Game {
  /** The view, once opened: the latest, if it was started again. */
  host: ViewHost | null;
  /** Set before the tab is opened, or before `Start again`. */
  trial: Trial;
}

/** The view that a place is for. */
interface Shown {
  /** What it is to who cannot see it. */
  label: string;
  /** What a sentence calls it, at its beginning. */
  called: string;
  /** Its name. */
  name: string;
  source(): Promise<Source>;
  /** Where it keeps a little from one opening to the next (decision 0107). */
  keeps?: string;
}

/** Wires the place `box`, which has the parts that the page's own has. Fetches nothing. */
export function viewPlace(box: HTMLElement, view: Shown): Game & { open(): void; left(): void; end(): Promise<void> } {
  const part = <T extends HTMLElement = HTMLElement>(name: string): T => box.querySelector<T>(`.${name}`)!;
  const picture = part('gamepic');
  const line = part('gameline');
  const ears = part('gamehears');
  ears.textContent = `${view.name} hears you`;
  const watched = new AbortController();
  const { signal } = watched;
  const state = (is: string): void => void (box.dataset['state'] = is);

  /** Its line and its button too: nothing moves if they are in view as it is. */
  const inView = (): void => box.scrollIntoView({ block: 'nearest' });

  // One start at a time, and none while a view lives.
  const start = async (): Promise<void> => {
    if (box.dataset['state']) return place.host?.canvas.focus({ preventScroll: true });
    state('loading');
    line.textContent = 'Loading.';
    try {
      const { ViewHost, missing } = await import('./view-host.js');
      const why = missing();
      if (why) {
        state('missing');
        line.textContent = `${view.called} cannot start ${why}`;
        return;
      }
      const source = await view.source();
      if (signal.aborted) return;
      // A canvas belongs to one view for good.
      const canvas = document.createElement('canvas');
      canvas.tabIndex = 0;
      canvas.setAttribute('role', 'application');
      canvas.setAttribute('aria-label', view.label);
      canvas.setAttribute('aria-describedby', line.id);
      picture.replaceChildren(canvas);
      if (!box.closest<HTMLElement>('[role="tabpanel"]')?.hidden) canvas.focus({ preventScroll: true });
      place.host = new ViewHost(
        canvas,
        source,
        {
          say: (words) => void (line.textContent = words),
          hears: (on) => void (ears.hidden = !on),
          state: (is, sentence) => {
            state(is);
            if (is === 'failed') line.textContent = sentence!;
          },
          out,
        },
        place.trial,
        view.keeps,
      );
    } catch (err) {
      console.error(err);
      state('failed');
      line.textContent = `${view.called} could not be loaded.`;
    }
  };
  part('gameagain').addEventListener('click', () => {
    state('');
    void start();
    inView();
  });

  // ---- the whole screen, which is the page's to give and to take back ----
  const whole = (on: boolean): void => {
    box.classList.toggle('whole', on);
    // What lies behind is out of reach meanwhile.
    for (let at: HTMLElement = box; at !== document.body; at = at.parentElement!) {
      for (const other of at.parentElement!.children) if (other !== at) (other as HTMLElement).inert = on;
    }
  };
  const isWhole = (): boolean => box.classList.contains('whole');
  function out(): void {
    // Out of the card there is nothing but the rest of the page.
    if (!isWhole()) place.host?.canvas.blur();
    else {
      if (document.fullscreenElement) void document.exitFullscreen();
      whole(false);
      place.host?.canvas.focus({ preventScroll: true });
    }
    void place.host?.left();
  }
  part('gamewhole').addEventListener('click', async () => {
    whole(true);
    place.host?.canvas.focus({ preventScroll: true });
    try {
      // Where a browser gives a page no full screen, the view still fills the page.
      await box.requestFullscreen?.({ navigationUI: 'hide' });
      // Where it lets a page have Escape, that is offered to the view first, and held it still leads
      // out by the browser itself. Elsewhere the browser leads out at once.
      await (navigator as { keyboard?: { lock?(keys: string[]): Promise<void> } }).keyboard?.lock?.(['Escape']);
    } catch {
      // As it is, then.
    }
  });
  part('gameleave').addEventListener('click', out);
  document.addEventListener(
    'fullscreenchange',
    () => {
      if (!document.fullscreenElement && isWhole()) out();
    },
    { signal },
  );
  // With the focus on what is the page's own, Escape is not the view's to hear of.
  document.addEventListener(
    'keydown',
    (e) => {
      if (e.code === 'Escape' && isWhole() && e.target !== place.host?.canvas) out();
    },
    { signal },
  );

  const place: ReturnType<typeof viewPlace> = {
    host: null,
    trial: {},
    open: () => {
      void start();
      inView();
    },
    left: () => void place.host?.left(),
    end: async () => {
      watched.abort();
      await place.host?.close();
    },
  };
  return place;
}

/** The place of another view, made as the page's own is. */
export function placeFor(title: string): HTMLElement {
  const box = $('gameBox').cloneNode(true) as HTMLElement;
  delete box.dataset['state'];
  for (const part of [box, ...box.querySelectorAll('[id]')]) part.removeAttribute('id');
  box.querySelector('.gamepic')!.replaceChildren();
  const line = box.querySelector('.gameline')!;
  line.id = `line-${crypto.randomUUID()}`;
  line.textContent = '';
  box.querySelector<HTMLElement>('.gamehears')!.hidden = true;
  box.querySelector('.gameleave')!.textContent = `Leave ${title}`;
  return box;
}

/** The game's tab. */
export function gameTab(tabs: WinTabs): Game {
  // The view's folder under components/ (scripts/build.mjs).
  const game = viewPlace($('gameBox'), { label: 'Thicket, a game: a bramble grows', called: 'The game', name: 'Thicket', source: async () => 'thicket' });
  tabs.has({ button: $('tabGame'), panel: $('game'), shown: game.open, left: game.left });
  return game;
}

/** Fireflies, in a place of its own on the page: it begins when it is asked for. */
export function firefliesPlace(): Game {
  const flies = viewPlace($('fliesBox'), { label: 'Fireflies: a lake at night, and lights that follow you', called: 'Fireflies', name: 'Fireflies', source: async () => 'fireflies' });
  $('playFireflies').addEventListener('click', flies.open);
  return flies;
}
