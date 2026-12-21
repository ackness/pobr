# 三仓库协作指南（面向外部贡献者与 Agent）

[English](cross-repo-guide.md) | **简体中文**

> 本页是 [cross-repo-guide.md](cross-repo-guide.md) 的简体中文镜像；如细节有差异，以英文正本与各仓库的 `AGENTS.md` / `RELEASING.md` 为准。

PoBR 由**三个独立的 Git 仓库**协作构成，它们之间只通过不可变、带 SHA-256 校验的 GitHub Release 传递数据。
本指南说明三个仓库如何衔接、**没有推送或发布权限的外部贡献者（人类或 AI Agent）**如何在本地端到端联调跨仓改动，以及多仓 PR 如何拆单与排序合并。

## 1. 整体架构一览

```mermaid
flowchart LR
  Client["PoE2 客户端 / CDN / 国服采集"] --> Repoe["ackness/repoe (Python)"]
  Repoe -- "facts/<patch>-<n>\n(repoe-facts-<patch>.zip)" --> Locale["ackness/poe2-zh-cn-stats (Node)"]
  Repoe -- "china-text/<patch>-<n>\n(异步国服文本)" --> Locale
  Repoe -- "facts/<patch>-<n>" --> Pobr["ackness/pobr (Rust + Web)"]
  Repoe -- "art/<patch>-<n>\n(repoe-art-<patch>.zip)" --> PobrWeb["pobr Web (web/art.lock.json)"]
  Locale -- "locale/<patch>-<m>\n(pobr-locale-<patch>.zip)" --> Pobr
  Pobr -- "tools/pobr-pack + rules/" --> Runtime["Schema-3 运行时快照与 Web 数据包"]
  Runtime --> Ship["v0.x.y 正式版 (CLI, WASM SDK, pobr.win)"]
```

