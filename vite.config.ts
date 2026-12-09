import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Tauri serves the built files from disk via its own protocol at runtime; the dev server below is
// only used by `npm run tauri dev`.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 5173, strictPort: true, host: "127.0.0.1" },
  build: { target: "es2021", outDir: "dist", assetsInlineLimit: 0, sourcemap: false },
});
