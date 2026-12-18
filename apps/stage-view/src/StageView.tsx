// The full stage screen: fixed 1920×1080 canvas with the legacy MK1.5 region grid
// (docs/development/legacy-stage-layout.md, binding; reconstruction.html is the approved
// baseline), with the owner's M2.7c change: white lines only *between* regions, none along a
// screen edge.
//
// Geometry (see regionLayout): every region is a tile at the spec's x/y/w/h – the tiles cover
// the screen exactly, without overlap. A tile draws the 2 px line on its top and/or left side only
// where it has a neighbour (y > 0 / x > 0), so each inner line is drawn once and stays where the
// legacy overlapping content-box borders put it (x 1500, 1600, 1740; y 80, 880, 980). Inside the
// tile, the region's content sits at the legacy content box (x + 2, y + 2, w × h), so text and the
// page are placed exactly as in the baseline. That box runs 2 px past the tile's right and bottom
// edge – the pixels legacy covered with the next region's border or lost past the screen edge – and
// the tile clips them deliberately (overflow hidden). Centred one-line fields are fitted to the
// part of the box that stays visible (regionLayout().fitWidthPx).
import type { CSSProperties, ReactNode } from "react";
import type { CanvasElement } from "@cs/contracts";
import {
  ScaledCanvas,
  StagePage,
  fontStack,
  legacyTheme,
  type PdfDocumentCache,
  type StageTheme,
} from "@cs/renderer";
import type { StageViewModel } from "./model.js";
import { useClockText, type Clock } from "./clock.js";
import { FIT_MARGIN_PX, fitFontPx, fitLine, type FittedLine } from "./fit.js";
import { t } from "./i18n.js";

export const SCREEN = { width: 1920, height: 1080 } as const;

/**
 * Region tiles (px, the spec's x/y/w/h; they tile the 1920×1080 screen exactly) and text style per
 * the legacy layout spec. Content boxes: see regionLayout.
 */
export const REGIONS = {
  main: { x: 0, y: 0, w: 1500, h: 1080, fontPx: 42, color: "#FFFFFF" },
  set: { x: 1500, y: 0, w: 420, h: 80, fontPx: 34, color: "#008000" },
  setlist: { x: 1500, y: 80, w: 420, h: 800, fontPx: 34, color: "#FFFFFF" },
  clock: { x: 1500, y: 880, w: 420, h: 100, fontPx: 72, color: "#00FFFF" },
  page: { x: 1500, y: 980, w: 100, h: 100, fontPx: 60, color: "#FF00FF" },
  key: { x: 1600, y: 980, w: 140, h: 100, fontPx: 72, color: "#FFFF00" },
  bpm: { x: 1740, y: 980, w: 180, h: 100, fontPx: 72, color: "#FF0000" },
} as const;

export type RegionName = keyof typeof REGIONS;

/** Lines between regions: 2 px white, as wide as the legacy box borders. */
export const LINE = { px: 2, color: "#FFFFFF" } as const;

/** Every legacy box had a 2 px border on all four sides around its content box. */
const LEGACY_BORDER_PX = 2;

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface RegionLayout {
  /** The tile (border box) on screen. */
  tile: Rect;
  /** Line widths on the tile's top and left side (0 along a screen edge); never right/bottom. */
  borderTop: number;
  borderLeft: number;
  /** The legacy content box on screen (text is centred in it, the page drawn at its origin). */
  content: Rect;
  /** The visible part of the content box (tile minus its lines). */
  visible: Rect;
  /**
   * Usable width (px) for one centred line: the widest span around the content box's centre that
   * stays inside `visible`, minus FIT_MARGIN_PX on each side.
   */
  fitWidthPx: number;
}

