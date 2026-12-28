// The tabs of the visitor's window: the noticeboard, the game, and one for each app that was added
// (apps.ts). The boxes and the noticeboard run on whichever tab is in front.

export interface Tab {
  button: HTMLElement;
  panel: HTMLElement;
  /** It came to the front, or was asked for again. */
  shown?(): void;
  /** Another came to the front. */
  left?(): void;
}

let made = 0;

export class WinTabs {
  private readonly tabs: Tab[] = [];
  private front: Tab | undefined;

  constructor(private readonly row: HTMLElement) {}

  /** A tab that the page already has. The first is the one in front. */
  has(tab: Tab): void {
    this.tabs.push(tab);
    this.front ??= tab;
    tab.button.addEventListener('click', () => this.show(tab));
    // The arrows go from tab to tab; Enter opens one. The game wants the arrows once it is open.
    tab.button.addEventListener('keydown', (e) => {
      const step = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0;
      const all = this.tabs;
      if (step) all[(all.indexOf(tab) + step + all.length) % all.length]!.button.focus();
    });
  }

  /** Another tab, behind the one in front, with `panel` as its page. */
  add(title: string, panel: HTMLElement, on: Pick<Tab, 'shown' | 'left'>): Tab {
    const button = document.createElement('button');
    const id = `tabMade${(made += 1)}`;
    Object.assign(button, { type: 'button', id, textContent: title, tabIndex: -1 });
    Object.assign(panel, { id: `${id}Panel`, hidden: true });
    for (const [name, value] of [['role', 'tab'], ['aria-controls', panel.id], ['aria-selected', 'false']] as const) button.setAttribute(name, value);
    panel.setAttribute('role', 'tabpanel');
    panel.setAttribute('aria-labelledby', id);
    this.row.append(button);
    this.tabs.at(-1)!.panel.after(panel);
    const tab = { button, panel, ...on };
    this.has(tab);
    return tab;
  }

  show(to: Tab): void {
    for (const { button, panel } of this.tabs) {
      const front = button === to.button;
      button.setAttribute('aria-selected', String(front));
      button.tabIndex = front ? 0 : -1;
      panel.hidden = !front;
    }
    const before = this.front;
    this.front = to;
    if (before !== to) before?.left?.();
    to.button.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    to.shown?.();
  }

  /** Takes a tab away; the noticeboard is in front then, if it was. */
  remove(tab: Tab): void {
    if (this.front === tab) this.show(this.tabs[0]!);
    this.tabs.splice(this.tabs.indexOf(tab), 1);
    tab.button.remove();
    tab.panel.remove();
  }
}
