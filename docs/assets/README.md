# Documentation and README Media

Central directory for README banners, live UI screenshots, and documentation illustrations.

## Promotional Media

| File | Purpose | Dimensions |
| --- | --- | --- |
| [pobr-preview-en.webp](pobr-preview-en.webp) | English README and repository social preview | 1280 × 640 |
| [pobr-preview-zh-CN.webp](pobr-preview-zh-CN.webp) | Simplified Chinese README | 1280 × 640 |
| [pobr-demo-en.gif](pobr-demo-en.gif) | English README animated tour | 960 × 480 |
| [pobr-demo-zh-CN.gif](pobr-demo-zh-CN.gif) | Simplified Chinese README animated tour | 960 × 480 |

Both banners combine [PoBR's icon](../../web/public/favicon.svg) with the [black-and-gold compass illustration](visual-philosophy.md) (base compass generated via image model, recolored, and typeset per language; its lines are decorative, not a real passive tree).

Both animated tours (~20 s loop) demonstrate build import, ring comparison, support-gem ranking, and passive routing using the Web dark theme and UI strings from `web/src/locales/`. The build-code prefix comes from the [public Ice Nova sample](../../examples/reference-builds/current/builds/pobb-2026-12-16-witch-lich-ice-nova-15ab50775451/code.txt), and the ring ("Plague Knot / 疫源 魔语") uses real English and `locale/1.0.0.4.3-4` zh-CN game text (DPS/EHP numbers are illustrative, not calculated outputs). Source lives in [web/scripts/readme-demo/demo.html](../../web/scripts/readme-demo/demo.html). To add a language, add a `TEXT` entry and render from `web/` (requires Playwright Chromium, `ffmpeg`, and web fonts):

```bash
mise exec -- node scripts/readme-demo/render.mjs en zh-CN
```

README images link to the live app. To update GitHub's social preview, upload the English banner manually under **Settings → General → Social preview** (committing the file does not update repository settings).

## UI Screenshots

Capture date, app/data versions, build provenance, and recapture steps live in [screenshots.md](screenshots.md).

| File | Route |
| --- | --- |
| [equipment.png](equipment.png) | `/items`, equipment overview |
| [support-upgrades.png](support-upgrades.png) | `/skills`, skills and supports |
| [passive-tree.png](passive-tree.png) | `/tree`, passive tree |
| [item-comparison.png](item-comparison.png) | `/trade`, item comparison |
| [settings-live.png](settings-live.png) | Top-bar display settings |
| [equipment-game-live.png](equipment-game-live.png) | `/items`, game-card mode |
| [calcs-live.png](calcs-live.png) | `/calcs`, game-card mode |
| [config-live.png](config-live.png) | `/config`, game-card mode |

## Documentation Figures

| File | Purpose |
| --- | --- |
| [jewel-ring-v0.0.26.png](jewel-ring-v0.0.26.png) | [Jewel Search](../jewel-search.md) illustration (UI v0.0.26) |
| [affix-editor-fields.webp](affix-editor-fields.webp), [affix-editor-source.webp](affix-editor-source.webp) | [Web Contracts](../web-contracts.md) figures: item affix editor fields vs. raw-text mode |
| [ignite-single.png](ignite-single.png), [ignite-sustained.png](ignite-sustained.png) | [Ignite breakdown comparison](../mechanics/snapshots.md), local 1.0.0.2.5 pack, synthetic level-20 Fireball |
