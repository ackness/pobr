# Changelog

See [GitHub Releases](https://github.com/ackness/pobr/releases) for published binaries and [RELEASING.md](RELEASING.md) for the release process.

## [Unreleased]

### Added

- The workbench shows the running calculation core version alongside the game data patch. The Updates page and GitHub Releases share the same curated highlights.
- 工作台同时显示当前计算核心版本和游戏数据版本。更新日志页面和 GitHub Release 共用同一份精选摘要。

## [0.2.0-rc.2] - 2026-12-29

### Highlights

- Moved pack compilation to pobr-data. Source builds now use one pinned runtime archive, data/1.0.1.2.2-3.
- Coverage reports distinguish missing combat inputs, random effects and mechanics that depend on an event sequence.
- Applied Abyssal Lich passive overrides to calculations, comparisons and exports. Jewel swaps now preserve radius effects and anoints.
- Prebuilt CLI packages for this release target Linux x86-64 and ARM64.

### 更新要点

- 数据包编译迁至 pobr-data，源码构建统一使用锁定的运行数据包 data/1.0.1.2.2-3。
- 覆盖报告区分缺失的战斗条件、随机效果和依赖事件顺序的机制。
- 深渊巫妖的天赋替换现已同步到计算、对比和导出。互换珠宝时保留范围效果和涂油。
- 本版 CLI 预编译包支持 Linux x86-64 和 ARM64。

### 更新重點

- 資料包編譯移至 pobr-data，從原始碼建置時統一使用鎖定的執行資料包 data/1.0.1.2.2-3。
- 覆蓋報告區分缺少的戰鬥條件、隨機效果和取決於事件順序的機制。
- 深淵妖巫的天賦替換已套用至計算、比較和匯出。交換珠寶時保留範圍效果和塗油。
- 本版 CLI 預編譯套件支援 Linux x86-64 和 ARM64。

### Breaking changes

- Source builds now consume one unified [PoBR Data](https://github.com/ackness/pobr-data) runtime archive (`data/1.0.1.2.2-3`); run `mise run data:prepare` after updating. The pack compiler now lives in `ackness/pobr-data`.
- Starting with this release, prebuilt CLI archives target Linux x86-64 and ARM64 (`pobr-v0.2.0-rc.2-{x86_64,aarch64}-unknown-linux-musl.tar.gz`). The cross-platform one-line installer (`install.sh` / `/install-cli.sh`) remains pinned to `v0.2.0-rc.1` for macOS and Linux parity, and `v0.2.0-rc.1` archives remain available.
- Custom Rust consumers should check updated rule symbols (`ModKey::ResourceLoss`, `FlagId::CannotBuild`) and use matching v0.2.0-rc.2 CLI, WASM, and data archives together. Back up existing browser workspaces and keep original PoB2 codes when upgrading.
- 源码构建改用统一的 [PoBR Data](https://github.com/ackness/pobr-data) 运行数据包（`data/1.0.1.2.2-3`），更新后请运行 `mise run data:prepare`，数据包编译器已迁入 `ackness/pobr-data`。
- 本版本起预编译 CLI 归档面向 Linux x86-64 与 ARM64（`pobr-v0.2.0-rc.2-{x86_64,aarch64}-unknown-linux-musl.tar.gz`）。跨平台一键安装脚本（`install.sh` / `/install-cli.sh`）暂保持固定在 `v0.2.0-rc.1` 以兼顾 macOS 与 Linux，`v0.2.0-rc.1` 归档仍可继续下载。
- 请配套使用同一版本的 `v0.2.0-rc.2` CLI、WASM 与数据包；升级前请备份浏览器工作区并保留原始 PoB2 构筑代码。

### Getting started

- For Linux CLI, extract `pobr-v0.2.0-rc.2-<target>.tar.gz` and `pobr-data-v0.2.0-rc.2.tar.gz` into one empty directory after verifying `SHA256SUMS`. Run `./pobr doctor --pack game-pack.json`, `./pobr --skill list`, or try the [Arc Witch example](https://github.com/ackness/pobr/blob/v0.2.0-rc.2/docs/examples/arc.txt) via the [CLI guide](https://github.com/ackness/pobr/blob/v0.2.0-rc.2/docs/cli.md).
- For the browser, serve the contents of `pobr-web-v0.2.0-rc.2.tar.gz` from the web root on localhost or HTTPS, or use [pobr.win](https://pobr.win). The separate `pobr-wasm-v0.2.0-rc.2-web.tar.gz` archive is for integrations. See the [Web guide](https://github.com/ackness/pobr/blob/v0.2.0-rc.2/web/README.md).
- Linux 命令行用户请校验 `SHA256SUMS` 后，将对应架构的 CLI 包与 `pobr-data-v0.2.0-rc.2.tar.gz` 解压到同一空目录，运行 `./pobr doctor --pack game-pack.json` 与 `./pobr --skill list`，或参考 [CLI 指南](https://github.com/ackness/pobr/blob/v0.2.0-rc.2/docs/cli.md)与[电弧女巫示例](https://github.com/ackness/pobr/blob/v0.2.0-rc.2/docs/examples/arc.txt)复现计算。
- 网页版用户可将 `pobr-web-v0.2.0-rc.2.tar.gz` 解压到 localhost 或 HTTPS 站点根目录，或直接访问 [pobr.win](https://pobr.win)。单独的 `pobr-wasm-v0.2.0-rc.2-web.tar.gz` 供第三方集成使用。

### Added

- **Item card tooltips & Affinity tiers**: display official client keyword definitions (906 EN / 906 zh-CN / 905 zh-TW) and 485 tier bonuses across 97 Affinities on item cards, while recognizing 46 older Traditional Chinese Affinity spellings when re-equipping vault jewels. (#610, #618, #619)
- **Ascendancy variants & tree jewels**: project variant ascendancy effects (such as Abyssal Lich) onto both the passive board and build evaluation/exports/comparisons, center ascendancy boards with free-start path highlights, and preview, move, or swap socketed jewels without losing imported radius grants, anoints, or WeGame/PoB coverage diagnostics. (#619)
- **Enduring Legacy & Config workbench**: model continuously active socketed Enduring Legacy banners and `derived_conditions` / `relevant_inputs`, expand enemy settings by default, surface build-referenced inputs at the top of Config without auto-enabling them, and show auto-derived gear/skill conditions. (#613)
- **Deployment & guides**: enable manual **Release** workflow deployment of checked `master` builds (including RCs) to [pobr.win](https://pobr.win), add `/install-cli.sh` alongside the v0.1.14 `/install.sh` redirect, and publish illustrated English and Simplified Chinese walkthroughs. (#610, #611)
- **物品卡片术语与亲和浮层**：在物品卡片上展示官方客户端术语说明（英文 906 / 简中 906 / 繁中 905）及 97 种亲和的 485 条逐档加成；从物品库重新装备珠宝时继续兼容 46 个繁中亲和旧名称，界面保持官方用词。(#610, #618, #619)
- **升华变体与无损珠宝互换**：支持深渊巫妖等升华变体的天赋盘布局与计算/导出/对比联动，居中展示升华盘并高亮免费起点路径；支持珠宝孔预览、移动与互换，同时保留导入的范围词缀、涂油与覆盖诊断。(#619)
- **持久传承战旗与配置面板**：建模持久传承持续激活战旗与 `derived_conditions` / `relevant_inputs`，默认展开敌人参数，在配置页顶部展示当前构筑引用的条件/计数与装备技能自动推导状态。(#613)
- **上线流程与文档**：支持在 **Release** 工作流中手动上线通过检查的 `master` 网页版本（含候选版）至 [pobr.win](https://pobr.win)，新增 `/install-cli.sh` 并保留旧版 `/install.sh` 重定向，补充中英文图文指南与示例构筑。(#610, #611)

### Changed & Fixed

- **Modifier mechanics & coverage**: expand shared native modifier rules across damage, ailments, defences, costs, supports, and minions, speed up multilingual clipboard decoding with preserved line positions and explicit zeros, and keep missing inputs, random effects (`in_game_random_effect`), and complex sequences (`complex_mechanic`) distinct in coverage reports. (#614, #615)
- **Correctness & Sinister socket guards**: resolve `v0.2.0-rc.1..HEAD` audit findings across buff/reservation/hit/ailment scoping, unified PoB2/WeGame item finalization, base implicits, meta-link filtering, workspace backup validation, planner mastery-marker exclusion and radius-jewel socket protection, and engine-backed Sinister socket validation for packets, anoints, and radius-only jewels. (#615, #619)
- **Light-mode contrast & localized art**: fix light-mode contrast across all 6 theme/mode presets (WCAG AA text and `>= 3:1` input borders), replace raw `<select>` elements with `NativeSelect`, resolve localized `zh-CN` / `zh-TW` unique and socketable artwork with retry handling, and refine PaperDoll/item card layout. (#612, #613, #615)
- **Build & check performance**: deduplicate and parallelize release hygiene scans and add verified WASM/runtime caching with parallelized `scripts/check.sh` stages. (#616, #617)
- **词缀机制与覆盖报告**：扩展伤害、异常、防御、消耗、辅助与召唤物共享原生规则，提速多语言剪贴板解码并保留换行与显式零值；在覆盖报告中区分缺失输入、无法建模的随机效果与复杂事件序列。(#614, #615)
- **正确性修复与 Sinister 孔校验**：修复 `v0.2.0-rc.1` 之后审查发现的核心计算、光环/保留、导入组装、Web 基底隐式词缀与备份校验问题，修复天赋规划器专精标记与范围珠宝孔保护，并在核心与前端加入 Sinister 珠宝孔合法性校验。(#615, #619)
- **浅色模式与本地化美术**：修复全部 6 套主题/明暗组合下的浅色模式对比度与原语控件，修复简/繁中暗金与镶嵌物图集匹配与失败重试，优化装备栏与物品卡片布局。(#612, #613, #615)
- **构建与检查提速**：为卫生扫描加入内容去重与并行分块，为 WASM 与运行时数据包加入校验缓存并并行化 `scripts/check.sh` 阶段。(#616, #617)

### Data & Known Limitations

- Built against locked international PoE 2 patch `1.0.1.2.2` via [`ackness/pobr-data@data/1.0.1.2.2-3`](https://github.com/ackness/pobr-data/releases/tag/data/1.0.1.2.2-3) (game pack schema 18, locale schema 2, matching art atlas; numerical pack and artwork are byte-identical to revision 2 while adding client item help, source-scoped display text, and Abyssal Lich variant mappings).
- This release remains a prerelease: in-game accuracy is not yet fully verified, and unmodeled mechanics, missing scenario inputs, random effects, and complex combat sequences are reported through the coverage gate rather than approximated.
- 数据锁定国际服 `1.0.1.2.2` 补丁的 [`ackness/pobr-data@data/1.0.1.2.2-3`](https://github.com/ackness/pobr-data/releases/tag/data/1.0.1.2.2-3)（游戏包格式 18、语言包格式 2 及配套图集；数值包与图集与修订版 2 逐字节一致，新增官方术语、按来源区分的词缀翻译与深渊巫妖升华变体映射）。
- 本版本仍为候选预览版：游戏内数值准确率尚未全部核验，未建模机制、缺失战斗条件、随机效果与复杂时序机制均通过覆盖报告显式标出，不会做静默估算。

## [0.2.0-rc.1] - 2026-12-27

### Highlights

- Rewrote the entire PoBR engine for v0.2.0. The initial rewrite cut Rust library source lines by over 90% compared with v0.1.14.
- The Web app, CLI and TypeScript SDK share one Rust evaluator and planner. The browser runs calculations locally through WASM by default.
- RC1 omitted the live-market CLI, checkpoint commands and standalone solvers. Older browser saves may require reimporting the original PoB2 code.

### 更新要点

- v0.2.0 全面重写了 PoBR 引擎。与 v0.1.14 相比，重写初版的 Rust 库源码行数减少了 90% 以上。
- 网页版、CLI 和 TypeScript SDK 共用一套 Rust 计算与规划引擎。网页默认通过 WASM 在本地计算。
- RC1 未保留 CLI 实时市集查询、检查点命令和独立求解器。旧版浏览器存档可能需要用原始 PoB2 代码重新导入。

### 更新重點

- v0.2.0 全面重寫了 PoBR 引擎。與 v0.1.14 相比，重寫初版的 Rust 函式庫原始碼行數減少了 90% 以上。
- 網頁版、CLI 與 TypeScript SDK 共用一套 Rust 計算與規劃引擎。網頁預設透過 WASM 在本機計算。
- RC1 未保留 CLI 即時市集查詢、檢查點指令和獨立求解器。舊版瀏覽器存檔可能需要用原始 PoB2 代碼重新匯入。

### Breaking changes

- Use the matching v0.2 CLI, WASM and data archives together. The former data directory, installer, live-market CLI, checkpoint commands and standalone solvers are outside this release. Keep a v0.1.14 installation if you rely on those commands.
- Back up existing workspaces and keep the original PoB2 codes. Reimport a copy into the new editor. Check weapon sets, skills and encounter inputs before trusting results. Older browser storage and private pack formats have no guaranteed migration path.
- 请配套使用同一版本的 CLI、WASM 和数据包。新版本不提供旧数据目录、安装脚本、实时市集命令、检查点命令和独立求解器。依赖这些功能的用户请保留 v0.1.14。
- 升级前请备份工作区，保留原始 PoB2 代码。建议用副本重新导入，核对武器组、技能和战斗条件。旧浏览器存储与内部数据包不保证能直接迁移。

### Getting started

- RC1 was available for local use. The stable website stayed on its previous version.
- For the CLI, extract the archive for your platform and `pobr-data-v0.2.0-rc.1.tar.gz` into one directory. Run `./pobr doctor --pack game-pack.json` and `./pobr --skill list`. Check the archives against `SHA256SUMS`.
- For the browser, serve the contents of `pobr-web-v0.2.0-rc.1.tar.gz` from the web root on localhost or HTTPS. The separate WASM archive is for integrations. See the [Web guide](https://github.com/ackness/pobr/blob/v0.2.0-rc.1/web/README.md).
- RC1 供本地试用，正式站点当时仍运行旧版。
- 使用命令行时，请把对应平台的程序包和 `pobr-data-v0.2.0-rc.1.tar.gz` 解压到同一目录，用 `./pobr doctor --pack game-pack.json` 检查数据，运行 `./pobr --skill list` 查看帮助。下载后请按 `SHA256SUMS` 校验文件。
- 使用网页版时，请把 `pobr-web-v0.2.0-rc.1.tar.gz` 解压到本地或 HTTPS 站点的根目录，通过 localhost 或 HTTPS 访问。网页已包含 WASM，单独的 WASM 包供开发者集成。

### Changed

- Counting all lines in `crates/*/src/**/*.rs`, including files directly under `src`, gives 222,177 for v0.1.14, 7,000 for the [initial rewrite](https://github.com/ackness/pobr/commit/c9e8fb193ab82f475a94b6057f3b9f3c092ff7b9) and 30,369 for RC1 as functionality returned.
- Compare gear, plan passive routes and inspect unresolved mechanics through the coverage report.
- In a private 100-build check, 64 saves had positive Combined DPS. The median absolute relative difference was 15.61% and 20 were within 5%. All 100 had unresolved inputs. These differences measure agreement with the saves. In-game accuracy remains unverified.
- 按各 crate 的 `src` 目录及其子目录下所有 Rust 源文件的总行数统计，v0.1.14 为 222,177 行，[重写初版](https://github.com/ackness/pobr/commit/c9e8fb193ab82f475a94b6057f3b9f3c092ff7b9)为 7,000 行，陆续补回部分功能后，RC1 为 30,369 行。
- 支持比较装备、规划天赋路线，并通过覆盖报告查看未能计算的机制。
- 在 100 份私有构筑中，64 份存档记录了正数综合 DPS。与存档相比，绝对相对偏差的中位数为 15.61%，其中 20 份在 5% 以内。100 份构筑都有未解决的输入。这些数值反映与存档的一致程度，不能当作游戏内准确率。

### Data

- Rebuild from the locked international PoE 2 patch `1.0.1.2.2`, game pack schema 18, locale schema 2 and a matching art atlas. English, Simplified Chinese and Traditional Chinese share the same native IDs.
- 数据来自锁定的国际服 `1.0.1.2.2` 补丁，游戏包格式为 18，语言包格式为 2，图集与补丁配套。英文、简体中文和繁体中文共用原生标识符。

## [0.1.14] - 2026-12-25

### Highlights

- Updated game data and localization to PoE 2 1.0.1.2.2. The base trap limit now follows the game constant, increasing from 5 to 7.
- WeGame imports now read all seven campaign reward choices. Fixed double counting when the passive tree and legacy configuration recorded the same reward.
- Corrected Spirit reservation for banners socketed in Enduring Legacy and the maximum resistance bonus from Dread Banner.

### 更新要点

- 游戏数据和本地化同步至 PoE 2 1.0.1.2.2。陷阱基础上限改为读取游戏常量，从 5 提高到 7。
- WeGame 导入支持全部 7 项剧情任务奖励选择。修复天赋树与旧配置同时记录同一奖励时重复计算的问题。
- 修正不灭传承中战旗的精魂保留量，以及恐怖战旗提供的抗性上限加成。

### 更新重點

- 遊戲資料與在地化同步至 PoE 2 1.0.1.2.2。陷阱基礎上限改為讀取遊戲常數，從 5 提高至 7。
- WeGame 匯入支援全部 7 項劇情任務獎勵選擇。修正天賦樹與舊設定同時記錄同一獎勵時重複計算的問題。
- 修正傳承堅決中旗幟的精魂保留量，以及恐懼之旗提供的抗性上限加成。

### Breaking changes

- None.

### Added

- Add a CLI-only AI agent platform across `pobr` and `pobr-build`: single-shot Pinnacle dewatering audits (`audit`) with native `LineUsage` coverage gating and 3-layer defense/HC checks, Copy-on-Write `what-if`, hypothesis `verify`, marginal and pairwise `ablate`, external named `build checkpoint` / 30-step `undo` / `redo`, and `build import --intake|--list-local|<public URL>`. (#600)
- Add PoE 2 build solvers and planners (`solve <fix-gaps|spirit|runes|instill>` enforcing build-wide `limit=1`/`AncientAugment` and Shaman-only `Bonded:` rules, plus `tree <plan|prune|steiner|radius-jewels>`), an offline EN/ZH game encyclopedia and live-constant grounding cards (`lookup`, `ground`), pure-Rust crafting odds and `<=50`-char regex compilers (`craft`, `regex`), zero-cookie public live market/economy/ladder commands (`trade <live-search|live-upgrades|price-check>` defaulting to `securable` instant buyout across `intl`/`cn`/`tw`, `econ`, `ninja`), and token-hygienic global controls (`--fields`, `--max-output-bytes`, `@<path>`, `setup`, `doctor`, `plan`). (#600)
- Add a second-level active-effect selector in the Web results sidebar when a socket group has multiple active effects, surface measured `minion_dps` for Summon Squire groups, and localize unarmed or incompatible Squire weapon diagnostics in `en-US`, `zh-CN`, and `zh-TW`. (#597)

### Fixed

- Model `Enduring Legacy` continuously active socketed Banners (scaling aura effects by `enduring_legacy_aura_effect_+%_final`, including `Uhtred's Omen` gem level grants, replacing standalone Spirit reservations with `enduring_legacy_base_spirit_reservation_per_socketed_banner`, and satisfying `Inspiring Leader` without `BannerPlanted`), map `Dread Banner`'s `+4%` maximum all elemental resistances, bridge `MinionPresenceCount > 0` to `NearbyAlly` when unconfigured, delegate Summon Squire sub-effects with host weapon restrictions, map Sanctuary Sword Parry duration and classify Greentusk Parry lines, and decode all 7 WeGame multi-choice campaign quest rewards from `talent_tree.skill_overrides`. (#597)
- Add PoE 2 `1.0.1.2.2` compiler, rules, and calculation compatibility: bind `GameConstants.TrapBaseLimit` (`5 -> 7`) dynamically in sidebar stats, map `SupportMultiTrapPlayer`'s `support_multithrow_damage_+%_final`, parse `Entwined Realities` radius bands dynamically (`Medium` -> `Very Large`), stop double-counting allocated campaign quest choice nodes against legacy `<Config>` on `ChoiceResolution::Matched`, tolerate single-word missing-`[` `Key|Display]` client typos in `pobr-pack` and Web gem descriptions (`blazing_vortex`), accept the `1.0.1.2.2` passive-tree qualification context hash, and update `special_mods.json` for `Greater Assault Affinity`, `Adaptive Skin`, `Cadigan's Forge`, `Entwined Realities`, and `Stormwalker`. (#598)

### Data

- Adopt PoE 2 `1.0.1.2.2` game data and localization (`ackness/repoe@facts/1.0.1.2.2-1`, `china-text/1.0.1.2.2-1`, and `ackness/poe2-zh-cn-stats@locale/1.0.1.2.2-1`, incorporating 2026-12-25 China-realm Trade2 base-name curation with 376 reviewed `base_names`), update `data/CURRENT`, `pipeline/data.lock.json`, `pipeline/data.lock.v3.json`, and `AUDITED_CONFIG_DATA_VERSION` to `1.0.1.2.2`, and refresh L2/L3 snapshots for the four balance-changed reference builds. (#601)
- Update `web/art.lock.json` to `ackness/repoe@art/1.0.1.2.2-1` (217 verified WebP atlas sheets covering 2,286 items, 521 uniques, 2,311 skills, 3,240 gems, 30 jewel sockets, and 37 UI frames). (#602)

### For developers

- Codify PoBR's CLI-only (no MCP server or daemon) and zero-cookie public live API policies across `AGENTS.md`, `docs/cli.md`, `docs/maintainer-guide.md`, and automated CLI/skill guard tests, and add bundled `pobr --skill` topics (`audit`, `whatif`, `solve`, `lookup`, `craft`, `live`) alongside `docs/agent-setup.md`, `docs/agent-setup.zh-CN.md`, `docs/agent-playbooks.zh-CN.md`, `docs/poe2-build-logic.zh-CN.md`, and `docs/repoe-encyclopedia-backlog.md`. (#600)

## [0.1.13] - 2026-12-23

### Highlights

- Added build-aware jewel searches for the international and China Trade2 markets, including Affinity tag counts and radius filters.
- Updated the standalone WASM API to schema 30 for Affinity catalogs and tag analysis. Added official Simplified Chinese names for all 97 Affinities.

### 更新要点

- 国际服和国服 Trade2 支持按当前构筑搜索珠宝，可统计亲和标签并按作用范围筛选。
- 独立 WASM API 升至 schema 30，新增亲和目录和标签分析接口，补齐 97 种亲和的国服官方名称。

### 更新重點

- 國際服與中國服 Trade2 支援依目前流派搜尋珠寶，可統計親和標籤並依作用範圍篩選。
- 獨立 WASM API 升至 schema 30，新增親和目錄與標籤分析介面，補齊 97 種親和的中國服官方名稱。

### Breaking changes

- The standalone WASM JSON API handshake is now schema 30 (previously 29), adding `affinityCatalogJson`, `buildAffinityTagsJson`, and optional `affinity_stacks` overrides on `VariantInput` and `CalculateBuildRequest`. Update the bindings and WASM binary together; clients checking `schemaVersion()` must expect 30. (#593)

### Added

- Add the unique jewel trade search workbench (`JewelSearchWorkbench`) supporting Megalomaniac, Pale Sovereign's Demand (with live equipped Affinity tag counts and current-gear vs. full-stack 3/5/7 scoring), Heart of the Well (66 verified EN/CN Trade2 explicit stats), Against the Darkness (23 Small/Notable radius mods with Small/Medium/Large selectors), and standard/Time-Lost jewels, featuring bilingual keyword and synonym search, build-archetype quick chips, complexity-budgeted Trade2 queries (`weight`/`count`/`and`/`not`), and localized Chinese/Traditional `Pale Sovereign's Demand` (`苍白王谕`) clipboard paste and CN Trade2 / WeGame import. (#593)
- Add a colorblind-safe passive tree weapon-set view (`Merged`, `Shared`, `Set 1`, `Set 2`, `Set 3`, and `Exclusive only`) with distinct high-contrast line patterns, numeric badges, ownership tooltips, and a bounded calculation response cache with background sibling weapon-set precomputation for instant switching. (#590)
- Expand PoE 2 1.0 and PoB2 parity modifier coverage with 100+ verified `special_mods.json` rules and 14 new config options, modeling Rally weapon damage sharing, Electrocute immunity, Archon crit and immunity bonuses, Coward's Legacy and Serpent's Lesson Low Life/Mana thresholds, Quecholli local crit override, Tetzlapokal's Desire Life Recharge, Harmony Within hit-only Mana-before-Life, Corrupted Blood loss reduction, Deflected crit mitigation and recoup, Kaltenhalt Parry Stun-to-Freeze buildup, 200% Armour chance, item slot disablers (The Bringer of Rain and Thief's Torment), Arcane Archery Bow+Wand gating, Entwined Realities Keystone radius grants, Baryanic Leylines Time-Lost radius scaling, Totem Life Regeneration and action-speed floors, and enemy curse ES recharge block. (#591)

### Fixed

- Guard filtered passive tree clicks, preserve skill bindings, and keep dashed weapon-set edge gaps open in the new passive tree view. (#590)
- Round 6-digit item range rolls to integers, resolve all seven campaign quest `VariantOverride` nodes without double-counting legacy config, bridge Effective-gated enemy presence multipliers (`enemyMultiplierEnemyPresenceSeconds`), keep Harmony Within hit-only Mana-before-Life out of non-hit and DoT pools, and disable imported item-source skill groups owned by removed or disabled equipment slots. (#591)
- Enforce build hard constraints (`Keep EHP` and custom limits) and resistance priorities when ranking or auto-picking unique jewel candidates, strip localized Chinese Affinity jewels in other sockets using engine-resolved socket IDs during `Limited to: 1` probing, validate same-tier Pale Sovereign's Demand Affinity conflicts and `countMin` bounds, refresh auto-picked baskets when constraints tighten, and guard synonym lookups with `Object.hasOwn`. (#593)

### Data

- Adopt `ackness/poe2-zh-cn-stats@locale/1.0.0.5.3-2` (paired with `ackness/repoe@facts/1.0.0.5.3-1` and `china-text/1.0.0.5.3-1`), adding 1,394 official PoE 2 1.0 China-realm stat lines (reducing supplemented lines from 326 to 34 and covering 412/412 Pale Sovereign's Demand Affinity bonus lines with official text), restoring `Pale Sovereign's Demand` (`苍白王谕`) and `1.0.0.5.3` display labels, aligning all 97 `zh-CN` Affinity names to official China-realm Trade2 wording, and updating the WeGame flask/charm duration test fixture to official 1.0 wording (`持续时间延长 15%`). (#592, #594)

### For developers

- Export `affinityCatalogJson` and `buildAffinityTagsJson` from `pobr-wasm` and wrap them on `PobrEngine` / `PobrBuild` in `web/scripts/wasm-sdk/{sdk.mjs,sdk.d.ts}` within the 20 KiB gzipped SDK budget, and update `docs/jewel-search.md`. (#593)

### Internal

- Align Playwright E2E session assertions with the worker calculation and weapon-set prewarm cache, and scope passive tree jewel socket option locators to accessible open options so closed `@ui-sdk` hover-prepared listboxes are ignored. (#596)

## [0.1.12] - 2026-12-21

### Highlights

- Fixed FullDPS and FullDotDPS evaluation in the planners and CLI so comparisons retain weapon-set passives and the selected main skill.
- Fixed support compatibility checks for minion sub-skills and Spirit reservation rounding for multiple instances of a skill.

### 更新要点

- 修复规划器和 CLI 计算 FullDPS、FullDotDPS 时丢失武器组天赋和主技能选择的问题。
- 修正召唤物子技能的辅助宝石兼容性判断，以及同一技能有多个实例时的精魂保留取整。

### 更新重點

- 修正規劃器與 CLI 計算 FullDPS、FullDotDPS 時遺失武器組天賦與主技能選擇的問題。
- 修正召喚物子技能的輔助寶石相容性判斷，以及同一技能有多個實例時的精魂保留取整。

### Breaking changes

- None.

### Added

- Add an interactive editable `EquipmentHoverCard` popover on hovered Paper Doll slots with inline affix editing, direct rune/socket controls, auto-pinning while editing, and a persistent hover-preview toggle (`pobr-item-hover-preview`), plus clickable `Poe2RuneSockets` displaying real socketed augment sprites and tooltips. (#583)

### Fixed

- Evaluate `FullDPS` and `FullDotDPS` on demand across all what-if endpoints (`optimizeVariantsJson`, `nodePowerJson`, `attributionJson`), Rust planners (`plan_passives`, `plan_jewel_passives`, `plan_equipment`, `trade_weights`, `optimize_trade_affixes`, `trade_priority`, `optimize_supports`, `compare_supports`, `plan_gem_upgrades`), and the `pobr` CLI while preserving weapon-swap passives, main-skill context, and secondary `FullDPS` group diagnostics. (#582)
- Check summoned minion sub-skills (`minion_list -> skill_list`) and `BuildData::granted_effects` in `supportGroupsCompatibleJson`, `optimize_supports`, and `plan_gem_upgrades` so attack, hit, and projectile supports compatible with summoned minions (such as Skeletal Snipers, Wild Protector, Spectres, and Tamed Beasts) are no longer wrongly rejected. (#581)
- Scale `MultipleReservation` Spirit reservation by actual gem or group instance count (`count` / `group_count`) with per-instance efficiency rounding, skip same-skill deduplication across separate paying minion gems, and preserve fractional flat totals in `calc_spirit_reservation`. (#584)
- Stop unmodelled `SkillGrantedBySupport` effects (such as Armour Explosion, Fiery Death, and Deadly Current) from borrowing host attack/cast rates or meta-gem triggers, require an enabled compatible host for them in `FullDPS`, and keep non-stacking single-instance support DoTs consistent across Culling Strike, breakdowns, and `Beira's Anguish`. (#585)
- Inherit sibling `ThrowsTrap` base cooldown, stored uses, and cooldown-recovery support bridges onto all eight `TriggeredByTrap` damaging trap payloads with matching server-tick rounding, map `SkillTypes::THROWS_TRAP` to `KeywordFlags::TRAP`, and keep trap payloads out of meta trigger loops. (#586)
- Fix `RuneSocketPicker` layout overlap and horizontal overflow, rebalance the Paper Doll and Flask/Charm tray proportions, align the hover-preview toggle's accessible name with its visible label, and resolve Chinese and diacritic item names (such as `Legacy of Mjölner`) in the visual art atlas. (#583)
- Default omitted compound `stat_descriptions` companion members to zero during crafting catalog branch matching (`itemCraftingCatalogJson`), restoring missing `% increased Physical Damage`, hybrid Physical/Accuracy, flask charges used, and crossbow additional-bolt affixes and implicits while keeping template rendering fail-closed. (#580)

### For developers

- Internationalize active developer, workflow, release, contract, and mechanics documentation to English, add the three-repository contributor guide (`docs/cross-repo-guide.md`) with Simplified Chinese onboarding mirrors (`CONTRIBUTING.zh-CN.md`, `docs/cross-repo-guide.zh-CN.md`), unify `CLAUDE.md` onto `@AGENTS.md`, and refresh `.agents/skills/*` for current `mise` tasks and `web/art.lock.json`. (#588)

### Internal

- Update 35 transitive Rust dependencies in `Cargo.lock` (`aws-lc-rs`, `rustls`, `libc`, `syn`, `zerocopy`, `zlib-rs`, etc.) while honoring the 7-day `global-min-publish-age` gate. (#587)

## [0.1.11] - 2026-12-19

This release deploys the verified 217-sheet RePoE visual art atlas to [pobr.win](https://pobr.win), cuts WASM and game data bundle sizes by roughly 24% gzipped (and 54% raw data), and removes the external `pob-web` size comparison from release packaging. It also ships a comprehensive hardening pass across three-weapon-set calculation and UI gating, passive tree art overlays, `pobr-pack` reachability pruning, and AI-agent CLI installation guides.

### Breaking changes

- None.

### Added

- Lock and deploy the verified 217-sheet RePoE visual art atlas (`web/art.lock.json`, `art/1.0.0.5.3-1`) automatically during Web builds and Cloudflare Pages deployments via `mise run art:prepare` and `POBR_REQUIRE_ART=1 pnpm --dir web sync-data`, enabling PoE 2 item artwork, skill and gem icons, socketed jewel icons, and passive tree canvas sprites on `pobr.win` with SHA-256 verification and immutable content-addressed caching. (#578)
- Add copy-pasteable AI-agent quick-start prompts in `README.md`, `README.zh-CN.md`, and `docs/cli.md` guiding users to install and try the standalone `pobr` CLI directly through an AI coding agent. (#578)

### Changed

- Shrink the standalone WASM binary and game data bundles (`pobr_wasm_bg.wasm` from 8.23 MiB to 6.20 MiB raw and 3.07 MiB to 2.38 MiB gzip; 67-file runtime data bundle from 91.08 MiB to 41.87 MiB raw and 6.89 MiB to 5.18 MiB gzip; `pobr-wasm-web.tar.gz` from 9.98 MiB to 7.60 MiB) using `opt-level = "z"`, `wasm-opt -Oz`, `serde_json::from_slice`, slimmed `regex` features, compact JSON default-field omission, and reachability pruning of unreachable skills, non-player mods, and dead stats in `pobr-pack`. (#578)
- Remove the external `pob-web` size comparison from standalone WASM release packaging (`package-wasm.mjs`, `release.yml`, and docs), keeping PoBR's own component breakdown and transfer estimates. (#578)
- Keep passive tree pan/zoom, search, and heatmap state intact when switching weapon sets in `TreePanel`, and add `1x3` (wands/daggers) and `1x4` (spears) inventory plate dimensions to Game-mode item showcases. (#578)

### Fixed

- Fix three-weapon-set calculation and UI gating: handle `weapon_set_mask` across inactive-set gem bonuses, granted skill requirements, `InbuiltTrigger` Full DPS deduplication, support planner resolution, and weapon-restricted auto-binding; disable locked Set 3 or all-disabled mask groups during calculation; align `calculate_skill_metrics` with the clamped active set; and automatically fall back from Set 3 to Set 1 in the Web UI (preserving Set 3 gear and passives while locking Set 3 controls) when Manifold Master (`50042`) is unallocated. (#578)
- Fix passive tree art overlays and sprite resolution: render planned route edges (`edge-plan-add`/`edge-plan-remove`) and Weapon Set 1/2/3 node highlights above `.has-tree-art`, map Abyssal Lich (`Witch3b`) to `classWitch:Class4`, stop treating Normal/Magic modifier lines as base item names in `parseItemVisualInfo`, and throttle failed `/data/art/manifest.json` requests with a retry cooldown. (#578)
- Harden `pobr-pack` pruning, art ZIP sync, and developer tooling: retain policy-declared virtual skill overrides (`EnemyExplode`), fail closed on malformed tables/non-player mod domains/unsafe ZIP archives, support 0-byte DEFLATE ZIP entries without double-reading locked archives, normalize omitted default fields in `devtools/diff_data.py`, and include art lock/cache state in `devtools/e2e.py` cache keys and custom `dataRoot` preview syncs. (#578)
- Restore deterministic full-key ordering in diagnosis and usage reports and stable XML/jewel socket ordering after adopting `sort_unstable*` on safe paths. (#578)

## [0.1.10] - 2026-12-19

This release hardens the standalone `pobr` CLI, shared planner engine, Developer WASM SDK, and `install.sh` installer after a full post-`v0.1.9` audit and live WeGame workflow testing. It adds persistent pinned default build profiles and `pobr build status`, installer lifecycle commands (`--upgrade`, `--clean`, `--uninstall`), and fixes across minion DPS surfacing, skill crit/sorting, live WeGame schemas, trade category inference, and session/tree/lock safety.

### Breaking changes

- None.

### Added

- Add persistent pinned default build profiles (`pobr build use <PATH>`, `pobr build unuse`, and `--use` on `build import`, `build new`, and `debug wegame build fetch`), plus `pobr build status [BUILD] [--calc]` and `pobr build import --calc` so subsequent CLI commands work from any directory without repeating `-b` while positional arguments, `-b`, and `POBR_BUILD` override one-shot without changing the pinned default. (#576)
- Surface `MainMinionDPS` across `pobr calc run`, `pobr calc skills`, `pobr build status --calc`, `pobr build import --calc`, and `pobr debug wegame build fetch --calc` so minion builds display minion DPS alongside player hit DPS. (#576)
- Add `--upgrade`, `--clean`, and `--uninstall` lifecycle modes to `install.sh` (`https://pobr.win/install.sh`) with version/data-marker freshness checks, fresh-install rollback on failed verification, physical protected-path guards, and cleanup of temporary staging/lock/config artifacts. (#576)

### Fixed

- Fix `pobr calc skills` crit chance scaling (`0..100%` instead of `0..1%`), Weapon Set 2 skill sorting, and `pobr item list` rune counts for multi-line `{rune}` modifiers (`Rune:` headers take precedence). (#576)
- Fix live WeGame PoE2 `poe2_leagueid` (`iLeagueID`, `LeagueNameCHS`, `LeagueNameEN`) and `GetRank` (`entries`, `role_class_name`, `skills[].total_dps`) schema parsing, and infer slot trade categories from `BuildData::base_items` when an equipped base item (such as `Chronal Sceptre`) is absent from `overlay/trade_catalog.json`. (#576)
- Fix `pobr` CLI breakdown/item parse/classify/config list-option handling, named loadout copy/rename session synchronization, forced cross-weapon-set passive disjointness in `pobr tree allocate`, and canonical private per-user advisory file locking (`BuildDoc::persist`). (#576)
- Harden `pobr-gamedata` uncompressed pack limits (including a 256 MiB `.json` cap), planner safety/scoping/performance, and tar/static-server validation. (#576)

### For developers

- Fix Developer WASM SDK (`sdk.mjs`) session synchronization edge cases (`custom_modifier_blocks`, clearing `enemyIsBoss`, and Magic/Superior `#slotCategory`) while keeping `sdk.mjs` + `sdk.d.ts` under the 20 KiB gzipped budget, and align built-in `pobr --skill` guides and `docs/cli.md` / `docs/wasm-package.md` with all v0.1.10 changes. (#576)

## [0.1.9] - 2026-12-18

PoBR now ships standalone cross-platform native `pobr` CLI binaries, an all-locales offline game data package, and a one-line installer at `https://pobr.win/install.sh` with full browser-parity build management, offline planning and optimization, and a zero-dependency Developer WASM SDK backed by a shared deterministic Rust planner engine.

### Breaking changes

- The standalone WASM JSON API handshake is now schema `29` (previously `28`), adding the unified `planJson` planner and optimizer export. Update the JS bindings and WASM binary together; existing browser saves and legacy `pobr` CLI subcommands remain compatible. (#570)

### Added

- Publish standalone native `pobr` CLI release binaries (`x86_64` and `aarch64` static Linux musl, plus Apple Silicon and Intel macOS), an all-locales offline `pobr-data` package, and a POSIX `sh` installer at `https://pobr.win/install.sh` with `SHA256SUMS` verification, atomic swaps, and post-install data verification. (#571, #573)
- Expand the `pobr` CLI to full browser parity with standalone game data discovery (`--data-dir`, `--data-pack`, `POBR_DATA_ROOT`, portable and XDG paths), CSV-first tabular output (`--csv`, `--json`, `--compact`, `--text`), a zero-data built-in agent manual (`pobr --skill [topic]`), `pobr data`, Web-compatible `.pobr.json` workspaces and loadouts (`pobr build`), calculation and diagnostics (`pobr calc`), passive tree and jewel management (`pobr tree`), equipment/flask/rune/unique/trade operations (`pobr item`), skill groups and gems (`pobr skill`), build configuration and party imports (`pobr config`), 11 read-only game catalogs (`pobr catalog`), mod/i18n helpers (`pobr mod`, `pobr i18n`), and an extensible `pobr debug wegame` workflow. (#567, #572)
- Wire all 17 shared deterministic Rust planners into the `pobr` CLI: `pobr optimize` (`supports` with inline `--compare`, `passives`, `jewel-passives`, `equipment`, `gems`, `affixes`, `priority`, and `variants`), offline `pobr trade` (`weights`, `score`, and `url` for international and China realms), `pobr item` (`fit`, `craft-base`, and lossless `edit-lines`), `pobr calc compare`, and `pobr config list --relevant`. (#570, #572, #573)
- Add an "Exclude all supports" quick action to the Support Gem Optimizer in the Web planner across English, Simplified Chinese, and Traditional Chinese. (#565)

### Fixed

- Fix JSON deserialization of integer-keyed maps (`attribute_choices`, `variant_overrides`, `timeless_choices`, and `EditItemLines.edits`) in `PlanRequest` over `planJson`, resolve localized support gem names in `pobr optimize supports --compare`, add single-affix fallback scoring when combinations are disabled or budget-limited, and pin `musl-gcc` / `musl-dev` for cross-architecture musl CLI release builds. (#573)

### For developers

- Ship a zero-dependency universal ESM Developer WASM SDK (`sdk.mjs` and `sdk.d.ts`) in `pobr-wasm-v0.1.9-web.tar.gz` for Node.js, Bun, Deno, browsers, Web Workers, and Cloudflare Workers, providing one-line `createPobrEngine()`, structured `PobrApiError` handling, `PobrEngine` wrappers across all WASM exports plus all 17 typed planner methods, and stateful `PobrBuild` sessions with 14 auto-injecting planner helpers. (#566, #570, #573)
- Introduce the shared deterministic Rust planner engine (`crates/pobr-build/src/planner/`, 17 operations) and the single WASM `planJson` entry point while keeping `CONTRACT_VERSION` at `1` and preserving all existing `pobr` CLI subcommands. (#567, #570, #572)

### Internal

- Speed up the local Playwright release suite roughly 2x via an in-memory uncompressed loopback static server, CPU/RAM-aware worker scaling, overlapped `browser` and `controls` runs, reduced-motion defaults, cached Node WASM replay helpers, and resharded straggler specs with zero loss of test or axe coverage, and stabilize `tree-keyboard-decisions` by awaiting preview-gated button enablement before focusing `Allocate`/`Refund`. (#565, #575)
- Update Rust dependencies (`serde` 1.0.230, `serde_json` 1.0.157, `sha2` 0.11.3) and Web dependencies (`lucide-react` 1.92.0, `@playwright/test` 1.66.0, `miniflare` 5.20261208.1, `oxlint` 1.98.0, `tw-animate-css` 1.5.0, `vite` 8.4.4, `@vitejs/plugin-react` 6.3.1, `@types/node` 26.6.12, `@types/react` 19.3.4), and migrate Pages Worker tests to Miniflare v5 options. (#568, #569)

## [0.1.8] - 2026-12-18

PoBR now runs on Path of Exile 2 patch `1.0.0.5.3`, brings PoE 2 in-game item frames, skill and gem icons, and a GPU-accelerated passive tree art canvas to the Web planner, and ships a full-repository hardening, determinism, performance, and CI security pass across the engine, CLI, WASM layer, Web workspace, and data pipeline.

### Breaking changes

- None.

### Added

- Render PoE 2 in-game item frames (3-slice ornamental headers, rarity/Vaal/Fractured/Desecrated emblems, recessed inventory plates, and rune socket pips), skill and gem icons across the Skills panel and gem picker, and a GPU-accelerated passive tree art canvas (`TreeArtCanvas`) backed by optional same-origin WebP visual atlases with automatic fallback to SVG/text when no art archive is present. (#559)
- Show resistance cap shortfall and uncapped overcap suffixes in the results rail, Squire level and stat summary plus inline item library editing in the Items panel, and Overview findings and import review links when Summon Squire has no gear equipped or WeGame omits multi-choice campaign quest rewards. (#559)

### Changed

- Default new browser sessions to the PoE 2 `game` display mode with dark-surface contrast locks for light-theme item cards, paginate game-mode item library cards in batches of 24 to keep large libraries responsive, and compute passive tree edges once per layout change. (#559, #561)
- Enable WeGame import by default in local tunnel previews (`web/scripts/preview.mjs`). (#559)

### Fixed

- Harden engine, build, and WASM correctness and boundaries across calculation numeric/reservation/warcry/crit/EHP guards, item parsing/drafting/range resolution, i18n template formatting, passive tree allocation, XML scanning/merging/export, `EditSession` Full DPS and weapon-swap parity, and WASM `skill_metrics`/`full_dps` selection cache keys. (#561)
- Harden the Web workspace and Cloudflare Pages Worker: enforce same-origin checks, league path validation, and strict `400`/`413` body limits on `/api/trade/search`, guard global paste and loadout/import actions against async races, recover cleanly from crashed WASM workers, fix art atlas retry/fallback and tree pan/zoom bounds, and speed up passive route search with `O(V+E)` 0-1 BFS. (#561)
- Prevent stationary pointer hover events from overriding keyboard navigation in the gem picker popover. (#564)
- Tighten pipeline and runtime pack safety by bounding `runtime_pack` ZIP reads and handling corrupt archives, isolating bot tokens and ignoring fork PRs in `patch-sync-pr`, and preserving structured forward-mode coverage issues fail-closed in `patch:sync` receipts. (#561)

### Data

- Update international Path of Exile 2 game data and Simplified Chinese translations from patch `1.0.0.5.2` to `1.0.0.5.3` (`facts/1.0.0.5.3-1`, `locale/1.0.0.5.3-1`), preserving zero display-audit issues and zero L2 numeric regressions across all 32 reference builds. (#560, #562)

### For developers

- `SCHEMA_VERSION` remains `28` and `CONTRACT_VERSION` remains `1`; `PassiveNode` / `PassiveNodeDef` gain an optional `icon` key (`skip_serializing_if = "Option::is_none"`), `web/scripts/sync-art.mjs` adds optional SHA-256-verified WebP atlas syncing into `/data/art/manifest.json`, and `docs/build-model.md` and `docs/web-contracts.md` update schema references to `28`. (#559, #561)
- `importTradeItemsJson` now returns structured `ApiError` JSON on malformed or oversized (>100 items) trade payloads, `pobr-pack build` adds optional `--coverage-report-out`, and `pobr` CLI keeps all subcommands and flags unchanged while fixing `explain-mod` keyword flags, `+` signs and non-finite surfacing in `compare`/marginal deltas, fail-closed `try_current_data_dir()` handling, and duplicate full calculation on `--usage --full-dps`. (#561)
- Internal Rust workspace crates switch `PassiveTreeSpec` maps from `HashMap` to deterministic `BTreeMap` (`NodeId: Ord`), unify `ModFlags` name tables, replace `ConfigVisibility` JSON round-trips with zero-alloc `fields()`, remove dead `ModList`/`ModCache` types, and drop unused `pobr_item::apply_range` parameters. (#561)

### Internal

- Pin GitHub Actions to commit SHAs, hash-lock CI `setuptools` with policy checks, consolidate the L2 `output_snapshot` test suite into `tools/pobr-parity`, dispatch top-level XML build sections in a single pass, and deduplicate `PATCH_RE` across pipeline and devtools scripts. (#561)
- Stabilize release-tier browser specs by explicitly selecting grouped display mode and game-mode separators in WeGame equipment tests and awaiting configuration catalog load readiness in config guidance tests. (#564)

## [0.1.7] - 2026-12-18

Equipping Summon Squire gear is now faster and more direct across the Items and Upgrade pages, letting you copy compatible gear from your current build or weapon sets, paste copied in-game items into empty Squire slots, or jump straight into the Unique catalog and item crafter for the selected Squire slot.

### Breaking changes

- None.

### Changed

- Selecting an empty Summon Squire slot now shows direct quick actions to paste an item from the game, open the Unique catalog, or open the item crafter with Squire-valid default templates instead of opening a raw ring text editor, and the slot switcher now offers compatible items from your current build and inactive weapon sets alongside cross-hand weapon entries from the item library. (#557)
- Previews opened from the Unique catalog or item crafter for a Squire slot now default to applying to that Squire slot instead of the player's slot. (#557)

### Fixed

- Include `Squire Weapon 1` and `Squire Weapon 2` when clicking Try on for a weapon in the item library, include unlocked empty Squire slots when pasting items on the Upgrade page, isolate Squire limited-augment checks from player equipment, and preserve the target slot when saving fallback unique drafts. (#557)

## [0.1.6] - 2026-12-17

PoBR now supports Path of Exile 2 1.0's Summon Squire companion with six dedicated Squire equipment slots and Holyflame Link, broadens WeGame 1.0 share imports and PoE 2 1.0 modifier coverage, and adopts updated `locale/1.0.0.5.2-3` Simplified Chinese translations for patch `1.0.0.5.2`.

### Breaking changes

- The standalone WASM JSON API handshake is now schema `28` (previously `27`), adding optional `squire_items` (`SquireSlot` equipment) across build decode, encode, and calculation payloads. Update the bindings and WASM binary together; existing browser saves from `v0.1.5` and earlier migrate automatically on load. (#552)

### Added

- Add `Summon Squire` (`SquireCompanionPlayer`) companion planning with six dedicated Squire equipment slots (`Squire Weapon 1`, `Squire Weapon 2`, `Squire Helmet`, `Squire Body Armour`, `Squire Gloves`, `Squire Boots`) persisted in XML and JSON, independent Squire attribute/defence/weapon/dual-wield calculation, embedded active attack skill execution with support buff isolation, and full Web workspace support across the Paper Doll, Items panel, crafter, unique catalog, and trade replacement checker. (#552)
- Model `Holyflame Link` (`HolyflameLinkPlayer`) via minion link buffs, plus PoE 2 1.0 modifiers including `Decree of Loyalty`, Frenzy Charge consumed extra elemental damage notables, Warbringer `Imploding Impacts`, Oracle unlucky enemy hits, Banners life regeneration, and item-granted `Withering Presence`, and raise the charm limit cap from 3 to 6. (#552)

### Fixed

- Fix WeGame 1.0 share imports and the Cloudflare Pages Worker proxy to support PoE 2 1.0 fixed quest and logbook passive nodes, third rings (`Ring3`), Runic Meridians tattoo runes (`Chakra`), up to six ordered charms (default-disabled), Spirit and Ward item properties, multi-line modifier translation, support gem level delta stripping, captured beast/spectre/soul crystal mapping, `Bonded:` shaman runes, jewel radius/affinity, item flags, transient upstream RPC retries, and actionable import review notes for unexported data. (#552)
- Fix WCAG 2.2 AA light-mode text contrast on empty equipment slots in the Items paper doll. (#552)

### Data

- Adopt `locale/1.0.0.5.2-3` alongside `facts/1.0.0.5.2-1` for Path of Exile 2 patch `1.0.0.5.2`, clearing shadowed Simplified Chinese stat lines and adding missing 1.0 base names and translations with zero L2 regression across all 32 reference builds. (#551, #553)

### Internal

- Update `support-diagnostics` Playwright coverage to activate the WeGame-imported Stone Charm explicitly under default-inactive charm imports. (#555)

## [0.1.5] - 2026-12-17

PoBR now runs on Path of Exile 2 patch 1.0.0.5.2 with updated game facts and Chinese display translations, and preserves structured upstream error messages for WeGame and build-code imports behind `pobr.win`.

### Breaking changes

- None.

### Fixed

- Preserve structured Pages Worker JSON errors behind Cloudflare custom domains so upstream WeGame and build-code import failures on `pobr.win` report the actual upstream status instead of falling back to a self-hosting error message. (#540)
- Parse slower combo falloff modifiers (`Skills lose Combo X% slower`) across `Moderate Flow Affinity` and passive tree nodes, and keep the affinity `skill_stats` fallback test independent of upstream CSD text availability. (#548)

### Data

- Update international Path of Exile 2 game data and Chinese translations from patch `1.0.0.4.3` to `1.0.0.5.2` (`facts/1.0.0.5.2-1`, `locale/1.0.0.5.2-2`), preserving all reviewed display supplements and zero L2 regression across all 32 reference builds. (#547, #549)

### Internal

- Add Vitest Browser Mode for real Chromium component and layout tests, migrate Waves 1–3 of mock-backed UI specs out of full Playwright suites, deduplicate E2E matrix coverage, speed up Playwright smoke discovery and PR sharding, and harden local test runners and pre-push hook isolation. (#542, #543, #544, #545, #546)
- Add animated feature tour GIFs to the English and Simplified Chinese READMEs. (#541)

## [0.1.4] - 2026-12-16

PoBR now runs on Path of Exile 2 patch 1.0.0.4.3 with full three-weapon-set planning, Pale Sovereign's Demand affinity jewels, Prospero's Coin slots, Runic Meridians tattoo sockets, expanded 1.0 unique items and player minions, and broad modifier coverage across 1.0 builds. This release also completes a comprehensive pre-release hardening and cleanup pass across the calculation engine, interactive editor sessions, Web workspace, and offline data compiler.

### Breaking changes

- The standalone WASM JSON API handshake is now schema 27 (previously 26). Update the bindings and WASM binary together: `previewTreeConversionJson` has been removed, retired pre-1.0 passive trees (`0_1` through `0_5`) and legacy China `.build` files are rejected, `WeaponSwapInput` replaces `source_sets` with native third-weapon-set fields (`third_items`, `third_exclusive_nodes`, `weapon_set_mask`) and `TreeConnectivityRequest` adds `third_exclusive_nodes`, and `encode_build_json` returns `decode_error` when `base_code` is corrupt. Existing browser saves from v0.1.3 with `source_sets` migrate automatically on load. (#470, #476, #484, #518)
- Energy-driven meta skills and invocations without a modelled or configured event source now report zero trigger rate and zero DPS (while keeping per-hit damage) with `at_own_rate: false` and a `missing_source` diagnostic instead of falling back to casting at their own rate. (#487)

### Added

- Plan with a full third weapon set (Master at Arms / Manifold Master) across equipment, passive tree exclusive nodes, skill-group bindings, WeGame imports, and build export round-trips, plus Prospero's Coin `coin1`/`coin2` slots in the Web workspace. (#484, #488, #518)
- Model `Pale Sovereign's Demand` affinity jewels from verified `base/jewel_tables.json` (97 affinities), manual conquered-notable choices for `Heroic Tragedy` and `Undying Hate` Timeless Jewels, and Runic Meridians tattoo rune sockets. (#477, #483, #484, #500, #512)
- Project lookup diamond uniques (`Prism of Belief`, `From Nothing`, `Megalomaniac`) and 10 curated 1.0 and Abyssal uniques (bringing the catalog to 448 uniques, including `Grip of Kulemak` Abyssal Wasting riders) plus 9 PoE 2 1.0 player minions and skill links directly from game facts. (#503, #506, #519)
- Broaden PoE 2 1.0 modifier coverage across batches 18 through 24, including 1.0 ascendancy choice effects, conditional passives and combat conditions, defence/immunity/ailment modifiers, minion/Shade/Impale/Infusion/Darkness/Prowess/Glory rules, Splash/Overkill/Decay/TerrainChain/DetonationTime effects, and Spell Repeat/Echo DPS scaling. (#471, #477, #484, #487, #489, #501, #502, #504, #512)
- Surface owned and 1.0-native build configuration options directly in the Configuration panel, including previously hidden flag-driven and read-gated 1.0 options. (#510, #526)

### Changed

- Compile PoE 2 1.0 runtime data directly from neutral RePoE facts via `tools/pobr-pack`, decoupling `mod_scalability`, catalysts, unarmed data, jewel slots and radii, item-granted skills, runtime constants, weapon types, passive jewels, gem effects, skill overrides, trigger configs, base item overrides, socketables, stat descriptions, stat set labels, minions/spectres, passive trees, and `skill_stat_map` from the legacy `compat_seed` archive and retiring dead PoE 1 config options. (#486, #492, #494, #495, #496, #497, #498, #499, #505, #507, #508, #509, #511, #521, #523, #527)
- Unify Web configuration relevance generation onto `pobr-pack config-relevance`, include all 71 PoE 2 1.0 options while excluding retired Volatility options, and fail closed on missing evidence files. (#530)
- Prefer current localized gem names in skill level lines and recover cleanly from unsupported saved passive trees without losing edits or exports. (#476, #482)

### Fixed

- Harden interactive `EditSession` patching, weapon-set swaps, compound slot issue accumulation, flask state pruning, affinity option gating, diagnostic usage ledgers, XML attribute scanning/merging, weapon-set export round-trips, and non-finite (`NaN`/`Infinity`) XML/Party inputs. (#529)
- Fix calculation edge cases across unbacked Shade soak capping, player Intimidate effective-mode gating, Blind-on-Shock stage ordering and immunity checks, Armour Break Maim and Offering life scaling, Tailwind/Unravelling idempotency, Culling Strike refresh, charm pack gating, triggered Spell Echo guards, Unlucky enemy damage range, zero-cost Energy triggers, Burgeon channel duration generalization across all channelled skills, and real 1.0 Frostfire native stats. (#487, #525, #533)
- Harden item parsing and rules for Heatshiver base variants, resistance modifier scaling metadata, `Soul Core:`/`Idol:` lines, UTF-8 safe `strip_during_effect`, `Selected Variant` and `{enchant}` round-trips, `ExplodeMod` and Fragment `DetonationTime` rules, `S0` rule validation gates, WeGame charm charge parsing, and `Prism of Belief` / jewel-limit / CSD projection checks. (#531)
- Harden WeGame imports with per-item isolation, set-3 and equipment jewel support, structured warnings, and browser library quota sync, delete confirmation guards, and a 4 MiB local file import cap. (#485, #488, #518)
- Unblock four season 1.0 builds and expand the L2 reference corpus to 32 builds across 13 ascendancies, while repairing `data:update` parity test gating, `v3_lock` transport environment variables, streaming ZIP decompression limits, E2E data manifest checks, `display-audit` non-finite and third-set checks, `install-tool` lockfile verification, and `pobr-pack` path-traversal, unified actor supplement, atomic output, locale validation, and 20-policy schema checks. (#480, #481, #515, #517, #520, #522, #524, #534)

### Data

- Update international Path of Exile 2 game data and Chinese translations through patch `1.0.0.2.5` to `1.0.0.4.3` (`facts/1.0.0.4.3-2`, `locale/1.0.0.4.3-4`), moving `pipeline/data.lock.json` to an input-only `pobr-data-lock/v3` lock whose compiled outputs are verified deterministically at prepare time. (#473, #474, #490, #493, #513)

### For developers

- `CONTRACT_VERSION` remains `1` and `pobr` CLI subcommands and flags have no breaking changes; `pobr explain` now describes `SourceSlot` and `ExposureSource` tags and `pobr-cli` resolves classes via `import_build_from_code_with_classes`. (#470, #500, #520)
- `tools/pobr-pack verify-rules` now validates all 20 policy schemas offline with strict unknown-field checks, and `pobr-pack config-relevance` exposes the single-source config-relevance generator used by `devtools`. (#530, #534)

### Internal

- Remove over 5,000 net lines of dead code, retired `pobr-data-adapter` receipts, pre-Rust Web display helpers, Radix UI remnants, duplicated CSD matchers, and symmetric `special_mods.json` boilerplate with zero calculation or snapshot changes, and consolidate shared `devtools` and `pobr-parity` helpers. (#528, #532, #535, #536, #537)
- Split Web CI validation and share default-branch WASM and Playwright caches across PR runs, and align repository, architecture, API, mechanics, pipeline, and release documentation across the codebase. (#478, #479, #514, #516, #538)

## [0.1.3] - 2026-12-14

PoBR now recognizes more Path of Exile 2 1.0 builds and keeps weapon set choices intact when you edit them. You can craft more bases from current game data and compare the unique items already in your build or library.

### Breaking changes

- For PoE2 1.0, use `DecayInflictedPerSecond` to read how quickly Profane Decay is applied. `DecayDPS` measures damage only and returns zero for this non-damaging debuff. (#465)

### Added

- Try new swords, daggers and traps in the item crafter. See available modifier ranges and compare the actual rolls of imported unique items. (#465)
- Inspect stored Impale damage, Shade life and limits, and the benefits of a single banner placement, warcry or flask use. (#465)
- Set Stealth, Ambushing and Boosted conditions for the relevant skills, and distinguish recent flask use from active flask effects. (#464)
- Use the in-browser agent bridge and WebMCP tools to inspect and interact with the planner. The bridge declines actions marked for human confirmation. (#463)

### Changed

- The command palette, tree search, menus and other controls now use the same UI component library. (#463)

### Fixed

- Trap groups can select the weapon set with the required tool. Supports check the equipped weapon and report incompatible combinations. (#464)
- Correct Runic Ward imports, shield scaling, warcry cooldowns and conditional support effects. (#464)
- Preserve third-set identities and class-specific passive bonuses. Resolve renamed gems by ID and distinguish same-named armour when the item's local defences identify it. (#465)
- Correct block and critical-hit defence, Poisonburst Arrow damage, minion Spirit costs and bonuses for spells that cost Life. (#465)
- Select nodes on the comparison tree without a tooltip intercepting clicks. Start a new equipment comparison immediately after cancelling the last one. (#465)
- Click navigation tabs even when a toolbar hint overlaps them after you close the stat inspector. (#467)

### Data

- Stay on game patch 1.0.0.2.5. The bundled snapshot includes weapon restrictions and class-specific passive variants. (#464, #465)

### For developers

- Crafting responses include optional base and modifier descriptions and roll data. Weapon swap requests and decoded builds can carry the original set numbers in `source_sets`. (#465)

### Internal

- Verify the Chinese jewel draft by its accessible name when testing narrow screens. (#468)
- Reuse verified data across CI jobs and check the merge tree before reusing validation results. (#462)

## [0.1.2] - 2026-12-13

WeGame imports now recognize new and renamed gems and swords from the China realm. Reimport a share to restore skill groups or equipment that an earlier import missed. (#458, #459, #460)

### Breaking changes

- None.

### Fixed

- A Knight can import Summon Squire with Earthrend and its linked supports intact. WeGame imports also recognize the current names for Bloodied Blade, Blade Conduit, Rending Dash and Charged Slash, while retaining older names for saved shares. Squire equipment and its separate damage remain unmodeled. (#458)
- Heavy Projectiles I and II now grant 10% and 15% more projectile damage respectively. This applies to the projectiles from Charged Slash and leaves its melee strikes unchanged. (#458)

### Data

- Update Simplified Chinese names for 116 gem IDs and 40 sword base IDs on patch 1.0.0.2.5. All 87 reference builds retained their recorded numeric results. (#459, #460)

## [0.1.1] - 2026-12-12

PoBR now uses Path of Exile 2 data from patch 1.0.0.2.5. You can drag outer ascendancy nodes clear of the toolbar, and the Simplified Chinese interface now shows Chinese names for the new Duelist and Shadow ascendancies.

### Breaking changes

- Custom readers of compact Simplified Chinese packs that enforce a single language must also allow the declared `i18n/zh-TW/display_texts.json` fallback. The WASM API schema and saved build format are unchanged. (#453)

### Changed

- When a Simplified Chinese label is missing, PoBR checks the international Traditional Chinese name and converts it to Simplified characters before falling back to English. This covers classes, ascendancies, passive nodes, gems and item bases. The Traditional Chinese interface uses the international names directly. (#453, #457)
- Search for gems by the converted Chinese name shown in the picker. A failed script converter download preserves available Chinese translations. (#453)

### Fixed

- Zooming and panning near an outer ascendancy no longer pull the view back toward the main tree. You can bring nodes at any edge into the centre of the canvas and allocate them. (#452)

### Data

- Update the international game snapshot and language pack from 1.0.0.1 to 1.0.0.2.5. All 87 reference builds retained their recorded numeric results. (#454, #455)

## [0.1.0] - 2026-12-11

PoBR now supports Path of Exile 2 1.0.0.1 end to end, including the `1_0` passive tree, 1.0 skill and combat rules, six charm slots, and updated socketables. The Web planner also adds full passive-path hover previews, mixed-language item affix editing, lighter bundles, and WCAG 2.2 AA accessibility fixes.

### Breaking changes

- The standalone WASM JSON API handshake is now schema 26 (previously 23), covering localized item line spans, native rule metadata, and version-capped six-charm-slot payloads. Update the bindings and WASM binary together; clients that check the schema must expect 26. (#431, #433, #438)

### Added

- Support Path of Exile 2 1.0 combat and skill mechanics, including version-gated `1_0` passive trees, six charm slots, dual-wield alternating and simultaneous hit scheduling, crossbow ammo per-shot costs, totem per-use costs and shared cooldowns, Mortar Cannon grenade cooldown inheritance, `ConsumedChargeEffect` and `CannotConsumeCharges`, Blackflame, Frostfire, Banner Glory and armour-scaled exposure, Sorcery Ward separate aegis capping, Glacial Cascade final-burst freeze consumption, Inevitable Critical Hits missed-crit penalties, elemental prevented recoup, loot rarity caps, split shield base classes, and 1.0 preview unique modifiers. (#435, #438, #441, #445, #446, #448)
- Hover any unallocated passive node to preview the complete path with total and per-point stat deltas before allocating points. (#440, #443)
- Edit item affixes and search modifiers across mixed English and Chinese text while preserving original source headers and line spans. (#431, #442)

### Changed

- Prefer native game facts over compatibility fallbacks for passive nodes, skills, enemy configuration, ring-slot modifiers, and 1.0 socketable/quality tables. (#433, #446, #448)
- Load Chinese script conversion (`opencc-js`) lazily and remove UI locale bundles from the WASM worker to shrink initial load size, while refining light-mode contrast, topbar and page spacing, and WCAG 2.2 AA focus and label semantics across the Web workspace. (#437, #443, #445)
- Accept 1.0 off-hand weapon categories in trade search and unify 1.0 hotfix patch-version parsing across the pipeline and UI. (#435, #443, #445)

### Fixed

- Recognize `replace_off_hand_unarmed_attack_stats_with_shield_wieldable_type` and combined shield armour-and-evasion scaling so Parry and Shield Throw compute shield damage accurately, assign fallback form indices for new or renamed 1.0 multi-stat-set skills such as Shockburst Shards, expose `TotalCharges`, and scope `base_decay_to_inflict_per_minute` to Decaying Hex. (#449)
- Harden 1.0 dual-wield ailment calculations, rule fallbacks, mixed-language item editing, Chinese script caching, Worker route guards, and strict display-audit raw-ID and locale purity checks across `en-US`, `zh-CN`, and `zh-TW`. (#436, #441, #442, #443, #444)
- Support 1.0 `GemTypes` schema and socketable/passive-tree metadata in `pobr-pack`, and resolve historical tree conversion detection in browser smoke tests. (#444, #446, #448)

### Data

- Update international Path of Exile 2 game data from 0.5.5.10 to 1.0.0.1 using `facts/1.0.0.1-1` and `locale/1.0.0.1-1`, including the `1_0` passive tree, updated gems, socketables, `configGameRelevance.json`, and L2 output snapshot across 87 reference builds. (#446, #448, #449)

### Internal

- Sync `mise.lock` with Rust 1.100.1 and refreshed Node, pnpm, and GitHub CLI toolchains, add `oxlint`, Playwright E2E typechecking, live CSP and axe-core WCAG 2.2 AA smoke checks, bundle-size and unused-UI-key guards, update the full browser release E2E suite for 1.0.0.1, and enforce architecture, rule, web, and release invariants in CI. (#434, #436, #437, #439, #444, #445, #451)
- Refresh bilingual README planner copy and banners. (#432)

## [0.0.60] - 2026-12-03

You can now try on equipment and compare support gems before changing your build. The passive tree lists matching nodes, and the build library lets you inspect a saved stage without leaving the stage you are editing.

### Breaking changes

- None.

### Added

- Paste an item into a slot or try it on from the item library. Switch between compatible slots to compare the results; your gear and stats stay unchanged until you equip it. (#429)
- Open an equipped slot directly from its removal-impact row in Overview. Returning to Overview restores your selected metric and place in the list. (#429)
- In the main skill group's support picker, turn on candidate comparison to see how each visible gem would change damage. Highlight a gem to inspect its resource costs and any new modifiers the engine cannot model. (#429)
- Search the passive tree by name, modifier or node ID. Select a result with the mouse or keyboard to locate it on the canvas without allocating it. (#429)
- Preview a saved stage's character, skills and equipment in the build library before deciding which stage to open. (#429)

## [0.0.59] - 2026-12-02

The planner now uses international PoE 2 data for 0.5.5.10. Equipment, passive tree and skill edits can update the current build without sending the entire build back to the engine.

### Breaking changes

- The standalone WASM JSON API handshake is now schema 23 (previously 22). Update the bindings and WASM binary together; clients that check the schema must expect 23. (#424)
- `pobr calculate-build` no longer accepts `--reference-basis`. For comparisons against an exporter's reference values, use `pobr-parity calculate-build --reference-basis`; ordinary build calculations still use `pobr`. (#424)
- Rust integrations that depended on `pobr-core` must move calculation imports to `pobr-calc`, parser and rule imports to `pobr-rules`, and display catalog imports to `pobr-build`. (#424)
- Scripts that read the production data lock must handle `pobr-data-lock/v3`. To install the pinned snapshot without parsing the lock, continue to use `mise run data:prepare`. (#427)

### Changed

- Item crafting fields and comparison cards reflow as text size changes, and controls on the Config and Upgrades pages align consistently. (#420)
- The Web planner applies edits to the current build session. Standalone WASM clients can use `start_build_session_json` and `apply_build_patch_json` for revision-checked edits, including changes to equipment, skills, passives and flasks. (#424)

### Data

- Update international game data from 0.5.5.8 to 0.5.5.10 using `facts/0.5.5.10-1` and `locale/0.5.5.10-1`. The Web and standalone WASM distributions retain Simplified and Traditional Chinese names. Available mainland-client text comes from the earlier 0.5.5.5 capture; it is not a new mainland-client snapshot. (#426, #427)

### For developers

- New facts and locale releases can open a review PR automatically. Adopting those inputs into the active data lock is a separate step that verifies the compiled snapshot, compact pack, translated display and build outputs. (#424, #426, #427)

### Internal

- Update Rust to 1.100.1 and refresh Cargo and Web dependencies. (#421, #423, #425)
- Document the release checks and workspace setup, add an offline Markdown link checker, and shorten browser layout tests without removing viewport coverage. (#417, #418, #419, #420)

## [0.0.58] - 2026-11-26

This release ships a ~24% smaller and faster-starting WASM engine, improves responsive layouts from phones to ultrawide monitors, and fixes a batch of damage, defence, minion, totem and skill calculation discrepancies across PoE2 builds. Game data remains at 0.5.5.8.

### Breaking changes

- None.

### Changed

- Smaller, faster-starting WASM engine: switching the release build to size optimisation with full LTO and trimmed Unicode regex tables cuts the raw `.wasm` binary by ~24% (7.6 MiB to 5.8 MiB) and reduces WASM compile and single-build calculation latency while keeping calculation outputs identical. (#412)
- Responsive Web workspace across mobile, split-screen desktop and ultrawide monitors: Items, Skills and Passive Tree avoid collapsing on narrow desktop viewports (`1024–1200px`), mobile places the Passive Tree canvas first with a 2+3 flask/charm grid and horizontally scrollable Calcs tabs, and ultrawide screens unlock multi-column workbenches for Items, Skills, Upgrades, Config, Calcs and Compare. (#413)

### Fixed

- Apply Wolf and Wyvern shapeshift form bonuses, scale and prioritise Blasphemy aura curses, honour incoming and outgoing elemental resistance-ignore modifiers, and apply Meat Shield minion damage dealt/taken multipliers and Danse Macabre offering effects. (#411)
- Fix Buckler shield-condition checks, all-armour defence pools, host meta-totem limits, totem average-damage views and placement resource rates, base cooldown recovery without an explicit skill cooldown base, minion life final multipliers and channelled skill times. (#411)
- Fix dual-wield double-hitting skills, Unleash seal scaling, periodic skill views, Spirit reservation ordering, Energy Shield caps, Atziri's Communion, per-effect stat-set selection, local "no physical damage" weapon modifiers and parsing of the Inherited Strength warcry modifier. (#411)
- Fix wrapped Passive Tree top bars overlapping tree edit error banners on shorter desktop viewports, keep ultrawide Config option columns within a readable 48rem width, and clean up mobile topbar and Skills header spacing. (#413, #415)

### Internal

- Add the repository-local PoE2 `audit-builds` agent skill and build source catalog for repeatable parity audits, add CSS invariant and responsive viewport E2E regression tests, and use cross-platform paste shortcuts in E2E tests. (#413, #414, #415)

## [0.0.57] - 2026-11-23

Choose, craft and replace jewels directly in passive sockets. This release also corrects damage, recovery and defence calculations across a range of builds, and preserves more weapon-set details on import and export. Game data remains at 0.5.5.8.

### Breaking changes

- Several WASM endpoints now return structured JSON errors where they previously returned plain text. Integrations that match error messages should read the structured error payload. (#400)
- PoB build-code encoding and decoding now cap inputs at 16 MiB. The decode limit includes whitespace in the encoded input. (#400)
- Legacy `.build` imports reject passive or skill weapon-set values outside 0, 1 and 2, and reject a passive assigned exclusively to both sets. (#396)

### Added

- Search for unique jewels in English or Chinese, configure their rolls, or craft a jewel for the selected passive socket. Preview the change before applying it, and undo the replacement and any dependent passive refunds together. (#392)
- Calculate Cast on Dodge using dodge rolls per second. The Web and CLI explain when a triggered skill is shown at its own rate because the Energy input is missing. (#394)

### Changed

- Passive reports make node details easier to scan, and workspace and startup errors use the selected interface language. (#391, #393)
- The command palette uses built-in keyboard navigation, and frequently used calculation queries avoid allocating temporary modifier names. (#408, #409)

### Fixed

- Count regeneration transfers once, apply debuffs and support buffs only on compatible weapon sets, and calculate Poison duration, Aggravated Bleeding, Living Lightning and crossbow costs and reload effects from their relevant skill inputs. (#394, #395)
- Apply rarity-specific armour break, culling and Wolf Pounce rules. Keep weapon-set assignments when sharing planner files and recognise the alternate weapon set in supported `.build` imports. (#396)
- Preserve explicit XML config values and apply quest and condition defaults when the corresponding input is absent. Keep item selection and dual sockets through item edits, and preserve passive route ordering. (#400, #407)
- Correct dual-wield damage and critical hit breakdowns, Energy Shield recovery, Shock avoidance, spell block, Full DPS multipliers, max hit, damaging ailments and fractional item bonuses. Keep enemy Chill separate from self-Chill. (#399, #401, #403)
- Update the current stage when switching loadouts, recover from failed worker startup, show channel formulas in Calcs, and keep tree hover responsive. Late equipment comparisons no longer cancel newer comparisons, and support capacity respects manual edits until occupancy changes. (#397, #408)

### For developers

- Build with Rust 1.100.0, mise 2026.11.12, Node 26.13.1 and pnpm 12.21.0. Public `ModDb` and `ModList` query signatures remain compatible. (#407, #409)
- Data acquisition and developer tools handle failed transports and invalid inputs more consistently. The retired PoB2 catalog sync task is removed. (#398, #404)

### Internal

- Verify the full CI gate on the exact PR commit, share pinned-data preparation across workflows, and lint the WASM feature in CI. Remove obsolete assets, scripts and unused Web dependencies. (#402, #404, #405, #406, #408)

## [0.0.56] - 2026-11-20

The Overview now guides you from importing a build to planning upgrades, keeping a baseline and sharing the current stage. Passive previews show exactly where to add or refund points, and applied support and equipment changes stay easy to review and undo. This release uses game data 0.5.5.8.

### Breaking changes

- None.

### Changed

- Review an imported build in the Overview and open passive planning, support recommendations, equipment upgrades or current-stage sharing directly. Keep a copy of the original build to compare later. (#389)
- See additions and refunds together on the passive tree, or focus on either group. Plan within the current point budget or explicitly approve a future plan that needs more points. (#389)
- Review applied support swaps and the slot used for an equipment replacement while the build recalculates. Both changes offer undo. Back to trade restores the original market slot. (#389)

### Fixed

- Keep long import and share codes in scrollable fields, reopen the import form on failure, and move focus to the Overview after a successful import. (#389)
- Count the original passive allocation on disconnected imports. Routes include the points needed to reconnect a branch, and a disconnected main tree or ascendancy disables automatic refunds. (#389)
- Preserve the app header when moving focus between pages, and avoid replaying the support recommendation scroll when the gem catalog loads. (#389)

### For developers

- `previewTreeEditJson` includes an optional `current_points` summary of the original allocation, even when the requested edit is invalid. (#389)

## [0.0.55] - 2026-11-19

Support recommendations now show the expected gains and which gems to swap, with the complete setup available on demand. Equipment details recognise more imported desecrated affixes and place them in the appropriate prefix or suffix group. Game data remains at 0.5.5.8.

### Breaking changes

- WASM JSON schema 22 allows `classifyItemLinesJson` to return an `affix` without a `tier` or `tier_total`. Check for `tier` before using it. `tier` and `tier_total` still appear together. (#386, #387)

### Changed

- Review support recommendations below the gem editor. Compare estimated metrics and see which supports to equip or remove before applying a setup, or expand the result to inspect every gem. (#386)

### Fixed

- Recognise eligible desecrated affixes on imported equipment, including jewels, while preserving known natural tiers. Check the item's base and the complete modifier before assigning a prefix or suffix, and use compatible modifier tags to verify catalyst scaling for desecrated rolls. (#386)

## [0.0.54] - 2026-11-18

Equipment details now put innate modifiers, enchantments and socketed effects first, with responsive prefix and suffix columns and clearer catalyst tiers. This release also makes the build library, calculation details and comparison controls easier to use on small screens. Game data remains at 0.5.5.8 and the WASM JSON schema stays at 21.

### Breaking changes

- None.

### Added

- See imported modifier source markers and game tags alongside tier labels, including on catalyst-quality equipment. Use Game cards for a compact, game-inspired alternative to the default grouped details. (#382, #383)
- Browse and preview compatible runes before changing a socket. Compare two editable stages and copy supported changes in either direction, with confirmation before overwriting data. (#383)

### Changed

- Find saved builds first in a populated library, open import directly from the navigation, and see what stage shares and workspace backups include. (#383)
- Navigate directly from recovery warnings, skill groups and import receipts to the corresponding calculation details, full DPS or omitted modifiers. See separate passive budgets and distinguish trade weights from replacement calculations. (#383)

### Fixed

- Preserve catalyst quality and special modifier markers on WeGame imports. Resolve tiers for complete native affixes when the display values identify a unique roll, including when a named catalyst is present but modifier tags are absent. (#382, #383)
- Keep result values legible at large font sizes on narrow screens, and show rounded recovery formulas with their raw values in the expanded calculation steps. (#383)
- Open the import form from the results panel or command menu while the build library is already open. Reject invalid imported character levels before saving and keep the current stage export available when no source loadouts match. (#383)
- Restore exactly the builds in a confirmed workspace backup when another tab saved changes during the import. (#383)

### For developers

- Add interface languages through message catalogs with checked keys and placeholders. Versioned game text continues to use its own locale data. (#383)
- Start a local browser preview with `mise run web:preview` and optionally share it temporarily through a Cloudflare tunnel. (#383)

### Internal

- Verify that restoring a workspace backup advances the browser sync generation and preserves saved builds, stages and values. (#384)

## [0.0.53] - 2026-11-17

Upgrades now show reference affix tiers, sources and roll ranges without requiring T1 items in trade searches. Item details recognise more hybrid affixes and show source labels from imported text, while the passive tree opens on the full tree instead of zooming into the ascendancy. The game data remains at 0.5.5.8 and the WASM JSON schema stays at 21.

### Breaking changes

- None.

### Added

- Expand an upgrade reference to see each tier's roll range and level requirement. Trade searches still use per-stat weights; the upgrade estimate uses a representative roll rather than calculating every tier. (#380)
- Item details show labels for annotations such as crafted and fractured (locked), and use consistent colours for attributes and damage types across display modes. The saved item text is unchanged. (#380)

### Fixed

- Item details recognise complete hybrid affixes across multiple lines and rank special affixes in their own source pools. Ambiguous or out-of-range rolls stay unclassified. (#380)
- The passive tree opens at the overview when loading or returning to the tab. Ascendancy focus and planner navigation still work when explicitly selected. (#380)

### For developers

- `mise run data:migrate` collects offline measurements and reviewable drafts for a data bump without applying or accepting new baselines. (#378)
- `mise run patch:status` reports data releases, adoption, CI and deployment evidence without changing anything. Missing evidence is reported as unknown. (#379)
- Item-line JSON adds the optional `modifier_sources` array. The WASM JSON schema and data contract versions are unchanged. (#380)

## [0.0.52] - 2026-11-15

PoBR now uses Path of Exile 2 international 0.5.5.8 data. ItemCrafter shows native item-class names in English, Simplified Chinese and Traditional Chinese while preserving the selected class and saved items. The WASM JSON schema version stays at 21.

### Breaking changes

- None.

### Added

- ItemCrafter uses the loaded game and locale catalogs for class labels. Switching languages keeps the selected class, draft text and saved item unchanged; older packs without the optional native class member retain their existing labels. (#374)

### Fixed

- The strict display audit starts correctly under Node's native TypeScript stripping mode. (#375)

### Data

- Updated the international data target to 0.5.5.8 with `game/0.5.5.8-1` and `locale/0.5.5.8-1`. Numeric outputs are unchanged for the 87 recorded regression builds. (#376)

### For developers

- The data contract accepts an optional native item-class member and ID-scoped translations while retaining compatibility with older packs. The data contract version stays at 1. (#371)
- The fixed PoB2 reference still uses 0.5.5.5. With active 0.5.5.8 data, L3 reports continue but agreement assertions are skipped because the game versions differ. (#376)

### Internal

- Documented how to replay a known data target locally and clarified the current framework, data status and distinction between offline validation and adoption. (#369, #370, #373)
- Pure modifier tests no longer depend on the active game-data package. (#372)

## [0.0.51] - 2026-11-13

Saved workspaces can now open their readable builds when another entry is damaged, and stages show a notice when they were saved with a different game-data version. Passive-tree class starts and point budgets, skill types and weapon conditions now use the loaded catalogs. The WASM JSON schema version is now 21.

### Breaking changes

- The WASM JSON schema version is now 21 (was 20). WASM callers and frontends that check the handshake must expect 21 and use the matching engine build and contract, including the new `dataInfo()` export. (#365)

### Added

- Stages record the game-data version when created or edited and show a notice when it differs from the loaded data. Legacy saves still open, and viewing a stage leaves its saved data version unchanged. (#365)

### Changed

- Passive-tree class starts, default travel attributes and point budgets come from the engine and tree metadata. A point budget that cannot be determined shows as unavailable. (#363)
- Weapon conditions follow the loaded weapon catalog. An unknown weapon flag keeps the generic one-handed/two-handed and melee/ranged properties and reports a diagnostic; unsupported type-specific damage remains diagnosed. (#362)

### Fixed

- An unreadable saved build, stage or baseline no longer prevents the rest of the workspace from opening. A recovery notice offers the original data for download and pauses automatic saving. Invalid imported workspace files are still rejected as a whole, preserving the current workspace. (#363)

### For developers

- Skill types map to engine bits by name, so reordered or larger tables retain their meaning. Missing named types are diagnosed and their scoped rules match no skills. (#361)
- The new WASM `dataInfo()` export returns the loaded game-data version, passive-tree label and locales. The engine owns the tree-label mapping and rejects unknown game-version families or mismatched tree metadata before replacing active data. (#365)
- Data bumps report per-build, per-stat output changes against a recorded PoBR snapshot. PoB2 reference gates run only when the reference game version matches the loaded data; otherwise they report the mismatch. (#364)
- `mise run data:accept` runs multi-version smoke checks, corpus calculations, a strict display audit and the data-bump browser smoke test, then reports each result. (#366)

### Internal

- Removed the obsolete separate `support_display` input; gem descriptions use the game and locale packages. The package pins remain `game/0.5.5.5-3` and `locale/0.5.5.5-4`, with the same runtime identity. (#360)
- Updated locale release instructions to review `expect.package` pins before publication, verify the immutable Release and then update PoBR's lock. (#367)

## [0.0.50] - 2026-11-11

Skills triggered by a meta gem whose Energy source PoBR does not model (Cast on Dodge, Cast Fire Spell on Hit and similar) now show 0 action rate and 0 DPS instead of a number based on the spell's own rate of use, and the app says why. Minion configuration options such as Onslaught and Chaotic Might now change the minions, stats like Evasion and Block show as percentages, and a page that fails to render no longer blanks the whole app. Builds saved in v0.0.49 open unchanged, and the WASM JSON schema version is now 20.

### Breaking changes

- The WASM JSON schema version is now 20 (was 19), because the app now requires the new `displayCatalogJson()` export; a cached older engine fails the version handshake instead of breaking later. No existing request or response field changed, so consumers that do not check `schemaVersion()` need no code change; consumers that compare it must expect 20. (#348)

### Added

- Calcs: the Miscellaneous category (gem level, light radius, item rarity) is shown again, and the Compare table also lists stats outside the usual sections when they changed or are non-zero. (#348)
- Skills triggered by an unmodelled meta gem now carry a short note beside the 0 DPS (results rail, Overview headline and skill ranking, Skills list and detail, Calcs skill metrics) naming the meta gem, plus an Overview "needs attention" warning. Affected skills stay in the Overview ranking with an empty bar. (#357)
- A page that fails to render or load no longer blanks the app: the error is shown on that page with a download of a backup of the current workspace, and the other pages keep working. (#352)

### Changed

- Main skills triggered by meta gems whose Energy event rate PoBR does not model (Cast on Dodge, Cast when Stunned, Cast Fire Spell on Hit, Reaper's Invocation and similar) now show 0 action rate and 0 DPS, and the limitation names the gem. This is deliberate: the old number was the spell's own cast rate, not the rate the meta gem triggers it, so it overstated or misstated DPS. The average hit is kept, and no new trigger rate is modelled. Among the corpus builds, only the four that use Cast on Dodge or Cast Fire Spell on Hit change. (#353, #357)
- Stats that are percentages (evade, block, deflect, damage reduction and about a hundred more) now show with a `%` sign, and Compare shows their change in percentage points (for example `+20 pp`). Comparison colours now follow the engine's own list of which direction is better, so damage-taken rows, `TakenMulti*`, survival time, costs, attribute requirements and totem, trap, mine, warcry and channel times are no longer coloured the wrong way. ES recharge rate and freeze and electrocute buildup show as plain numbers, not percentages. Flask and charm recovery, uses, charges, duration and area now count as higher is better. (#348)
- Resistance findings use your build's own resistance cap instead of assuming 75%. A raised cap no longer misses a warning, a lowered cap no longer gets a false one, and "Fix in Upgrades" targets the real cap. (#352)
- Shield skills (shield-scaled added damage, Raise Shield and Parry style groups) now read the same Armour, Evasion and Energy Shield as the item panel, including hybrid bases, whole-point rounding and per-level defences. In the audit example the skill saw 1529 Armour against 1657 on the panel. (#351)

### Fixed

- Minion configuration options now take effect on minions: Onslaught, Chaotic Might, Unholy Might, Full Life, Full Energy Shield, Leeching Energy Shield and minion Rage did nothing before. Minions also no longer inherit the character's Full Life, leech, Rage and similar state. The six minion charge options remain unsupported and are shown as unread in the line ledger. Builds with minions can change; for example the corpus build `spirit-walker-09` goes from 312,585 to 332,883 DPS, matching the PoB2 export of its attack speed. (#347)
- Incision (and Bleed IV) from a support in any skill group now counts for the main skill, and the "# of Incision Stacks" option is no longer hidden when Incision is in a different group. Incision on a minion's attacks (Wolf Pack, Wild Protector) counts too. In the example, bleed chance goes from 0% to 100%. (#349)
- Reduced local defence lines, such as `50% reduced Evasion Rating`, now lower the item's own defence instead of acting as a character-wide increase. (#351)
- Coal Stoker no longer shares the fire part of an "all elemental resistances" source, such as the Stag charm spirit's, to cold and lightning. Stag with Coal Stoker now gives 30/30/30 instead of 30/45/45. This follows PoB2 and has not been checked in game. (#354)
- Calcs no longer shows Chinese full-width colons and commas in English text. (#352)
- Passive tree: the hover tooltip now follows the attribute choice after you change it. (#352)
- Browsers that block `localStorage` or have it full no longer break the app: preferences fall back to defaults and your choices are kept for the session. (#352)

### For developers

- New optional field `unmodelled_meta_trigger: { meta_gem_id, host_skill_id }` on the `calculate_build_json` response and on each `skill_metrics_json` row. It appears only for a main skill whose meta gem's Energy event rate is not modelled, and is omitted otherwise; `unsupported_modifiers` is unchanged. It is additive, so the schema version is not affected. (#357)
- New static WASM export `displayCatalogJson()` returns `{id, category, value_type, higher_is_better}` for every display stat and needs no game data. Use `value_type: "Percent"` to add `%` (values are 0-100) and `higher_is_better` to colour comparisons. The calculate response is unchanged. (#348)
- `pobr calculate-build` default output reports 0 action rate and 0 DPS for skills triggered by an unmodelled meta gem. The reference-basis recomputation now also runs for them, so `reference.at_own_rate_of_use` is `true` and exports are compared at the spell's own rate, not against zeros. (#353)
- `mise run audit:display` reports "0 DPS explained: unmodelled meta trigger" for these skills, so an explained zero is distinguished from an unexplained one. (#357)

### Internal

- Removed unused UI components, the old comparison list and two unused dependencies; consolidated duplicate trigger and modifier tests and strengthened data-loading and localization tests; the scratch browser test is split into equipment and heat-map regressions; script tests are discovered automatically; performance diagnostics stay opt-in. (#346)
- Fixed the driver tests of `mise run check:pr`: they no longer inherit the caller's `POBR_DATA_ROOT`, which made "Automation contracts" fail on local runs. (#350)
- `AGENTS.md` gains a "Common pitfalls" section for agent environment errors, and the maintainer guide orders mechanism sources as game data, Wiki/PoE2DB, `agent-docs/`, PoB2 Lua. (#355)
- JSON imports in the web code declare `with { type: 'json' }` and a test guards it. Without it every browser test spec failed at collection since #348, so `mise run e2e` ran 0 tests and `mise run audit:display` failed. (#356)
- CI no longer installs `lua-dkjson` with apt. Nothing in CI loads it and local oracle runs use the copy bundled with PoB2, so an Ubuntu mirror outage no longer blocks the Rust test shard. (#358)

## [0.0.49] - 2026-11-07

Layout fixes. The Skills page uses the full width like the other pages. The left rail's damage split lines up with the rows below it. Dragging the passive tree's side column no longer stutters, and the tree's top bar no longer covers the ascendancy hint. Builds saved in v0.0.48 open unchanged, and the WASM JSON schema version stays at 19.

### Breaking changes

- None.

### Fixed

- Passive tree: dragging the side column's edge no longer stutters. The tree keeps its size while you drag and lays out once when you let go. (#342)
- Passive tree: when the tree's top bar wraps to two rows (a narrow tree area, or the longer Chinese labels), it no longer covers the "Pick an ascendancy" hint, the edit error or the import notice. They now sit below the bar. (#342)
- Skills page: the gem list and support picker use the page's full width. Wide windows show two columns: the socket group's gems on the left, and Add support plus the optimizer on the right. The support picker's description and search box no longer touch. (#343)
- Left rail: the damage-type split (Cold, Lightning, Fire, Physical…) and its colour dots no longer touch the window edge. They line up with the rows below. (#340)

### For developers

- `mise run warm` now also works on filesystems without copy-on-write, such as ext4. It falls back to a plain copy that preserves timestamps, after checking for free space, and it copies atomically. (#341)
- The browser suite runs the tests of one spec file in parallel, and the exhaustive config sweep is split into four tests (`… (share 1/4)` to `(share 4/4)`). A tree-only change's `affected` tier takes about 170 s instead of 217 s, and the release tier about 11.5 minutes. (#344)

## [0.0.48] - 2026-11-07

The passive tree's side column now resizes by dragging its edge and remembers its width. Browser tests moved out of cloud CI into a local, tiered runner, and every release now runs the full browser suite before it is tagged. Builds saved in v0.0.47 open unchanged, and the WASM JSON schema version stays at 19.

### Breaking changes

- None.

### Added

- Passive tree: drag the side column's left edge to resize it, between 22 and 44rem and at most 48% of the page. The edge also works from the keyboard (arrow keys, Shift for bigger steps, Home/End), double-click resets it, and each browser remembers the width. This replaces the width slider, which also forgot its value between visits. (#337)

### For developers

- `mise run e2e [smoke|affected|default|release]` runs the Playwright suite locally: a 20-test `@smoke` tier, the specs affected by your changes (the default), today's default run, or the full matrix plus the isolated configs. It rebuilds only stale WASM, data and dist, and gives each worktree its own port on 127.0.0.1. (#338)
- Cloud CI no longer runs the browser suite: `mise run ci` drops `--e2e`, and only the data-bump smoke spec still runs in the cloud when the data lock changes. Releases run `mise run e2e release` locally, and `mise run release:e2e-check` must pass on the merge commit before tagging. (#338)
- `mise run check:pr --quick` runs fmt, `cargo check` of the affected packages, i18n, typecheck and the Vitest tests related to your changes, in seconds. `check:pr` now really passes `--maxWorkers=4` to Vitest. (#338)

## [0.0.47] - 2026-11-06

A maintenance release: the passive tree and the Skills page do less work while you use them, and release notes now come from this changelog. Builds saved in v0.0.46 open unchanged, and the WASM JSON schema version stays at 19.

### Breaking changes

- None.

### Changed

- Passive tree: moving the pointer over nodes no longer recomputes socket labels, point totals and edit previews; a selected node's change totals are calculated when you open them; Simplified and Traditional Chinese stat lines are translated only once you type a search (on the tree or in the node table) and are kept while you keep editing, so Refund and other previews respond sooner. (#335)
- Skills page: the results rail, Overview and Skills share one skill-damage calculation per change instead of running it once each; gem descriptions load when a gem picker or optimizer opens; the gem list sorts faster. (#335)

### Fixed

- The support gem picker's keyboard highlight no longer jumps back to the first entry while the page updates. (#335)

### For developers

- `GemCatalogEntry` has a new `is_unique_only` boolean for skills granted only by unique items (the picker's old `Unique` id-prefix rule, now in the catalog). The field is additive; the schema version is unchanged. (#335)
- Release notes and release PR bodies come from the `CHANGELOG.md` section; `release-policy.py` requires that section on a version bump and gains a `notes` command. (#334)
- `devs/scripts/ci-plan.py` drops the unused `--local` flag. (#335)

### Internal

- Cleanup of code merged since v0.0.45: duplicated rules and helpers merged (`colon`, `formatStat`, `cleanLineText`, one `MainMinionDPS` producer), dead CSS and exports removed, inline disclosure summaries no longer need `data-disclosure-level`, and web unit tests share one hook harness. (#335)

## [0.0.46] - 2026-11-06

Picking a gem now shows what it does, in English, Simplified Chinese and Traditional Chinese. Simplified Chinese stat lines, gem descriptions and minion names now use the China client's official text. Summoner builds lead with the main minion's damage instead of 0, most pages had a round of wording, layout and number-format fixes, and PoBR has its own icon. Builds saved in v0.0.45 open unchanged, and the WASM JSON schema version stays at 19.

### Breaking changes

- None.

### Added

- Gem descriptions: the Add skill group and Add support pickers show the highlighted gem's in-game description, tags and attribute requirements beside the list (below it on phones), with an Add button. Support recommendations use the same panel. A language without the text shows the English text, labelled as the original. (#322)
- A copy button next to every gem name on the Skills page, for pasting into trade or chat. (#295)
- Build baselines: "Save as baseline" keeps one snapshot per build without adding a stage, and Compare opens with the baseline as A and the current build as B. (#317)
- Build library: rename, duplicate and delete on each row; duplicating copies every stage. After an import, a dismissible summary shows the character, calculated skill, headline damage and the number of unsupported modifiers. Changing class lists what the active stage will lose first. (#312)
- Upgrades: four steps (goal, method, equipment analysis, trade check). Item details have "Find a better one on the trade site", which opens the trade step with that slot, goal and equipped item selected. (#314)
- The PoBR mark in the top bar and on the start and error screens, and browser icons (`favicon.svg`, `favicon.ico`, `apple-touch-icon.png`). (#333)
- Passive tree: jewel sockets have readable names and a "locate on tree" action, refunding a node that would drop a branch warns first, and Chinese searches find the same nodes as English ones. (#300, #307)
- Items: library, crafted, unique and pasted-item comparisons share one card with combined DPS, effective HP and life before and after the swap. The unique list filters by slot and shows actual modifier values. (#308)
- Calculation explanations: one three-language catalogue says what each headline number means, formulas lead into folded steps, and source groups fold with counts and subtotals. (#310)
- Config: choosing an enemy tier shows its resistances, level limits and armour and evasion multipliers, and tier names are the same on every page. (#313)

### Changed

- Summoner builds lead with the main minion's hit DPS in the results panel, Overview, Skills, Calcs, Compare, the change summary and the tree heatmap; the player's own DPS is shown second when above zero. The value is one minion's hit DPS, not multiplied by the minion count. (#306)
- Final stats use one precision everywhere: the change bar, results rail, Calcs damage chain, formula steps, gem optimizer and swap cards. (#328)
- Player terms and number formats are the same on every page (for example 技能, 配置, 提升, 综合 DPS, 击中 DPS). Large negative numbers keep their thousands separators. (#311)
- Skills page: "set as calculated skill" is separate from the support optimizer, internal counters fold into the calculation details, and shared templates ask before replacing a group. (#299, #309)
- Compare: B defaults to the nearest stage of the same build instead of a blank character, percentage differences are shown in percentage points, and colours follow whether a higher value is better. The first import replaces a lone blank starter build. (#301, #317)
- Overview: an empty character leads to import or create, search ranks common values first and shows units, attention items link to the relevant modifier details, a resistance summary was added, and energy-shield builds lead with ES. (#302, #318)
- Config page: one filter with three choices (Relevant, Modified, All), and a row you just edited stays in the list. Non-damaging skills no longer show 0 DPS in the Calcs skill overview. (#304)
- Folds, segmented switches, controls, headings and borders share one style and line up across pages; Skills rows and the Config jump list no longer move under the pointer. (#295, #297, #319)
- Clearer wording and empty states on Calcs, the passive tree reports and point counts, upgrade search, items and configuration values. Minion builds with 0 player DPS point to the minion. (#298, #299, #300, #313)

### Fixed

- Chinese text: a rendered line no longer mixes Chinese and English (an untranslatable line stays whole in English), roll ranges such as `+(1-2)` render through the line's own templates, and a signed value prints one sign (`+5%`, not `++5%`). Half-English Chinese lines such as `有 4 Augment 个插槽` are reported as unsupported instead of being misread. (#292, #294, #326)
- The gem picker leaves out the 8 skills only a unique item grants, so Spark, each Herald and Withering Presence appear once. Imported builds keep these skills. (#316)
- Allocating the first node next to a jewel-granted class start (for example Split Personality) no longer stores the start node or costs an extra point, and removing the jewel removes the start. (#315)
- The passive tree no longer stalls for tens of seconds while dragging with reduced motion on; panning, allocating and refunding are faster with animations too. (#324)
- Reopening a row's menu right after cancelling its dialog no longer closes the menu. (#327)
- zh-CN no longer rewrites the official Bonded prefix 羁绊： as 纽带：. (#321)
- Overview skill damage shows "Calculating…" while it runs instead of claiming there is no damage, and Calcs no longer shows "-0" life regeneration. (#297, #319)
- The passive tree, Display settings and Config page fit a 390 px phone at 32 px text, and Chinese labels stay whole in the inspector's modifier table. (#303, #305, #316)

### Data

- Game package `game/0.5.5.5-3` (data contract 1.3) adds the optional `overlay/gem_descriptions.json` with English gem descriptions; calculations are unchanged. (#296, #330)
- Language package `locale/0.5.5.5-4`: Simplified Chinese stat lines, gem descriptions and minion names from the China client's official text, and Traditional Chinese gem descriptions from the international client. 2 of 447 skill gem names per language still have no translation. The support-display asset stays at `locale/0.5.5.5-3`. (#330, #331)
- Supplement translations carry their origin (`official`, `agent` or `human`; data contract 1.2), and official text always wins over a supplement. Minion, spectre and companion names are looked up by monster variety id. The web app does not mark supplement text yet. (#293)

### For developers

- WASM: new export `translateLinesDetailed(lang, linesJson)` returns `[{text, origin}]`, where `origin` is `"agent"`, `"human"` or `null` for official text. Minion catalog entries and calculate-build minion entries gain an optional `monster_variety_id`. While the calculated skill summons a minion, calculate-build stats include `MainMinionDPS`, and the node-power, variant-optimizer and attribution requests accept it as a target. (#293, #306)
- CLI: `--lang` text reports mark supplement lines with `†` and end with a footnote; JSON reports add an `origins` map, left out when empty. `pobr_cli::render_build_text` is exported for library users. (#293)
- The translation repository no longer publishes the support display. Until the PR that retires `support_display` merges, `data:bump` refuses a new game patch or a trade catalogue change. (#331)

### Internal

- Browser tests: the default run leaves out `@extended` cases and per-test traces, the quarantined Config tests were rewritten and `@quarantine` is now empty, and the island-reconnect test checks the intended behaviour. The full Config sweep runs in full CI. (#320, #323, #329)
- `mise run check:pr` runs the pre-push checks for the changed files, and `mise run hooks:install` enables an opt-in pre-push hook. Rust, data and pipeline PRs need a green `mise run ci <branch>` before merging. (#325, #331)
- Guides updated after `game/0.5.5.5-3` and `locale/0.5.5.5-4`. (#331)
- `docs/web-contracts.md` documents gem description lookup, the 羁绊 exception, reduced motion, final-stat precision and the dialog and menu rules. (#296, #321, #322, #324, #327, #328)

## [0.0.45] - 2026-11-05

Gems and skills that showed a raw id such as `Metadata/Items/Gems/SkillGemHeraldOfIce` now show their names. In Chinese, passive and base item names are looked up by id, and stat descriptions the game writes on several lines translate as one description. A new developer command checks what the web app shows for real builds. The WASM JSON schema version stays at 19.

### Breaking changes

- WASM: `translateLines` and `parseLocalizedLines` still return one output per input, but a line that a multi-line description folds into the line before it now comes back as `""`. Skip empty strings or read the output by position. (#291)

### Fixed

- Gems and skills no longer show their metadata id as their name. Base items were indexed by English name, so bases sharing a name (Herald of Ice, Blink, Withering Presence, Lightning Bolt, Ember Fusillade and others) overwrote each other; 20 of 1073 gem catalogue rows were affected. The fix covers the gem catalogue, config, locale tables and WeGame import. (#285)
- WeGame import resolves Herald of Ice, Ash and Thunder and Withering Presence to the ordinary gem rather than the version only a unique item grants. Decompose and weapon default attacks are reported as unknown or ambiguous instead of being picked silently. (#285)
- zh-CN and zh-TW passive and base item names are looked up by id, so a name with several official translations no longer falls back to English. 24 more base names are translated, and the 暗影 class name shows in Chinese. (#289, #290)
- Chinese stat descriptions written on two or more lines translate as one description. Before, the second line stayed in English or was read as another stat: the second line of 心灵升华 was read as mana regeneration rate instead of mana recovery rate, so Chinese builds with it can now calculate differently. (#291)
- The unsupported-modifier lists on Overview and Compare no longer show raw `Tree:12345:` prefixes or `[Curse|Curses]` markup. Calcs shows skill names and short reasons instead of internal stat ids, and the Thorns and Explode skill groups have localized names. (#288)

### Data

- Language package `locale/0.5.5.5-3` adds passive names by id (`PassiveSkills.Name`, covering every named node on the tree); earlier entries are byte-identical to `-2`. The game package stays `game/0.5.5.5-2`. (#290)

### For developers

- `mise run audit:display [--release <tag> | --package <path>] [--strict] <builds>` runs the web app's naming path in Node over real build codes and reports errors, raw ids, untranslated text and calculation coverage; `--strict` fails on errors and raw-id names. (#287, #289, #291)
- `BuildData.base_item_names` (id to English name) sits next to `base_items`. (#285)

### Internal

- `docs/data-status.md` records that v0.0.44 serves the Release-based data. (#284)

## [0.0.44] - 2026-11-05

pobr.win now calculates with game data 0.5.5.5 (was 0.5.5.4.2), imported from the RePoE Release `game/0.5.5.5-2` and the translation Release `locale/0.5.5.5-2`. Several calculation fixes change DPS and EHP for affected builds, and the Items page can mark each flask or charm as selected. For WASM users the JSON schema goes from 16 to 19 and the translation exports are replaced by a language-neutral locale API; the CLI gains a global `--lang` option.

### Breaking changes

- Players: none. Builds saved with 0.0.43 open: equipment-socket jewels are restored from the build and every flask and charm counts as selected. Numbers can differ because of the new data and the fixes below. (#207, #218, #260)
- WASM: `SCHEMA_VERSION` is 19 (was 16). 17 adds `equipment_jewels`, 18 adds the flask and charm `active` flag, and 19 removes `translateLinesToZhCn`. (#207, #260, #275)
- WASM: decoded `items.flasks` also lists equipped flasks and charms that are not selected, each with `active: true|false`. In requests `active` is optional (default `true`), and slot names must be exactly `Flask 1`, `Flask 2`, `Charm 1`, `Charm 2` or `Charm 3`; other names and duplicate slots are rejected. A `flasks` override also replaces the unselected entries. (#260)
- WASM: equipment-socket jewels have their own `equipment_jewels` field in decode responses and calculate requests. Replacing `jewels` no longer drops them; send `equipment_jewels: []` to remove them. (#207)
- WASM: `translateLinesToZhCn` is removed; call `translateLines("zh-CN", linesJson)` instead. `translate(lang, key)` is removed without a replacement, since interface text belongs to the caller. (#263, #275)
- WASM and CLI data: the engine refuses a schema-3 `manifest.json` that does not declare `contract_version` 1, and data without `base/active_skill_types.json`. Data prepared for 0.0.43 does not load; use the data in the 0.0.44 WASM archive or run `mise run data:prepare`. (#267, #276, #277)
- Rust crates used by tag, such as the RePoE adapter: `strip_display_markup` moved to `pobr_data::text`; the built-in monster tables (`EnemyTierDefaults::compute`, `MonsterScalingRow`) were removed in favour of the data's `MonsterScalingTable`; the `pobr-i18n` API was replaced; `catalog::native_runtime` was removed. Depend on `contract/1.x` tags. (#262, #263, #264, #265, #266, #273)

### Added

- Items page: a "Selected for use" checkbox for each equipped flask and charm, kept through edits, saves, reloads, trade comparisons and build-code export. Item rules still apply; for example Reverie can keep an unselected non-unique Life Flask active. (#260)
- CLI: a global `--lang <code>` option (for example `zh-CN`). `calculate --mod`, `parse-mod`, `explain-mod` and `parse-item` accept lines in that language, and reports print unsupported lines, breakdown sources and item bases in it. Numbers are the same in every language. A language without line templates (zh-TW for now) warns and keeps English lines. (#275)
- WASM: `translateLines(lang, linesJson)`, `parseLocalizedLines(lang, linesJson)`, `availableLocales()` and `gameName(lang, kind, id)`, which follow the fallback chain the data package declares. (#264, #275)

### Changed

- Chinese game text comes from the new language-neutral `pobr-i18n` engine. On 47,570 Chinese and 67,663 English lines it matches the old converter, except that 14 Chinese base names matching two English bases now always resolve to the same one. (#264)
- Simplified Chinese falls back to Traditional Chinese names through the chain the data package declares. The 51 skills and 92 bases that exist only in zh-TW still show, converted to Simplified Chinese. (#275)

### Fixed

- Imported builds keep their selected effects in the right scope again: enemy resistance overrides (including 0), selected Shock, infused Flame Wall and Ice Bite, weapon-local guaranteed or unlimited poison, and Full DPS poison totals. Dark Effigy counts distinct eligible chaos damage-over-time effects, and an unlimited poison stack limit shows `∞` instead of `0`. One poison spear build went from 1,382 to 6,379 combined DPS. (#253)
- Dimensional Weakspot's 15% elemental resistance inversion is applied, and partial inversion resolves each hit outcome with its own penetration. Spirit of the Primate's freeze-based energy reads freeze eligibility instead of chill, and "cannot penetrate or ignore elemental resistances" also blocks penetration. (#256)
- Wildsurge Incantation applies its full effect to Storm and Plant spells: more damage, lower cost and shorter duration. (#257)
- The strongest Blind includes Blind from supports on minion attacks (Wolf Pack, Wild Protector); the strongest effect is used, not the sum. (#258)
- Bonuses nested in ring modifiers are scaled by slot effects such as Ingenuity and Mystic Attunement. (#259)
- Gemling Legionnaire: a gem's effective quality reaches compatible supports, Blasphemy and Spell Totem. Twister's additional projectile speed applies. Reverie and Shaman Mantle life-flask effects, Azmeri Brew recovery, Maim conditions and body-armour defence gates are modelled within stated limits, and false "applied" or "inactive" diagnoses are corrected. (#260)
- Saving a build no longer turns a defaulted condition into an explicit `false`, which changed an Infernalist's energy trigger rate after reopening. (#191)
- Config and Calcs keep their layout and scroll position during a recalculation, and equipment-socket jewels are no longer lost when a build is edited or saved. (#207)
- The Config Reset button no longer appears when a checkbox is set back to its default. (#209)
- Chinese support gems show Chinese effect descriptions (534 of 567; the rest show a marked fallback), and Evasion Rating is translated and grouped with the other item properties. (#183)
- Traditional Chinese affix names resolve. (#280)

### Data

- Game data 0.5.5.5 replaces 0.5.5.4.2. PoBR no longer stores game or language snapshots: it imports pinned Releases from RePoE (game) and poe2-zh-cn-stats (language), now `game/0.5.5.5-2` and `locale/0.5.5.5-2`, and fails when a package is missing or a hash does not match. (#218, #219, #221, #245, #270, #271, #272, #277, #278, #280)
- The 0.5.5.5 data is converted from pinned game-client files: stats and mods, item bases, skills, gem quality and effects, monster resistances and scaling, totems, minions and spectres, the passive tree, constants, runes, ascendancies, stat descriptions and the crafting catalogue. 4,624 of 4,913 passive nodes use the game's own stat descriptions. Fields the client does not provide yet are kept from the previous data and marked. The converter now lives in RePoE. (#192, #193, #194, #195, #196, #197, #198, #199, #200, #201, #202, #203, #204, #205, #206, #208, #210, #211, #212, #214, #215, #221, #240)
- Data contract: `contract/1.0` marks the first versioned contract (`CONTRACT_VERSION = 1`), and `contract/1.1` adds optional fields (`base_maximum_rage`, `active_skill_types.json`, per-node passive stat packets). Maximum rage, jewel radii, skill-type names and monster scaling come from the data package instead of tables in the engine; values are unchanged. (#265, #267, #276, #277)
- Translation coverage on 0.5.5.5: zh-CN covers 92–100% of each table (164 stat templates missing); zh-TW covers base items, skills and affixes. Missing text falls back to English. (#274)
- Owner publications were synchronized during the cycle, and the frozen 0.5.5.4.2 rollback package is retired. (#231, #244, #246, #251, #254, #255)

### For developers

- `mise run data:bump <owner> <tag>` adopts a new data Release: it verifies the Release (SHA256SUMS, receipt, contract version), rewrites the lock and `data/CURRENT`, and moves the support display with the language Release. [RELEASING.md](RELEASING.md) covers the process across the three repositories, including rollback. (#270, #278, #281)
- Game and language data are no longer committed under `data/<patch>/`. `pipeline/data.lock.json` pins the owner Releases, and the new `mise run data:prepare` downloads, verifies and installs them; `POBR_DATA_CACHE` points to a shared download cache. (#218, #249, #270)
- The 0.0.43 data-producing tasks (`data`, `data:fetch`, `data:adapt`, `data:regen`, `data:index`, `data:export`, `data:prune`) are removed; data fixes go to the owner repositories. (#235)
- An experimental schema-4 native calculation path (CLI `calculate-native`, WASM lifecycle exports) was added and removed within this cycle; 0.0.43 never had it. (#180, #181, #182, #184, #185, #186, #188, #189, #262)
- Agent skills live in `.agents/skills/` (`.claude/skills/` keeps symlinks); the WASM archive still ships `skills/use-pobr-wasm/`. (#247)

### Internal

- CI: quick PR checks and full integration runs on master, Rust tests in three parallel shards, cached WASM bindings, and the compact release packaged from the prepared owner snapshot. `pr-ready` suggests merge commits. (#176, #217, #236, #250, #255)
- Data pipeline cleanup: PoBR no longer produces or rewrites data. Raw-table, vendor and duplicate acquisition code is retired, the adapter and its policies moved to RePoE, and the unused vendor tree art was removed (the tree looks the same). (#224, #225, #226, #228, #232, #233, #235, #237, #239, #240, #243, #248, #261, #266, #273)
- Data tooling that was added and replaced within this cycle: per-domain lock files and lock schemas, the `--crafting` and `--keep-current` options, and the automatic data-sync workflow (`data-sync.yml`, `data:latest`), all superseded by the single lock and `data:bump` pull requests. (#231, #237, #238, #245, #246, #269)
- Web interface text is one JSON file per language in `web/src/locales/`, checked by `mise run i18n:check` in CI; `mise run i18n:coverage` reports game-text coverage. A smoke E2E runs when the data lock changes. (#268, #274)
- Tests: an obsolete domain-rejection case was removed, and `pobr-gamedata` parses floats exactly in every shard. (#213, #241)
- Docs: the three-repository architecture, data provenance, data status, maintainer guides, READMEs and screenshots. (#175, #187, #190, #220, #222, #223, #229, #230, #234, #242, #252, #279, #281, #282)
- Dependencies: Rust 1.99.1, `sha2` 0.11.1, TypeScript 7.0.2, Vite 8.3.5, Vitest 5.0.5, React 19.3.1 and `actions/cache` v6. (#177, #178, #179, #216, #227)

## Earlier releases

Notes for 0.0.43 and earlier are on [GitHub Releases](https://github.com/ackness/pobr/releases).

[0.1.14]: https://github.com/ackness/pobr/compare/v0.1.13...v0.1.14
[0.1.13]: https://github.com/ackness/pobr/compare/v0.1.12...v0.1.13
[0.1.12]: https://github.com/ackness/pobr/compare/v0.1.11...v0.1.12
[0.1.11]: https://github.com/ackness/pobr/compare/v0.1.10...v0.1.11
[0.1.10]: https://github.com/ackness/pobr/compare/v0.1.9...v0.1.10
[0.1.9]: https://github.com/ackness/pobr/compare/v0.1.8...v0.1.9
[0.1.8]: https://github.com/ackness/pobr/compare/v0.1.7...v0.1.8
[0.1.7]: https://github.com/ackness/pobr/compare/v0.1.6...v0.1.7
[0.1.6]: https://github.com/ackness/pobr/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/ackness/pobr/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/ackness/pobr/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/ackness/pobr/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/ackness/pobr/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/ackness/pobr/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/ackness/pobr/compare/v0.0.60...v0.1.0
[0.0.60]: https://github.com/ackness/pobr/compare/v0.0.59...v0.0.60
[0.0.59]: https://github.com/ackness/pobr/compare/v0.0.58...v0.0.59
[0.0.58]: https://github.com/ackness/pobr/compare/v0.0.57...v0.0.58
[0.0.57]: https://github.com/ackness/pobr/compare/v0.0.56...v0.0.57
[0.0.56]: https://github.com/ackness/pobr/compare/v0.0.55...v0.0.56
[0.0.55]: https://github.com/ackness/pobr/compare/v0.0.54...v0.0.55
[0.0.54]: https://github.com/ackness/pobr/compare/v0.0.53...v0.0.54
[0.0.53]: https://github.com/ackness/pobr/compare/v0.0.52...v0.0.53
[0.0.52]: https://github.com/ackness/pobr/compare/v0.0.51...v0.0.52
[0.0.51]: https://github.com/ackness/pobr/compare/v0.0.50...v0.0.51
[0.0.50]: https://github.com/ackness/pobr/compare/v0.0.49...v0.0.50
[0.0.49]: https://github.com/ackness/pobr/compare/v0.0.48...v0.0.49
[0.0.48]: https://github.com/ackness/pobr/compare/v0.0.47...v0.0.48
[0.0.47]: https://github.com/ackness/pobr/compare/v0.0.46...v0.0.47
[0.0.46]: https://github.com/ackness/pobr/compare/v0.0.45...v0.0.46
[0.0.45]: https://github.com/ackness/pobr/compare/v0.0.44...v0.0.45
[0.0.44]: https://github.com/ackness/pobr/compare/v0.0.43...v0.0.44
