// The visitor's window has two tabs: the noticeboard, and a game (decision 0098). This file
// is the tabs, and what the page owes the game's view: its place, the whole screen and the way out of
// it, the words beside it. The game itself, its host and all it needs are fetched when its tab is first
// opened, and not before. The boxes and the noticeboard run on whichever tab is in front.

import type { ViewHost } from './view-host.js';
import type { Trial } from './view-words.js';

/** The view's folder under components/ (scripts/build.mjs), and what the page calls it. */
const GAME = 'thicket';
const TITLE = 'Thicket';

const $ = <T extends HTMLElement = HTMLElement>(id: string): T => document.getElementById(id) as T;

/** The game's tab: what `window.bramble` has of it, for the checks. */
export interface Game {
  /** The view, once opened: the latest, if it was started again. */
  host: ViewHost | null;
  /** Set before the tab is opened, or before `Start again`. */
  trial: Trial;
}

/** Wires the two tabs. Fetches nothing. */
export function gameTab(): Game {
  const game: Game = { host: null, trial: {} };
  const tabs = [$('tabBoard'), $('tabGame')];
  const box = $('gameBox');
  const picture = $('gamePicture');
  const line = $('gameLine');
  const again = $('gameAgain');
  const state = (is: string): void => void (box.dataset['state'] = is);

  /** Its line and its button too: nothing moves if they are in view as it is. */
  const inView = (): void => box.scrollIntoView({ block: 'nearest' });

  // One start at a time, and none while a view lives.
  const open = async (): Promise<void> => {
    if (box.dataset['state']) return game.host?.canvas.focus({ preventScroll: true });
    state('loading');
    line.textContent = 'Loading.';
    try {
      const { ViewHost, missing } = await import('./view-host.js');
      const why = missing();
      if (why) {
        state('missing');
        line.textContent = `The game cannot start ${why}`;
        return;
      }
      // A canvas belongs to one view for good.
      const canvas = document.createElement('canvas');
      canvas.tabIndex = 0;
      canvas.setAttribute('role', 'application');
      canvas.setAttribute('aria-label', `${TITLE}, a game: a bramble grows`);
      canvas.setAttribute('aria-describedby', line.id);
      picture.replaceChildren(canvas);
      if (!$('game').hidden) canvas.focus({ preventScroll: true });
      game.host = new ViewHost(
        canvas,
        GAME,
        {
          say: (words) => void (line.textContent = words),
          state: (is, sentence) => {
            state(is);
            if (is === 'failed') line.textContent = sentence!;
          },
          out,
        },
        game.trial,
      );
    } catch (err) {
      console.error(err);
      state('failed');
      line.textContent = 'The game could not be loaded.';
    }
  };
  again.addEventListener('click', () => {
    state('');
    void open();
    inView();
  });

  // ---- the tabs ----
  const show = (to: number): void => {
    tabs.forEach((tab, i) => {
      tab.setAttribute('aria-selected', String(i === to));
      tab.tabIndex = i === to ? 0 : -1;
      $(tab.getAttribute('aria-controls')!).hidden = i !== to;
    });
    if (to === 1) {
      void open();
      inView();
    } else void game.host?.left();
  };
  tabs.forEach((tab, i) => {
    tab.addEventListener('click', () => show(i));
    // The arrows go from tab to tab; Enter opens one. The game wants the arrows once it is open.
    tab.addEventListener('keydown', (e) => {
      if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') tabs[1 - i]!.focus();
    });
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
    if (!isWhole()) game.host?.canvas.blur();
    else {
      if (document.fullscreenElement) void document.exitFullscreen();
      whole(false);
      game.host?.canvas.focus({ preventScroll: true });
    }
    void game.host?.left();
  }
  $('gameWhole').addEventListener('click', async () => {
    whole(true);
    game.host?.canvas.focus({ preventScroll: true });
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
  $('gameLeave').addEventListener('click', out);
  document.addEventListener('fullscreenchange', () => {
    if (!document.fullscreenElement && isWhole()) out();
  });
  // With the focus on what is the page's own, Escape is not the view's to hear of.
  document.addEventListener('keydown', (e) => {
    if (e.code === 'Escape' && isWhole() && e.target !== game.host?.canvas) out();
  });
  return game;
}
