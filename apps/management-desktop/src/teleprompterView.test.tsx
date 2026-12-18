import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { LOCALES } from "./i18n.js";
import type { ShowRow } from "./ipc.js";
import {
  CloseShowDialog,
  EndShowDialog,
  GotoDialog,
  OpenShowDialog,
} from "./teleprompterDialogs.js";
import type { GotoSet } from "./teleprompterModel.js";
import type { TeleprompterApi } from "./teleprompterIpc.js";
import { Banner, EndedOverlay, ShowPicker, TeleprompterWindow } from "./teleprompterView.js";

const noop = () => undefined;
const never = () => new Promise<never>(() => undefined);

/** An API whose calls never answer: the first render before any state arrived. */
const pending: TeleprompterApi = {
  teleprompterState: never,
  teleprompterOpen: never,
  teleprompterApply: never,
  teleprompterSnapshot: never,
  teleprompterAssetBytes: never,
  teleprompterCheck: never,
  teleprompterReload: never,
  teleprompterClose: never,
  teleprompterFullscreen: never,
  teleprompterPersonalLayer: never,
  showList: never,
};

const show: ShowRow = {
  id: "sh1",
  name: "Synthetic Summer Show",
  date: "2026-12-31",
  venue: "Synthetic Hall",
  setCount: 2,
  duration: { knownS: 0, unknownCount: 0 },
};

/** No `{placeholder}` and no raw `tp.` key leaked into visible text. */
function expectNoLeaks(html: string, what: string) {
  const text = html.replace(/<[^>]+>/g, " ");
  expect(text, what).not.toMatch(/\{\w+\}/);
  expect(text, what).not.toMatch(/\btp\.\w+/);
}

describe("teleprompter window", () => {
  it("renders a labelled toolbar and the loading state before the first answer", () => {
    for (const locale of LOCALES) {
      const html = renderToStaticMarkup(
        <TeleprompterWindow api={pending} bandId="b1" locale={locale} />,
      );
      expect(html).toContain('role="toolbar"');
      expect(html).toContain('class="tp-status"');
      expectNoLeaks(html, locale);
    }
    const en = renderToStaticMarkup(<TeleprompterWindow api={pending} bandId="b1" locale="en" />);
    expect(en).toContain("Loading…");
    // Nothing to navigate or close before a show is known.
    expect(en).not.toContain("tp-close");
  });

  it("lists shows to open with named buttons", () => {
    const html = renderToStaticMarkup(
      <ShowPicker
        locale="en"
        title="No show is open"
        lines={["Choose a show."]}
        shows={[show]}
        busy={false}
        onOpen={noop}
        className="tp-idle"
      />,
    );
    expect(html).toContain('aria-labelledby="tp-picker-title"');
    expect(html).toContain("Synthetic Summer Show");
    expect(html).toContain("2026-12-31 · Synthetic Hall");
    expect(html).toContain('aria-label="Open “Synthetic Summer Show” in the teleprompter"');
    const empty = renderToStaticMarkup(
      <ShowPicker
        locale="de"
        title="t"
        lines={[]}
        shows={[]}
        busy={false}
        onOpen={noop}
        className="tp-idle"
      />,
    );
    expectNoLeaks(empty, "empty");
    expect(empty).not.toContain("tp-shows");
  });

  it("shows one-line banners with inline actions and a details toggle", () => {
    const html = renderToStaticMarkup(
      <Banner locale="en" kind="warning" text={{ summary: "one", details: ["two", "three"] }}>
        <button type="button">act</button>
      </Banner>,
    );
    expect(html).toContain('class="notice notice-warning tp-banner"');
    expect(html).toContain('<p class="tp-banner-summary" title="one">one</p>');
    expect(html).toMatch(
      /<button type="button" class="tp-banner-toggle" aria-expanded="false" aria-controls="([^"]+)">Details<\/button><button type="button">act<\/button>/,
    );
    const id = /aria-controls="([^"]+)"/.exec(html)?.[1];
    expect(html).toContain(
      `<div id="${id}" class="tp-banner-details" hidden=""><p>two</p><p>three</p>`,
    );
    const plain = renderToStaticMarkup(
      <Banner locale="de" kind="info" text={{ summary: "only", details: [] }} />,
    );
    expect(plain).not.toContain("tp-banner-toggle");
    expect(plain).not.toContain("tp-banner-actions");
  });
});

describe("show ended overlay (M3.7e)", () => {
  it("says the show ended and offers Close show in every locale", () => {
    const en = renderToStaticMarkup(
      <EndedOverlay locale="en" showName="Synthetic Summer Show" onClose={noop} />,
    );
    expect(en).toContain('<section class="tp-ended" aria-labelledby="tp-ended-title">');
    expect(en).toContain('<h2 id="tp-ended-title" role="status">Show ended</h2>');
    expect(en).toContain("“Synthetic Summer Show” has ended.");
    expect(en).toContain(
      '<button type="button" class="danger tp-ended-close">Close show…</button>',
    );
    for (const locale of LOCALES) {
      const html = renderToStaticMarkup(
        <EndedOverlay locale={locale} showName="Synthetic Summer Show" onClose={noop} />,
      );
      expect(html).toContain("Synthetic Summer Show");
      expectNoLeaks(html, locale);
    }
  });
});

