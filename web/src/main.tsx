import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./styles/globals.css";
import { App } from "./App";

const PRELOAD_RELOAD_KEY = "pobr.preloadReload.v1";

// After a deployment replaces hashed chunks, reload once cleanly instead of leaving an open tab broken.
window.addEventListener("vite:preloadError", (event) => {
  try {
    const raw = window.sessionStorage.getItem(PRELOAD_RELOAD_KEY);
    const last = raw === null ? Number.NaN : Number(raw);
    const elapsed = Date.now() - last;
    if (Number.isFinite(elapsed) && elapsed >= 0 && elapsed < 30_000) return;
    window.sessionStorage.setItem(PRELOAD_RELOAD_KEY, String(Date.now()));
    event.preventDefault();
    window.location.reload();
  } catch {
    // Fall back to the in-page ErrorBoundary reload UI when sessionStorage is unavailable.
  }
});

const root = document.getElementById("root");
if (!root) {
  throw new Error("Missing #root mount element");
}

createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
