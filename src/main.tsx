import React from "react";
import ReactDOM from "react-dom/client";
import { IconContext } from "@phosphor-icons/react";
import App from "./App";
import "./styles/globals.css";

window.addEventListener("contextmenu", (e) => e.preventDefault());
// Benign Chromium ResizeObserver notification from UI primitives; stop before @vite/client logs it.
window.addEventListener(
  "error",
  (e) => {
    if (e.message.startsWith("ResizeObserver loop")) e.stopImmediatePropagation();
  },
  true
);

// Phosphor's regular weight is 1px at 16px (sub-pixel at 12–14px on Windows DPI);
// bold (~1.5px at 16px) stays crisp across the UI while explicit weights still override.
const ICON_CONTEXT = { weight: "bold" as const };

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <IconContext.Provider value={ICON_CONTEXT}>
      <App />
    </IconContext.Provider>
  </React.StrictMode>
);
