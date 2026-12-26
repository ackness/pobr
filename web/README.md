# PoBR Web (Standalone Frontend)

Self-contained React 19 + Tailwind CSS v4 + `@ui-sdk/react` workbench for the PoE2 PoBR calculation engine. Zero imports leave `web/`, so the directory can be extracted into its own repository without touching `crates/` or `apps/`.

## Architecture

- `src/styles/globals.css` — `@ui-sdk/core/layer.css` above `@import "tailwindcss"`, semantic CSS custom properties for `slate-amber`, `zinc`, and `emerald-studio` (dark & light), density/radius scales, accent hue override, and `prefers-reduced-motion`.
- `src/theme/` — Pure normalization helpers (`theme.ts`) and `ThemeProvider` persisting mode, preset, density, radius, and accent hue to `localStorage`.
- `src/i18n/` — Edit each UI message once in [the message table](src/i18n/locales/messages.ts). Columns are English, Simplified Chinese and Traditional Chinese. Type checking requires all three and tests verify matching placeholders.
- `src/engine/` — Standalone serde-matched domain types (`types.ts`), PoE2 starter presets (`presets.ts`), `BuildProvider` and its workspace, equipment, skill and evaluation hooks. The default WASM worker provides batch evaluation and source stats. A configured endpoint selects `HttpEngineAdapter`.
- `src/components/ui/` — Thin shadcn-style wrappers around `@ui-sdk/react` subpath entries (`button`, `tabs`, `select`, `switch`, `dialog`, `field`, `input`, `textarea`, `segmented-control`, `separator`).
- `src/features/` — Decoupled panels: `header/TopBar`, `settings/ThemeSettingsPanel`, `results/ResultsRail` (KPIs + honest `CoverageGate`), `items/ItemsPanel`, `tree/TreePanel`, `scenario/ScenarioPanel` (CoW `BuildPatch` simulator), `json/RawBuildPanel`, and shared `PlanReportTable`.

## Commands

```bash
pnpm install
pnpm run dev        # Vite dev server (proxies /api and /health to 127.0.0.1:8787)
pnpm run typecheck  # tsc --noEmit
pnpm run build      # typecheck + production Vite bundle
bun test            # unit and DOM tests, including imports, history, calculations and i18n
```

To target a remote or non-proxied backend at runtime, open **Appearance & Engine** in the top bar, enter the endpoint and select **Save & Check**.
