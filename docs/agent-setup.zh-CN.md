# AI Agent 一键接入指南（`pobr` CLI）

[English](agent-setup.md) | **简体中文**

PoBR 的全部 AI Agent 能力均通过独立的 **`pobr` 命令行工具** 以及内置技能手册（`pobr --skill` / `pobr setup`）交付。

> **永久架构原则——严格仅提供 CLI，永不提供 MCP 服务：**
> PoBR 永远不会内置或维护 MCP Server。任何 AI 编程助手（Claude Code、Codex、Cursor、Antigravity、OpenCode、DSH 等）都直接执行 `pobr` 命令，天然享有精简 CSV 输出、`--fields` 字段投影、`--max-output-bytes` 输出上限、结构化退出码以及零 Cookie 网络安全边界。

## 1. 安装 `pobr` 与官方校验游戏数据

```sh
curl -fsSL https://pobr.win/install.sh | sh
pobr doctor
```

## 2. 一键为 AI 客户端部署技能包（`pobr setup`）

`pobr setup` 会将 `SKILL.md`、各主题 `references/*.md`、`references/poe2-build-logic.md` 与清单 `.pobr-skill-manifest.json` 写入目标目录；若检测到你手动修改过旧文件，会自动备份到缓存目录后再更新，绝不静默覆盖。

支持的客户端（`--client`）：`claude`、`codex`、`agents`、`cursor`、`antigravity`、`opencode`、`dsh`、`all`。

```sh
# 预览将要部署的路径（不写盘）
pobr setup --workspace . --dry-run

# 部署到当前工作区（.claude/skills、.agents/skills、.cursor/skills 等）
pobr setup --workspace .

# 部署到全局用户目录（~/.claude、~/.agents、~/.codex、~/.cursor 等）
pobr setup --global --client claude,codex,cursor

# 仅刷新已安装过 pobr 技能的目录
pobr setup --refresh-existing
```

随时运行健康检查，确认二进制版本、官方数据快照、默认绑定 BD、技能同步状态与零 Cookie 策略：

```sh
pobr doctor
```

## 3. 纯离线核心与零 Cookie 公开联网边界

- **100% 纯离线核心**：`audit`、`what-if`、`verify`、`ablate`、`solve`、`tree`、`lookup`、`ground`、`craft`、`regex`、`optimize`、`calc`、`build`、`item`、`skill`、`config`、`catalog` 与 `trade weights|score|url`。
- **零 Cookie 公开实时查询**：`econ`（`poe2scout` 汇率和物价）、`trade live-search|live-upgrades|price-check`（国际服 `securable` 一口价直购检索，并在 PoBR 引擎内逐件实算真收益）、`ninja`（`poe.ninja` 天梯快照）、`debug wegame`（严格脱敏）以及公开构筑链接导入（`pobb.in`、`pastebin.com`、`poe2db.tw`、`wegame.com.cn`）。
- **零 Cookie 红线**：`pobr` 拒绝任何 `--cookie` / `--poesessid` 等账号凭证参数，遇 HTTP 403/429 立即中止不重试；传入全局 `--offline` 时硬拦截所有网络请求（退出码 `5`）。

## 4. 12 套开箱即用的中文提示词

直接复制以下任一句发给你的 AI Agent 即可：

1. **一键导入 + 脱水体检 + 盲区排查**
   > 请用 `pobr build import <粘贴 PoB2 分享码 / pobb.in / WeGame 链接> -o hero.pobr.json --use --intake` 导入我的流放之路 2 BD，并运行 `pobr audit`。告诉我裸面板与 Pinnacle 持续实战 DPS 的虚高水分来源、`coverage_gate` 里有哪些未建模词条，以及最致命的前 3 个瓶颈。
2. **零花钱修补抗性过溢与属性缺口**
   > 对当前 BD 运行 `pobr solve fix-gaps --overcap 15 --chaos-floor 0 --max-points 3`（严禁拉平抗性，三元素必须各自达到上限+15%过溢）。先预览每一步的 DPS/EHP 变化，经我确认后再 `--apply`。
3. **50 崇高预算内一口价挑装（真引擎实算）**
   > 运行 `pobr trade live-upgrades --slot ring1 --league Standard --max-price 50 --currency exalted --top 5`，只搜国际服 `securable` 一口价现货，全部放进 PoBR 引擎实算穿戴前后的真实 DPS、EHP 和抗性变化，按每 1% 提升花费排序。
4. **买前无痕试穿（零残留 CoW）**
   > 先 `pobr build checkpoint save pre_buy`，再用 `pobr what-if --equip "Weapon 1=@item.txt"` 无痕试穿这件装备，不要改盘，直接告诉我真实 DPS、EHP、最大生命、精魂和四抗变化。
5. **照抄大佬 BD 时拆解哪件装备差距最大**
   > 用 `pobr what-if --borrow-from ladder.pobr.json` 逐槽借穿参考 BD 的装备，列出哪一件装备带来的 DPS 和生存差距最大，帮我排定换装优先级。
6. **天赋剪枝 + 下一档加点 + 范围珠宝雷达**
   > 运行 `pobr tree plan --metric balanced --points 5`、`pobr tree prune --metric balanced` 和 `pobr tree radius-jewels --radius large`，找出能安全退还的低效分支、未来 5 点最高收益大点，以及最适合插大范围珠宝的孔位。
7. **合法符文 / 魂核 / 神像排序**
   > 运行 `pobr solve runes --slot "Body Armour" --objective balanced`，严格遵守全身 `limit=1` / `AncientAugment` 上限，并核实我是否是萨满（非萨满严禁把 `Bonded:` 词条算作生效）。
8. **项链涂油（Instill）真引擎实算排行**
   > 运行 `pobr solve instill --objective balanced --limit 10`，用引擎实算所有未点主天赋大点替换当前项链涂油后的净 DPS/EHP 收益排行。
9. **精魂预算审计与光环组合寻优**
   > 运行 `pobr solve spirit --objective balanced --extra-spirit 30`，检查我的武器组精魂保留是否溢出或重复，并看看多出 30 精魂后能开启哪套最强常驻组合。
10. **伤害归因与辅助宝石协同消融**
    > 运行 `pobr ablate --kind gem --metric dps --pairs 4` 和 `pobr optimize supports --objective dps`，拆解每个辅助宝石的真实边际贡献和两两协同倍率。
11. **做装精确概率与底材物等甜点**
    > 运行 `pobr craft odds --base "Expert Dualstring Bow" --ilvl 82 --want "Physical Damage" --kind prefix --lever perfect` 和 `pobr craft sweetspot`，算出普通/高阶/完美崇高石的命中率、期望手数和最佳底材物等。
12. **专家模式（HC）一击线体检 + 专属换界石正则**
    > 运行 `pobr audit --hc --overcap 20 --chaos-floor 60` 和 `pobr regex waystone --from-build`，检查物理/元素/混沌一击线与护盾穿透风险，并生成一条严格 <=50 字符、`!` 在引号外的防翻车换界石过滤正则。

延伸阅读：[CLI 完整参考](cli.md) · [6 大实战工作流手册](agent-playbooks.zh-CN.md) · [PoE2 1.0 构筑逻辑参考](poe2-build-logic.zh-CN.md)。