/** Geometry of one region (pure; unit-tested against the legacy line positions). */
export function regionLayout(name: RegionName): RegionLayout {
  const r = REGIONS[name];
  const borderTop = r.y > 0 ? LINE.px : 0;
  const borderLeft = r.x > 0 ? LINE.px : 0;
  const content = { x: r.x + LEGACY_BORDER_PX, y: r.y + LEGACY_BORDER_PX, w: r.w, h: r.h };
  const visible = {
    x: r.x + borderLeft,
    y: r.y + borderTop,
    w: r.w - borderLeft,
    h: r.h - borderTop,
  };
  const centre = content.x + content.w / 2;
  const half = Math.min(centre - visible.x, visible.x + visible.w - centre);
  return {
    tile: { x: r.x, y: r.y, w: r.w, h: r.h },
    borderTop,
    borderLeft,
    content,
    visible,
    fitWidthPx: 2 * half - 2 * FIT_MARGIN_PX,
  };
}

/** Current setlist row: yellow on a solid red bar with a 1 px red border (legacy). */
export const CURRENT_ROW = { color: "#FFFF00", background: "#FF0000" } as const;

/**
 * Pause marker (wireframes.md §2: small "PAUSED" marker in the set box). Not in the legacy
 * layout; design (owner to confirm): bold 18 px black on amber, bottom-right corner of the set
 * box, where the short set label line leaves room – visible at a glance, covers no content.
 */
export const PAUSE_MARKER = { fontPx: 18, color: "#000000", background: "#FFA500" } as const;

/**
 * Stale marker (new, M2.7b; design proposal, owner to confirm): shown while the stage view has
 * lost its connection to the stage server, so the band knows the screen may be outdated and
 * the pedal may not work. Same shape as the pause marker but grey, in the top-left corner of
 * the clock box (the clock keeps running locally, the centred time leaves that corner free).
 * Never in the main (lyrics) area; also shown on a black (idle/blackout) screen.
 */
export const STALE_MARKER = {
  fontPx: 18,
  color: "#000000",
  background: "#A0A0A0",
  x: REGIONS.clock.x + 2 + 4,
  y: REGIONS.clock.y + 2,
} as const;

function Region({
  name,
  font,
  centre = true,
  children,
}: {
  name: RegionName;
  font: string;
  centre?: boolean;
  children?: ReactNode;
}) {
  const r = REGIONS[name];
  const g = regionLayout(name);
  const line = (px: number) => (px > 0 ? `${px}px solid ${LINE.color}` : undefined);
  const tile: CSSProperties = {
    position: "absolute",
    left: g.tile.x,
    top: g.tile.y,
    width: g.tile.w,
    height: g.tile.h,
    boxSizing: "border-box",
    borderTop: line(g.borderTop),
    borderLeft: line(g.borderLeft),
    overflow: "hidden",
    background: "#000000",
  };
  const content: CSSProperties = {
    position: "absolute",
    left: g.content.x - g.visible.x,
    top: g.content.y - g.visible.y,
    width: g.content.w,
    height: g.content.h,
    fontFamily: font,
    fontSize: r.fontPx,
    color: r.color,
    display: "flex",
    alignItems: "center",
    ...(centre ? { justifyContent: "center", textAlign: "center" } : {}),
  };
  return (
    <div className={`cs-region cs-region-${name}`} style={tile}>
      <div className="cs-region-content" style={content}>
        {children}
      </div>
    </div>
  );
}

/** The one-line status fields that shrink to fit (owner decision 2026-11-30). */
export type FitField = "page" | "key" | "bpm";

/** Font size of a status field for `text`: legacy size if it fits, else shrunk (fit.ts). */
export function fieldFontPx(name: FitField, text: string): number {
  return fitFontPx(text, REGIONS[name].fontPx, regionLayout(name).fitWidthPx);
}

/** Style of a status field: one line, laid out like the fit model (no kerning, no ligatures). */
function fieldStyle(name: FitField, text: string): CSSProperties {
  return {
    fontSize: fieldFontPx(name, text),
    whiteSpace: "nowrap",
    fontKerning: "none",
    fontVariantLigatures: "none",
  };
}

