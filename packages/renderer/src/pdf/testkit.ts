// Test helpers: a fake PDF engine (no pdf.js, no canvas) for the cache, render job and view.
import type {
  PdfDocumentLike,
  PdfEngine,
  PdfPageLike,
  PdfPageRenderParams,
  PdfRenderTaskLike,
} from "./engine.js";

export interface FakeDoc extends PdfDocumentLike {
  destroyed: boolean;
  renders: PdfPageRenderParams[];
}

export interface FakeEngineOptions {
  numPages?: number;
  pageWidth?: number;
  pageHeight?: number;
  /** The page's own /Rotate. */
  rotate?: number;
  /** Rejects `load` with this error. */
  loadError?: unknown;
  /** Rejects every render with this error. */
  renderError?: unknown;
  /** Renders stay pending until `resolveRenders()` (cancel rejects them). */
  manualRenders?: boolean;
}

export interface FakeEngine extends PdfEngine {
  loads: string[];
  docs: FakeDoc[];
  cancelled: number;
  options: FakeEngineOptions;
  resolveRenders(): void;
}

export function fakeEngine(options: FakeEngineOptions = {}): FakeEngine {
  const pending: (() => void)[] = [];
  const engine: FakeEngine = {
    loads: [],
    docs: [],
    cancelled: 0,
    options,
    resolveRenders() {
      for (const r of pending.splice(0)) r();
    },
    async load(url) {
      engine.loads.push(url);
      await Promise.resolve();
      if (engine.options.loadError !== undefined) throw engine.options.loadError;
      const doc: FakeDoc = {
        numPages: engine.options.numPages ?? 3,
        destroyed: false,
        renders: [],
        async getPage(): Promise<PdfPageLike> {
          await Promise.resolve();
          return {
            rotate: engine.options.rotate ?? 0,
            size: () => ({
              width: engine.options.pageWidth ?? 595,
              height: engine.options.pageHeight ?? 842,
            }),
            render(params): PdfRenderTaskLike {
              doc.renders.push(params);
              let reject: (e: unknown) => void = () => undefined;
              const promise = new Promise<void>((res, rej) => {
                reject = rej;
                if (engine.options.renderError !== undefined)
                  rej(engine.options.renderError as Error);
                else if (engine.options.manualRenders) pending.push(res);
                else res();
              });
              return {
                promise,
                cancel() {
                  engine.cancelled++;
                  reject(
                    Object.assign(new Error("cancelled"), { name: "RenderingCancelledException" }),
                  );
                },
              };
            },
          };
        },
        async destroy() {
          doc.destroyed = true;
        },
      };
      engine.docs.push(doc);
      return doc;
    },
  };
  return engine;
}

/** A canvas stand-in with the properties the render job sets. */
export function fakeCanvas(): HTMLCanvasElement {
  return { width: 0, height: 0, style: {} } as unknown as HTMLCanvasElement;
}

/** Lets pending promise callbacks run. */
export async function flush(times = 10): Promise<void> {
  for (let i = 0; i < times; i++) await Promise.resolve();
}
