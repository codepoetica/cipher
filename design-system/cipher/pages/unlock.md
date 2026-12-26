# 页面规范：解锁屏（unlock）

> 覆盖 `MASTER.md` 的部分：本文件优先于 Master。适用组件：`Unlock.svelte`、`Logo.svelte`、`AmbientLayer.svelte`。这是应用第一屏——Vault Steel 的第一印象在此。

## 氛围

- 深蓝黑 `--bg` 全屏，允许比主视图**更多**的氛围表达（AmbientLayer 基座氛围光在解锁态提档）——保险库大门在内侧越朴素，在门外越有仪式感。
- 中央玻璃面板是**允许玻璃的核心场景**（Master §3 白名单）：blur 20px、`--glass-edge-hi` 高光边、`--shadow-lg`。
- Logo 下方一句字距 `0.15em` 的小字（`--text-muted`）：如「本地加密 · 全程离线」——信任声明前置（Trust & Authority 转译）。

## 表单

- 主密码输入框：宽 320–360px、min-height 44px、`--font-mono` 展示遮罩点；显隐切换按钮内嵌右侧。
- 错误反馈：`--danger` 文案在输入框正下方 + `aria-live="assertive"`，输入框描边转红 3:1；**连错不抖动**（禁 shake 惩罚动画），错误文案给出具体出路（error-clarity）。
- 生物解锁按钮与主密码输入**并列为等效路径**（accessible-authentication 非认知路径）：Touch ID 图标按钮 44px，悬停文案说明当前指纹名。
- 紧急恢复码入口弱化但可达（`--text-muted` 链接），不与生物解锁竞争注意力。

## 状态机

- 校验中：按钮 spinner + 输入框禁用，不阻塞 Esc 取消（no-blocking-animation）。
- 解锁成功：面板 scale-out（0.22s，入场时长的 ~65%）+ 内容 crossfade 进主视图（fade-crossfade），保持空间连续。
- 锁定倒计时（错太多次）：以完整句子播报剩余时间，不只显示图标（contextual-live-badge-updates）。

## 亮色主题

- 面板玻璃降级为白色 85% + `--shadow-lg`（Master §1.2）；氛围光减淡 40%。
- 对比度按亮色 token 表，勿复用深色值（dark-mode-pairing）。
