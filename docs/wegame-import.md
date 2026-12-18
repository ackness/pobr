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
Vite 会把它复制到 `dist/`；本地 `mise run web dev`、`mise run web preview` 与 `mise run web:preview`（含公网 `--tunnel` 默认模式；可用 `--no-wegame` 关闭）
也使用同一处理器。其他静态托管服务需另行提供这个接口。计算仍由浏览器中的 WASM 执行。

## 保留的输入

Rust 导入器与 `.build` 共用 `decode_build_file_json` 入口，读取：

- 角色等级、职业和升华。
- 装备基底、词条、已掷出的防御值（含护甲、闪避、能量护盾、精魂 `type: 25`、符文结界 `type: 54`）、品质、符文插槽以及物品状态（双重腐化、复制、圣化）。识别到的催化类型随品质保留，词条沿用导入的数值；多行词条先整段翻译再分行，避免无根之源、永恒珠宝和传奇多行效果被拆散。工艺、破裂、亵渎和异化来源（含珠宝 `mod_descriptions[].type`）保留在对应词条上。
- 装备栏位支持第三戒指（`Ring3`）、符文经络纹身符文（`Chakra` → `tattoo_runes`）、最多 6 枚咒符（`Charm 1`–`6`，按槽位顺序排列且咒符默认关闭以贴合常规面板），以及仅配备副武器组时自动激活对应武器组。
- 技能组及宝石等级、品质、腐化状态；辅助宝石追加等级（如「由辅助宝石增加 N 等级」）会从面板等级中扣除以避免重复计入，腐化 `+1` 等级则原样保留；物品授予技能与默认攻击会关联来源装备与武器组；捕捉野兽（`伙伴：`）、灵体（`灵体：`）和灵魂水晶（`灵魂水晶：`）前缀自动映射到对应召唤技能。
- 天赋属性选择、升华多选变体（`variant_overrides`）、追猎者「行者智慧」替代属性点、最多三组武器（`Weapon`／`Weapon2`／`Weapon3`）及专属天赋（`set1`–`set3`）、树上珠宝（含 `talent_tree.jewel_data` 半径与 Affinity 词缀）和活跃装备插槽中的已插珠宝。
- PoE2 1.0 剧情固定任务天赋节点（9 项固定奖励）与终局航海日志祝福节点（沃拉娜、乌崔德、梅德韦德）会从普通天赋点中剥离并写入对应配置／任务奖励，替代默认剧情配置；旧版显式 `quest_stats` 仍向下兼容。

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

活跃装备与肢体插槽中的珠宝会导入到 `equipment_jewels` 并参与计算；萨满专用的 `Bonded:` 符文／神像词缀现会原样保留并交由引擎按天赋或狐狸神像条件自动启用。
WeGame 接口本身不导出以下数据，导入后需在对应页面人工核对或补充：
- **7 项剧情多选任务**（部落圣物、毒液药剂、卡鲁教诲、第四章三项纹身、正义女神，WeGame 在 `skill_overrides` 中返回 `null`）——请在配置页勾选。
- **召唤侍从专属装备**（6 槽位）——请在装备页的「侍从装备」区域手动配置。
- **「妄想症」珠宝词条**（WeGame 返回空的 `mod_descriptions`）与 **永恒珠宝征服核心**——请在天赋树珠宝槽补充。
- **非活动武器组装备中的珠宝**及**同时配备双武器组时的主副手归属**。
词典缺少的 1.0 新增宝石／底材名会在解析失败时报告；未支持的词条保留现有计算诊断。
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
