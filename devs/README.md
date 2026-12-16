# 开发与验证工具

本目录只保留开发命令、固定基线和参考来源声明。
命令从仓库根目录通过 [mise](../mise.toml) 执行；用法和验证范围见
[开发与 CI 工作流](../docs/development-workflow.md)。

| 路径 | 职责 |
| --- | --- |
| `scripts/` | CI／发布策略与测试、Rust 测试分片、工具安装、数据归属检查、workflow 校验、LuaJIT 构建与已知差异登记（日常开发命令已迁入 `devtools/`） |
| `hooks/` | 可选的 pre-push 本地检查；安装与跳过方法见开发工作流 |
| `ci/` | WASM 包大小的固定基线（`pob-web-wasm-size-baseline.json`） |
| [reference-sources.json](reference-sources.json) | 独立固定 PoB2 测试参考来源（LuaJIT 源码 pin 在 `scripts/pob2-luajit.sh`） |

运行生成的审计、性能、诊断和抓取结果放在忽略的 `.cache/`，不在 `devs/` 新建报告目录。
例如 triage、显示审计或性能报告默认写入 `.cache/` 下的对应子目录。
