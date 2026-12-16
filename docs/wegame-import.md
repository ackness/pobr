# WeGame 分享导入

在顶栏“BD 库”的导入框粘贴
`https://www.wegame.com.cn/helper/poe2/#/share/<code>`。
导入后可使用现有装备编辑器、技能组、天赋树、物品库和规划器，也可导出 PoBR 存档或 PoB2 构筑码。
各格式携带的信息见[导入格式](import-formats.md)。

## 请求与部署

页面向同源的 `POST /api/import/wegame` 发送 `{ "url": "..." }`。
服务只读取分享页使用的五个公开 Profile 接口：`GetRoleInfo`、`GetEquipments`、
`GetTalentTree`、`GetJewels`、`GetSkills`。请求不需要登录，不转发 Cookie 或凭据。
返回包不包含账号 id、角色名或分享令牌，响应不缓存。

分享过期、任一接口失败或数据格式错误都会使导入失败，当前 BD 不会被残缺结果替换。
返回的 `{ "format": "wegame", "version": 1, ... }` JSON 也可保存到本地，再从 JSON／文件入口导入。

`web/public/_worker.js` 是 Cloudflare Pages 的 advanced-mode Worker。
Vite 会把它复制到 `dist/`；本地 `mise run web dev`、`mise run web preview` 与 `mise run web:preview`（公网 `--tunnel` 模式需显式加 `--allow-wegame`）
也使用同一处理器。其他静态托管服务需另行提供这个接口。计算仍由浏览器中的 WASM 执行。

## 保留的输入

Rust 导入器与 `.build` 共用 `decode_build_file_json` 入口，读取：

- 角色等级、职业和升华。
- 装备基底、词条、已掷出的防御值、品质和符文插槽。识别到的催化类型随品质保留，词条沿用导入的数值。工艺、破裂、亵渎和异化来源在输入提供时保留在对应词条上。
- 技能组及宝石等级、品质、腐化状态；带注释的等级取开头数字。
- 天赋属性选择、最多三组武器（`Weapon`／`Weapon2`／`Weapon3`）及专属天赋（`set1`–`set3`）、树上与活跃装备插槽中的已插珠宝。
- 实际任务奖励；这些奖励替换默认剧情奖励，避免重复计入。

宝石和装备基底优先使用简中语言包中按 ID 记录、英文名与当前游戏数据一致的名称，找不到时再查旧字典。
导入器按每颗宝石的辅助标记匹配，因此「召唤侍从」里嵌入的主动技能也会保留。
同名时优先选普通宝石。单件物品缺基底类型或解析失败时会跳过该件并保留其余装备；所有非致命问题
（跳过物品、无法消除歧义的宝石或装备基底、未知天赋、未支持栏位等）同时写入结构化 `import_warnings`
与 `[import]` 笔记。
`PassiveJewel_<n>` 按游戏插槽表的行号映射，不能按第 n 个插槽猜测。

## 导入后要检查什么

WeGame 不提供 PoB 战斗配置、主技能选择或技能与武器组的绑定。
请确认主技能、抗性惩罚和战斗条件，并在技能页分配武器组。
第二、第三组武器与专属天赋会保留，可在页面切换；来源顺序不能证明技能属于哪一组。

活跃装备与肢体插槽中的珠宝会导入到 `equipment_jewels` 并参与计算；萨满专用的羁绊符文效果以及
非活动武器组装备中镶嵌的珠宝仍需人工核对。
词典缺少的宝石名会在解析失败时报告；未支持的词条保留现有计算诊断。
导入成功不代表每个游戏机制都已支持。旧存档若曾丢失另一组武器或物品结构，需要重新导入来源。

## 旧国服 `.build` 与 PoBR 存档

旧版国服装备 `.build` JSON（含顶层 `items`）已停止支持，`decode_build_file` 会直接返回不支持错误；无关 JSON 或格式错误会在修改当前 BD、阶段或物品库前失败。
显式 `format` 字段选择 WeGame 解码器，再执行版本与角色检查；无 `items` 且含 `name` 的对象走游戏 Build Planner v1 `.build` 解码器。

PoBR 单阶段存档、全部阶段文件和工作区备份请使用“从文件导入”，不要粘贴到 `.build` 输入框。
完整工作区备份恢复前会确认替换范围。

## 箭袋换装示例

先选定弓技能，再把候选箭袋按副手（`weapon2`）存入物品库，以 DPS 为目标运行物品优化。
优化器会实际装备每件候选并完整重算。主手与副手候选分开保存，导入弓不会使它成为箭袋栏候选。

提升页的加权市集链接用于初步筛选。它不自动抓取商品，也不能证明在预算内找到了整个市场的最优解。

## 依据与验证范围

协议参考为公开的 [WeGame PoE2 助手](https://www.wegame.com.cn/helper/poe2/) 和
[PoB2 ImportTab.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Classes/ImportTab.lua)，原核对日期为 2026-09-11。
实现见 `crates/pobr-build/src/wegame.rs` 与 `web/public/_worker.js`。
测试见 `apps/pobr-wasm/tests/wegame.rs`、`web/e2e/wegame-import.spec.ts`，使用合成数据。
本地可设置 `POBR_WEGAME_FILE` 指向私有样本，单独运行 `wegame_live_bundle_calculates` 检查宝石识别、计算和构筑码往返。
`wegame_live_quiver_upgrades` 另需配有箭袋的冰霜射击样本。两项测试默认跳过，玩家导出不提交到仓库。
