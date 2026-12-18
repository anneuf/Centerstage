// Minimal typing for the pngjs calls used by the browser tests (avoids an extra @types package).
declare module "pngjs" {
  export class PNG {
    constructor(opts: { width: number; height: number });
    width: number;
    height: number;
    data: Buffer;
    static sync: { read(buf: Buffer): PNG; write(png: PNG): Buffer };
  }
}
