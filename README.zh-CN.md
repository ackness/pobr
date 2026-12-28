# PoBR · 流放之路 2 构筑工作台

[English](README.md) · **简体中文** | [在线使用](https://pobr.win) · [下载 CLI](#下载-cli) · [玩家指南](docs/user-guide.md) · [更新日志](CHANGELOG.md)

下一组天赋点怎么走？换枚戒指后，伤害和抗性各差多少？把角色导入 PoBR，选定主技能、武器组和敌人，先看改动前后的数值，再决定是否应用。网页版默认本地计算，CLI 可离线运行。

## 下载 CLI

**[v0.2.0-rc.1 候选版](https://github.com/ackness/pobr/releases/tag/v0.2.0-rc.1)** · 国际服补丁 `1.0.1.2.2`。下载对应平台的程序和[配套数据包](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-data-v0.2.0-rc.1.tar.gz)，用 [SHA256SUMS](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/SHA256SUMS) 校验后，解压到同一个空目录。

| 系统 | Intel / AMD x64 | ARM64 |
| --- | --- | --- |
| Linux | [x86_64](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-x86_64-unknown-linux-musl.tar.gz) | [aarch64](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-aarch64-unknown-linux-musl.tar.gz) |
| macOS | [Intel](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-x86_64-apple-darwin.tar.gz) | [Apple silicon](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-aarch64-apple-darwin.tar.gz) |

Windows 用户可在 WSL 2 中运行对应的 Linux 版本。`v0.2.0-rc.1` 候选版仍提供 macOS 双架构下载。后续预编译版本仅面向 Linux。

<details>
<summary>复制命令，自动识别平台、下载并校验</summary>

在准备存放程序的父目录运行。脚本会新建 `pobr-rc`，若已有同名目录则停止。

```sh
(
  set -eu
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) target=x86_64-unknown-linux-musl ;;
    Linux-aarch64) target=aarch64-unknown-linux-musl ;;
    Darwin-x86_64) target=x86_64-apple-darwin ;;
    Darwin-arm64) target=aarch64-apple-darwin ;;
    *) echo "Unsupported platform" >&2; exit 1 ;;
  esac
  mkdir pobr-rc
  cd pobr-rc
  tag=v0.2.0-rc.1
  url="https://github.com/ackness/pobr/releases/download/$tag"
  curl -fsSLO "$url/SHA256SUMS"
  cli="pobr-$tag-$target.tar.gz"
  for file in "$cli" "pobr-data-$tag.tar.gz"; do
    curl -fsSLO "$url/$file"
    awk -v file="$file" '$2 == file' SHA256SUMS > check.txt
    if command -v sha256sum >/dev/null; then
      sha256sum -c check.txt
    else
      shasum -a 256 -c check.txt
    fi
  done
  tar -xzf "$cli" pobr
  tar -xzf "pobr-data-$tag.tar.gz"
  ./pobr doctor --pack game-pack.json
)
```

看到 `status: ok` 和补丁号后，再运行 `cd pobr-rc`。

</details>

### 算一次电弧伤害

把[电弧女巫示例](docs/examples/arc.txt)的原始文本另存为程序旁的 `arc.txt`，在解压目录运行以下命令。

```sh
export POBR_PACK="$PWD/game-pack.json"
./pobr import-code @arc.txt --locale-pack locale-en.json --compact |
  ./pobr calc -b - --metrics combined_dps,max_life,fire_res --csv
```

这个 75 级女巫的初始结果为 **综合 DPS 235.34、生命 1,243、火焰抗性 75%**。CSV 每行还会标明计算是否完整，以及有多少条词缀无法识别或存在歧义。需要 JSON 输出、批量对比或接入 AI 助手时，见 [CLI 指南](docs/cli.md)。

## 预览下一组天赋点

[在线站点](https://pobr.win)跟随稳定版更新。想体验下图的新版工作台，可以[在本地运行候选版网页](web/README.md#run-the-release-candidate)，或[从源码构建](docs/developer-guide.md)。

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
