// Autosave of the page editor (M3.3c, ADR-0013, rule "never lose edits"): every edit is saved
// as the local draft 500 ms after typing stops, at once on blur and before the editor is left
// (`flush`). One save at a time, in order; a failed save keeps the text and is retried with a
// growing pause (1 s … 30 s) until it succeeds. No DOM: tested with fake timers.
import type { PageDocument } from "@cs/contracts";
import { toCommandError, type DraftSaved } from "./ipc.js";
import {
  retryDelayMs,
  saveEdited,
  saveFailed,
  saveStarted,
  saveSucceeded,
  type SaveState,
} from "./pageModel.js";

/** Pause after the last keystroke before the draft is saved. */
export const AUTOSAVE_DELAY_MS = 500;

export interface DraftSaverOptions {
  /** Stores the document as the draft (`saveDraft`); resolves when it is durable. */
  save: (doc: PageDocument) => Promise<DraftSaved>;
  /** Every state change (status line, dirty flag). */
  onState: (state: SaveState) => void;
  /** After each successful save, with the document it stored (fit report, stale flag). */
  onSaved?: (result: DraftSaved, doc: PageDocument) => void;
  initial: SaveState;
  /** The document the editor shows at the start (already stored: draft or library version). */
  initialDoc: PageDocument;
  delayMs?: number;
}

export class DraftSaver {
  private state: SaveState;
  /** The newest edited document that is not known to be durable (`null`: all saved). */
  private latest: PageDocument | null = null;
  /** JSON of the last stored document (an unchanged document is not sent again). */
  private storedJson: string;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private running: Promise<void> | null = null;
  private disposed = false;
  private readonly delayMs: number;

  constructor(private readonly opts: DraftSaverOptions) {
    this.state = opts.initial;
    this.storedJson = JSON.stringify(opts.initialDoc);
    this.delayMs = opts.delayMs ?? AUTOSAVE_DELAY_MS;
  }

  get current(): SaveState {
    return this.state;
  }

  /** There is typed text that is not durable yet. */
  get dirty(): boolean {
    return this.latest !== null || this.running !== null;
  }

  /** The editor emitted a new document: save it once typing pauses. */
  edit(doc: PageDocument): void {
    if (this.disposed) return;
    this.latest = doc;
    this.set(saveEdited(this.state));
    this.schedule(this.delayMs);
  }

  /**
   * Saves pending text now (blur, leaving the editor). `true` when everything typed is durable;
   * `false` if the save failed (the text stays, a retry is scheduled).
   */
  async flush(): Promise<boolean> {
    this.clearTimer();
    // A few rounds: text typed while a save runs is saved right after it.
    for (let round = 0; round < 5; round++) {
      while (this.running !== null) await this.running;
      if (this.latest === null) break;
      this.clearTimer();
      await this.run();
      if (this.state.status === "failed") break;
    }
    return this.latest === null && this.state.status !== "failed";
  }

  /** "Retry now" after a failure. */
  retry(): void {
    this.clearTimer();
    void this.run();
  }

  /**
   * The editor shows another stored document (loaded again, draft discarded): nothing is
   * pending any more.
   */
  reset(doc: PageDocument, state: SaveState): void {
    this.clearTimer();
    this.latest = null;
    this.storedJson = JSON.stringify(doc);
    this.set(state);
  }

  /**
   * The editor goes away. Text that is still pending gets one last save (best effort: the
   * leave flow flushes before, so this only matters if the component is removed otherwise).
   */
  dispose(): void {
    this.clearTimer();
    this.disposed = true;
    const doc = this.latest;
    if (doc !== null && JSON.stringify(doc) !== this.storedJson) {
      this.opts.save(doc).catch(() => undefined);
    }
  }

  private set(state: SaveState): void {
    this.state = state;
    if (!this.disposed) this.opts.onState(state);
  }

  private clearTimer(): void {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
  }

  private schedule(ms: number): void {
    this.clearTimer();
    this.timer = setTimeout(() => {
      this.timer = null;
      void this.run();
    }, ms);
  }

  private async run(): Promise<void> {
    while (this.running !== null) await this.running;
    const doc = this.latest;
    if (doc === null || this.disposed) return;
    const json = JSON.stringify(doc);
    if (json === this.storedJson) {
      this.latest = null;
      this.set({ ...this.state, status: this.state.hasDraft ? "saved" : "idle", error: null });
      return;
    }
    this.set(saveStarted(this.state));
    let done = () => {};
    this.running = new Promise<void>((resolve) => (done = resolve));
    try {
      const result = await this.opts.save(doc);
      this.storedJson = json;
      if (this.latest === doc) this.latest = null;
      this.set(saveSucceeded(this.state, result, this.latest !== null));
      if (!this.disposed) this.opts.onSaved?.(result, doc);
    } catch (e) {
      this.set(saveFailed(this.state, toCommandError(e)));
      if (!this.disposed) this.schedule(retryDelayMs(this.state.failures));
    } finally {
      this.running = null;
      done();
    }
  }
}
