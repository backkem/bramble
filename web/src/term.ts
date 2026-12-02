// The terminal's screen (decision 0039, "The tab"): a laptop's console output, as bytes, read by
// offset while the Terminal tab is on screen, turned into lines of text. A small renderer, for what
// toybox's shell and curl send: text in UTF-8, CR and LF, backspace and tab, and escape sequences,
// of which it acts on erasing a line and clearing the screen, takes the node's hint that the shell
// reads its console, and drops the rest (colours, cursor reports). What it keeps is bounded.

/** The lines a screen keeps, the oldest dropped first. */
export const SCREEN_LINES = 1_000;
/** The longest line it keeps, in characters. */
const LINE_MAX = 4_000;
/** The node's in-band hint that a reader of its console waits for input (wasmshim's `READING_HINT`), without its ESC ] and BEL. */
const READING = '5379;reading';

export class Screen {
  /** How many of the console's bytes this screen has taken. */
  offset = 0;
  /** The finished lines, oldest first (at most `SCREEN_LINES`), and the one being written. */
  readonly lines: string[] = [];
  private cur: string[] = [];
  private col = 0;
  /** Lines dropped at the top. */
  dropped = 0;
  /** The shell waits for input: the node said so, and nothing was written since. */
  reading = false;
  private utf8 = new TextDecoder('utf-8');
  /** An escape sequence cut between two writes. */
  private pending = '';

  /**
   * Takes the console's bytes from offset `from`; bytes before `offset` are skipped, a gap starts
   * the screen afresh, and so does output that begins again at 0.
   */
  write(from: number, bytes: Uint8Array): void {
    if (from === 0 && this.offset > 0) {
      this.newline();
      this.lines.push('— the laptop started again —');
      this.offset = 0;
      this.pending = '';
      this.utf8 = new TextDecoder('utf-8');
    }
    if (from > this.offset) {
      this.reset();
      this.lines.push(`… (${from} bytes before this were not read)`);
      this.offset = from;
    }
    const skip = this.offset - from;
    if (skip >= bytes.length) return;
    const fresh = bytes.subarray(skip);
    this.offset += fresh.length;
    this.feed(this.pending + this.utf8.decode(fresh, { stream: true }));
  }

  private reset(): void {
    this.lines.length = 0;
    this.cur = [];
    this.col = 0;
    this.pending = '';
    this.utf8 = new TextDecoder('utf-8');
  }

  private newline(): void {
    this.lines.push(this.cur.join(''));
    if (this.lines.length > SCREEN_LINES) {
      const n = this.lines.length - SCREEN_LINES;
      this.lines.splice(0, n);
      this.dropped += n;
    }
    this.cur = [];
    this.col = 0;
  }

  private feed(text: string): void {
    this.pending = '';
    let i = 0;
    while (i < text.length) {
      const c = text[i]!;
      if (c === '\x1b') {
        const end = this.escape(text, i);
        if (end < 0) {
          // Cut between two writes: kept for the next.
          this.pending = text.slice(i);
          return;
        }
        i = end;
        continue;
      }
      i += 1;
      if (c !== '\x07') this.reading = false;
      if (c === '\n') this.newline();
      else if (c === '\r') this.col = 0;
      else if (c === '\b') this.col = Math.max(0, this.col - 1);
      else if (c === '\t') this.col = Math.min(LINE_MAX, (Math.floor(this.col / 8) + 1) * 8);
      else if (c >= ' ' || c > '\x7f') {
        if (this.col >= LINE_MAX) continue;
        while (this.cur.length < this.col) this.cur.push(' ');
        this.cur[this.col] = c;
        this.col += 1;
      }
    }
  }

  /** Reads the escape sequence at `i`; answers the index after it, or -1 if it is cut short. */
  private escape(text: string, i: number): number {
    const next = text[i + 1];
    if (next === undefined) return -1;
    if (next === '[') {
      // CSI: parameters, then a final byte in @..~.
      let j = i + 2;
      while (j < text.length && !(text[j]! >= '@' && text[j]! <= '~')) j += 1;
      if (j >= text.length) return text.length - i > 64 ? text.length : -1;
      const params = text.slice(i + 2, j);
      const n = Number(params.split(';')[0] || '0');
      const f = text[j]!;
      if (f === 'K') {
        // Erase in line: from the cursor (0), to it (1), or all (2).
        if (n === 0) this.cur.length = Math.min(this.cur.length, this.col);
        else if (n === 2) this.cur = [];
        else for (let k = 0; k < Math.min(this.col, this.cur.length); k++) this.cur[k] = ' ';
      } else if (f === 'J' && n >= 2) {
        this.lines.length = 0;
        this.cur = [];
        this.col = 0;
      } else if (f === 'C') this.col = Math.min(LINE_MAX, this.col + Math.max(1, n));
      else if (f === 'D') this.col = Math.max(0, this.col - Math.max(1, n));
      else if (f === 'G') this.col = Math.max(0, Math.min(LINE_MAX, n - 1));
      return j + 1;
    }
    if (next === ']') {
      // OSC: up to BEL, or ESC \.
      for (let j = i + 2; j < text.length; j++) {
        if (text[j] === '\x07' || (text[j] === '\x1b' && text[j + 1] === '\\')) {
          if (text.slice(i + 2, j) === READING) {
            this.reading = true;
            this.showNotes();
          }
          return text[j] === '\x07' ? j + 1 : j + 2;
        }
      }
      return text.length - i > 256 ? text.length : -1;
    }
    // Any other escape: two bytes.
    return i + 2;
  }

  /**
   * A line of the page's own, not of the laptop's: what the run's guard did (it interrupted a
   * program, or started the laptop again). It is shown when the shell next reads, above its
   * prompt, after whatever the program printed until it stopped.
   */
  note(text: string): void {
    if (this.notes.length < 8) this.notes.push(`[the page] ${text}`);
  }
  private notes: string[] = [];
  private showNotes(): void {
    for (const n of this.notes.splice(0)) this.lines.push(n);
    if (this.lines.length > SCREEN_LINES) this.dropped += this.lines.splice(0, this.lines.length - SCREEN_LINES).length;
  }

  /** The screen as text: its lines and the one being written. */
  text(last = SCREEN_LINES): string {
    const all = [...this.lines, this.cur.join('')];
    return all.slice(-last).join('\n');
  }
}
