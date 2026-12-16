# 构筑模型、导入与运行时数据

本文补充[维护者指南](maintainer-guide.md)，说明 `Build` 的输入结构、保存和导出、
计算编排、缓存与浏览器运行时。各来源携带的信息见[导入格式](import-formats.md)，
页面操作见 [Web 契约](web-contracts.md)。
Build 是计算输入，ModDb 是计算词条数据库；stat 是游戏属性标识，stat set 是技能效果的一组数值。
INC 表示相加的 increased／reduced，MORE 表示相乘的 more／less。

## 数据快照、身份与会话

### 活动版本与文件清单

`pobr_gamedata::data_version()` 按以下顺序选择活动版本：先读 `POBR_DATA_VERSION`，
再读 `POBR_DATA_ROOT/CURRENT`；根目录默认是仓库的 `data/`。两者都没有时报错，代码不内置版本号。
完整游戏／语言快照通过独立来源的不可变锁临时物化，不进入 PoBR Git。
当前版本由默认锁准备；历史回滚按明确的旧版本锁恢复，见[固定数据准备与选择](../pipeline/runtime/locked-update.md)。
清理已结束任务的临时目录前，先确认进程占用和证据保留需求，不按版本号或目录日期自动删除。

schema 3 的 `manifest.json` 列出运行时文件和 SHA-256 摘要。
原生文件与 WASM 内存数据都只承认清单中的文件，天赋树只加载当前版本。
`BuildData::load` 先验证完整快照，再决定可选数据能否降级。旧 schema 1/2 保持兼容行为。
`patch/` 和 `overlay-common/` 是独立覆盖层，不属于快照文件哈希清单。
正式生成和 Web 同步先检查候选目录，再替换；失败恢复旧目录，不自动认可新的 golden 对照值。

`GameData` 首次访问会验证并缓存不可变快照。磁盘数据被替换后必须新建实例。
`GameData::identity()` 对快照、共享覆盖与有效 patch 的文件字节计算稳定摘要；
`BuildData::load` 固定该身份，克隆共享缓存，原生／WASM 使用同一算法。
完整 CLI、marginal 与 WASM 响应的 `provenance` 包含 `engine_version`、`data_version`、`data_sha256`。
摘要定位的是文件字节，JSON 空白变化也会改摘要。复现还需构筑、条件和开发构建的源码 revision。

测试与 PoB2 对照采用当前赛季样本。用 `mise run triage` 比较当前构筑码与两个计算器的输出。
parity 下降说明需要调查新版差异，不能为通过而降低基线。

