import React from "react";
import ReactDOM from "react-dom/client";
import { OverlayApp } from "./overlay/OverlayApp";
import "./styles/globals.css";

window.addEventListener(
  "error",
  (e) => {
    if (e.message.startsWith("ResizeObserver loop")) e.stopImmediatePropagation();
  },
  true
);

interface ErrorBoundaryState {
  hasError: boolean;
}

class OverlayErrorBoundary extends React.Component<
  { children: React.ReactNode },
  ErrorBoundaryState
> {
  state: ErrorBoundaryState = { hasError: false };

  static getDerivedStateFromError(): ErrorBoundaryState {
    return { hasError: true };
  }

  render() {
    if (this.state.hasError) {
      return (
        <div className="flex h-screen w-screen items-end justify-center bg-transparent pb-10 select-none">
          <div className="flex h-11 items-center gap-2 rounded-xl bg-[#111113] px-4 text-[12.5px] font-medium text-[#F2F2F0] shadow-[0_0_0_1px_rgba(255,255,255,.08),0_16px_36px_-14px_rgba(0,0,0,.75)]">
            <span className="h-2 w-2 rounded-[2px] bg-[#FF6A2B]" />
            <span>NeatSay 正在运行</span>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

window.addEventListener("contextmenu", (e) => e.preventDefault());

ReactDOM.createRoot(document.getElementById("overlay-root")!).render(
  <React.StrictMode>
    <OverlayErrorBoundary>
      <OverlayApp />
    </OverlayErrorBoundary>
  </React.StrictMode>
);