/**
 * Set box lines (show name, set label; owner decision 2026-12-01, M2.7d): each line stays on one
 * line at the legacy 34 px when it fits into the set box's usable width (regionLayout("set")
 * .fitWidthPx = 412 px), else at the largest whole px that fits, never below this minimum; a text
 * that does not fit even at the minimum is shortened with an ellipsis (last resort, fit.ts fitLine).
 */
export const MIN_SET_FONT_PX = 16;

/** Fitted set box line for `text` (show name or set label). */
export function setLineFit(text: string): FittedLine {
  return fitLine(text, REGIONS.set.fontPx, regionLayout("set").fitWidthPx, MIN_SET_FONT_PX);
}

/**
 * One set box line. The line's block keeps the region's 34 px font (its strut fixes the legacy
 * line height, so a shrunk line never moves the other line or the box's vertical layout); the
 * text sits in an inline span at the fitted size on the same baseline, laid out like the fit
 * model (no wrapping, kerning or ligatures).
 */
function SetLine({ className, text }: { className: string; text: string }) {
  const fit = setLineFit(text);
  return (
    <div className={className} style={{ whiteSpace: "nowrap" }}>
      <span
        style={{
          fontSize: fit.fontPx,
          fontKerning: "none",
          fontVariantLigatures: "none",
        }}
      >
        {fit.text}
      </span>
    </div>
  );
}

/**
 * Setlist titles wrap 4 px narrower than the legacy 420 px (owner decision 2026-12-01, M2.7d):
 * the row (and the red bar of the current row) keeps the full content width, the title gets this
 * horizontal padding, so a wrapped line ends at the latest at the screen edge instead of 2 px
 * past it.
 */
export const SETLIST_TITLE_INSET = { left: 2, right: 2 } as const;

/** Width (px) at which setlist titles wrap. */
export const SETLIST_WRAP_PX =
  REGIONS.setlist.w - SETLIST_TITLE_INSET.left - SETLIST_TITLE_INSET.right;

export interface StageViewProps {
  /** `null` = nothing loaded (idle): black screen. */
  model: StageViewModel | null;
  clock: Clock;
  /** Fixed viewport (tests, visual check); default fills the parent. */
  viewport?: { width: number; height: number } | undefined;
  /** Stage theme (fonts); default the legacy theme with bundled Arimo. */
  theme?: StageTheme | undefined;
  /** Connection to the stage server lost: content may be outdated (stale marker). */
  stale?: boolean | undefined;
  /**
   * Asset hash → URL of its bytes (live: the stage server's `/api/v1/assets/<hash>`; demo: the
   * bundled demo chart). Without it, PDF/image elements are placeholder boxes.
   */
  assetUrl?: ((hash: string) => string) | undefined;
  /**
   * PDF document cache for PDF views (default the renderer's shared cache). The desktop
   * teleprompter (M3.7c) passes a cache that reads asset bytes over its IPC.
   */
  pdfCache?: PdfDocumentCache | undefined;
  /**
   * Renders image / PDF view elements itself (overrides `assetUrl`, passed to `StagePage`). The
   * desktop teleprompter (M3.7c) draws images from verified bytes (its CSP has no `blob:`).
   * The stage itself does not use it.
   */
  renderAsset?: ((element: CanvasElement) => ReactNode) | undefined;
}

