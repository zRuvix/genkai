import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { viteSingleFile } from "vite-plugin-singlefile";

// Builds one self-contained HTML file (JS, CSS and fonts inlined) that the Rust binary embeds.
export default defineConfig({
  plugins: [react(), viteSingleFile()],
  build: {
    outDir: "../src/app",
    emptyOutDir: true,
    assetsInlineLimit: 100_000_000,
    cssCodeSplit: false,
  },
});