describe("teleprompter dialogs", () => {
  it("asks before replacing a running show; cancel is the default", () => {
    const html = renderToStaticMarkup(
      <OpenShowDialog
        locale="en"
        choice={{ kind: "confirmOther", current: "Synthetic Summer Show", phase: "live" }}
        showName="Synthetic Winter Show"
        busy={false}
        onOpen={noop}
        onContinue={noop}
        onCancel={noop}
      />,
    );
    expect(html).toContain('role="alertdialog"');
    expect(html).toContain("Replace the show in the teleprompter?");
    expect(html).toMatch(/<button type="button" autofocus="">Cancel<\/button>/i);
    expect(html).toContain('class="danger">Open “Synthetic Winter Show”</button>');
  });

  it("offers to continue the same show by default", () => {
    const html = renderToStaticMarkup(
      <OpenShowDialog
        locale="en"
        choice={{ kind: "confirmSame", phase: "paused" }}
        showName="Synthetic Summer Show"
        busy={false}
        onOpen={noop}
        onContinue={noop}
        onCancel={noop}
      />,
    );
    expect(html).toContain("This show is already open");
    expect(html).toMatch(/class="primary" autofocus="">Continue where it is<\/button>/i);
    expect(html).toContain("Start from the first page");
  });

  it("confirms closing the show in every locale", () => {
    for (const locale of LOCALES) {
      const html = renderToStaticMarkup(
        <CloseShowDialog
          locale={locale}
          showName="Synthetic Summer Show"
          busy={false}
          onConfirm={noop}
          onCancel={noop}
        />,
      );
      expect(html).toContain('role="alertdialog"');
      expect(html).toContain("Synthetic Summer Show");
      expect(html).toContain('class="danger"');
      expectNoLeaks(html, locale);
    }
  });

  it("asks before ending the show; cancel is the default", () => {
    for (const locale of LOCALES) {
      const html = renderToStaticMarkup(
        <EndShowDialog
          locale={locale}
          showName="Synthetic Summer Show"
          busy={false}
          onConfirm={noop}
          onCancel={noop}
        />,
      );
      expect(html).toContain('role="alertdialog"');
      expect(html).toContain("Synthetic Summer Show");
      expect(html).toMatch(
        /<button type="button" autofocus="">[^<]+<\/button><button type="button" class="danger">/i,
      );
      expectNoLeaks(html, locale);
    }
  });

  const sets: GotoSet[] = [
    {
      setIndex: 0,
      label: "Set 1",
      current: true,
      entries: [
        { entryId: "e1", title: "Synthetic One", number: 1, current: false },
        { entryId: "e2", title: "Synthetic Two", number: 2, current: true },
      ],
    },
    {
      setIndex: 1,
      label: "Encore",
      current: false,
      entries: [{ entryId: null, title: "No songs (empty page)", number: 1, current: false }],
    },
  ];

  it("lists the songs by set with the current one marked and focused", () => {
    const html = renderToStaticMarkup(
      <GotoDialog
        locale="en"
        sets={sets}
        blackout={false}
        onGoto={noop}
        onStartSet={noop}
        onCancel={noop}
      />,
    );
    expect(html).toContain("Go to a song");
    expect(html).toContain('aria-label="Start “Encore” from its first song"');
    expect(html).toMatch(
      /class="tp-goto-song current" aria-current="true" aria-label="Go to 2\. “Synthetic Two” \(Set 1\)" autofocus="">/i,
    );
    expect(html).toContain('<span class="badge tp-goto-now">now</span>');
    expect(html).toContain('aria-label="Go to 1. “No songs (empty page)” (Encore)"');
    expect(html.match(/aria-current="true"/g)).toHaveLength(1);
    expect(html).not.toContain('disabled=""');
    for (const locale of LOCALES) {
      expectNoLeaks(
        renderToStaticMarkup(
          <GotoDialog
            locale={locale}
            sets={sets}
            blackout={false}
            onGoto={noop}
            onStartSet={noop}
            onCancel={noop}
          />,
        ),
        locale,
      );
    }
  });

  it("disables every jump during a blackout and says why", () => {
    const html = renderToStaticMarkup(
      <GotoDialog
        locale="en"
        sets={sets}
        blackout
        onGoto={noop}
        onStartSet={noop}
        onCancel={noop}
      />,
    );
    expect(html).toContain("The screen is dark. Turn it on first, then choose a song.");
    expect(html.match(/class="tp-goto-(song|start-set)[^"]*"[^>]*disabled=""/g)).toHaveLength(5);
    expect(html).toMatch(/<button type="button" autofocus="">Close<\/button>/i);
  });
});
