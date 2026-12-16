# 当前赛季参考构筑

[current/builds](current/builds/) 包含 32 套 1.0 构筑，覆盖 9 个职业、17 个升华（在原有 21 套 6 升华的基础上，补充了 11 套公开分享的 `pobb.in` / `maxroll.gg` `1_0` 构筑，覆盖 11 个新增升华）。见[来源与验证记录](current/validation.json)。每套保留 `code.txt`（已去除账号名与角色名等个人信息）和 `meta.json`，不得仅改旧样本的树版本来替代实录。固定数量和覆盖面随下一次换季或后续补采一同复核。

核对赛季时读取 XML 中每个 `Spec` 的 `treeVersion`。这些构筑使用 `1_0` 天赋树，导出器写入的 `Build.targetVersion` 仍是 `0_1`，不能用它判断天赋树版本。

## 如何判断差异

- `mise run accuracy` 比较 PoBR 与这些构筑码自带的 PlayerStat、MinionStat。参考值绝对值小于 1 时使用 0.05 的绝对误差，其余使用 5% 相对误差。主输出采用角色或所选召唤物的 TotalDPS。
- `mise run triage` 用固定版本的 PoB2 独立重算，对照导出值与 PoBR 的差异。`mise run compare <构筑名片段> <属性>` 展开单项来源。先核对主技能、模式和开关，再查对应版本的游戏表、词缀、单位及取整。
- `mise run snapshot:report` 对比原生输出。只在变化有证据且经过复核时更新基线。任何一方的数值都不能单独证明准确性。

## 更新

外部候选用 `mise run builds:fetch .cache/reference-candidate` 单独采集，确认当前联赛、天赋树版本和代码哈希，再替换本目录。默认集只用于回归和诊断，不能推算未见构筑的准确率。额外样本可用 `mise run accuracy <本地构筑目录>` 单独评估。不要将原始账号、私人分享或本地日志提交到仓库。

[2026 年 12 月 15 日的 poe.ninja 样本](ninja-20261215/README.md)可用原始 ZIP 本地重建，适合单独运行 accuracy 和 triage。
