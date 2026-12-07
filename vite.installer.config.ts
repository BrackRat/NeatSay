import { defineConfig } from "vite";
import path from "path";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  publicDir: "public",
  resolve: {
    alias: {
      "@": path.resolve(import.meta.dirname, "./src"),
    },
  },
  clearScreen: false,
  build: {
    outDir: "dist-installer",
    emptyOutDir: true,
    rollupOptions: {
      input: {
        installer: path.resolve(import.meta.dirname, "installer.html"),
      },
    },
  },
});
