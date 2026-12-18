import { describe, expect, it } from "vitest";
import { PdfLoadError } from "./engine.js";
import { PdfDocumentCache } from "./pdfCache.js";
import { fakeEngine, flush } from "./testkit.js";

const url = (h: string) => `/api/v1/assets/${h}`;

describe("PdfDocumentCache", () => {
  it("loads a document once per hash and shares it", async () => {
    const engine = fakeEngine();
    const cache = new PdfDocumentCache(engine, 4);
    const [a, b] = await Promise.all([
      cache.acquire("h1", url("h1")),
      cache.acquire("h1", url("h1")),
    ]);
    expect(engine.loads).toEqual([url("h1")]);
    expect(a.doc).toBe(b.doc);
    a.release();
    b.release();
    const c = await cache.acquire("h1", url("h1"));
    expect(c.doc).toBe(a.doc); // warm
    expect(cache.loads).toBe(1);
  });

  it("is bounded: evicts and destroys the least recently used unleased document", async () => {
    const engine = fakeEngine();
    const cache = new PdfDocumentCache(engine, 2);
    for (const h of ["h1", "h2"]) (await cache.acquire(h, url(h))).release();
    (await cache.acquire("h1", url("h1"))).release(); // h1 is now the most recent
    (await cache.acquire("h3", url("h3"))).release();
    await flush();
    expect(cache.keys()).toEqual(["h1", "h3"]);
    expect(engine.docs.map((d) => d.destroyed)).toEqual([false, true, false]);
    // h2 again: a new load.
    (await cache.acquire("h2", url("h2"))).release();
    expect(engine.loads).toEqual([url("h1"), url("h2"), url("h3"), url("h2")]);
    expect(cache.size).toBe(2);
  });

  it("never destroys a document that is still leased; evicts it on release", async () => {
    const engine = fakeEngine();
    const cache = new PdfDocumentCache(engine, 1);
    const held = await cache.acquire("h1", url("h1"));
    (await cache.acquire("h2", url("h2"))).release();
    await flush();
    // Over capacity while h1 is leased: h2 (unleased) went, h1 stays.
    expect(cache.keys()).toEqual(["h1"]);
    expect(engine.docs[0]?.destroyed).toBe(false);
    const again = await cache.acquire("h3", url("h3"));
    await flush();
    expect(cache.keys()).toEqual(["h1", "h3"]); // both leased: temporarily over capacity
    held.release();
    held.release(); // idempotent
    await flush();
    expect(cache.keys()).toEqual(["h3"]);
    expect(engine.docs[0]?.destroyed).toBe(true);
    again.release();
  });

  it("does not cache failed loads (the next acquire retries)", async () => {
    const engine = fakeEngine({ loadError: new PdfLoadError("unavailable", "HTTP 503") });
    const cache = new PdfDocumentCache(engine, 4);
    await expect(cache.acquire("h1", url("h1"))).rejects.toMatchObject({ kind: "unavailable" });
    await flush();
    expect(cache.has("h1")).toBe(false);
    engine.options.loadError = undefined;
    const ok = await cache.acquire("h1", url("h1"));
    expect(ok.doc.numPages).toBe(3);
    expect(engine.loads).toHaveLength(2);
  });

  it("clear() destroys every unleased document", async () => {
    const engine = fakeEngine();
    const cache = new PdfDocumentCache(engine, 4);
    (await cache.acquire("h1", url("h1"))).release();
    const held = await cache.acquire("h2", url("h2"));
    cache.clear();
    await flush();
    expect(cache.keys()).toEqual(["h2"]);
    expect(engine.docs.map((d) => d.destroyed)).toEqual([true, false]);
    held.release();
  });
});
