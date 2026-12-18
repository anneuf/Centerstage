// "Review changes" screens (M4.6): static render of the dialog with start data, every language;
// the sync status bar's button text.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { LOCALES, t } from "./i18n.js";
import type { DesktopApi } from "./ipc.js";
import { item, list, removal, version } from "./reviewFixtures.js";
import { ReviewDialog } from "./reviewScreens.js";

const never = () => new Promise<never>(() => undefined);
const pending = new Proxy({}, { get: () => never }) as DesktopApi;
const band = { id: "b1", name: "Synthetic Band", keyNotation: "english" as const };

function render(locale: (typeof LOCALES)[number], initial?: ReturnType<typeof list>) {
  return renderToStaticMarkup(
    <ReviewDialog
      api={pending}
      locale={locale}
      band={band}
      onClose={() => undefined}
      {...(initial === undefined ? {} : { initial })}
    />,
  );
}

const text = (html: string) => html.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");

describe("review dialog", () => {
  it("shows each item with names, field, both versions, who and when, and what is in use", () => {
    const html = render("en", list());
    const plain = text(html);
    expect(plain).toContain("Review changes – Synthetic Band");
    expect(plain).toContain("Synthetic Song One");
    expect(plain).toContain("What differs: title");
    expect(plain).toContain("Your version");
    expect(plain).toContain("Their version");
    expect(plain).toContain("Alex, ");
    expect(plain).toContain("Sam, ");
    expect(plain).toContain("Synthetic Song 1");
    expect(plain.match(/In use now/g)).toHaveLength(1);
    expect(html).toContain('aria-label="Keep my version of “Synthetic Song One”"');
    expect(html).toContain("Keep both");
    expect(plain).toContain("Name for the copy (optional)");
  });

  it("offers keep both only when it is possible, and a copy name only for named records", () => {
    const html = render(
      "en",
      list({
        versions: [
          item({ canKeepBoth: false, id: "b".repeat(64) }),
          item({ recordType: "page", id: "c".repeat(64), name: "P" }),
        ],
      }),
    );
    expect(html.match(/Keep both versions of/g)).toHaveLength(1);
    expect(text(html)).not.toContain("Name for the copy");
  });

  it("calls a version made by someone else just the version in use here", () => {
    const html = render(
      "en",
      list({
        versions: [item({ mineIsOwn: false, theirs: version({ by: null, atMs: null }) })],
      }),
    );
    expect(text(html)).toContain("Version in use here");
    expect(text(html)).toContain("Other version");
    expect(text(html)).toContain("Author unknown");
  });

  it("shows who removed what and when, counts, named items and both choices", () => {
    const html = render("en", list({ versions: [], removals: removal() }));
    const plain = text(html);
    expect(plain).toContain("Sam removed 4 items from the band on ");
    expect(plain).toContain("Songs 3 of 6");
    expect(plain).toContain("Sets 1 of 2");
    expect(plain).toContain("Synthetic Set");
    expect(plain).toContain("Accept the removal");
    expect(plain).toContain("They go to the trash here too");
    expect(plain).toContain("Restore them");
    expect(plain).not.toContain("Different versions");
  });

  it("lists at most 20 named items and says how many more", () => {
    const records = Array.from({ length: 23 }, (_, i) => ({
      recordType: "song",
      recordId: `s${i}`,
      name: `Synthetic Song ${i}`,
    }));
    const plain = text(render("en", list({ versions: [], removals: removal({ records }) })));
    expect(plain).toContain("Synthetic Song 19");
    expect(plain).not.toContain("Synthetic Song 20 ");
    expect(plain).toContain("and 3 more");
  });

  it("says that a decision about removals waits for the next synchronization", () => {
    const plain = text(
      render("en", list({ versions: [], removals: removal({ decision: "restore" }) })),
    );
    expect(plain).toContain("You chose to restore them. The next synchronization carries it out.");
  });

  it("says when nothing is left to review", () => {
    expect(text(render("en", list({ versions: [], removals: null })))).toContain(
      "Nothing to review. Everything is up to date.",
    );
  });

  it("renders in every language without leaked placeholders or keys", () => {
    for (const l of LOCALES) {
      const html = render(
        l,
        list({
          versions: [item(), item({ id: "d".repeat(64), mineIsOwn: false })],
          removals: removal(),
        }),
      );
      const plain = text(html);
      expect(plain, l).not.toMatch(/\{\w+\}/);
      expect(plain, l).not.toMatch(/\breview\.\w+/);
      expect(plain, l).toContain(t(l, "review.keepMine"));
      expect(plain, l).toContain(t(l, "review.removals.accept"));
    }
  });
});