| 仓库 | 默认分支 | 负责范围 | 发布产物 |
| --- | --- | --- | --- |
| [ackness/repoe](https://github.com/ackness/repoe) | `master` | 客户端获取、DAT/PSG/CSD/`.it` 解码、中性游戏事实、WebP 精灵图集、异步国服采集文本、独立 `trade2` 快照 | `facts/<patch>-<n>`、`art/<patch>-<n>`、`china-text/<patch>-<n>` |
| [ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats) | `main` | `en` / `zh-CN` / `zh-TW` 翻译策展、市集词典、原生目录匹配、PoBR 语言包组装 | `locale/<patch>-<m>` |
| [ackness/pobr](https://github.com/ackness/pobr) | `master` | 数据契约（`pobr-data`）、常青领域策略（`rules/`）、`pobr-pack` 编译器、计算引擎、CLI（`pobr`）、WASM + Developer SDK、Web 界面 | `v0.x.y`（CLI 压缩包、WASM SDK、数据包、`pobr.win`） |

**核心边界规则：**
- 在**归属仓库**修复问题（不要在 `pobr` 里给原始客户端事实或游戏翻译打补丁；也不要在 `repoe` 或 `poe2-zh-cn-stats` 里写 PoBR 玩法计算公式）。
- 切勿提交 `.cache/`、`data/<patch>/`、`web/src/fixtures/*.json` 或原始 PoE2 客户端文件。
- 已发布标签（`facts/*`、`art/*`、`china-text/*`、`locale/*`、`v*`）不可变；任何修正都通过递增序号 `<n+1>` 向前发布。

## 2. 推荐的多仓库工作区目录

将三个仓库的 fork 并排放在一个**普通目录**下（不要在父目录运行 `git init`）：

```text
pobr-workspace/          # 普通目录（不含 .git）
├── repoe/               # 你的 ackness/repoe fork
├── poe2-zh-cn-stats/    # 你的 ackness/poe2-zh-cn-stats fork
├── pobr/                # 你的 ackness/pobr fork
└── wt/                  # 可选：供并行分支 / Agent 使用的 git worktree 目录
```

分别初始化三个仓库的 `mise` 环境：

```sh
# 1. RePoE (Python + uv)
(cd repoe && mise trust && mise install --locked && mise bootstrap --only packages && mise run setup && mise run check)

# 2. 翻译库 (Node)
(cd poe2-zh-cn-stats && mise trust && mise install --locked && mise run setup && mise run check)

# 3. PoBR (Rust + Node/pnpm + Python + wasm-pack)
(cd pobr && mise trust && mise bootstrap --only packages,tools,task && mise run data:prepare)
```

若 `pobr` 本地 Web 构建需要显示物品/技能图标，请额外运行 `mise run art:prepare`。

## 3. 决策表：单仓改动 vs 跨仓改动

| 你想改什么 | 涉及仓库 | 是否需要本地跨仓联调？ |
| --- | --- | --- |
| 计算公式、技能/辅助/触发逻辑、词条规则（`rules/common/special_mods.json`）、CLI/WASM/SDK、Web 界面或界面文案（`web/src/locales/`） | 仅 `pobr` | 不需要 — 运行 `mise run data:prepare` 直接在 `pobr` 开发 |
| 游戏中文文本（词条行、宝石/基底/传奇/怪物名、显示补译） | 仅 `poe2-zh-cn-stats` | 可选 — 本地演练可在 `pobr` 中预览显示效果 |
| DAT/PSG/CSD 解码缺失或错误、`facts/*` 新增导出表，或 `art/*` 新增 WebP 精灵提取 | `repoe`（+ `pobr`，视情况 + `poe2-zh-cn-stats`） | **需要** — 见第 4 节 |
| `pobr-pack` 新字段同时依赖 `repoe` 新导出表与新的中文译名 | 全部三个仓库 | **需要** — 见第 4 节 |

## 4. 外部贡献者本地端到端联调流程

你**不需要**任何仓库的推送权限、打标权限或 GitHub Actions 派发令牌，即可在本地完整验证三仓联动。所有临时产物都放在各仓 gitignore 的 `.cache/` 目录中。

### 第一步：在 `repoe` 生成本地 facts（或 art）演练包

```sh
cd repoe
mise run check   # 离线单测、schema 校验和、Ruff、文档与架构测试

# 从官方 CDN 演练提取（或传入 --client-ggpk /path/to/PoE2）：
mise run facts:extract -- --patch latest --rehearsal
# 产物：.cache/release/facts-<patch>/repoe-facts-<patch>.zip + SHA256SUMS
```

若同时改动了视觉图集提取：

```sh
mise run art:extract -- --patch <patch> \
  --facts .cache/release/facts-<patch>/repoe-facts-<patch>.zip
# 产物：.cache/release/art-<patch>/repoe-art-<patch>.zip + SHA256SUMS
```

### 第二步：在 `poe2-zh-cn-stats` 演练语言包（若涉及翻译改动）

先在同级 `pobr` 中构建 `pobr-pack`（`cd ../pobr && mise exec -- cargo build --locked --release -p pobr-pack`），再在翻译库运行本地干跑：

```sh
cd poe2-zh-cn-stats
mise run check   # 离线单测、策展 schema 与文档检查

# 读取本地 facts ZIP 与本地 pobr 检出（只写入 .cache/）：
mise run locale:publish -- \
  --facts ../repoe/.cache/release/facts-<patch>/repoe-facts-<patch>.zip \
  --pobr-repo ../pobr
# 完全离线演练可加：--offline --china-text none --compat-seed /path/to/seed.zip
# 产物：.cache/release/locale-publish/.../pobr-locale-<patch>.zip + receipt.json
```

### 第三步：在 `pobr` 本地验证消费

使用 `pobr-pack` 将上述本地 ZIP 编译到 `pobr/.cache/` 下的临时目录（不改动受版本控制的 `pipeline/data.lock.json`）：

```sh
cd pobr
mise exec -- cargo build --locked --release -p pobr-pack

# 在 .cache/local-e2e/ 下构建隔离的 schema-3 快照与 Web 数据包：
# （compat-seed 可复用 .cache/ 中缓存的固定种子 ZIP）
./target/release/pobr-pack build \
  --facts ../repoe/.cache/release/facts-<patch>/repoe-facts-<patch>.zip \
  --locale ../poe2-zh-cn-stats/.cache/release/locale-publish/<run>/pobr-locale-<patch>.zip \
  --rules rules \
  --compat-seed <path-to-compat-seed.zip> \
  --out-data .cache/local-e2e/data \
  --out-web .cache/local-e2e/web-pack \
  --strict
```

通过 `POBR_DATA_ROOT` 将测试或 CLI 指向这份本地快照：

```sh
POBR_DATA_ROOT="$PWD/.cache/local-e2e/data" mise run test build skills <filter>
```

若要本地验证视觉图集压缩包，可向 `web/scripts/prepare-art.mjs` 传入 `.cache/` 下的临时锁文件与 `--archive`（不改动受追踪的 `web/art.lock.json`）：

```sh
mise exec -- node web/scripts/prepare-art.mjs \
  --lock .cache/local-art.lock.json \
  --archive ../repoe/.cache/release/art-<patch>/repoe-art-<patch>.zip
```

再运行 `mise run web sync-data` 同步到 `web/public/data/`，并确认 `git status` 不含 `.cache/` 或未跟踪夹具。

### 第四步：PR 拆单顺序与避免循环依赖

因为 PoBR 的锁文件（`pipeline/data.lock.json`、`web/art.lock.json`）按 SHA-256 严格绑定不可变 GitHub Release，**绝不要**把本地文件路径或未发布分支写进锁文件。推荐按如下顺序提交互链 PR：

1. **PR 1 — `ackness/repoe`**：提交解码器/导出器/图集改动（通过 `verify.yml`），并在描述中关联下游 PR。
2. **维护者发布 1**：PR 1 合入 `master` 后，维护者发布 `facts/<patch>-<n>`（或 `art/<patch>-<n>`）。
3. **PR 2 — `ackness/poe2-zh-cn-stats`**（如需要）：基于已发布的 `facts/<patch>-<n>` 摘要提交翻译或 producer 更新。
4. **维护者发布 2**：PR 2 合入 `main` 后，维护者发布 `locale/<patch>-<m>`。
5. **PR 3 — `ackness/pobr`**：
   - **推荐解耦模式**：让 `pobr-pack` 和引擎读取方对新增可选表优雅兼容（缺失时跳过或回退），这样 **PR 3 可独立于数据换锁完成评审与合并**，甚至能与 PR 1 并行评审。
   - 待上游 Release 全部就绪后，由维护者另开独立的数据采用 PR（经 `patch:sync:pr` + `mise run data:adopt` 更新 `pipeline/data.lock.json`，或更新 `web/art.lock.json`；坚持单轴原则，不把引擎代码改动与换锁混在同一 PR）。

## 5. Fork PR 与 CI 注意事项

- **首次外部 CI 审批**：外部 Fork PR 的 GitHub Actions 需等待维护者点击批准后才会运行。
- **无仓库密钥**：Fork PR 不会注入任何跨仓派发或部署密钥（`LOCALE_DISPATCH_TOKEN`、`POBR_DISPATCH_TOKEN`、Cloudflare 凭据），所有验证均走只读/离线公开路径。
- **纯 Rust `pobr` PR（免装 `web/node_modules`）**：如果只改 Rust crate 或 `rules/`，本地可执行：
  ```sh
  mise run data:prepare
  mise exec -- cargo fmt --all --check
  mise exec -- cargo clippy --locked -p <touched-crates> --all-targets -- -D warnings
  mise run verify <short-crate-name> <suite> [filter]
  mise run schema:check   # 改动 apps/pobr-wasm 或共享 DTO 时必跑
  ```
  在 PR 描述的 Validation 段落写清本地已运行项，以及 Web 检查交由 PR CI 自动执行即可。
- **`repoe` 中的 `gh` 命令**：因为 `ackness/repoe` 本身是 GitHub Fork，执行 `gh` 时请始终显式带上 `-R ackness/repoe`。

## 6. 维护者例行发版摘要

拥有发布权限的维护者按自动化 v3 管线推进（逐步操作手册见各仓 `RELEASING.md`）：

1. **RePoE**（[repoe/RELEASING.md](https://github.com/ackness/repoe/blob/master/RELEASING.md)）：运行 `publish-facts.yml`（先 `dry_run=true`，再正式运行）-> 发布 `facts/<patch>-<n>` 并自动派发 `repoe-facts-published` 到翻译库；图集有变更时另运行 `mise run art:extract` 并发布 `art/<patch>-<n>`。
2. **翻译库**（[poe2-zh-cn-stats/RELEASING.md](https://github.com/ackness/poe2-zh-cn-stats/blob/main/RELEASING.md)）：`publish-locale.yml` 响应派发（或手动触发）-> 发布 `locale/<patch>-<m>` 并自动派发 `pobr-locale-published` 到 PoBR。
3. **PoBR**（[RELEASING.md](../RELEASING.md)）：`patch-sync-pr.yml` 自动创建/更新 `pipeline/data.lock.v3.json` 审阅 PR -> 合并后另开数据采用 PR 执行 `mise run patch:sync` + `mise run data:adopt` + `mise run data:accept` -> 如图集更新则同步 `web/art.lock.json` -> 最后由独立的 `release/v0.x.y` PR + 附注 `v0.x.y` tag 发布应用。
4. **随时核对状态**：在 `pobr` 运行只读命令 `mise run patch:status` 查看三仓与生产站点全链路交接状态。
