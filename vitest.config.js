// Vitest for the npm workspace. M0 prototypes are throwaway code with their own setup.
import { configDefaults, defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    exclude: [...configDefaults.exclude, "prototypes/**", "**/target/**", "**/dist/**"],
  },
});
