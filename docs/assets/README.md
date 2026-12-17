# 文档与 README 图片

本目录集中保存 README 宣传图、线上界面截图与文档配图。

## 宣传图片

| 文件 | 用途 | 尺寸 |
| --- | --- | --- |
| [pobr-preview-en.webp](pobr-preview-en.webp) | 英文 README、可用于仓库社交预览 | 1280 × 640 |
| [pobr-preview-zh-CN.webp](pobr-preview-zh-CN.webp) | 中文 README | 1280 × 640 |
| [pobr-demo-en.gif](pobr-demo-en.gif) | 英文 README 功能演示动画 | 960 × 480 |
| [pobr-demo-zh-CN.gif](pobr-demo-zh-CN.gif) | 中文 README 功能演示动画 | 960 × 480 |

两张横幅使用 [PoBR 的项目图标](../../web/public/favicon.svg)与同一幅[黑金罗盘插画](visual-philosophy.md)。
罗盘底图由图像模型生成，再重新配色并分别排入中英文文案；其中的路线不是实际游戏天赋树。

两张演示动画约 20 秒循环，依次展示导入、换装比较、辅助宝石组合排序和天赋路线。
画面按 Web 深色主题的颜色与排版绘制，界面文字取自 `web/src/locales/`；
构筑码开头取自[公开冰霜新星样本](../../examples/reference-builds/current/builds/pobb-2026-12-16-witch-lich-ice-nova-15ab50775451/code.txt)，
戒指「Plague Knot / 疫源 魔语」取自当前赛季公开样本，戒指词条与宝石名用游戏英文原文和
`locale/1.0.0.4.3-4` 语言包的简体中文；DPS、EHP 等属性数值只作示意，不是实际计算结果。源文件是
[web/scripts/readme-demo/demo.html](../../web/scripts/readme-demo/demo.html)，文案按语言写在 `TEXT` 中。
新增语言时在 `TEXT` 加一组文案，再在 `web/` 下运行（需要 Playwright Chromium、ffmpeg 和网络字体）：

```bash
mise exec -- node scripts/readme-demo/render.mjs en zh-CN
```

README 中的图片链接到在线应用。需要设置 GitHub 社交预览时，在仓库的
**Settings → General → Social preview** 上传英文图片；提交图片文件本身不会修改该设置。

## 界面截图

拍摄日期、应用与数据版本、输入来源和重拍步骤见 [线上界面截图](screenshots.md)。

| 文件 | 页面 |
| --- | --- |
| [equipment.png](equipment.png) | `/items`，装备总览 |
| [support-upgrades.png](support-upgrades.png) | `/skills`，技能与辅助 |
| [passive-tree.png](passive-tree.png) | `/tree`，天赋树 |
| [item-comparison.png](item-comparison.png) | `/trade`，换装比较 |
| [settings-live.png](settings-live.png) | 顶栏显示设置 |
| [equipment-game-live.png](equipment-game-live.png) | `/items`，游戏卡片模式 |
| [calcs-live.png](calcs-live.png) | `/calcs`，游戏卡片模式 |
| [config-live.png](config-live.png) | `/config`，游戏卡片模式 |

## 文档配图

| 文件 | 用途 |
| --- | --- |
| [jewel-ring-v0.0.26.png](jewel-ring-v0.0.26.png) | [珠宝搜索](../jewel-search.md) 配图，界面版本 v0.0.26 |
| [affix-editor-fields.webp](affix-editor-fields.webp)、[affix-editor-source.webp](affix-editor-source.webp) | [Web 契约](../web-contracts.md) 配图，装备词缀编辑器字段模式与原文模式 |
| [ignite-single.png](ignite-single.png)、[ignite-sustained.png](ignite-sustained.png) | [点燃明细对照](../mechanics/snapshots.md)，本地 1.0.0.2.5 数据包，使用合成的 20 级火球示例 |
