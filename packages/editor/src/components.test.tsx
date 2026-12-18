import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { legacyVoicePalette } from "@cs/renderer";
import { LyricsEditor } from "./LyricsEditor.js";
import { LyricsToolbar, shortcutLabel } from "./LyricsToolbar.js";
import { CanvasEditor } from "./CanvasEditor.js";
import { CanvasToolbar } from "./CanvasToolbar.js";

describe("LyricsToolbar (static markup)", () => {
  it("is localized and disabled without an editor", () => {
    const html = renderToStaticMarkup(
      <LyricsToolbar editor={null} palette={legacyVoicePalette} locale="de" />,
    );
    expect(html).toContain('aria-label="Textformat"');
    expect(html).toContain("Standardfarbe");
    expect(html).toContain('aria-label="Fett"');
    expect(html).toContain("Akkord");
    expect(html).toContain("Voice 1+2"); // voice names are band data, not translated
    expect(html).not.toContain("Default colour");
    expect(html).toContain("disabled");
  });

  it("shortcut labels per platform", () => {
    expect(shortcutLabel("K", false)).toBe("Ctrl+K");
    expect(shortcutLabel("K", true)).toBe("⌘K");
  });
});

describe("LyricsEditor (server render)", () => {
  it("renders the design canvas at the given scale", () => {
    const html = renderToStaticMarkup(
      <LyricsEditor
        value={{ schema: "cs.page/1", blocks: [{ type: "lyrics", lines: [] }] }}
        palette={legacyVoicePalette}
        scale={0.5}
      />,
    );
    expect(html).toContain("width:750px;height:540px");
    expect(html).toContain("--cs-voice-voice-2:#FFFF00");
  });

  it("refuses to edit an unknown schema version, with a localized message", () => {
    const html = renderToStaticMarkup(
      <LyricsEditor value={{ schema: "cs.page/2", blocks: [] }} palette={[]} locale="fr" />,
    );
    expect(html).toContain("cs.page/2");
    expect(html).toContain("format plus récent");
    expect(html).not.toContain("ProseMirror");
  });
});

describe("CanvasEditor (server render)", () => {
  const HASH = "ab".repeat(32);
  const doc = {
    schema: "cs.page/1",
    blocks: [
      {
        type: "canvas" as const,
        elements: [
          {
            x: 100,
            y: 200,
            w: 400,
            h: 100,
            z: 2,
            kind: {
              type: "text_box" as const,
              lines: [
                { spans: [{ text: "Lantern song", voice: "voice-2", bold: false }], chords: [] },
              ],
            },
          },
          { x: 0, y: 0, w: 300, h: 200, z: 1, kind: { type: "image" as const, asset: HASH } },
        ],
      },
    ],
  };

  it("draws the page with the stage renderer at the given scale", () => {
    const html = renderToStaticMarkup(
      <CanvasEditor value={doc} palette={legacyVoicePalette} scale={0.5} />,
    );
    expect(html).toContain('class="cs-canvas-editor"');
    expect(html).toContain("width:750px;height:540px");
    expect(html).toContain("cs-stage-page"); // StagePage draws the content
    expect(html).toContain("Lantern song");
    expect(html).toContain("color:#FFFF00"); // voice colour as on stage
  });

  it("elements are focusable buttons in stacking order with localized labels", () => {
    const html = renderToStaticMarkup(
      <CanvasEditor value={doc} palette={legacyVoicePalette} scale={0.5} locale="de" />,
    );
    expect(html).toContain('aria-label="Freie Seite"');
    // image (z 1) before the text box (z 2): DOM order = stacking order
    const imageAt = html.indexOf('aria-label="Bild 2"');
    const textAt = html.indexOf('aria-label="Textfeld 1: Lantern song"');
    expect(imageAt).toBeGreaterThan(0);
    expect(textAt).toBeGreaterThan(imageAt);
    expect(html.match(/role="button" tabindex="0"/g)?.length).toBe(2);
    // positions in screen px (canvas px × scale)
    expect(html).toContain("left:50px;top:100px;width:200px;height:50px");
    expect(html).not.toContain("Text box");
  });

  it("an unknown schema version is not editable, with a localized message", () => {
    const html = renderToStaticMarkup(
      <CanvasEditor value={{ schema: "cs.page/2", blocks: [] }} palette={[]} locale="fr" />,
    );
    expect(html).toContain("format plus récent");
    expect(html).not.toContain("cs-canvas-overlay");
  });
});

describe("CanvasToolbar (static markup)", () => {
  it("is localized and disabled without an editor; optional add buttons from the host", () => {
    const html = renderToStaticMarkup(
      <CanvasToolbar
        editor={null}
        palette={legacyVoicePalette}
        locale="de"
        onAddImage={() => {}}
      />,
    );
    expect(html).toContain('role="toolbar"');
    expect(html).toContain("Textfeld");
    expect(html).toContain(">Bild hinzufügen…<");
    expect(html).toContain('title="Bild hinzufügen…"');
    expect(html).not.toContain("PDF-Seite"); // no onAddPdf
    expect(html).toContain("In den Vordergrund");
    expect(html).toContain("Rückgängig");
    expect(html).toContain('aria-pressed="true"'); // snap on by default
    expect(html).not.toContain("Duplicate");
    expect(html.match(/disabled=""/g)?.length).toBeGreaterThan(10);
  });
});
