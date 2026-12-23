// The names boxes give themselves for people (decision 0093): what this tab's boxes are called, and the
// other boxes' names as a list. Text nobody checked: shown beside a box's short id, in an element of
// its own, and never what a box is found or told apart by.

/** The browsers and the systems a user agent string names, the first that fits. */
const BROWSERS: [RegExp, string][] = [
  [/\bEdg(A|iOS)?\//, 'Edge'],
  [/\bOPR\//, 'Opera'],
  [/\bSamsungBrowser\//, 'Samsung'],
  [/\b(Firefox|FxiOS)\//, 'Firefox'],
  [/\b(HeadlessChrome|Chrome|Chromium|CriOS)\//, 'Chrome'],
  [/\bSafari\//, 'Safari'],
];
const SYSTEMS: [RegExp, string][] = [
  [/Android/, 'Android'],
  [/iPhone/, 'iPhone'],
  [/iPad/, 'iPad'],
  [/\bCrOS\b/, 'ChromeOS'],
  [/Windows/, 'Windows'],
  [/Macintosh|Mac OS X/, 'macOS'],
  [/Linux|X11/, 'Linux'],
];

/**
 * What a tab calls its box `box` to the rest of its mesh: the browser, the system and what this page
 * calls the box, as `Chrome on Windows · shed`, so that a person tells it from the boxes of another
 * device. At most 32 characters, as every name; nothing a user agent string did not say.
 */
export function tabBoxName(ua: string, box: string): string {
  const of = (all: [RegExp, string][]) => all.find(([is]) => is.test(ua))?.[1];
  const browser = of(BROWSERS);
  const system = of(SYSTEMS);
  const where = browser && system ? `${browser} on ${system}` : (browser ?? system ?? 'A tab');
  return `${where} · ${box}`;
}

/** The name a node's line gives as `text` (`%XX` for every byte that is not printable ASCII); null for none. */
export function readName(text: string | undefined): string | null {
  if (text === undefined || text === '""') return null;
  try {
    return decodeURIComponent(text);
  } catch {
    return null;
  }
}

/** A box of another device or tab, for the list. */
export interface Other {
  node: string;
  /** What it calls itself; null: it gives itself no name, or runs a release that has none. */
  name: string | null;
  /** This tab's boxes did not hear it for a few seconds. */
  quiet: boolean;
}

/** The most rows the list shows. */
const ROWS = 12;

/** Draws `others` in `list`: a row each, the name and the start of the node id; drawn again only when it is another. */
export function drawOthers(list: HTMLElement, others: Other[]): void {
  const rows = [...others].sort((a, b) => (a.name ?? '\uffff').localeCompare(b.name ?? '\uffff') || (a.node < b.node ? -1 : 1));
  const drawn = JSON.stringify(rows);
  if (list.dataset.drawn === drawn) return;
  list.dataset.drawn = drawn;
  list.hidden = rows.length === 0;
  list.replaceChildren(
    ...rows.slice(0, ROWS).map((o) => {
      const li = document.createElement('li');
      // An element of its own direction: a name in another script does not reorder the row.
      const name = document.createElement('bdi');
      name.textContent = o.name ?? 'no name';
      if (o.name === null) name.className = 'none';
      const id = document.createElement('code');
      id.textContent = o.node.slice(0, 8);
      id.title = o.node;
      li.append(name, ' ', id, ...(o.quiet ? [' not heard now'] : []));
      return li;
    }),
  );
  if (rows.length > ROWS) {
    const li = document.createElement('li');
    li.textContent = `and ${rows.length - ROWS} more`;
    list.append(li);
  }
}
