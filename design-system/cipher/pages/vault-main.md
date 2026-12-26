# 页面规范：保险库主视图（vault-main）

> 覆盖 `MASTER.md` 的部分：本文件优先于 Master。适用组件：`Sidebar.svelte`、`VaultToolbar.svelte`、`EntryCard.svelte`、`EntryDetail.svelte`、`MainView.svelte`、`AmbientLayer.svelte`。

## 布局架构（2026-12-22 实机审计定案，覆盖初稿三栏构图）

- 应用视口为 889×667 CSS px（1200×900 窗口 × 1.35 zoom），初稿的三栏构图在该视口下不可行。实机保持既有信息架构，材质与状态按本文各节对齐：
  - **侧栏 = 桌面常驻窄面板 / 窄屏与移动端抽屉**：桌面（非 `body.mobile`）侧栏常驻 200px；`body.mobile`（窄窗/触控）下 `drawer-toggle` 呼出抽屉、遮罩关闭、Esc 可退。激活态规则见下文「侧栏」节。
  - **详情 = 玻璃弹窗**（detail-modal，六面板配方组成员）；字段行与操作规则见「详情面板」节。
  - **主列表 = 虚拟滚动纵向列表**：flex 纵排 + `--spacing-list-gap` 8px 间隙，非网格——大库量虚拟化约束下的既有决策，保留。
- 初稿的「三栏 / 卡片网格」构图仅在视口 ≥1024 CSS px 时重新评估；当前产品窗口尺寸下不做。

## 侧栏

- 底座 `--surface`；macOS 上优先原生 vibrancy，CSS 玻璃仅兜底（Master §3）。
- 导航项：图标 20px + 文字 `--text-md`，激活态 = `--selection-tint` 底 + `--text` 字色 + 左侧 2px `--accent-text` 指示条（三重编码，color-not-only）。
- 分类计数徽章 `--text-muted`；垃圾箱入口与普通导航**空间隔离**在底部分组（destructive-nav-separation）。
- 拖拽排序有 4px 阈值防误拖（drag-threshold），并提供键盘排序替代。

## 工具栏（VaultToolbar）

- 实心 `--surface`，无玻璃。搜索框为最高优先级控件（search-accessible）：`⌘F` 可达、占位符给语法提示（现有 search-syntax 提示保留）、有最近搜索下拉。
- 「新建条目」是本视图**唯一** primary 绿按钮。
- 视图切换（卡片/列表）用 segmented control，选中态 `--selection-tint`。

## 条目卡片（EntryCard）

- 实心底（`--surface-elevated`，含 `--surface-solid`）、`--radius-md`、`--border`；悬停仅 border+shadow 变化（无位移、无扫光伪元素）；选中态用专用柔和蓝底 token `--selection-bg-soft`（深 `#1E3A5F` / 亮 `#E6EFFA`；勿直接用实体深蓝 `--selection-tint` 以免亮主题深字不可读），不用绿环。
- 入场 stagger 35ms/项、封顶 12 项（`--order` 按 `Math.min(index, 12)` 下发，Master §6）。
- 卡内紧凑层级（左 40px 徽标顶对齐 + 右侧内容）：首行名称（600 字重）与更多按钮（`more` 省略号图标）→ 用户名·网址单行省略 → 合并徽章行 → 密码槽（`--field` 实底）+ 中性 outline「复制密码」（成功短暂绿闪）。图标徽标 = 站点字母简称/首字母（`--selection-tint` 蓝底白字）或类型线性 Icon，禁 emoji。
- 健康标记 = 线性图标 + 语义文案（soft 底）；与重复组合一为可点击的「重复 ×n」（点击高亮同组，不再另放无文案色点）；健康标记最多展示 2 枚 + `+n` 溢出（单击卡片打开详情），分类胶囊用中性 `--surface`/`--text-secondary` 而非绿色，自定义字段收为行尾 `.cf-inline` 小计数。
- TOTP 有才显示紧凑行：mono 验证码（tabular-nums）+ 剩余秒数进度条 + 复制/二维码图标钮。

## 详情面板（EntryDetail，弹窗形态）

- **打开入口**：非多选/非修饰键单击卡片直接打开详情（同步键盘光标 `selectedId`）；Ctrl/⌘ 点击仅多选；方向键移动光标后 `Enter` 打开详情（多选态下普通点击只勾选）。原「菜单 → 详情」入口保留。
- 玻璃弹窗（六面板配方组），`max-height` 用相对 backdrop 的 `%`（禁 `vh`，1.35 zoom 下会溢出窗口）；`.detail-scroll` 独立滚动 + `.detail-foot` 固定底栏（不随内容滚动裁切）。
- 字段行 label（`--text-muted`）+ 值（mono）；时间戳格式 `YYYY-MM-DD HH:mm` 独立 `.detail-dates` 行展示；图标一律 `<Icon>` 不用 emoji；内层字段卡 `--radius-md` 且卡头补齐上圆角。
- 密码默认遮罩，显隐切换带 `aria-label`；面板内主操作（编辑）为 primary 绿并固定于底栏，删除入口远离编辑按钮。

## 搜索与过滤

- 高亮命中词用 `--accent-soft` 底 + `--text` 字色，不用纯色字变化。
- 无结果空状态：「未找到与『xx』匹配的条目」+ 清除筛选按钮（error-recovery / empty-states）。
- 过滤 chips：可移除（× 命中 ≥24px），换行优先于收缩标签。

## 快捷面板（quickpanel）

- ✅ 玻璃白名单（Master §3）；从触发位置 scale+fade 进场，Esc 关闭，焦点困留 trap + 关闭后归还焦点（focus-management）。
