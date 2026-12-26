# 页面规范：设置（settings）

> 覆盖 `MASTER.md` 的部分：本文件优先于 Master。适用组件：`Settings.svelte`、`AppearancePanel.svelte`、`GeneralPanel.svelte`、`SecurityPanel.svelte`、`DataPanel.svelte`、`SyncPanel.svelte`、`SystemPanel.svelte`、`PasswordGenerator.svelte`、`OffsitePanel.svelte`、`AuditTimelinePanel.svelte`、`ChangePasswordAssistant.svelte`。（`AppearancePresetCard.svelte` 随外观预设包移除，Master §11。）

## 信息架构

- 左侧设置导航（二级导航，Drawer 用法）：图标 + 文字，激活态同主侧栏规则（`--selection-tint` + 指示条）。
- 导航分组顺序固定，跨版本不重排（consistent-help / navigation-consistency）；危险区（数据、系统）与常规区分组并用间距隔离。
- 面板切换用 crossfade（0.18s）而非滑动——设置是同层级内容替换，不是导航深入（fade-crossfeed / hierarchy-motion 辨析）。

## 表单规则（本页最高频错误来源）

- 每个 input 可见 label（`<label for>` 精确关联，不使用包含 helper 的全段文字作 label）；分组用 fieldset 语义或 16px 组间距 + 小节标题（`.set-title`：`--font-ui`、`--text-md`、600 字重、`--text` 字色，下细边框，无渐变装饰线与印章字距；行为等纯文字小节不加 `✓` 图标）。
- 复杂设置带持久 helper text（`--text-muted`，`--text-sm`）；helper 说明「改了会影响什么」。
- 校验 on blur，错误就近 + `aria-describedby` + `aria-live`；提交失败后焦点移到首个错误字段（focus-management）。
- 开关（toggle）：统一 `.check-row` 内原生 checkbox 伪装滑块——轨道 40×22px、on 态 `--accent` 绿 + 白点（18px 行程）、off 态实底 `--border-strong`；`.check-row` flex 行布局 `min-height: 52px`、label 整行可点。
- 数字输入（自动锁分钟数等）用 `inputmode="numeric"` + tabular-nums。
- 只读态与禁用态视觉分离：只读 = 正常字色 + 无边框；禁用 = 0.45 透明度 + `--text-disabled`（read-only-distinction）。

## 外观面板（AppearancePanel）特别规则

- 收敛后的面板仅含：主题（跟随系统/深色/亮色）与窗口玻璃（macOS vibrancy 开关）。皮肤、外观预设、自定义强调色已随旧主题体系移除（Master §11），面板不得残留入口或僵尸字段。
- 主题选择器：三选项以**真实缩略卡**呈现（Vault Steel 深/亮实心色样 + 系统项双色拼接），不用纯文字单选；当前项打勾图标 + 文字，不只描边。
- 窗口玻璃开关：仅 macOS 可用时显示，其余平台隐藏而非禁用（empty-nav-state）；切换失败回滚为不透明并提示（对应现有 `window_vibrancy` 持久化失败即恢复的逻辑）。
- 主题切换沿用 0.4s 过渡窗口机制（`theme.ts` 过渡思路泛化），避免引用 `--accent`/`--bg` 的元素跳变。

## 安全面板 / 数据面板

- 危险操作（清空垃圾箱、删除备份、导出明文）一律红色描边按钮 + 独立分组 + SensitiveActionConfirm 二次确认（destructive-emphasis）。
- 导出完成给 toast（3–5s 自动消失，`aria-live="polite"`，不抢焦点）+ 「打开位置」按钮。
- 备份轮转状态用时间线列表（AuditTimelinePanel），时间戳 tabular-nums。

## 密码生成器（PasswordGenerator）

- 长度/词数 `type="range"` 滑杆与 `inputmode="numeric"` 数字框双向同步；字符集为两列 checkbox 组（label 整行可点）。
- 生成结果区：mono 大字号展示（20px / 600 / tabular-nums，`aria-live="polite"`）+ 强度条（StrengthMeter：红→黄→绿连续色阶 + 文字标签「弱/中/强」，色与文字双重编码）。
- 「重新生成」与「复制」并列，复制后 1s 对勾反馈；排除字符输入错误就近提示。

## 通用

- 面板内滚动不嵌套主滚动（scroll-behavior）；长面板有吸顶小节锚点（>3 屏时）。
- 所有修改即时生效型设置给 1 次 `--success` 闪烁；需保存型设置吸底操作条（主按钮绿、取消 ghost），离开未保存需确认（sheet-dismiss-confirm）。
