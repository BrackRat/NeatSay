import React from "react";
import ReactDOM from "react-dom/client";
import { InstallerApp } from "./InstallerApp";
import "./styles/installer.css";

window.addEventListener("contextmenu", (e) => e.preventDefault());

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <InstallerApp />
  </React.StrictMode>
);
