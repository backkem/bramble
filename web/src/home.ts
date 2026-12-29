// "Take it home" (decision 0066, "As built": the page's section; decision 0067, section 11.13): the
// install line of `brambled` for the visitor's system, chosen from what the browser says of its
// platform, the other a tap away in the card's bar; on a page built with a relay, the line that
// starts a box meeting at that relay and the line that enters it with this tab's key file; a Copy
// beside each. On an Android phone it is the app's file instead, on a page built with one
// (scripts/apk.mjs). The lines are in the page (page/index.html), as the public README has them; this
// chooses which shows and fills in the relay and the key's mark. It fetches nothing.

/**
 * What shows: macOS and Linux's install line, Windows', the phone's app, or both lines (for a system the
 * page has nothing for, or does not know).
 */
export type Os = 'unix' | 'win' | 'android' | 'both';

/**
 * The system a user agent string names. An iPhone, a tablet, ChromeOS and anything unnamed get
 * both lines: the installer runs on a computer, and the page does not guess which.
 */
export function osOf(ua: string): Os {
  if (/Android.*Mobile/.test(ua)) return 'android';
  if (/Android|iPhone|iPad|iPod|Mobile|CrOS/.test(ua)) return 'both';
  if (/Windows/.test(ua)) return 'win';
  if (/Macintosh|Mac OS X|Linux|X11/.test(ua)) return 'unix';
  return 'both';
}

/** The README's relay in the line that starts a box, which the page replaces with its own. */
export const README_RELAY = 'https://relay.example';

/**
 * Wires the section: the line for this browser's system, the switch, each Copy; with `relay` (the
 * page's, from its build) the box's line at that relay and the key's line with `mark()`, the mark of
 * the key this tab holds now (its file is `bramble-owner-<mark>.key`); without, those two hidden.
 */
export function takeItHome(relay: string | null, mark: () => string | null): void {
  const home = document.getElementById('home');
  if (!home) return;
  home.dataset.meet = relay ? 'on' : 'off';
  const meet = home.querySelector<HTMLElement>('.step[data-line="meet"] .ln');
  const enter = [...home.querySelectorAll<HTMLElement>('.step[data-line="enter"] .ln')];
  if (relay && meet) meet.textContent = (meet.textContent ?? '').replace(README_RELAY, relay);
  if (!relay) {
    const say = document.getElementById('homeSay');
    if (say) say.textContent = 'Run the same boxes on your machine.';
  }
  const keyLine = () => {
    const m = mark();
    // The file the dialog's Download key saves (`expand.ts`), wherever the line names it.
    if (m) for (const e of enter) e.textContent = (e.textContent ?? '').replace(/bramble-owner-[^ ]*?\.key/g, `bramble-owner-${m}.key`);
  };
  keyLine();
  if (relay) window.setInterval(keyLine, 1_000);
  const tabs = [...home.querySelectorAll<HTMLButtonElement>('.ostabs button[data-os]')];
  const label = home.querySelector('.tlab');
  const show = (os: Os) => {
    home.dataset.os = os;
    if (label) label.textContent = os === 'android' ? 'your phone' : 'your terminal';
    for (const b of tabs) b.setAttribute('aria-pressed', String(b.dataset.os === os));
  };
  const mine = osOf(navigator.userAgent);
  show(tabs.some((b) => b.dataset.os === mine) ? mine : 'both');
  for (const b of tabs) b.addEventListener('click', () => show(b.dataset.os as Os));
  for (const block of home.querySelectorAll<HTMLElement>('.oscmd, .step')) {
    const button = block.querySelector<HTMLButtonElement>('.copy');
    const line = block.querySelector<HTMLElement>('.iline .ln');
    if (!button || !line) continue;
    let timer = 0;
    const say = (word: string) => {
      button.textContent = word;
      clearTimeout(timer);
      timer = window.setTimeout(() => (button.textContent = 'Copy'), 1600);
    };
    button.addEventListener('click', () => {
      const text = line.textContent ?? '';
      // Without a clipboard (an insecure origin, a refusal) the line is selected, to copy by hand.
      const select = () => {
        const range = document.createRange();
        range.selectNodeContents(line);
        const s = window.getSelection();
        s?.removeAllRanges();
        s?.addRange(range);
        say('Selected');
      };
      if (!navigator.clipboard) return select();
      navigator.clipboard.writeText(text).then(() => say('Copied'), select);
    });
  }
}
