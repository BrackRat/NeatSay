import path from "path";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

/**
 * In dev, Vite pre-bundles `@phosphor-icons/react`'s 3,024-icon barrel into a
 * single ~6.6 MB file loaded by every webview. Rewriting named imports to
 * per-icon subpaths keeps startup instant without changing source imports.
 */
function phosphorDevSubpath(): Plugin {
  const IMPORT_RE = /import\s*\{([^}]+)\}\s*from\s*["']@phosphor-icons\/react["']\s*;?/g;
  return {
    name: "phosphor-dev-subpath",
    apply: "serve",
    transform(code, id) {
      if (!id.includes("/src/") && !id.includes("\\src\\")) return null;
      if (!code.includes("@phosphor-icons/react")) return null;
      const rewritten = code.replace(IMPORT_RE, (_m, specifiers: string) => {
        const lines: string[] = [];
        for (const raw of specifiers.split(",")) {
          const part = raw.trim();
          if (!part || part.startsWith("type ")) continue;
          const [imported, alias] = part.split(/\s+as\s+/).map((s) => s.trim());
          const binding = alias ? `${imported} as ${alias}` : imported;
          if (imported === "IconContext") {
            lines.push(`import { ${binding} } from "@phosphor-icons/react/dist/lib/context";`);
          } else if (imported === "IconBase") {
            lines.push(`import { ${binding} } from "@phosphor-icons/react/dist/lib/IconBase";`);
          } else {
            const file = imported.endsWith("Icon") ? imported.slice(0, -4) : imported;
            lines.push(`import { ${binding} } from "@phosphor-icons/react/dist/csr/${file}";`);
          }
        }
        return lines.join("\n");
      });
      return rewritten === code ? null : { code: rewritten, map: null };
    },
  };
}

export default defineConfig({
  plugins: [react(), tailwindcss(), phosphorDevSubpath()],
  optimizeDeps: {
    exclude: ["@phosphor-icons/react"],
  },
  resolve: {
    alias: {
      "@": path.resolve(import.meta.dirname, "./src"),
    },
  },
  clearScreen: false,
  server: {
    port: 15420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  build: {
    rollupOptions: {
      input: {
        main: path.resolve(import.meta.dirname, "index.html"),
        overlay: path.resolve(import.meta.dirname, "overlay.html"),
        installer: path.resolve(import.meta.dirname, "installer.html"),
      },
    },
  },
});
