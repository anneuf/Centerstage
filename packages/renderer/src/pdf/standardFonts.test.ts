import { describe, expect, it } from "vitest";
import { STANDARD_FONT_SUBSTITUTES, binaryDataFactory, standardFontFile } from "./standardFonts.js";

const urls = {
  cMapUrl: "http://box/pdfjs/cmaps/",
  standardFontDataUrl: "http://box/pdfjs/standard_fonts/",
  wasmUrl: "http://box/pdfjs/wasm/",
};

function fakeFetch(status = 200) {
  const seen: string[] = [];
  const impl = (input: string | URL | Request) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    seen.push(url);
    return Promise.resolve(new Response(new Uint8Array([1, 2, 3]), { status }));
  };
  return { seen, impl: impl as typeof fetch };
}

describe("standard font substitutes", () => {
  it("map every Liberation Sans style to Arimo, other files unchanged", () => {
    expect(standardFontFile("LiberationSans-Regular.ttf")).toBe("Arimo-Regular.ttf");
    expect(standardFontFile("LiberationSans-Bold.ttf")).toBe("Arimo-Bold.ttf");
    expect(standardFontFile("LiberationSans-Italic.ttf")).toBe("Arimo-Italic.ttf");
    expect(standardFontFile("LiberationSans-BoldItalic.ttf")).toBe("Arimo-BoldItalic.ttf");
    expect(standardFontFile("FoxitSerif.pfb")).toBe("FoxitSerif.pfb");
    expect(Object.isFrozen(STANDARD_FONT_SUBSTITUTES)).toBe(true);
  });

  it("the BinaryDataFactory redirects font requests and passes cMaps/wasm through", async () => {
    const f = fakeFetch();
    const Factory = binaryDataFactory(() => f.impl);
    const factory = new Factory(urls);
    const data = await factory.fetch({
      kind: "standardFontDataUrl",
      filename: "LiberationSans-Bold.ttf",
    });
    expect([...data]).toEqual([1, 2, 3]);
    await factory.fetch({ kind: "standardFontDataUrl", filename: "FoxitFixed.pfb" });
    await factory.fetch({ kind: "cMapUrl", filename: "LiberationSans-Bold.ttf" }); // not a font
    await factory.fetch({ kind: "wasmUrl", filename: "openjpeg.wasm" });
    expect(f.seen).toEqual([
      "http://box/pdfjs/standard_fonts/Arimo-Bold.ttf",
      "http://box/pdfjs/standard_fonts/FoxitFixed.pfb",
      "http://box/pdfjs/cmaps/LiberationSans-Bold.ttf",
      "http://box/pdfjs/wasm/openjpeg.wasm",
    ]);
  });

  it("reports HTTP errors and missing URLs (pdf.js then logs and draws without the file)", async () => {
    const Factory = binaryDataFactory(() => fakeFetch(404).impl);
    await expect(
      new Factory(urls).fetch({ kind: "standardFontDataUrl", filename: "Arimo-Regular.ttf" }),
    ).rejects.toThrow(/HTTP 404/);
    await expect(
      new Factory({}).fetch({ kind: "wasmUrl", filename: "openjpeg.wasm" }),
    ).rejects.toThrow(/not configured/);
  });
});
