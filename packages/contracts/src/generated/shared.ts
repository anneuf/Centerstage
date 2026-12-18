// Generated from the Rust domain types (crates/cs-domain) by scripts/gen-contracts.mjs.
// Do not edit: change the Rust types and run `npm run contracts:gen`.
// Source: definitions shared by packages/contracts/schema/*.schema.json

/**
 * ArrangementId: UUID (v7 for new records) in canonical lowercase hyphenated form.
 */
export type ArrangementId = string;

/**
 * SHA-256 of the asset bytes as 64 lowercase hex characters.
 */
export type AssetHash = string;

/**
 * Validated asset type (serialized as the MIME type string).
 */
export type AssetMime = "application/pdf" | "image/png" | "image/jpeg" | "font/woff2";

/**
 * BandId: UUID (v7 for new records) in canonical lowercase hyphenated form.
 */
export type BandId = string;

/**
 * Band-wide settings.
 */
export interface BandSettings {
  key_notation?: KeyNotation;
  locale: Locale;
  voice_palette: Voice[];
}

/**
 * A document block.
 */
export type Block =
  | {
      lines: Line[];
      type: "lyrics";
    }
  | {
      elements: CanvasElement[];
      type: "canvas";
    };

/**
 * Tempo in beats per minute, 20-400 with at most two fractional digits (stored exactly as hundredths). Whole values are written as integers (`128`), others as decimals (`92.5`).
 */
export type Bpm = number;

/**
 * A positioned element on a canvas page, in canvas pixels.
 */
export interface CanvasElement {
  h: number;
  kind: ElementKind;
  w: number;
  x: number;
  y: number;
  /**
   * Stacking order; higher is in front.
   */
  z: number;
}

/**
 * Virtual design canvas in pixels; the renderer scales it uniformly (no reflow).
 */
export interface CanvasSize {
  height: number;
  width: number;
}

/**
 * A chord label anchored above the character at `at`.
 */
export interface Chord {
  /**
   * UTF-16 code unit offset into the line text (0 ..= length).
   */
  at: number;
  /**
   * Chord symbol, e.g. `Am7`, `G/B`; non-empty, no whitespace.
   */
  symbol: string;
}

/**
 * Content of a canvas element.
 */
export type ElementKind =
  | {
      lines: Line[];
      type: "text_box";
    }
  | {
      asset: AssetHash;
      type: "image";
    }
  | (PdfView & {
      type: "pdf_view";
    });

/**
 * One account of a member at a Git host (ADR-0019 §3.4). `user_id` is authoritative (logins
 * can be renamed); `login` is the name at the time it was recorded. Each `(host, user_id)`
 * appears at most once per member.
 */
export interface HostAccount {
  /**
   * Normalised host address, e.g. `https://git.example.org` (`https://`, lowercase host,
   * no trailing slash).
   */
  host: string;
  /**
   * The account's login (user name) at the host.
   */
  login: string;
  /**
   * The account's numeric ID at the host.
   */
  user_id: number;
}

/**
 * How keys are shown and typed on the band's devices, incl. the stage display (ADR-0018).
 * Keys are stored in English notation regardless. **Omitted when `english`** and read as
 * `english` when missing, so records, repositories and snapshots written before ADR-0018
 * keep their bytes and content hashes.
 */
export type KeyNotation = "english" | "german";

/**
 * Page layout (serialized as `"flow"` / `"canvas"`).
 */
export type Layout = "flow" | "canvas";

/**
 * One explicit line (never wrapped by the renderer).
 */
export interface Line {
  /**
   * Sorted by `at`, at most one chord per anchor.
   */
  chords: Chord[];
  spans: Span[];
}

/**
 * Default UI language for new devices of the band (ADR-0016). Serialized as the lowercase
 * ISO 639-1 code. `fr`, `it` and `es` were added after `en`/`de`; readers that only know
 * `en`/`de` reject them.
 */
export type Locale = "en" | "de" | "fr" | "it" | "es";

/**
 * MemberId: UUID (v7 for new records) in canonical lowercase hyphenated form.
 */
export type MemberId = string;

/**
 * Exactly one band-level role per member (owner decision, 2026-11-29).
 */
export type MemberRole = "admin" | "editor" | "member";

/**
 * Major or minor (serialized as `"major"` / `"minor"`).
 */
export type Mode = "major" | "minor";

/**
 * A musical key, e.g. E minor (contract: `{"tonic": "E", "mode": "minor"}`).
 */
