# PoBR · 流放之路 2 构筑工作台

[English](README.md) · **简体中文** | [打开工作台](https://pobr.win) · [安装 CLI](#下载-cli) · [玩家指南](docs/user-guide.md) · [更新日志](CHANGELOG.md)

打开 [pobr.win](https://pobr.win)，粘贴《流放之路 2》的构筑码，就能**预览接下来 10 点天赋怎么加**。看中一枚戒指？先算算换上后能增加多少生命、三抗会不会掉，再决定买不买。习惯用终端的玩家可以在 Linux 或 macOS 上[安装 CLI](#下载-cli)。

<a href="https://pobr.win">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/arc-zh-CN.jpg">
    <img src="docs/assets/pobr-demo-zh-CN.gif" width="1000" alt="10 秒看懂 PoBR。预览 10 点天赋路线，对比两枚戒指，给侍从配装，再用 CLI 试算属性变化。">
  </picture>
</a>

PoBR 的 Rust 计算内核通过 WebAssembly 在浏览器里运行。打开网页就能用，省去下载和解压几百 MB 桌面安装包的步骤。补丁 `1.0.1.2.2` 的核心游戏数据压缩后只有 **2.15 MiB**，内核、界面和图集分开加载。

## 能帮你做什么

- **接着已有的 BD 改。** 支持导入 PoB2 构筑码、WeGame 分享和游戏内 `.build` 规划，把开荒、过渡和毕业配装分阶段保存。界面支持简中、繁中和英文。
- **换装备、洗天赋前先试算。** 对比辅助宝石，切换武器组，给侍从单独配装，或预览天赋退点和重排。想知道某件装备贡献了多少伤害，单独摘掉它就能看到差值。
- **带着自己的面板逛市集。** 按区服、赛季、价格和已支持的词缀筛选，也可以直接粘贴市集结果，逐件对比换装后的伤害、生命和抗性。后续会继续扩展筛选条件。
- **让 AI Agent 按条件优化 BD。** 比如「火抗不能低于 75%，怎么换装能让 DPS 提升最多？」能执行终端命令的助手可以通过 [CLI](docs/cli.md#work-with-an-ai-agent) 在同一会话里批量试算，列出收益、代价和未能确认的效果，等你决定是否采用。

### 重算速度与词缀精度

在同一台机器上用 100 份 BD 跑了两轮测试。预热后，单次重算耗时的中位数为 **PoBR 1.0–1.1 毫秒**，**PoB2 0.26.0 无界面模式 13.0–13.4 毫秒**。[查看测试方法](docs/developer-guide.md#recalculation-benchmark)。

有些词缀，PoBR 能算得更准。比如箭袋上的「大法师的增益也适用于攻击」，实测的 PoB2 版本未能解析，PoBR 会在装备提供该词缀时计入加成。在[冰霜射击示例](docs/cli.md#check-an-archmage-quiver)里，1,000 点最大魔力带来 40% 额外闪电伤害，平均每击从 516 提升到 722.4。

不同 BD 的支持程度有差异。比较 DPS 前，请先看[覆盖率与词缀账本](docs/user-guide.md#read-calculation-coverage)。

## 下载 CLI

**Linux 和 macOS** 均支持 x86-64 与 ARM64。可先[查看安装脚本](install.sh)，再在终端运行对应通道的命令。

```sh
# 最新 v0.2+ 正式版（默认通道）
curl -fsSL https://raw.githubusercontent.com/ackness/pobr/master/install.sh | bash

# 最新测试版 / 候选版（RC）；--channel rc 是 beta 的别名
curl -fsSL https://raw.githubusercontent.com/ackness/pobr/master/install.sh | bash -s -- --channel beta
```

脚本会从 [GitHub Releases](https://github.com/ackness/pobr/releases) 自动获取所选通道（`stable`、`beta`、`dev`）或指定版本（`--version <tag>`）的 CLI 和配套数据，按 `SHA256SUMS` 校验后安装到 `~/.pobr/`，无需 `sudo`，也不会改动终端配置或旧版安装。再次运行脚本即可按上次记住的通道原地更新：已是最新版本时自动跳过下载（加 `--force` 可强制重新下载校验），升级成功后会自动清理旧版本目录。在 `v0.2.0` 正式版发布前，Linux 用户请加 `--channel beta` 安装最新 RC，macOS 预编译包可通过 `--version v0.2.0-rc.1` 获取。运行 `export PATH="$HOME/.pobr/bin:$PATH"` 后，当前终端的 `pobr` 命令即可生效。Windows 用户可以直接使用[网页版](https://pobr.win)。

<details>
<summary>手动下载和校验</summary>

下载对应平台的程序和[配套数据包](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-data-v0.2.0-rc.1.tar.gz)，用 [SHA256SUMS](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/SHA256SUMS) 校验后，解压到同一个空目录。

| 系统 | Intel / AMD x64 | ARM64 |
| --- | --- | --- |
| Linux | [x86_64](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-x86_64-unknown-linux-musl.tar.gz) | [aarch64](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-aarch64-unknown-linux-musl.tar.gz) |
| macOS | [Intel](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-x86_64-apple-darwin.tar.gz) | [Apple silicon](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-aarch64-apple-darwin.tar.gz) |

</details>

### 算一次电弧伤害

把[电弧女巫示例](docs/examples/arc.txt)的原始文本另存为 `arc.txt`。一键安装后，在示例所在目录运行以下命令。若使用手动解压版，请先运行 `export POBR_PACK="$PWD/game-pack.json"`，并把命令中的 `pobr` 换为 `./pobr`。

```sh
pobr doctor
pobr import-code @arc.txt --compact |
  pobr calc -b - --metrics combined_dps,max_life,fire_res --csv
```

这个 75 级女巫的初始结果为 **综合 DPS 235.34、生命 1,243、火焰抗性 75%**。CSV 每行还会标明计算是否完整，以及有多少条词缀无法识别或存在歧义。需要 JSON 输出、批量对比或接入 AI 助手时，见 [CLI 指南](docs/cli.md)。

## 预览下一组天赋点

[打开在线工作台](https://pobr.win)，或[在本地运行候选版网页](web/README.md#run-the-release-candidate)。

1. 在「概览」粘贴[示例代码](docs/examples/arc.txt)，按 **Ctrl+Enter** 或 **⌘+Enter** 导入，保持计算技能为「电弧」。
2. 打开「天赋树 → 多点路线规划」，目标指标选「综合 DPS」、可用天赋点数选 10，点击**规划最优 10 点路线**。先看预览，再点击**一键分配 10 点路线**。
3. 连续规划并分配三次（每次 10 点），第四次只预览不分配，即可复现下图的对比效果。

![已分配 31 点的天赋树。绿色路线预览了继续投入 10 点后，电弧综合 DPS 从 821.4 提升至 1,027 的效果。](docs/assets/arc-zh-CN.jpg)

这条绿色路线在示例中能增加 **205.6 综合 DPS**。换一个敌人，或把目标改为生存指标，推荐路线也可能随之变化。

**对比前先检查计算覆盖。** 打开「计算 → 覆盖率与词缀账本」，查看未匹配词条和待补的战斗条件。例如触发类法术若缺少实际触发频率，只能算出单次伤害，持续 DPS 缺少依据。[了解如何解读部分结果](docs/user-guide.md#read-calculation-coverage)。

## 继续使用

| 想做什么 | 对应文档 |
| --- | --- |
| 导入 PoB2 或 WeGame 构筑、对比装备、备份工作区 | [玩家指南](docs/user-guide.md) |
| 输出 JSON、批量对比、接入 AI 助手 | [CLI 指南](docs/cli.md) · [会话示例](docs/session.ndjson) |
| 开发 Rust 内核、WASM 或 TypeScript SDK | [开发指南](docs/developer-guide.md) · [Web 工作台](web/README.md) |
| 更新游戏数据或翻译 | [数据接入指南](docs/cross-repo-guide.md) · [PoBR Data](https://github.com/ackness/pobr-data) |
| 升级或发布版本 | [迁移说明](CHANGELOG.md) · [发布指南](RELEASING.md) |

[提交问题](https://github.com/ackness/pobr/issues/new/choose)时请尽量使用自行构造的最小示例，不要公开账号、私人构筑码、备份或凭据。安全问题请[私下报告](https://github.com/ackness/pobr/security/advisories/new)。

PoBR 是独立项目。代码采用 [MIT 许可](LICENSE)，游戏数据与美术素材归各自权利人所有。
