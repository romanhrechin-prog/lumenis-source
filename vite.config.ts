import react from "@vitejs/plugin-react";
import { createReadStream, existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { defineConfig, type Plugin } from "vite";

/** Стилі pdf.js і дані, які він довантажує сам: шрифти, таблиці символів, декодери зображень. */
function pdfData(): Plugin {
  const root = join(import.meta.dirname, "node_modules/pdfjs-dist");
  const folders = ["cmaps", "iccs", "standard_fonts", "wasm"];
  return {
    name: "pdf-data",
    enforce: "pre",
    transform(code, id) {
      // У стилях pdf.js є класи .sidebar, .page і .dialog, які інакше змінили б решту Lumenis.
      if (id.split("?")[0].endsWith("/pdf_viewer.css")) return `@scope (.pdf-view) {\n${code}\n}`;
    },
    configureServer(server) {
      server.middlewares.use("/pdfjs", (request, response, next) => {
        const path = join(root, decodeURIComponent((request.url ?? "").split("?")[0]));
        if (!folders.some((f) => path.startsWith(join(root, f, "/"))) || !existsSync(path)) return next();
        if (path.endsWith(".js")) response.setHeader("Content-Type", "text/javascript");
        createReadStream(path).pipe(response);
      });
    },
    generateBundle() {
      for (const folder of folders) {
        // quickjs виконує скрипти всередині PDF, а їх Lumenis не запускає.
        for (const name of readdirSync(join(root, folder)).filter((n) => !n.startsWith("quickjs"))) {
          this.emitFile({
            type: "asset",
            fileName: `pdfjs/${folder}/${name}`,
            source: readFileSync(join(root, folder, name)),
          });
        }
      }
    },
  };
}

export default defineConfig({
  plugins: [react(), pdfData()],
  clearScreen: false,
  // Перегляд PDF завантажується окремо, лише коли його відкривають.
  build: { chunkSizeWarningLimit: 1500 },
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**", "**/crates/**", "**/target/**"] },
  },
});
