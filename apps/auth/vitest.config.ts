import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: ["tests/**/*.test.ts", "tests/**/*.test.tsx"],
    // Integration tests talk to one Postgres. Each file isolates itself in its
    // own schema, so files may run together, but a single file's tests share
    // that schema and must not race each other.
    fileParallelism: true,
    sequence: { concurrent: false },
    testTimeout: 30_000,
    hookTimeout: 30_000,
  },
  // React Email templates are TSX; oxc is vitest 5's transformer.
  oxc: { jsx: { runtime: "automatic" } },
});