宝石品质由 `tools/pobr-pack`（`ordinary_facts/quality.rs`）结合 `rules/policies/gem-quality.json` 从目标 `facts` 生成，沿用 `overlay/` 路径（历史 v2 包由 RePoE `pobr-data-adapter` 生成）。
它严格校验输入表与政策，不从 vendor 或旧产物猜范围。见[品质生成说明](https://github.com/ackness/repoe/blob/master/tools/pobr-data-adapter/policies/gem-quality/README.md)。

加载器只接受 manifest schema 1–3。曾用于受限原生候选的 schema 4 及其 `NativeData`、
原生存档、CLI 与 WASM 入口已删除（无产品调用方）；schema 4 包按未知 schema 拒绝，需要时从 Git 历史恢复。

### 可选 native 天赋 stat

`PassiveNodeDef.native_stats` 是完整节点的可选事实包，随现有
`GameData` 天赋域进入 `BuildData`；缺省仍走文本解析。包绑定数据版本、构筑的
`treeVersion`、节点编号／定义 ID 和完整原始文本。当前只接受默认树上未变换的普通
单 stat、无条件玩家节点；显示文本必须是一个完整行，原生目录也可同时省略节点与包的
显示文本，不捏造英语词条。职业变体、属性选择、需求、升华与珠宝征服／
替换／追加都不能复用旧包，文本变动也会使绑定失效。

内建语义规则集中在 `pobr_rules::rules::passive_stats`（`crates/pobr-rules/src/rules/passive_stats.rs`）：当前精确映射 45 个无条件玩家 stat（覆盖四抗、三属性、回复与吸纳、防御与阈值、各类伤害与穿刺、攻速／施法／暴击／命中／范围／持续／投射物速度／冷却与元素穿透）。
不按节点名、编号、值或 stat 后缀推导语义。原始值是 `i64`，零与负值保留；无法精确
表示为 `f64` 的整数拒绝 native 路径。完整成功包在 parser 过滤之前选中，原文不再
重复解析或注入。小天赋效果增幅复用同一 ingest 与原有 delta／取整。

`native_stats` 缺省或为 JSON `null` 时沿用文本路径。非 null 包必须先满足已知字段的
类型和必需字段约定：stat `value` 必须是 `i64` 整数；字符串、浮点数、越界整数或缺少
必需字段会使天赋域加载失败，由 `BuildData::load` 返回解析错误。这与节点是否分配无关，
不会生成会话级 native 诊断或降级成字段缺省；重新封存错误 JSON 的哈希也不能使其符合 schema。
可空的 `tree_version` 缺省或为 null 后，仍须通过使用时的版本匹配。

数据包为每个符合条件的节点都带包，不按引擎是否认识其 stat 筛选。
包里有 `passive_stats::map_stat` 不认识的 stat 时，这个包不是给本引擎的：节点按没有包处理，
走文本路径，不记诊断，也不再检查其他拒绝原因（`ingest::passive::native_packet_known`）。

完整文本 fallback 适用于成功解码、stat 都认识，但在 native 选择阶段被拒绝的包：不支持的
上下文或 bundle、绑定／版本不符、节点变换，以及无法精确表示为 `f64` 的 `i64`。
先记录 `CalculationSession::native_passive_diagnostics()`（`Diagnosis.session` 也可读），
再把节点当前完整文本交给既有 wrap／filter／parse 路径；不应用 native 包的子集，
后续效果增幅也不能恢复该子集。fallback 仍受原有文本解析规则约束，不保证每行都能计算。

诊断保留原因、解码后的包、来源与 fallback 原文；没有显示文本的原生包仍须保留拒绝诊断，
不能把空 fallback 当作成功应用。成功的无文本包保留完整 native stat 证据，`raw_text` 为 `None`。
诊断不是原始 native JSON 的无损副本。
未知字符串 `context` 解码为 `Unsupported` 后走 fallback；未知对象字段按现有 serde 行为忽略。
新增元数据不能改变旧字段语义；需要新语义的 producer 应使用旧消费者不支持的上下文、
对旧消费者省略包，或明确升级不兼容的数据契约。文本解析结果仍由逐行台账记录。
成功来源的 `ModifierSource.native_stat` 保留游戏 ID、原始值与证据，`stat_id` 仍是
引擎 modifier 名称。零值沿用台账的 inactive 记录，不标成未知或全局无效果。
`native_stats` 与来源的 `native_stat` 扩展字段可缺省，其非 null 对象内部仍有必需字段；
现有导入文本、构筑码与 WASM 握手版本保持不变。

受控示例和来源边界见
[native passive fixture](../crates/pobr-data/tests/fixtures/native_passive/README.md)。
包内引用只是离线验证后的证据地址，运行时不会打开原始客户端资源。`tools/pobr-pack` 已在当前生产快照中启用该原生通道；
候选来源的选择与完整上下文审查仍由规则与数据管线守护，本通道不推定跨 patch 等价。

### 一次性计算会话

`CalculationSession`／`Env` 只能执行一次，再次 `perform` 返回 `AlreadyPerformed`。
构筑入口返回只读 `CompletedCalculationSession`，手动组装用 `finish(self)` 完成。
Full DPS 用消费式 `with_full_dps` 附加汇总，不再开放输入修改。
重新计算创建新会话，避免资源转换重复应用。

属性缩放和资源派生共用包含职业基础值及 INC／MORE 的最终属性。
关联天赋的装备、品质和诊断都使用所选树。
分配天赋时保留基础节点编号。若游戏的 `ClassPassiveSkillOverrides` 为该职业指定了替换节点，
计算使用替换节点的整组词缀。例如同一个节点 56910 给决斗者增加格挡，给佣兵增加护甲和闪避。
暗影天赋分别记录过去 8 秒内施加伤害型异常状态和提取穿刺的历史，以及过去 4 秒内打破潜行和使当前敌人不可移动的历史。
只有对应事件能触发加成，不能仅凭当前的敌人状态推断。
触发来源子计算复用已准备的 Build 视图，不能再次加品质。
计算中的启用组序号必须映射回原始组序号，才能改来源选择。

## 导入与构筑结构

`import_build*` 并列返回 `Build` 和 `ImportReport`。
`Build` 只放计算输入，导入损耗留在报告中，不能混入构筑状态。

### 珠宝、肢体和物品原文

`Build.jewels` 的每颗珠宝带 `JewelSocket`，可表示树上插槽、导入记录的节点
（`JewelSocket::Node`，PoB `<Socket nodeId>`）、被授予插槽或装备插槽。
永恒珠宝的手动显著天赋选择绑定在对应 `RadiusJewel.timeless_choices`（原显著节点 ID → 候选 `AlternatePassiveSkills` ID），PoB 构筑码导出时以 `<Socket … pobrTimeless="…"/>` 扩展属性保留，不改动物品原文与 PoB 既有节点属性；增量编辑会话（`EditSession`）在树节点变更重分区时保持该映射。
Sinister、带孔核心，以及珠宝的 `Allocates <插槽>` 都可授予孔，
例如 Megalomaniac 的 `Allocates Zarokh's Gift`。
亲和珠宝（`Pale Sovereign's Demand`）读取 `base/jewel_tables.json` 的预解析 `affinities` 目录（97 条亲和），由 `calc_orchestrator/affinity.rs` 按已分配天赋计算。
“珠宝插槽天赋效果”只缩放树上真正的珠宝插槽天赋。

非珠宝孔节点按自身规则处理。例如 Lich 的 Crystalline Phylactery 允许插入非传奇基础珠宝，
并使其加成效果提高 100%，所以该珠宝按两倍计算；The Adorned 的
`Jewel Socket Passive Skills containing Corrupted Rare Jewels` 不适用于它。
实现为 `calc_orchestrator::collect::jewel_socket_increase`，原文见 [Lich](https://poe2db.tw/us/Lich)。

超越肢体保存在 `Build.limbs`，按 `LimbSlot` 区分 PoB `Arm 1/2`、`Leg 1/2`，
游戏类别为 `IncursionArm`／`IncursionLeg`。词条全局生效，在装备后注入，按如
`item.arm1.implicit` 的来源归因。宝石等级与 Allocates 等按文本读取的路径也包含肢体。

`Build.tattoo_runes`（PoB 活动 `<ItemSet>` 中的 `<RuneSlot slotName="..." runeName="..."/>`，忽略空名与 `"None"`）与 `Build.beast_companion`（`<Build>` 中的 `<BeastCompanion id="..."/>`）已完整解析、建模并在 XML 与结构化 WASM 请求间往返：
- `Runic Meridians`（`enable_chakras`）启用时，`inject_tattoo_runes` 依据对应护甲槽（头盔／胸甲／手套／鞋子）容量上限，仅注入 `kind == "Rune"` 的符文词缀，按 `limit`／`limit_id` 与已装备护甲共享上限，并按 `gains_all_bonded` 结算 `Bonded:` 行，来源归因为 `tattoo.<slot>`。
- 拥有 `CanCaptureUniqueBeasts` 且 `SummonBeastPlayer` 未手工指定怪物时，召唤生物解析回退使用 `Build.beast_companion`。

PoB 的 `Implicits: N` 是序列化行边界，区间内的附魔与符文行也要消耗计数，
虽然最终仍归入 `enchant_texts`。否则换行的 Adorned 词条会被拆进隐式和外延区，
原文没丢却不生效。结构导入审计只证明行与 id 保留，不证明分区或后续效果正确。

### 武器组与主动效果序号

`Build.weapon_set`（`WeaponSet::{First, Second, Third}`）标明 `items` 属于哪组，其余非活动武器组分别存放在 `Build.inactive_weapons` 与 `Build.inactive_weapon_set_nodes`。
PoB 导入按主技能选组：武器授予技能必须使用该武器，显式绑定的组用其绑定，
其余读取活动物品集的 `weaponSet`，旧版导出回退到 `useSecondWeaponSet`。
当武器授予技能又作为普通组出现时，以“组首、等级等于授予等级、零品质、未腐化”等信息识别。
主技能不在物品集活动组时，跨组可用的常驻组绑定到物品集那组，代表平时持有武器。
树上的组专属点随选组变化；三套中启用两套的技能（如 `set1="true" set2="false" set3="true"`）在 `SocketGroup::weapon_set_mask` 中保留原掩码。

1.0 的武器大师（Manifold Master，节点 `50042` / `enable_third_weapon_set`，词缀 `Gain an additional Weapon Set`）解锁第三武器组（`AdditionalWeaponSet` flag）。
XML 导入、WASM API、编辑器、天赋分配与 Full DPS 均原生支持三套武器组同时共存：
- 未解锁 `AdditionalWeaponSet` 时，计算阶段将第三武器组门控回退至第一武器组并忽略第三组装备与专属天赋（`line_usage` 记录缺失前置提示），天赋编辑器也拒绝往模式 `3` 分配节点（`third_weapon_set_locked`）。
- WASM 的 `weapon_swap.active` 取 `1 | 2 | 3`；`alternate_items` 与可选字段 `third_items` 按 `active.others()` 顺序承载两套非活动武器（`active=1` 为 `[2, 3]`、`active=2` 为 `[1, 3]`、`active=3` 为 `[1, 2]`）；`exclusive_nodes` 承载 1/2 组专属天赋，可选字段 `third_exclusive_nodes` 承载第 3 组专属天赋。二套构筑省略可选字段以保持 JSON/XML 导出与既有格式兼容。
- XML 导出直接写入 `<WeaponSet3>`、`Weapon 1/2 Set 3`、`weaponSet` 与 `set3` 属性，并用 `merge_active_sets` 合并回多套构筑底稿。
- `SocketGroup::weapon_set` 绑定非活动武器组时（含 `granted_skills::mark_item_granted_skills` 标记的物品技能），宝石等级／品质由 `skill::resolve::apply_other_weapon_set_gem_bonuses` 按对应武器组求得，其余计算保持当前组上下文。编排设置 `WeaponSet1`／`WeaponSet2`／`WeaponSet3` 条件，Rigwald's Ferocity 的 `support_rigwald_*_in_weapon_set_*` 等只在对应组生效。

`mainActiveSkill` 从 1 起，数技能组里可选择的主动效果，而不是只数主动宝石。
每颗宝石内部先按 `GemEffects.GrantedEffectDisplayOrder`
（`GemEffectDef::granted_effect_display_order`）排列，未列效果接后，再去掉辅助效果。
辅助授予的主动效果也计入，入口为 `skill_env::group_active_effects`。
宝石 `skillId` 是主效果，不保证为序号 1：弩弹先射击再装填，旗帜先旗帜再保留，
幻影先生成效果再 meta 主效果。无显示顺序的旧快照用主效果、附加效果顺序。
导入、计算、目录和导出共用该顺序。

未固定武器组时，先查选中效果的武器要求，再查授予该效果的宝石。选中效果和来源宝石均无限制时，
同组其他宝石的要求不会改变当前选择。辅助候选按技能和可用武器类别筛选，实际计算再核对该组的装备。
代理攻击沿用代理自身的武器限制。辅助在至少一个宿主效果上生效，才计入该宝石的辅助数量。
被拒绝的辅助所授予的主动效果保留序号，不计入总伤害；单独预览无武器限制的辅助时仍可查看其技能。

`Boosted` 和 `AmbushingSkill` 的手动设置作用于主技能组内符合条件的效果。
Full DPS 计算其他组时移除这两个设置，回查主组中的触发来源时再恢复，
因此同一来源的直接伤害和触发计算使用相同设置。

`<Gem enabled="false">` 留在 `Build` 的 `GemSkillRef::enabled`，到
`calc_orchestrator::stage_build_view` 才移除。辅助、技能、buff、精魂、触发和召唤生物都看不到它，
主动效果序号只数剩余效果。

## 武器组与精魂保留

精魂按当前计算组保留。绑定另一组的技能及其辅助追加量不保留，
除非游戏 stat `display_skill_reserves_in_all_weapon_sets` 要求所有组保留，如 Blink、Convalescence、Eternal Rage。
Svalinn 的 Cast on Block 自身没有基础保留；Direstrike II 和 Herbalism II 的 40／30 精魂
只在持盾组计入，再应用保留效率。

如果主技能在第一组，所有会保留精魂的常驻技能只绑定第二组且没有跨组保留词条，
计算第一组时它们的精魂保留为 0。另一组常驻技能的 buff／光环仍按生效处理。
切武器后这些 buff 在游戏中是否保持，尚无说明或实测，不能据此推断游戏行为。
超出精魂池时的输出规则见[精魂保留](calc-outputs.md#精魂保留)。

## 存档格式、技能／配置集与队伍

### 命名组与 XML 保留

JSON/WASM 握手版本以 `pobr_wasm::SCHEMA_VERSION`（当前为 27，`apps/pobr-wasm/src/lib.rs`）与 Web `EXPECTED_SCHEMA_VERSION`（`web/src/api/types.ts`）配对校验（20 起 Web 初始化需要 `displayCatalogJson`，21 起需要 `dataInfo`）。
解码返回 config_sets／skill_sets 及活动 id，按 XML 稳定 id 选组，不把稀疏 id 当位置。
`xml_merge::manage_named_set` 可新建、复制、重命名、删除，拒绝不存在 id 和删最后一组。
旧平铺 Config／Skills 管理时包装为 Default，平铺 Skills 导出也包装。
合并只替换活动片段，其他组、未知标量、原拼写、扩展属性和子节点保留。
技能／宝石扩展只在来源可识别时保留；删重复组后不能猜归属。

`SkillSet.mainSocketGroup` 记忆各集主组，从 1 起、0 未指定，活动值也写 `Build.mainSocketGroup`。
旧文件未记忆的非活动集首次选第一组，PoB2 再存可能丢掉扩展记忆。
`loadout::derive_loadouts` 按同名或花括号标识关联配置与技能等组，某类别只有一组时豁免匹配。

### Planner 与 WeGame

`build_api::decode_build_file_json` 支持游戏 Planner v1 `.build`和 WeGame。
`encode_build_file_json({ code, name, all_loadouts, source })` 返回文件名／JSON 内容的 files 与去重 warnings，
可逐来源 loadout 导出，不切会话。
Planner 使用游戏天赋／宝石 id 和武器组。装备只是提示，不生成装备、药剂、珠宝；
角色默认 1 级，宝石默认 1/0，仅精确 `Level N, Q% Quality` 提示可恢复宝石值。
`planner_source` 保存作者、链接、说明、等级区间和文本，区间不参与计算。
未知 id 诊断，导出跳过 meta、无映射项、无装备栏映射的珠宝／肢体。
已有格式契约和合成测试，尚无游戏内导入验证。

WeGame 在 `crates/pobr-build/src/wegame.rs` 统一平台写法，不能统一的写 `[import]` 笔记。
简中宝石按“名、是否辅助”查找；普通宝石优先同名的 item_granted_skills／Unique 变体，
仍有歧义报 `Unknown or ambiguous gem`。等级／品质读开头数字，如 `20(最高等级)`。
`PassiveJewel_<n>` 指游戏 PassiveJewelSlots 行号，该行 Slot 对应 PassiveSkills.Id。
映射表 `overlay/passive_jewel_slots.json` 由 `tools/pobr-pack`（`projections/passive_jewel_slots.rs`）直接从目标客户端 `PassiveJewelSlots` 与 `PassiveSkills` 投影生成；曾用真实分享核对行 4、5、12、17。
WeGame 不提供主技能、授予来源或技能组绑定，必须提示。
详见[格式差异](import-formats.md)和 [WeGame 部署与限制](wegame-import.md)。

### 队伍

`Build.party` 保存成员。`party::parse_party`／`party_xml` 保留 ImportedBuffs／ExportedBuffs，
导出启用成员的合并标准块，用可忽略 PoBRMember 保留成员边界与停用状态。
`party::import_member`／WASM `import_party_member_json(code)` 先清掉成员的队伍输入，
再算资源、属性及已支持的外放光环／诅咒。可重算的同名效果替换导出值，其余沿用原始块。
效果走 `calc::buff_pass` 的接收者缩放、召唤生物投递、最强副本和各施法者诅咒上限；
敌人效果用既有敌人路径。来源为 `party.<成员>.<目标>.<来源>`，进入缓存身份与逐行归因。
战吼、链接等仍依赖导出块或手填。只支持简单 parent／partyMembers 资源属性缩放；
嵌套 LIST、复杂标签、未知 GlobalEffect 保留并诊断，不剥限制。PoB2 再存可能丢成员边界。

## 编排、来源写入与缓存

### 计算阶段的约束

`prepare.rs` 一次返回完整的技能、配置和武器结果，不用默认值占位后逐步补。
攻击／法术／近战标志来自含辅助修改的技能类型；投射物／范围命中标志来自所选 stat set 的
`base_is_projectile`／`is_area_damage`，旧快照缺 stat 时退回技能类型。
`skill_env::stat_set_hit_flags`、`skill_keyword_flags` 分别处理这些标志与关键字。
Warcry、Movement、Aura、AppliesCurse、伤害类型等限制各自技能；主技能、buff、战吼、召唤生物各用自己的类型。
规则和 stat 映射共用 `KeywordFlags::from_name`，未知名报错；丢关键字会把限定伤害错加给所有技能。

`CalculationContext` 显式携带 stat-map 目录、观察模式和触发子计算状态，热路径不使用线程局部上下文。
映射诊断用 `calculate_with_data_report`，结果由 `CalculationReport.stat_map_records` 独占，包含触发子计算。
旧 `take_stat_map_compare_records` 已移除。

来源阶段只能持有 `sources.rs::SourceWriter`，不开放 mod_db、聚合读取或 Deref。
`finish_sources` 消费写入器后才读；精魂读取含额外词条的完整来源，召唤生物数量在属性准备与条件桥接后读取。
保持线性流程，不为每个注入函数加状态类型。
`prepare_player_stats` 派生属性和初始资源；build 补装备事实／计数／来源，再 `bridge_player_conditions`。
初始快照在 buff 前，perform 在防御转换后刷新 Life／Mana stats 与 multipliers，两处共用资源池计算。
初始值不能当转换后最终值。

光环统一走 `calc/buff_pass.rs`，由 mode_buffs 控制，curse／debuff 另受 mode_effective 控制。
旧 buff-pass-aura feature 和编排直接注入光环都已删除，不按历史文档恢复。

### 单轮复用与输出缓存

逐技能总览和 Full DPS 对各主动效果独立重算，触发来源也会克隆 Build 重算。
`selection_memo.rs::SelectionMemo` 由一次普通计算或逐技能批次持有，惰性复用不依赖技能选择的结果，
包括宝石等级与品质加成、范围珠宝授予的词条、装备槽位加成的缩放系数和当前武器类别。
双持需要巨人之血时，先从角色来源确认该天赋是否生效，避免尚未启用的副手让辅助生效。
`SelectionScope` 显式借用当前选定的构筑、游戏数据及这轮 memo。触发子计算只改变技能选择，借用父轮 memo；
换装、切换武器组、准备阶段的独立属性计算或开始新计算时，使用各自的 memo。
函数注释列出所读字段。debug 构建对宝石加成、范围珠宝和槽位缩放的缓存命中重算核对。
每个效果仍写入完整来源：插入顺序、来源字符串所有权、support_limits 等副作用不能省掉。
这不是依赖追踪，也没有跨天赋变体复用触发来源。

此前对 325 个构筑核对过总览、编辑重算和每个 8 种天赋变体，响应逐字节不变。
原生 release 的单变体示例为 Stormweaver 23.4→17.9ms、Blood Mage 10.9→8.8ms、Titan 5.5→4.7ms。
这只是该轮样本。group_judgement 当时占一轮 11–15%、单次约 2.6µs；
触发来源在 Stormweaver Comet 占约 70%，perform 约 15–25%，不能据此声称缓存了完整计算阶段。

`DataCalcCache::new(&BuildData, &DataOrchestratorOptions, capacity)` 是调用方自愿启用、自己持有的有界输出／触发缓存。
不可变借用固定数据与选项，结构身份包含 Build 全部输入及配置 placeholder。
手写缓存键逐字段解构，不能用 `..` 漏新字段。Compare 模式、report/session 入口不缓存。
旧文本 CalcCache 默认 64 项，计算时核对结构相等；peek(u64) 仍只查哈希。
两者都不做按依赖重算，也不会自动改变应用缓存。
BuildData 保留平铺公共字段／构造器，查询分在 build_data/{skills,equipment,passives,rules,quality}.rs。

## Web 运行时与天赋树规划

### 浏览器启动与数据校验

`api/wasmBackend.ts` 默认在专用 module Worker 运行，经 wasmWorker.ts、workerBackend.ts、rpc.ts 调用。
Worker 起不来则回退页面线程，`?engine=main` 或构建时 VITE_POBR_WORKER=0 强制回退。
Web 的 api/types.ts 镜像 JSON 接口，contract_golden.rs 约束其形状。
Pages Worker 只处理受限 HTTP，Rust 计算仍在浏览器。

编辑器按最近已确认的请求串行同步构筑：`startBuildSessionJson` 返回完整结果与 revision，随后其余计算输入不变时可用 `applyBuildPatchJson(revision, patch)`（`BuildPatch`，支持 10 种操作，定义见 `crates/pobr-build/src/api/edit_session.rs` 与 `web/src/api/generated/session.ts`）：

- `{op: "compound", patches}`：原子提交多个补丁，单次计算、失败整体回滚。
- `{op: "config_input", key, value}`：改一个配置覆盖项。`value: null` 恢复导入值或默认值。
- `{op: "equipment_slot", target, slot, text, index}`：改一个显式装备槽。`target: "active" | "alternate" | "third"` 分别指 `items`、`weapon_swap.alternate_items` 与 `weapon_swap.third_items`（非活动组只接受武器槽）。`index` 是修改后该槽在列表中的位置，用于保持 `item_errors` 的顺序。`text: null` 移除该槽，不传 `index`。
- `{op: "equipment", items?, alternate_items?, third_items?, active?, exclusive_nodes?, third_exclusive_nodes?, allocated_nodes?, attribute_choices?}`：多槽装备变更、三武器组切换及连带专属天赋更新（每项 `PatchSlotItem` 省略 `text` 时复用会话已解析文本）。
- `{op: "tree", allocated_nodes?, attribute_choices?}`：更新已分配天赋节点与属性选择。
- `{op: "skills", socket_groups?, main_socket_group?, full_dps?}`：更新技能组、主技能组或 Full DPS 开关。
- `{op: "character", level?, class_name?, ascendancy_name?}`：更新角色等级、职业或升华。
- `{op: "custom_modifier_blocks", blocks}`：替换或清空自定义词条块列表。
- `{op: "calc_options", mode_effective?, enemy_tier?}`：更新有效模式或敌人档位。
- `{op: "flask_active", slots}`：批量切换药剂／咒符的启用状态。

Rust 只本地化并解码变更槽的装备原文，重新计算时复用其他已解析装备。无效装备文本仍按全量接口的规则跳过该件并报告 `item_errors`；结构、计算或渲染失败不提交变更，也不替换当前 revision。数据成功重载时丢弃会话。Worker 只把结果变化回传页面，页面还原与 `calculateBuild` 相同的完整结果；补丁失败时用本次编辑的完整请求重建基线。

仅当会话尚未建立、补丁应用失败，或编辑超出增量补丁范围（如珠宝、超越肢体、纹身符文、野兽伙伴、队伍或来源构筑码切换）时回退全量请求。旧版 WASM、导出、规划与明细查询继续使用原有计算接口。

启动按以下顺序加载：

1. 取 `/data/manifest.json` 的 version、files、digests，再取快照 manifest。
2. `api/dataPack.ts` 最多同时下载 8 个文件，边取边校验 SHA-256。
   `dataIntegrity.ts` 优先用浏览器原生摘要；旧测量中同包在 WASM 软件哈希约需 180ms。
3. 用 stageDataBytes（文本兼容入口 stageDataFile）暂存到 WASM，随即立即释放 JS 侧全部字节副本。
4. 全部通过后用 initStagedDataVerified 建内存 GameData／BuildData。它只跳过字节再比较，
   schema、清单、路径、摘要格式和文件齐全仍检查，身份由摘要确定。
   无原生摘要或旧清单时改用 initStagedData 在 WASM 中哈希。

`init_staged_data*` 用 `GameData::from_memory_releasing`。
BuildData 解析完仅自身读取的 passive_tree、skill_gems、granted_effects、
granted_effect_levels、granted_effect_stat_sets、jewel_tables 后 release_domain，减少原文与解析结果同时驻留。
键仍保留供身份和枚举；再读已释放文件时 debug panic、release 报错，不能假装缺文件降级。
base_items、mods、stat_descriptions、i18n、overlay 等后续仍读，不能释放。
新增释放项前用 `POBR_DBG_RELEASE_BACKEND=1 mise exec -- cargo test -p pobr-wasm --no-fail-fast`
使宿主测试走相同路径并通过套件。浏览器 WASM 线性内存只增不减，降低峰值有意义。
原生用 GameData::new 读文件，其他内存调用可用 GameData::from_memory。

### 静态缓存与 404

sync-data 为文件生成 `/data/h/<摘要前16位>/<文件>` 副本，副本不列入 files。
`public/_headers` 只对 `/data/h/*` 和带内容哈希的 `/assets/*` 设置
`Cache-Control: public, max-age=31536000, immutable`。
清单与 `/data/<版本>/` 普通路径仍须重新校验。
`_routes.json` 只把 API 发给 Worker，静态头必须放 _headers；该文件按路径匹配，不按查询串。

缺失的长期缓存文件必须返回 404，不能以 200 返回应用外壳再被永久缓存。
Pages 从目录向上寻找最近的 404.html。仓库提供 `public/assets/404.html`，
sync-data 生成 data/h/404.html，分别覆盖这两类路径；平台 404 响应使用 no-store。
**根目录和页面路由目录不能放 404.html**，否则 `/build` 等页面不能回退应用外壳。
规则由 `worker-tests/static-headers.test.mjs` 检查。

计算、市场目录与树使用初始化固定的数据版本；再初始化清翻译和词缀阶级缓存。
非法嵌套存档不覆盖当前内容；启动失败保留原始字节并可下载恢复。
明确指定旧版天赋树的构筑在导入时返回不支持该版本的错误。

### 当前天赋树与热力图

`node_power_json` 显式 nodes 每次最多 16 个，返回单点 delta、distance: 0，不保证合法路线。
省略 nodes 时按邻接搜索，max_depth 默认 5、最多 12。Web 完整变体另算路线／每点收益。
可选 window: {offset, limit} 只算候选段并返回 total；未带 window 时响应保持旧形状，无 total。
候选按节点定义再节点号排序后切片，窗口响应按节点号排序。
Web 每批 64 个，批间让出 Worker，可显示进度／取消；BD 改动中止本轮，已算部分标过期。

只有完整定义和范围珠宝成员关系相同的节点才能共享单点计算。
定义排除 skill、id、坐标、连线，再加入 radius_jewel_membership 的圆内关系；不能只按词条原文共享。
passive_jewel_state 存在 nodes 改写、征服或未解析变换时不共享。
allocation_grants／rings 只改可分配性、不改数值，所以不阻止共享。
node_power_sharing.rs 逐位比较共享 delta 与逐节点请求，并核对通用变体至指标量级 1e-12；
语料抽样为 release ignored 测试。

旧原生 release 样本中，深度 3 约 770–1100 候选、深度 8 约 1900–3100，每次完整重算 4.5–17.8ms。
定义复用后的深度 5 示例为 Stormweaver 35→19s、Blood Mage 10.9→6.2s、Titan 7.8→4.0s，
各带 2–3 颗半径珠宝。这些是特定样本测量，不是所有 BD 的耗时保证。
路线和页面应用限制见[天赋树契约](web-contracts.md#web-passive-tree-editing)。
