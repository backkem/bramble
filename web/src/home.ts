// "Take it home" (decision 0066, "As built": the page's section): the install line of `brambled`
// for the visitor's system, chosen from what the browser says of its platform, the other a tap
// away in the card's bar, and a Copy beside each. The lines themselves are in the page
// (page/index.html), as the public README has them; this only chooses which shows. It fetches
// nothing.

/** Which install line shows: macOS and Linux's, Windows', or both (a phone, or a system the page does not know). */
export type Os = 'unix' | 'win' | 'both';

/**
 * The system a user agent string names. A phone or a tablet, ChromeOS and anything unnamed get
 * both lines: the installer runs on a computer, and the page does not guess which.
 */
export function osOf(ua: string): Os {
  if (/Android|iPhone|iPad|iPod|Mobile|CrOS/.test(ua)) return 'both';
  if (/Windows/.test(ua)) return 'win';
  if (/Macintosh|Mac OS X|Linux|X11/.test(ua)) return 'unix';
  return 'both';
}

/** Wires the section: the line for this browser's system, the switch, and each Copy. */
export function takeItHome(): void {
  const home = document.getElementById('home');
  if (!home) return;
  const tabs = [...home.querySelectorAll<HTMLButtonElement>('.ostabs button[data-os]')];
  const show = (os: Os) => {
    home.dataset.os = os;
    for (const b of tabs) b.setAttribute('aria-pressed', String(b.dataset.os === os));
  };
  show(osOf(navigator.userAgent));
  for (const b of tabs) b.addEventListener('click', () => show(b.dataset.os as Os));
  for (const block of home.querySelectorAll<HTMLElement>('.oscmd')) {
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