export interface MusicalKey {
  mode: Mode;
  tonic: Note;
}

/**
 * A note spelled as letter + accidental. Output is always English with `#` or `b` (`C`, `F#`, `Bb`); input also accepts `♯`/`♭`. German `H` is converted on input parsing, never stored.
 */
export type Note = string;

/**
 * A versioned page document.
 */
export interface PageDocument {
  blocks: Block[];
  /**
   * Always [`PAGE_SCHEMA_V1`] in this version.
   */
  schema: string;
}

/**
 * PageId: UUID (v7 for new records) in canonical lowercase hyphenated form.
 */
export type PageId = string;

/**
 * Text and background defaults of a page.
 */
export interface PageStyle {
  background: Rgb;
  font_family: string;
  font_size_px: number;
  /**
   * Explicit line height; `None` = the font's natural line height (from the metrics).
   */
  line_height_px?: number | null;
}

/**
 * How a PDF page is fitted into its frame.
 */
export type PdfFit = "width" | "page";

/**
 * A view onto pages of a PDF asset. Several `pdf_pages` = local sub-navigation on one stage
 * page (never moves the global position).
 */
export interface PdfView {
  asset: AssetHash;
  fit: PdfFit;
  /**
   * 1-based PDF page numbers, non-empty.
   */
  pdf_pages: number[];
  rotation: Rotation;
  /**
   * 25–400.
   */
  zoom_percent: number;
}

/**
 * The personal content itself.
 */
export type PersonalBody =
  | {
      content: PageDocument;
      type: "richtext";
    }
  | {
      content: string;
      type: "chordpro";
    }
  | {
      content: PageDocument;
      type: "canvas";
    }
  | {
      content: PdfView;
      type: "pdf_view";
    };

/**
 * PersonalContentId: UUID (v7 for new records) in canonical lowercase hyphenated form.
 */
export type PersonalContentId = string;

/**
 * What a personal content record applies to.
 */
export type PersonalScope =
  | {
      page_id: PageId;
      type: "page";
    }
  | {
      type: "song";
    };

/**
 * sRGB colour `#RRGGBB`. Written uppercase; input hex digits are case-insensitive.
 */
export type Rgb = string;

/**
 * Clockwise rotation of a PDF view in degrees.
 */
export type Rotation = 0 | 90 | 180 | 270;

/**
 * One song slot in a set.
 */
export interface SetEntry {
  /**
   * `None` = the song's default arrangement.
   */
  arrangement_id?: ArrangementId | null;
  bpm_override?: Bpm | null;
  id: SetEntryId;
  key_override?: MusicalKey | null;
  note?: string | null;
  song_id: SongId;
}

/**
 * SetEntryId: UUID (v7 for new records) in canonical lowercase hyphenated form.
 */
export type SetEntryId = string;

/**
 * SetId: UUID (v7 for new records) in canonical lowercase hyphenated form.
 */
export type SetId = string;

/**
 * Calendar date `YYYY-MM-DD`, years 0001-9999; the day must exist in the month.
 */
export type ShowDate = string;

/**
 * ShowId: UUID (v7 for new records) in canonical lowercase hyphenated form.
 */
export type ShowId = string;

/**
 * One set slot in a show.
 */
export interface ShowSetEntry {
  id: ShowSetEntryId;
  /**
   * e.g. "Set 1", "Encore".
   */
  label?: string | null;
  set_id: SetId;
}

/**
 * ShowSetEntryId: UUID (v7 for new records) in canonical lowercase hyphenated form.
 */
export type ShowSetEntryId = string;

/**
 * SongId: UUID (v7 for new records) in canonical lowercase hyphenated form.
 */
export type SongId = string;

/**
 * A run of text with one style.
 */
export interface Span {
  bold: boolean;
  text: string;
  /**
   * Voice from the band palette (text colour); `None` = page default colour.
   */
  voice?: VoiceId | null;
}

/**
 * Time signature `n/m`: beats 1-32, note value 1, 2, 4, 8, 16 or 32, no leading zeros or spaces.
 */
export type TimeSignature = string;

/**
 * One voice of the palette (a singer/part), shown as a text colour on pages.
 */
export interface Voice {
  color: Rgb;
  id: VoiceId;
  name: string;
}

/**
 * Stable voice slug from the band palette: 1-32 characters a-z, 0-9, `-`.
 */
export type VoiceId = string;
