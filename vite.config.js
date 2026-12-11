import { defineConfig } from "vite";
import { sveltekit } from "@sveltejs/kit/vite";
// @ts-expect-error part of Node.js, which has no types here
import { readdirSync, readFileSync } from "node:fs";

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;

/**
 * The files PDF.js only needs for some PDFs, put at /pdfjs: for text in other alphabets,
 * fonts that aren't in the PDF, scanned pages and print colors.
 * @returns {import("vite").Plugin}
 */
function pdfjsData() {
  /** @param {string} name */
  const from = (name) => new URL(`./node_modules/pdfjs-dist/${name}`, import.meta.url);
  const files = ["cmaps", "standard_fonts", "wasm", "iccs"].flatMap((folder) =>
    /** @type {string[]} */ (readdirSync(from(folder)))
      // QuickJS runs scripts inside PDFs, which the viewer doesn't do. The fallbacks are
      // for browsers without WebAssembly.
      .filter((name) => !/quickjs|fallback/i.test(name))
      .map((name) => `${folder}/${name}`),
  );
  return {
    name: "pdfjs-data",
    configureServer(server) {
      server.middlewares.use("/pdfjs", (/** @type {any} */ req, /** @type {any} */ res, next) => {
        const file = files.find((name) => req.url?.split("?")[0] === `/${name}`);
        if (!file) return next();
        res.setHeader("Content-Type", file.endsWith(".wasm") ? "application/wasm" : "application/octet-stream");
        res.end(readFileSync(from(file)));
      });
    },
    generateBundle() {
      // SvelteKit also makes a build for a server, which isn't part of the app.
      if (this.environment.name !== "client") return;
      for (const file of files) {
        this.emitFile({ type: "asset", fileName: `pdfjs/${file}`, source: readFileSync(from(file)) });
      }
    },
  };
}

// https://vite.dev/config/
export default defineConfig(async () => ({
  plugins: [sveltekit(), pdfjsData()],

  // It's ready to use as it is, and only loaded when a PDF is opened.
  optimizeDeps: { exclude: ["pdfjs-dist"] },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1430,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1431,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
