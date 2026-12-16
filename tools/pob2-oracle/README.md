# pob2-oracle — PoB2 headless 计算 oracle

把 vendored 的 **PathOfBuilding-PoE2**（Lua）引导成 headless，加载一个 build 并 dump
PoB2 的完整计算分解（中间值 + 最终值）为 JSON。用于钉死 PoBR vs PoB2 的逐分量偏差，
并作为持续的 golden 中间值参照。

**不修改任何 vendor 源**——只是一个独立 wrapper 脚本，靠 `LUA_PATH` 注入纯 Lua 运行时库。

## 依赖 / 阻塞解决

`luajit -e "dofile('HeadlessWrapper.lua')"` 从 `src/` 直接跑会因 `require 'xml'` 失败。
**原因不是缺原生模块**——PoB2 仓库自带纯 Lua 版的 `xml` / `base64` / `sha1` / `dkjson` /
`lua-utf8`（在 `vendor/PathOfBuilding-PoE2/runtime/lua/`），只是不在默认 `package.path` 上。
PoB 自己的 `.busted` 配置就是靠 `lpath = "../runtime/lua/?.lua"` 解决的。

**解法**：把 `runtime/lua/` 加进 `LUA_PATH` 即可，无需 luarocks。`shim/` 只放一个纯 Lua 的
`lua-utf8`，排在 vendor 运行时之前，替代本平台缺失的原生模块。
`run-parsemod.sh`（词条审计的 PoB2 对照）用同一条 `LUA_PATH`；少了
`shim/` 时 PoB2 的主模块加载失败，报错是 `modLib.parseMod missing after bootstrap`。
`HeadlessWrapper.lua` 已经把 `lcurl.safe` stub 成 no-op，所以不需要 lcurl。

在仓库根运行 `mise run setup:oracle`，自动准备固定 vendor 与支持 `+=` 的 LuaJIT。
PoB2 仓库、完整 commit 与输出协议由 [reference-sources.json](../../devs/reference-sources.json)
独立固定，不由活动游戏快照的 parser 元数据选择。`vendor/.pob2-version.txt` 仅为本地安装记录。
项目 runtime 的 commit 由 `devs/scripts/pob2-luajit.sh` 维护，mise 将 `.cache/runtime/bin`
加入 PATH 并由该脚本解析兼容运行时（也可用 `POBR_LUAJIT` / `LUAJIT` 显式覆盖）；不要求手工安装系统 LuaJIT。
`mise run status` 只检查，不安装。独立调用下面的 runner 时也经 `mise exec --` 执行，
以便使用同一份环境和纯 Lua 依赖。

独立 worktree 可设 `POBR_VENDOR_ROOT=/path/to/main/repo/vendor` 读取已有 vendor。

## 用法

```bash
# 从仓库根目录运行：
mise exec -- bash tools/pob2-oracle/run.sh <decoded.xml> [out.json]

# 解码当前赛季冰霜新星样本
mkdir -p .cache
mise exec -- cargo run -q -p pobr-cli -- decode-code "$(cat examples/reference-builds/current/builds/user-2026-12-14-sorceress-chronomancer-ice-nova-b3502949c4dc/code.txt)" > .cache/current-build.xml
mise exec -- bash tools/pob2-oracle/run.sh .cache/current-build.xml .cache/current-oracle.json
```

省略输出文件时，写入标准输出。

## 输出字段（JSON）

- `mainOutput` — `build.calcsTab.mainEnv.player.output` 的全部 scalar（最终值，PoB2 面板口径）。
  含 `AverageDamage` / `TotalDPS` / `CritChance` / `Speed` / 各 `<Type>StoredCombinedAvg`
  （分类型平均击中）/ 抗性 / 防御等。
- `calcsOutput` — `calcsEnv.player.output` scalar（带 breakdown 的那份）。
- `minionOutput` — 主环境存在召唤生物时 `mainEnv.minion.output` 的全部 scalar。
- `fullDPSSkills` / `calcsFullDPSSkills` — `mainOutput.SkillDPS` 与 `calcsOutput.SkillDPS`（Full DPS 逐技能明细）。
- `intermediates` — main skill 的 `skillModList` 聚合查询：分类型 increased / more /
  conversion（`Convert_<From>To<To>`）/ gain-as-extra（`DamageGainAs_<To>` 等）/ 暴击。
- `components` — `mainOutput[<Type>Min/Max/HitAverage]`（按技能部件可能为空，看 StoredCombinedAvg）。
- `summedBase` / `conversionTable` / `damageAgg` — 转换链中间值（部分仅 CALCS env 可见）。
- `mainHandOutput` / `offHandOutput` / `calcsMainHandOutput` / `calcsOffHandOutput` — 分手输出。
- `damageModList` / `critModList` / `defenceModList` / `auraEffectList` / `enemyMitigation` /
  `spiritReservations` / `spiritReservedBreakdown` — 逐来源的词条与预留明细，定位偏差用。
- `skillInfo` — 主技能 active gem 名 / **有效等级** / quality / supports（核对 +N gem level）。

## 校验

将输出与同一数据版本、同一 vendor pin 下的构筑参考值比较，核对主技能和计算口径。
L2 原生输出快照随 `mise run snapshot:record` 重录，实时对照用 `mise run triage` / `mise run compare`，不在本说明中重复固定数值。
PoB2 是回归参照，游戏数据和词条文本决定预期机制。

## 词条解析对照

`run-parsemod.sh` 把词条文本交给 vendor 的 `parseMod`，逐行输出 JSONL，用于核对
PoBR 解析结果：

```bash
echo "20% increased Fire Damage" | mise exec -- bash tools/pob2-oracle/run-parsemod.sh
mise exec -- bash tools/pob2-oracle/run-parsemod.sh --lines-file lines.txt > out.jsonl
```
