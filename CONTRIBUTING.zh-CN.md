# 参与 PoBR 贡献

[English](CONTRIBUTING.md) | **简体中文**

> 本页是 [CONTRIBUTING.md](CONTRIBUTING.md) 的简体中文镜像；如细节有差异，以英文正本与仓库代码、测试为准。

感谢你的参与。本页说明提交 Pull Request 的基本要求；更详细的规则见下方链接文档。

## 开始之前

请安装最新稳定版 [mise](https://mise.jdx.dev/) 管理本地工具链。运行
`mise trust && mise bootstrap --only packages,tools,task` 即可准备日常开发环境；
仓库内命令请统一通过 `mise run` 或 `mise exec --` 执行。可选工具由对应任务按需安装，
CI 通过官方/受维护的 Actions 使用完全相同的锁定版本。

- [AGENTS.md](AGENTS.md)（同时由 [CLAUDE.md](CLAUDE.md) 导入）是面向人类开发者与 AI Coding Agent 的精简规则总入口。
- [维护者指南](docs/maintainer-guide.md) 说明架构边界、验证分层与跨主题约定；
  [机制约定](docs/mechanics/README.md) 记录具体游戏机制的计算规则与假设。
- [三仓库协作指南](docs/cross-repo-guide.zh-CN.md)（[English](docs/cross-repo-guide.md)）说明三个仓库如何衔接、外部贡献者在没有发布权限时如何在本地联调三仓，以及跨仓 PR 的拆单与合并顺序。
- [文档索引](docs/README.md) 汇总全部契约与指南。要新增或修复词条规则，可先看
  [词条贡献指南](docs/contributing-mods.md) 与 [常见改动配方](docs/recipes.md)。

<a id="which-repository-owns-the-fix"></a>
## 问题归哪个仓库

PoBR 的计算与界面消费两个上游仓库发布的版本化资产。请到对应仓库提交 Issue 或 PR：

| 问题类型 | 所属仓库 |
| --- | --- |
| 游戏原始事实错误或缺失（装备基底、词缀、技能、天赋树、stat 数值）、客户端解码，或 WebP 视觉图集（`facts/*`、`art/*`、`china-text/*`） | [ackness/repoe](https://github.com/ackness/repoe) |
| 游戏中文文本错误或缺失：词缀/stat 措辞、装备/技能名、宝石说明（`locale/*`） | [ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats) |
| 运行时 JSON 投影（`tools/pobr-pack`、`rules/`）、词条解析与 stat 语义、计算公式、构筑导入导出、CLI/WASM/SDK、Web 应用与界面文案 | `ackness/pobr`（本仓库） |

上游数据或图集修复在对应仓库发布新 Release 后，由维护者在 PoBR 更新锁文件接入（见 [RELEASING.md](RELEASING.md)）。
不要直接把原始客户端数据或游戏翻译提交到 PoBR 仓库。不确定归属时可先在本仓库提 Issue，由维护者协助分流。

## 跨仓库改动（外部贡献者）

即使你在三个仓库中都**没有**推送或发布权限，也可以完整开发并验证横跨 `repoe`、`poe2-zh-cn-stats` 与 `pobr` 的改动：

1. 在同一个普通目录（**不要**在父目录执行 `git init`）下并排克隆三个仓库的 fork。
2. 在各仓库 gitignore 的 `.cache/` 目录下进行本地演练（在 `repoe` 运行 `mise run facts:extract -- --patch latest --rehearsal`；在 `poe2-zh-cn-stats` 运行 `mise run locale:publish -- --facts /path/to/facts.zip --pobr-repo /path/to/pobr`），并在本地 `pobr` 中用 `pobr-pack` / `POBR_DATA_ROOT` 验证消费。
3. 按依赖顺序提交彼此互链的独立 PR（`repoe` -> 维护者发布 `facts/*` 或 `art/*` -> `poe2-zh-cn-stats` -> 维护者发布 `locale/*` -> `pobr`）。**切勿**在 `pipeline/data.lock.json` 或 `web/art.lock.json` 中写入本地路径或未发布的分支地址。

完整的逐步命令与解耦模式请阅读 [三仓库协作指南](docs/cross-repo-guide.zh-CN.md)。

## 什么样的改动是高质量的

- **以游戏自身数据为准。** 依据 `data/<version>/base/` 中的游戏 stat ID 与常量、词条原文及官方补丁说明实现机制（在代码与测试中注明依据，例如 `attack_damage_final_permyriad_per_rage = 100`）。Path of Building 2 仅作回归基线与交叉核对，不是权威标准，代码/注释中不要引用 PoB2 Lua 行号。与 PoB2 的有意差异请记录在 [docs/pob2-differences.md](docs/pob2-differences.md)。本地 PoB2 参考检出由 `devs/reference-sources.json` 固定（`mise run vendor`）。
- **优先通用规则而非按技能打补丁。** 一次性修好底层共用机制，并排查同类受影响技能，而不是为单个技能名加白名单。
- **为行为变化补回归测试。** 逻辑与计算修改需要针对性断言；绝不通过调低 parity 基线来让测试通过。
- **保持 PR 聚焦。** 一个 PR 解决一个问题。代码、注释、PR 描述与开发者文档默认使用英文。

## 本地验证

按风险和成本选择检查范围（见 [验证分层](docs/maintainer-guide.md#validation-tiers)）。
纯文档改动检查 diff 与链接（`python3 -m devtools check-docs`）；真实数据测试需先运行 `mise run data:prepare`；需要本地物品/技能图标的 Web 构建还需运行 `mise run art:prepare`。

```bash
mise exec -- cargo check --locked -p pobr-calc --lib  # 可选：定向编译检查
mise run verify build skills <filter>                # 定向测试、格式化与 Clippy
mise run schema:check                                # 检查 WASM TypeScript 契约漂移
mise run check:workflows                             # 自动化脚本与文档链接检查（不编译 Rust）
mise run web test <file>                             # 定向 Web 单元测试
mise run check:pr                                    # 推送前：按改动区域做离线检查
```

如果只是在 Fork 上做 **纯 Rust / 规则 PR** 且不想安装 `web/node_modules`，可运行：
`mise exec -- cargo fmt --all --check`、定向 `cargo clippy` / `cargo test`（若改动 `apps/pobr-wasm` 或共享 DTO，再运行 `mise run schema:check`），并在 PR 验证说明中写清本地已运行项，以及 Web 检查交由 PR CI 自动执行。

请如实报告实际检查内容、执行的命令/结果与跳过的项；代码审查或 `cargo check` 不能代替实际测试通过。

涉及 Rust、活动数据或数据管线的 PR 会自动触发完整 CI（首次外部贡献需等待维护者批准触发 GitHub Actions）。合并前请核对当前 head 提交上的 `PR gate` 与 `PR integration / Full gate`，无需再手动触发第二次 CI。详见 [CI 职责与触发规则](docs/development-workflow.md#ci-responsibilities-and-triggers)。

## Pull Request 与代码审查

一个 PR 只处理一个问题，可参考 `.github/pull_request_template.md` 写明问题、改动、实际验证与剩余边界；可见 UI 变化建议附前后对比截图。欢迎提早创建 Draft PR 交流方案。

高风险或较大改动建议进行独立评审并注明评审对应的 commit 与范围；小修复和纯文档无需额外表单。审查后的修改直接追加在同一 PR 上并重新验证受影响项。

维护者通常会直接在你的 PR 上提出修改建议；仅在确实需要接管时才会追加提交或另开替代 PR，且会保留原作者署名并在关闭原 PR 时注明合入链接。详见 [处理外部 PR](docs/development-workflow.md#handling-external-prs)。
