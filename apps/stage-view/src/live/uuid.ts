// UUID v4 without secure-context APIs (ADR-0009: the stage view and LAN clients run on plain
// HTTP, where `crypto.randomUUID` is unavailable). `crypto.getRandomValues` works in insecure
// contexts; the Math.random fallback only covers environments without Web Crypto at all (IDs only
// need to be unique per session, they are not secrets).

type RandomFill = (bytes: Uint8Array) => void;

const defaultFill: RandomFill = (bytes) => {
  const c = (globalThis as { crypto?: { getRandomValues?: (b: Uint8Array) => Uint8Array } }).crypto;
  if (c?.getRandomValues) {
    c.getRandomValues(bytes);
    return;
  }
  for (let i = 0; i < bytes.length; i++) bytes[i] = Math.floor(Math.random() * 256);
};

/** A random RFC 4122 version 4 UUID in lowercase hex. */
export function uuidV4(fill: RandomFill = defaultFill): string {
  const b = new Uint8Array(16);
  fill(b);
  b[6] = ((b[6] ?? 0) & 0x0f) | 0x40;
  b[8] = ((b[8] ?? 0) & 0x3f) | 0x80;
  const h = Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}
