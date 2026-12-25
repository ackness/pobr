# PoBR AI Agent 六大实战工作流手册

本手册整理了 6 条最常用、端到端可复现的 `pobr` CLI 实战工作流，适合玩家直接复制执行或作为 AI Agent 的标准 SOP。所有命令均通过 **`pobr` CLI** 完成，无需桌面版 PoB2，也无需任何账号 Cookie。

---

## 工作流 1：一键导入、脱水体检与覆盖率门禁

**目标**：避免被“满球 + 满药 + 临时爆发 Buff + 普通小怪”的虚假面板欺骗，第一时间发现未建模词条和核心短板。

```sh
# 1) 扫描本机桌面版 PoB2 存档（纯离线），或直接导入分享码 / pobb.in / WeGame 链接
pobr build import --list-local
pobr build import share_code.txt -o hero.pobr.json --use --intake

# 2) 运行完整脱水审计（默认元素过溢 +15%、混沌底线 0%）
pobr audit

# 3) 若只需结构化 JSON 且控制上下文体积，用 --fields 投影（自动保留 coverage_gate）
pobr audit --compact --fields character,dewatering,coverage_gate,bottlenecks --max-output-bytes 16000
```

**判读要点**：
- `dewatering.dps_inflation_pct > 25%` 时，优先以 `pinnacle_sustained` 为准，逐项查看 `drivers` 找到虚高来源。
- `coverage_gate.required == true` 时，务必先检查 `core_suspects` 与 `inactive_config_hints`（引擎会直接给出需要开关的原生配置键）。
- 后续若要用 `--apply` 改写磁盘文件，携带 `--ack-coverage-gate <gate_key>` 表示已核对盲区。

---

## 工作流 2：零花钱补洞 + 预算内一口价挑装

**目标**：先通过免费调整（过路属性点、可覆盖符文、极少数天赋点）补齐抗性与属性，再用真引擎去市集筛选高性价比现货。

```sh
# 1) 零花钱补抗/补属性（严禁拉平抗性，各自守住 上限+15%）
pobr solve fix-gaps --overcap 15 --chaos-floor 0 --max-points 3

# 2) 先打一个命名检查点，方便随时回滚
pobr build checkpoint save before_shopping

# 3) 查当前赛季汇率和物价（零 Cookie）
pobr econ rates --league Standard --limit 20

# 4) 搜国际服一口价现货并逐件放进 PoBR 引擎实算提升
pobr trade live-upgrades --slot ring1 --league Standard --max-price 50 --currency exalted --top 5

# 5) 也可以生成离线市集直达链接自己逛（默认 securable 一口价，支持 intl / tw / cn）
pobr trade url --slot ring1 --realm intl --status securable --max-price 50 --currency exalted
```

**收尾验证**：买到候选装备后，粘贴文本到 `ring.txt`，用无痕试穿与假设校验确认：

```sh
pobr verify --equip "Ring 1=@ring.txt" --expect up --metric dps --fail-on-mismatch
pobr what-if --equip "Ring 1=@ring.txt" --apply
# 不满意随时一键撤回
pobr build undo
```

---

## 工作流 3：天赋树剪枝、Steiner 最短路与范围珠宝雷达

**目标**：找出“性价比最低、退掉也不破抗/不破属性/不破精魂”的分支，把省出的点数投向更高收益的大点或范围珠宝孔。

```sh
# 1) 一站式查看：安全剪枝候选 + 近/中/远高收益大点 + 大范围珠宝孔红绿灯
pobr tree plan --metric balanced --points 5 --limit 8

# 2) 细查可退分支（自动标注 [safe] 或 [protected: breaks_fire_res / breaks_attributes / breaks_spirit]）
pobr tree prune --metric balanced --max-cluster 12 --overcap 15

# 3) 同时奔赴多个目标大点时，求最短连通 Steiner 路线
pobr tree steiner --targets 12345,23456,34567

# 4) 扫描全树珠宝孔的大范围大点密度（适配 Controlled Metamorphosis / Against the Darkness）
pobr tree radius-jewels --radius large --stat life --limit 10
```

---

## 工作流 4：技能 1–40 成长、跨表检索、消融与精魂排错

**目标**：在不切游戏、不翻第三方网页的前提下，彻底搞懂机制协同、技能倍率成长和辅助宝石组合。

```sh
# 1) 中英文跨表检索（同步扫天赋、暗金、技能、词缀、符文、催化剂）
pobr lookup mechanism 精魂 --scope all --limit 25

# 2) 查技能 1–40 级精确成长表 + 正反向兼容辅助（查辅助也能反查所有可辅主动技能！）
pobr lookup skill-detail "Ice Shot" --levels 1,10,20,30,40 --supported-by
pobr lookup rank-skills --level 20 --sort multiplier --tag Attack --limit 20

# 3) 实测当前 BD 各项组件（装备/宝石/天赋/配置）移除后的真实损失与两两协同
pobr ablate --kind gem --metric dps --top 10 --pairs 4

# 4) 排查精魂保留溢出、重复光环与 +30 精魂解锁方案
pobr solve spirit --objective balanced --extra-spirit 30

# 5) 排查装备孔符文/魂核/神像（自动拦截 limit=1 冲突与非萨满 Bonded 误算）
pobr solve runes --slot "Weapon 1" --objective dps --limit 15
pobr solve instill --objective balanced --limit 15
```

---

## 工作流 5：做装前缀/后缀精确概率与底材物等甜点

**目标**：在砸高阶/完美崇高石或混沌石之前，先用官方权重表算清真实命中率与防稀释物等甜点。

```sh
# 1) 体检底材/半成品：查开放前后缀、已锁定词缀组、品质与腐化锁
pobr craft inspect item.txt

# 2) 比较普通 / 高阶（Greater）/ 完美（Perfect）通货的真实命中率与期望手数
pobr craft odds --base "Expert Dualstring Bow" --ilvl 82 --want "Physical Damage" --kind prefix --lever normal
pobr craft odds --base "Expert Dualstring Bow" --ilvl 82 --want "Physical Damage" --kind prefix --lever perfect

# 3) 基于现有半成品直接屏蔽已存在词缀家族，算下一手精准概率
pobr craft odds --item item.txt --want "Movement Speed" --kind suffix

# 4) 扫描物等区间，避开高物等稀释词条，找命中率峰值甜点
pobr craft sweetspot --base "Expert Dualstring Bow" --want "Physical Damage" --min-ilvl 50 --max-ilvl 84
```

---

## 工作流 6：专家模式（HC）生存审计、机制校验与换界石正则

**目标**：验证 PoE2 1.0 核心公式无幻觉，守住 Pinnacle 一击线，并自动产出不误杀的 `<=50` 字符防翻车换界石过滤正则。

```sh
# 1) 核验内置 PoE2 1.0 机制卡与已加载官方常数完全一致
pobr ground --verify --strict
pobr ground -q conversion -q armour -q penetration -q ailments

# 2) HC 生存审计（+20% 元素过溢、60% 混沌底线、五维 Max Hit 与护盾穿透预警）
pobr audit --hc --overcap 20 --chaos-floor 60

# 3) 根据当前 BD 的实际防御短板自动编译 <=50 字符换界石正则（! 严格在引号外，零假阴/假阳自检）
pobr regex waystone --from-build --text

# 4) 手动指定避坑词条或查看全部内置危险词条表
pobr regex waystone --list-hazards
pobr regex waystone --avoid ele_pen,minus_max_res,less_recovery,extra_chaos
```
