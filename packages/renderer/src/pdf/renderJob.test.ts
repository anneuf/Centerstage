import { describe, expect, it } from "vitest";
import { PdfLoadError, classifyPdfError, isTransient } from "./engine.js";
import { PdfDocumentCache } from "./pdfCache.js";
import { startPdfRender, type PdfRenderRequest } from "./renderJob.js";
import { pdfjsSupported } from "./pdfjsEngine.js";
import { fakeCanvas, fakeEngine, flush, type FakeEngine } from "./testkit.js";

function request(engine: FakeEngine, over: Partial<PdfRenderRequest> = {}): PdfRenderRequest {
  return {
    cache: new PdfDocumentCache(engine, 4),
    asset: "a".repeat(64),
    url: "/api/v1/assets/aaaa",
    pageNumber: 2,
    fit: "page",
    rotation: 0,
    zoomPercent: 100,
    boxWidth: 1500,
    boxHeight: 1080,
    outputScale: 1,
    createCanvas: fakeCanvas,
    ...over,
  };
}

describe("startPdfRender", () => {
  it("renders the page into a canvas sized and placed by the layout", async () => {
    const engine = fakeEngine();
    const r = await startPdfRender(request(engine, { outputScale: 2 })).promise;
    expect(r).not.toBeNull();
    const c = r?.canvas as HTMLCanvasElement;
    expect([c.width, c.height]).toEqual([1528, 2160]);
    expect(c.style).toMatchObject({ left: "368px", top: "0px", width: "764px", height: "1080px" });
    const call = engine.docs[0]?.renders[0];
    expect(call?.rotation).toBe(0);
    expect(call?.scale).toBeCloseTo((1080 / 842) * 2, 10);
    expect(r?.numPages).toBe(3);
  });

  it("adds the page's own /Rotate to the view rotation", async () => {
    const engine = fakeEngine({ rotate: 90 });
    const r = await startPdfRender(request(engine, { rotation: 270 })).promise;
    expect(r?.layout.rotation).toBe(0);
    const r2 = await startPdfRender(request(engine, { rotation: 90 })).promise;
    expect(r2?.layout.rotation).toBe(180);
    expect(engine.docs.flatMap((d) => d.renders.map((x) => x.rotation))).toEqual([0, 180]);
  });

  it("rejects a page outside the document with kind 'page'", async () => {
    const engine = fakeEngine({ numPages: 1 });
    const job = startPdfRender(request(engine, { pageNumber: 2 }));
    await expect(job.promise).rejects.toMatchObject({ kind: "page" });
    const job0 = startPdfRender(request(engine, { pageNumber: 0 }));
    await expect(job0.promise).rejects.toMatchObject({ kind: "page" });
  });

  it("classifies load and render errors", async () => {
    const pw = fakeEngine({
      loadError: Object.assign(new Error("x"), { name: "PasswordException" }),
    });
    await expect(startPdfRender(request(pw)).promise).rejects.toMatchObject({
      name: "PasswordException",
    });
    expect(classifyPdfError(Object.assign(new Error("x"), { name: "PasswordException" }))).toBe(
      "password",
    );
    expect(classifyPdfError(Object.assign(new Error("x"), { name: "InvalidPDFException" }))).toBe(
      "invalid",
    );
    expect(classifyPdfError(new PdfLoadError("unavailable", "HTTP 404"))).toBe("unavailable");
    expect(classifyPdfError(new TypeError("boom"))).toBe("render");
    expect(classifyPdfError("weird")).toBe("render");
    expect(isTransient("unavailable")).toBe(true);
    expect(isTransient("invalid")).toBe(false);
    const broken = fakeEngine({ renderError: new Error("draw failed") });
    const job = startPdfRender(request(broken));
    await expect(job.promise).rejects.toThrow("draw failed");
  });

  it("cancel: pending render cancelled, resolves null, lease released", async () => {
    const engine = fakeEngine({ manualRenders: true });
    const req = request(engine);
    const job = startPdfRender(req);
    await flush();
    expect(engine.docs[0]?.renders).toHaveLength(1);
    job.cancel();
    await expect(job.promise).resolves.toBeNull();
    expect(engine.cancelled).toBe(1);
    // Lease released: with capacity 1 the document can now be evicted.
    const small = new PdfDocumentCache(engine, 1);
    const j1 = startPdfRender({ ...req, cache: small, asset: "h1" });
    await flush();
    j1.cancel();
    await j1.promise;
    const j2 = startPdfRender({ ...req, cache: small, asset: "h2" });
    await flush();
    engine.resolveRenders();
    await j2.promise;
    await flush();
    expect(small.keys()).toEqual(["h2"]);
  });

  it("cancel before the document arrived releases the lease without rendering", async () => {
    const engine = fakeEngine();
    const req = request(engine);
    const job = startPdfRender(req);
    job.cancel();
    await expect(job.promise).resolves.toBeNull();
    await flush();
    expect(engine.docs[0]?.renders ?? []).toHaveLength(0);
  });

  it("nothing visible: no render call, empty canvas", async () => {
    const engine = fakeEngine();
    const r = await startPdfRender(request(engine, { boxWidth: 0 })).promise;
    expect(r?.layout.visible).toBeNull();
    expect(engine.docs[0]?.renders).toHaveLength(0);
  });
});

describe("pdfjsSupported", () => {
  it("requires the modern features pdfjs-dist 6 uses", () => {
    const fake = (over: Record<string, unknown>) =>
      ({
        Map: { prototype: { getOrInsertComputed: () => 0 } },
        Math: { sumPrecise: () => 0 },
        Promise: { withResolvers: () => 0 },
        Worker: function Worker() {},
        ...over,
      }) as unknown as typeof globalThis;
    expect(pdfjsSupported(fake({}))).toBe(true);
    expect(pdfjsSupported(fake({ Map: { prototype: {} } }))).toBe(false);
    expect(pdfjsSupported(fake({ Math: {} }))).toBe(false);
    expect(pdfjsSupported(fake({ Worker: undefined }))).toBe(false);
  });
});
