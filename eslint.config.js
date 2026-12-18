// Flat ESLint config for the npm workspace (ADR-0004).
import js from "@eslint/js";
import tseslint from "typescript-eslint";

export default tseslint.config(
  {
    ignores: ["**/dist/**", "**/node_modules/**", "**/target/**", "prototypes/**"],
  },
  js.configs.recommended,
  ...tseslint.configs.strict,
  {
    rules: {
      // Allow omitting properties via rest destructuring (`const { a: _a, ...rest } = obj`).
      "@typescript-eslint/no-unused-vars": [
        "error",
        { ignoreRestSiblings: true, varsIgnorePattern: "^_", argsIgnorePattern: "^_" },
      ],
    },
  },
  {
    // Node scripts and config files (no extra `globals` dependency for a handful of names).
    files: ["scripts/**/*.mjs", "*.config.js"],
    languageOptions: {
      globals: { process: "readonly", console: "readonly", performance: "readonly" },
    },
  },
);
