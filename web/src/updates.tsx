import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./styles/globals.css";
import { UpdatesPage } from "./features/updates/UpdatesPage";
import type { Release } from "./features/updates/releases";
import { I18nProvider } from "./i18n";
import { ThemeProvider } from "./theme/ThemeProvider";

declare const __POBR_RELEASES__: Release[];

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ThemeProvider>
      <I18nProvider>
        <UpdatesPage releases={__POBR_RELEASES__} />
      </I18nProvider>
    </ThemeProvider>
  </StrictMode>,
);
