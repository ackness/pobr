# Changelog

See [GitHub Releases](https://github.com/ackness/pobr/releases) for published binaries and [RELEASING.md](RELEASING.md) for the release process.

## [Unreleased]

### Added

- The workbench shows the running calculation core version alongside the game data patch. The Updates page and GitHub Releases share the same curated highlights.
- 工作台同时显示当前计算核心版本和游戏数据版本。更新日志页面和 GitHub Release 共用同一份精选摘要。
- The Updates page shows the 10 latest releases and loads earlier highlights by series on demand.
- 更新日志默认显示最近 10 个版本，展开历史系列时再加载对应的更新要点。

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

## Earlier releases

- [0.1.x](changelog/0.1.md)
- [0.0.x](changelog/0.0.md)
- [0.0.43 and earlier](https://github.com/ackness/pobr/releases)