export function StageView({
  model,
  clock,
  viewport,
  theme = legacyTheme,
  stale = false,
  assetUrl,
  pdfCache,
  renderAsset,
}: StageViewProps) {
  return (
    <ScaledCanvas width={SCREEN.width} height={SCREEN.height} viewport={viewport}>
      <div
        className="cs-stage-view"
        data-blackout={model?.blackout ? "true" : undefined}
        data-stale={stale ? "true" : undefined}
        style={{
          position: "relative",
          width: SCREEN.width,
          height: SCREEN.height,
          overflow: "hidden",
          background: "#000000",
        }}
      >
        {/* Blackout (ADR-0006): whole screen black, nothing else rendered. */}
        {model && !model.blackout && (
          <Grid
            model={model}
            clock={clock}
            theme={theme}
            assetUrl={assetUrl}
            pdfCache={pdfCache}
            renderAsset={renderAsset}
          />
        )}
        {stale && (
          <div
            className="cs-stale-marker"
            style={{
              position: "absolute",
              left: STALE_MARKER.x,
              top: STALE_MARKER.y,
              padding: "0 6px",
              fontFamily: fontStack(theme.fontFamily, theme.fallbackFonts),
              fontSize: STALE_MARKER.fontPx,
              lineHeight: "22px",
              fontWeight: 700,
              color: STALE_MARKER.color,
              background: STALE_MARKER.background,
            }}
          >
            {t(model?.locale ?? "en", "offline")}
          </div>
        )}
      </div>
    </ScaledCanvas>
  );
}

function Grid({
  model,
  clock,
  theme,
  assetUrl,
  pdfCache,
  renderAsset,
}: {
  model: StageViewModel;
  clock: Clock;
  theme: StageTheme;
  assetUrl: ((hash: string) => string) | undefined;
  pdfCache: PdfDocumentCache | undefined;
  renderAsset: ((element: CanvasElement) => ReactNode) | undefined;
}) {
  const time = useClockText(clock);
  const font = fontStack(theme.fontFamily, theme.fallbackFonts);
  return (
    <>
      <Region name="main" font={font} centre={false}>
        {model.page && (
          <StagePage
            document={model.page.document}
            style={model.page.style}
            design={model.page.design}
            voices={model.voices}
            theme={theme}
            assetUrl={assetUrl}
            pdfCache={pdfCache}
            renderAsset={renderAsset}
            locale={model.locale}
          />
        )}
      </Region>
      <Region name="set" font={font}>
        <div className="cs-set-lines">
          <SetLine className="cs-show-name" text={model.showName} />
          <SetLine className="cs-set-label" text={model.setLabel} />
        </div>
        {model.phase === "paused" && (
          <div
            className="cs-pause-marker"
            style={{
              position: "absolute",
              right: 4,
              bottom: 2,
              padding: "0 6px",
              fontSize: PAUSE_MARKER.fontPx,
              lineHeight: "22px",
              fontWeight: 700,
              color: PAUSE_MARKER.color,
              background: PAUSE_MARKER.background,
            }}
          >
            {t(model.locale, "paused")}
          </div>
        )}
      </Region>
      <Region name="setlist" font={font}>
        <div className="cs-setlist" style={{ width: "100%" }}>
          {model.setlist.map((row) => (
            <div
              key={row.index}
              className={row.current ? "cs-entry cs-entry-current" : "cs-entry"}
              data-index={row.index}
              style={{
                paddingLeft: SETLIST_TITLE_INSET.left,
                paddingRight: SETLIST_TITLE_INSET.right,
                ...(row.current
                  ? {
                      color: CURRENT_ROW.color,
                      background: CURRENT_ROW.background,
                      border: `1px solid ${CURRENT_ROW.background}`,
                    }
                  : {}),
              }}
            >
              {row.title}
            </div>
          ))}
        </div>
      </Region>
      <Region name="clock" font={font}>
        <div className="cs-clock">{time}</div>
      </Region>
      <Region name="page" font={font}>
        <div className="cs-page-label" style={fieldStyle("page", model.pageLabel)}>
          {model.pageLabel}
        </div>
      </Region>
      <Region name="key" font={font}>
        <div className="cs-key" style={fieldStyle("key", model.key)}>
          {model.key}
        </div>
      </Region>
      <Region name="bpm" font={font}>
        <div className="cs-bpm" style={fieldStyle("bpm", model.bpm)}>
          {model.bpm}
        </div>
      </Region>
    </>
  );
}
