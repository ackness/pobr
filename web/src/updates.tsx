import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./styles/globals.css";
import { UpdatesPage, type ReleaseIndex } from "./features/updates/UpdatesPage";
import { ThemeProvider } from "./theme/ThemeProvider";

declare const __POBR_RELEASES__: ReleaseIndex;

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ThemeProvider>
      <UpdatesPage releases={__POBR_RELEASES__} />
    </ThemeProvider>
  </StrictMode>,
);
