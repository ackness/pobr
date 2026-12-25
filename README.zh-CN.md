# PoBR — 流放之路 2 在线 BD 规划工具

[English](README.md) | **简体中文**

**把你的 BD 导进浏览器，先算再改。**

PoBR 是开源的**流放之路 2 在线 BD 规划工具**，无需安装桌面应用。粘贴 PoB2 分享码或
WeGame PoE2 分享链接，就能试换装备、调整辅助宝石、改天赋路线，
看看伤害和防御怎么变，再决定要不要在游戏里改。

**[打开 BD 规划工具](https://pobr.win)** ·
[Pages 备用地址](https://pobr-web.pages.dev) ·
[更新记录](https://github.com/ackness/pobr/releases) ·
[反馈问题](https://github.com/ackness/pobr/issues)

[![PoBR：在浏览器里规划流放之路 2 BD，换装或改天赋后快速重算。支持 PoB2 分享码、WeGame 分享链接和 .build 文件。](docs/assets/pobr-preview-zh-CN.webp)](https://pobr.win)

> **测试版：** 还不能计算所有游戏机制。比较升级收益前，请核对战斗配置和未计入的效果。

## 你可以用它做什么

- **买之前先试穿。** 粘贴市集的完整物品文本，比较所有兼容的已装备位置或已分配珠宝孔，
  看看每秒伤害（DPS）、有效承伤量（EHP）和抗性怎么变。
- **给主技能换套辅助。** 比较已计算的宝石搭配，排除不想用的辅助，看看升等级或提品质有多少收益。
- **算清天赋的过路点。** 预览一条路线要经过哪些节点、花几点、能提升什么，再决定要不要应用。
- **按 BD 和预算逛市集。** 生成带词缀权重、等级要求和预算筛选的 PoE2 官方市集链接。
- **看看数值从哪来。** 改装备、技能或战斗配置时，查看伤害是怎么算的、哪些词条影响了结果。

[![动画演示：导入 BD、比较一枚戒指、给辅助宝石组合排序、预览天赋路线，每一步后综合 DPS 随之更新。](docs/assets/pobr-demo-zh-CN.gif)](https://pobr.win)

<sub>按应用自身样式绘制的功能演示。戒指词条与宝石名取自游戏原文，属性数值仅作示意，不是实际计算结果。</sub>

## 现在的界面

| 装备总览与实时角色属性 | 完整物品换装比较 |
| --- | --- |
| [![装备布局与实时伤害、防御、抗性数据](docs/assets/equipment.png)](docs/assets/equipment.png) | [![示例戒指与两个已装备戒指的换装比较](docs/assets/item-comparison.png)](docs/assets/item-comparison.png) |
| **查看技能组与辅助宝石** | **查看天赋树与已分配节点** |
| [![当前技能组与辅助宝石操作](docs/assets/support-upgrades.png)](docs/assets/support-upgrades.png) | [![当前天赋树与已分配节点](docs/assets/passive-tree.png)](docs/assets/passive-tree.png) |

截图展示 v0.0.43 的简体中文界面，使用公开回归样本，不作 BD 推荐。
[截图来源和更多页面](docs/assets/screenshots.md)。

## 用你的 BD 试一试

1. [打开在线版](https://pobr.win)，点击顶栏「BD 库」。空白概览也可点击「导入或创建 BD」。
2. 展开「导入 BD」，粘贴 **PoB2 代码**或支持的分享链接（如 **WeGame PoE2** 或 poe.ninja 构筑分享页）。
   「从文件导入」可打开当前游戏规划器 `.build`、PoBR 存档和备份。也可直接新建角色。
3. 核对主技能、战斗配置与未支持效果，再到「提升」「技能」或「天赋树」比较改动。

网站首页就是工作台。「设置」可以切换游戏风格、分组、紧凑三种显示方式，为单独页面指定样式，
或调整语言、主题和间距。显示方式不改变计算结果。

修改会自动保存在当前浏览器中，不同构筑和阶段分别保留。导入构筑代码默认新增构筑；
只有想覆盖当前阶段时，才将导入位置选为当前阶段。同一域名下的标签页会协调 BD 库的变化。
**`pobr.win` 和 `pobr-web.pages.dev` 的本地存档各自独立**，换域名时请用文件迁移。

「下载此 BD（全部阶段）」包含各阶段的笔记和已记录的对比基线，基线保留记录当时的笔记。
PoB2 分享码只带当前阶段及其来源 PoB 配装。「备份本地 BD 库」包含所有 BD、阶段、基线和未应用的草稿。
恢复备份会在确认后替换本地 BD 库。物品库、珠宝库和可复用的技能模板独立存储，换设备时需另行保留。

不同导入格式携带的信息不同，游戏内规划器文件不包含完整角色装备。
[查看各导入格式能保留什么](docs/import-formats.md)。

PoBR 计算的是选定条件下的 BD，不会重放一场战斗，也不会自动推算技能循环、触发历史或增益覆盖率。
EHP 取决于配置的敌人和来伤，不能保证角色在任何场景下都能存活。
[机制与计算假设](docs/mechanics/README.md)说明了具体边界。

PoBR 是以 [Path of Building for PoE2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2)
为计算参考的独立实现，尚未覆盖全部 PoB2 机制。推荐范围限于已计算的候选与已建模效果；
市集权重用于初筛，不保证找到最优购买方案，购买前请比较完整物品的换装收益。

## 命令行工具（`pobr`）

### 直接交给 AI Agent 安装并试用

`pobr` 内置了结构化指南（`pobr --skill`）、多客户端一键技能部署（`pobr setup`）与精简 CSV 输出，坚持纯 CLI 交互（永不提供 MCP 服务），支持 Claude Code、Codex、Cursor、Antigravity、OpenCode、DSH 等 AI Agent 直接驱动。详见 [AI Agent 一键接入指南](docs/agent-setup.zh-CN.md)、[六大实战工作流手册](docs/agent-playbooks.zh-CN.md) 与 [PoE2 1.0 构筑逻辑参考](docs/poe2-build-logic.zh-CN.md)，或直接发送下面这句话试用：

> 请通过 `https://pobr.win/install.sh` 安装 `pobr` CLI，运行 `pobr setup --workspace .` 和
> `pobr doctor`，然后导入我的流放之路 2 构筑 `<粘贴 PoB2 分享码、.build 文件路径、pobb.in 或 WeGame 链接>`（加 `--use --intake` 设为默认并体检），运行 `pobr audit` 与 `pobr tree plan`，给出脱水评估、零花钱补抗与升级建议。

### 手动安装

一行命令即可安装独立的 `pobr` 命令行工具及校验过的 PoE2 游戏数据包（支持 Linux `x86_64`/`aarch64`、macOS Apple Silicon/Intel）：

```sh
curl -fsSL https://pobr.win/install.sh | sh
```

安装完成后，可查看内置使用指南并校验本地游戏数据：

```sh
pobr --skill
pobr data verify
```

更多安装、升级与清理参数（`--upgrade`、`--clean`、`--uninstall`、`--version`、`--bin-dir`、`--data-dir`、`--no-data`、`--from-dir`）、校验和验证与离线安装步骤见 [CLI 安装与使用指南](docs/cli.md)。

## 参与改进与关注更新

发现计算差异或未支持词条？欢迎[提交 Issue](https://github.com/ackness/pobr/issues/new)，
附上可公开分享的最小复现构筑、相关物品或技能，以及预期值与实际值。界面反馈也很有帮助。
游戏文本的中文翻译（词缀措辞、物品与技能名）由 [poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats/issues)
发布，翻译修正请到那里反馈；见[问题归哪个仓库](CONTRIBUTING.zh-CN.md#which-repository-owns-the-fix)。

想参与开发，可以从[贡献指南](CONTRIBUTING.zh-CN.md)（[English](CONTRIBUTING.md)）、[三仓库协作指南](docs/cross-repo-guide.zh-CN.md)或[添加词条规则](docs/contributing-mods.md)开始。
如果 PoBR 对你有用，可以 **Star 收藏仓库**；希望收到发版通知，可选择 **Watch → Custom → Releases**。

## 开发者入口

PoBR 全称为 Path of Building in Rust。Rust 计算引擎由 WebAssembly 应用和 CLI 共用，
网页版提供简体中文、繁体中文和英文界面。引擎支持词条离线预编译，并通过 `TraceGraph`
和 `AttributionReport` 提供计算追踪与来源归因。计算使用稳定 ID，与显示翻译分离。
PoB2 parity 测试保护已记录的回归基线，不代表所有机制均已覆盖。

游戏数据、图标图集与语言包不存放在本仓库，而是由两个配套仓库以带版本的 GitHub Release 发布：
[ackness/repoe](https://github.com/ackness/repoe) 发布从 PoE2 客户端解码的中性游戏事实（`facts/*`，含英文与繁体中文文本）与 WebP 视觉图集（`art/*`），
[ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats) 发布简体与繁体中文语言包（`locale/*`）。
PoBR 在 `pipeline/data.lock.json` 中固定 facts 与 locale（用 `mise run data:prepare` 经 `tools/pobr-pack` 与 `rules/` 本地编译运行快照），在 `web/art.lock.json` 中固定视觉图集（`mise run art:prepare`）；详见[三仓库协作指南](docs/cross-repo-guide.zh-CN.md)与[数据架构](docs/data-architecture.md)。

计算在浏览器内完成；WeGame 和市集 HTTP 适配由 Pages Worker 提供。
WASM/JSON API 与 CLI 仍在迭代，可能随版本变更。

### 本地运行

使用最新稳定版 [mise](https://mise.jdx.dev/getting-started.html) 安装并执行项目固定的工具。
在仓库根运行：

```bash
mise trust
mise bootstrap --only packages,tools,task
mise run data:prepare                 # 导入固定版本的游戏与语言数据
mise exec -- cargo run -p pobr-cli -- calculate --base-life 1000 --mod "+50 to maximum Life"
mise run verify build codec           # 按需定向测试与 lint
mise run targets                      # 只列测试目标，不编译
```

Web 的 WASM、数据准备与 Vite 启动见 [Web 开发说明](web/README.zh-CN.md)。
验证与 review 的规则见[维护者指南](docs/maintainer-guide.md)，命令与 CI 见[开发工作流](docs/development-workflow.md)，
换数据与发版步骤见 [RELEASING.md](RELEASING.md)；
可选性能测量和解读限制见 [WASM 包说明](docs/wasm-package.md)。

Rust 使用 **edition 2024**；应用与工具继承 workspace 发布版本，八个内部库独立维护版本。

## 文档

| 想做什么 | 从这里开始 |
| --- | --- |
| 找文档 | [文档目录](docs/README.md) |
| 安装与使用命令行工具 | [CLI 指南](docs/cli.md) |
| 了解各目录放什么 | [源码、数据与本地产物](docs/development-workflow.md#repository-layout) |
| 参与开发 | [贡献要求](CONTRIBUTING.zh-CN.md)（[EN](CONTRIBUTING.md)）、[AGENTS.md](AGENTS.md)、[三仓库协作指南](docs/cross-repo-guide.zh-CN.md)（[EN](docs/cross-repo-guide.md)）、[维护者指南](docs/maintainer-guide.md) |
| 换游戏数据或发版 | [换数据与发版](RELEASING.md) |
| 添加或修复词条 | [词条指南](docs/contributing-mods.md)、[常见改动步骤](docs/recipes.md) |
| 使用 JSON 接口 | [构筑模型](docs/build-model.md)、[计算输出](docs/calc-outputs.md)、[WASM 包](docs/wasm-package.md) |
| 核对机制 | [机制约定](docs/mechanics/README.md)、[有意保留的差异](docs/pob2-differences.md) |

工作区包含八个 Rust 库、两个应用和两个 Rust 工具，React / TypeScript 界面在 `web/`。
维护者指南说明了架构与数据流。`docs/mechanics/reference/` 中的历史研究资料需要结合当前游戏数据和测试使用，
不能当作当前实现的说明。

## 参考与致谢

- [PathOfBuildingCommunity/PathOfBuilding-PoE2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2)（MIT）是测试参考：
  `vendor/` 中固定版本的 Lua 运行 parity 对照与计算 oracle。游戏数据和词条原文是规则依据，Lua 用于交叉核对，
  与游戏证据冲突时不默认 Lua 正确。仍由 PoB2 转换的字段只以固定 `compat_seed` 或本仓 `rules/engine/` 中的冻结文件进入 PoBR
  （[仍依赖哪些数据](docs/pob2-differences.md)）。
- [ackness/repoe](https://github.com/ackness/repoe)（RePoE 的 fork）与 [ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats)——
  PoBR 使用的游戏与语言数据包。
- [poe2db.tw](https://poe2db.tw/) 与 PoE2 Wiki——游戏机制与文本翻译的查证来源。

## License

代码以 [MIT](LICENSE) 协议发布。

本项目与 Grinding Gear Games 无任何关联，亦未获其背书。应用消费的游戏数据
派生自 Path of Exile 2 客户端资源，版权归 Grinding Gear Games 所有，仅用于
构筑计算的互操作目的（与 Path of Building 社区惯例一致）。
