/// <reference types="vite/client" />
import { describe, expect, it } from "vitest";
import { blockContextMenu } from "./contextMenu.js";
import stage from "../main.tsx?raw";
import admin from "../admin/main.tsx?raw";

const contextMenu = () => new Event("contextmenu", { cancelable: true });

describe("blockContextMenu", () => {
  it("prevents the context menu until detached", () => {
    const target = new EventTarget();
    const detach = blockContextMenu(target);
    const e1 = contextMenu();
    target.dispatchEvent(e1);
    expect(e1.defaultPrevented).toBe(true);
    detach();
    const e2 = contextMenu();
    target.dispatchEvent(e2);
    expect(e2.defaultPrevented).toBe(false);
  });

  it("is wired for the whole stage view (live and demo) but not the admin page", () => {
    // Entry wiring needs a browser (checked for real by the visual check and the smoke test);
    // here: the stage entry installs it on window before rendering either mode, the admin not.
    const call = stage.indexOf("blockContextMenu(window);");
    expect(call).toBeGreaterThan(0);
    expect(call).toBeLessThan(stage.indexOf("createRoot(root).render("));
    expect(admin).not.toMatch(/contextmenu|blockContextMenu/i);
  });
});
