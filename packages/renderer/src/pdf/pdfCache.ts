// Bounded cache of loaded PDF documents, keyed by asset hash (assets are immutable, so a hash
// always means the same bytes). Least recently used documents beyond `capacity` are destroyed –
// but never while a view still holds a lease on them (a render in progress must not lose its
// document); such entries are evicted as soon as their last lease is released.
// A failed load is not cached: the next acquire loads again (e.g. after a server restart).
import type { PdfDocumentLike, PdfEngine } from "./engine.js";

/** Default number of documents kept (a set rarely uses more than a few charts in a row). */
export const DEFAULT_PDF_CACHE_CAPACITY = 4;

export interface PdfLease {
  readonly doc: PdfDocumentLike;
  /** Ends the lease (idempotent). */
  release(): void;
}

interface Entry {
  promise: Promise<PdfDocumentLike>;
  leases: number;
}

export class PdfDocumentCache {
  readonly #engine: PdfEngine;
  readonly #capacity: number;
  /** Insertion order = LRU order (oldest first); `acquire` moves an entry to the end. */
  readonly #entries = new Map<string, Entry>();
  #loads = 0;

  constructor(engine: PdfEngine, capacity = DEFAULT_PDF_CACHE_CAPACITY) {
    this.#engine = engine;
    this.#capacity = Math.max(1, Math.floor(capacity));
  }

  /** Number of cached (loading or loaded) documents. */
  get size(): number {
    return this.#entries.size;
  }

  /** Number of engine loads started so far (tests, measurements). */
  get loads(): number {
    return this.#loads;
  }

  has(key: string): boolean {
    return this.#entries.has(key);
  }

  /** Keys from least to most recently used. */
  keys(): string[] {
    return [...this.#entries.keys()];
  }

  /** Leases the document `key`, loading it from `url` if it is not cached. */
  async acquire(key: string, url: string): Promise<PdfLease> {
    let entry = this.#entries.get(key);
    if (entry) {
      this.#entries.delete(key);
    } else {
      this.#loads++;
      const created: Entry = { promise: this.#engine.load(url), leases: 0 };
      created.promise.catch(() => {
        if (this.#entries.get(key) === created) this.#entries.delete(key);
      });
      entry = created;
    }
    this.#entries.set(key, entry);
    entry.leases++;
    this.#evict();
    const e = entry;
    let released = false;
    const release = () => {
      if (released) return;
      released = true;
      e.leases--;
      this.#evict();
    };
    try {
      const doc = await e.promise;
      return { doc, release };
    } catch (err) {
      release();
      throw err;
    }
  }

  /** Destroys every unleased document. */
  clear(): void {
    for (const [key, e] of [...this.#entries]) {
      if (e.leases === 0) this.#drop(key, e);
    }
  }

  #evict(): void {
    for (const [key, e] of this.#entries) {
      if (this.#entries.size <= this.#capacity) return;
      if (e.leases === 0) this.#drop(key, e);
    }
  }

  #drop(key: string, e: Entry): void {
    this.#entries.delete(key);
    e.promise.then(
      (doc) => doc.destroy().catch(() => undefined),
      () => undefined,
    );
  }
}
