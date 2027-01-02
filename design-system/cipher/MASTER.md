# 密语 · Cipher — 设计系统 Master（Vault Steel 方向）

> **LOGIC:** 构建某个页面时，先查 `design-system/cipher/pages/[page-name].md`。
> 若该文件存在，其规则**覆盖**本 Master 文件；否则严格遵循以下规则。
>
> **状态（2026-12-23）：** 规范已落地并经过第二轮精修（详见 `docs/superpowers/specs/2026-12-22-vault-steel-polish-design.md`）：全局 `button` 复位原生背景修复白底关闭钮/白 `?` 钮；`.check-row` 开关统一 off `--border-strong`；吉祥物层 z-index 40 低于弹窗遮罩；表单/详情弹窗采用独立滚动区 + 静态固定页脚（禁用 `vh` 限高）；亮玻璃 α 0.88 / blur 8px（不透明度约 94%）；标题统一 `--font-ui` 600；卡片紧凑化 + 单击打开详情 + `--selection-tint` 选中柔和蓝底 `--selection-bg-soft`；外观缩略卡与生成器滑杆/重摇落地；品牌字母简称与 `icon-paths.ts` 线性图标替代 emoji 图标位。

---

**Project:** 密语 · Cipher（个人本地密码管理器，全离线，Tauri 2 + Svelte 5）
**Generated:** 2026-12-22（ui-ux-pro-max 设计系统 + 人工适配 cipher 代码库）
**Design Dials:** Variance 3/10（居中/极简）| Motion 4/10（标准）| Density 7/10（偏密）

---

## 0. 方向宣言：Vault Steel

信任感来自**秩序与克制**，不来自装饰。密码库是一座钢制保险库：深蓝灰底座、实心面板、精确的绿色确认信号。

| 维度 | 旧（紫罗兰液态玻璃） | 新（Vault Steel） |
|------|---------------------|-------------------|
| 底色 | 近黑紫 `#0d0e15` | 午夜蓝 `#0B1120` |
| 强调色 | 紫罗兰 `#8577f0` | 安全绿 `#047857`（填充）/ `#10B981`（文本/图标） |
| 面板 | 玻璃 everywhere（blur 20px） | 实心为主；玻璃仅限浮层（见 §3） |
| 气质 | 氛围感、氛围光、光晕 | Swiss 网格、留白、信息密度 |
| 主题体系 | 6 主题（dark/dark-green/dark-amber/light/warm/gray）× 10 皮肤包 | **仅深色/亮色/跟随系统**，变体与皮肤包整体移除（§11） |
| 字体 | PingFang SC + mono | 不变（离线约束，见 §4） |

**保持不变**：语义 token 架构、健康语义色板（§8）、AmbientLayer 氛围层（改由基座 token 驱动）、吉祥物（固定单一形象，§11）、motion token 三档、mono 展示密码。

脚本输出的 "Trust & Authority + Conversion" 落地页 Pattern（Hero/Proof/Solution/CTA）**不适用于桌面工具**，其精神转译为 §9 的信任感原则。

---

## 1. 语义色板（含对比度验证）

### 1.1 深色主题（默认）

| Token（沿用现有变量名） | 旧值 | 新值 | 用途 | 对比度 |
|------|------|------|------|------|
| `--bg` | `#0d0e15` | `#0B1120` | 窗口底 | — |
| `--surface` | `#151620` | `#131C30` | 侧栏/工具栏底座 | — |
| `--surface-hover` | `#1b1d29` | `#1B2540` | 悬停态 | — |
| `--surface-solid` | `#1c1e29` | `#192134` | 卡片/实心面板 | — |
| `--field` | `#13141d` | `#101828` | 输入框底 | — |
| `--border` | `#262834` | `rgba(148,163,184,0.16)` | 常规描边 | — |
| `--border-hover` | `#34374a` | `rgba(148,163,184,0.30)` | 悬停描边 | — |
| `--border-strong` | （新增） | `#2A3852` | 输入框/可交互控件描边（非文本 3:1 要求） | — |
| `--text` | `#e7e8f1` | `#F1F5F9` | 正文 | 16.3 on bg / 14.7 on card ✓ |
| `--text-secondary` | `#9ca0b4` | `#94A3B8` | 次级文本 | 6.3 on card ✓ |
| `--text-muted` | `#6b6f85` | `#7B8CA6` | 弱化文本（时间戳/计数） | 4.7 on card ✓ |
| `--text-disabled` | （新增） | `#64748B` | 禁用/占位（仅此用途） | 3.4，禁用态豁免 |
| `--accent`（填充） | `#8577f0` | `#047857` | 主按钮填充、选中底 | 白字 5.5 ✓ |
| `--accent-hover` | `#9a8ff5` | `#065F46` | 主按钮悬停 | 白字 7.7 ✓ |
| `--accent-text`（新增） | — | `#10B981` | 强调文本/图标/焦点环/开关 on 态 | 6.3 on card / 7.0 on bg ✓ |
| `--accent-soft` | `rgba(133,119,240,.14)` | `rgba(16,185,129,0.13)` | 强调底光 | — |
| `--danger` | `#f87171` | `#F87171` 不变 | 危险 | 5.8 on card ✓ |
| `--success` | `#4ade80` | `#4ade80` 不变 | 成功 | ✓ |
| `--info` | `#60a5fa` | `#60a5fa` 不变 | 信息 | 6.3 on card ✓ |
| `--warn` | `#fbbf24` | `#fbbf24` 不变 | 警告 | ✓ |
| `--overlay-scrim` | `rgba(5,6,12,0.68)` | `rgba(2,6,18,0.70)` | 弹层遮罩 | — |
| `--selection-tint`（新增） | — | `#1E3A5F` | 列表选中/信息区结构蓝 | 白字 11.5 ✓ |

**规则：**
- `#059669`（emerald-600）白字对比 3.8 ✗ —— **禁止**作正文底色；仅限 ≥18px 粗体或非文本图形（进度条、图标底）。
- 一个强调色原则：绿色是唯一「行动/确认」信号；结构蓝 `#1E3A5F` 只用于**选中/信息**，永不用于按钮。

### 1.2 亮色主题（与深色同时设计，dark-mode-pairing）

| Token | 值 | 对比度 |
|------|-----|------|
| `--bg` | `#F5F7FA` | — |
| `--surface` / `--surface-solid` | `#FFFFFF` | — |
| `--field` | `#FFFFFF` | — |
| `--border` | `#E2E8F0` | — |
| `--border-strong` | `#CBD5E1` | — |
| `--text` | `#0F172A` | 17.9 ✓ |
| `--text-secondary` | `#475569` | 7.6 ✓ |
| `--text-muted` | `#64748B` | 4.8 ✓ |
| `--accent`（填充） | `#047857` | 白字 5.5 ✓ |
| `--accent-text` | `#047857` | 5.5 on 白 ✓ |
| `--selection-tint` | `#1E3A5F` | 白字 11.5 ✓ |

亮色主题的玻璃层降级为**白色 85% + 阴影**（无 blur 或 blur ≤8px），避免灰蒙蒙。

### 1.3 主题收敛：旧变体整体移除

`dark-green`（赛博绿）/ `dark-amber`（暖橙）/ `warm`（暖棕）/ `gray`（灰白）四个变体**移除，不重校**（用户决策 2026-12-22）。`theme.ts` 的 `THEMES` 收敛为 `system | light | dark`，`ResolvedTheme` / `THEME_LABELS` 同步收缩，标签去掉「紫罗兰」命名（深色即 `深色`）。唯一主题 = Vault Steel 深 + 亮两套；「跟随系统」解析为这两套之一。皮肤包随主题一并移除，清单见 §11。

---

## 2. 字体系统（离线约束）

- **禁止 Google Fonts CDN `@import`**（本应用全离线，脚本的 Inter CDN 方案作废）。
- 字体栈不变：`--font-ui`（PingFang SC → 系统栈）、`--font-mono`（Cascadia/JetBrains/SF Mono）。
- **可选增强**：如需 Inter 的数字气质，将 Inter woff2（OFL 许可）打包进 `static/fonts/` 本地加载，仅用于拉丁与数字；CJK 永远走系统栈。优先级低。
- 密码/TOTP/验证码一律 `--font-mono` + `font-variant-numeric: tabular-nums`，防止跳动。
- 字号阶梯沿用现有 `--text-xs`~`--text-3xl`（11–20px ×1.35 zoom）；**11px 仅用于徽章/角标**，正文最低 `--text-md`（13px）。层级靠字重（600 标题 / 400 正文 / 500 标签），不靠颜色深浅硬拉。

---

## 3. 玻璃降级规则（blur-purpose）

玻璃 = 「这层浮在内容之上」的信号，不是装饰。blur 保留 20px / saturate 160% 参数，但**使用范围收窄**：

| 位置 | 处理 |
|------|------|
| 弹层（ConfirmModal / ImportPreviewModal / quickpanel） | ✅ 玻璃 + `--overlay-scrim` |
| 右键菜单 / 下拉 | ✅ 玻璃（薄，blur 16px） |
| 侧栏 | ✅ 可选玻璃——macOS 优先用原生 vibrancy（`vibrancy.ts`），CSS 玻璃只在 vibrancy 不可用时兜底 |
| QR 传输浮层 / 时间机器 | ✅ 玻璃 |
| **条目卡片 / 工具栏 / 按钮 / 输入框 / 设置面板 / 健康徽章** | ❌ 一律实心（`--surface-solid` / `--field`） |

EntryCard 上的玻璃被移除后，其与背景的分离由「border + shadow-sm」承担，不再依赖透底色。

---

## 4. 密度与间距（Density 7）

现有三档保留并补全（4/8 网格）：

| Token | 值 | 用途 |
|-------|-----|------|
| `--spacing-list-gap` | `8px` 不变 | 卡片网格纵向间隙 |
| `--spacing-card-padding` | `14px` → `16px` | 卡片内边距 |
| `--spacing-section-gap` | `24px` 不变 | 区块间距 |
| （新增）`--space-xs/sm/md/lg` | `4/8/16/24px` | 组件内部细粒度 |

圆角：`--radius-lg 16px`（弹层） / `--radius-md 10px`（卡片、输入）不变；按钮取 `--radius-md`。**禁止**同一层级混用多种圆角。

---

## 5. 阴影 / Elevation

实心面板体系下阴影更轻（Swiss 克制）：

| Token | 深色值 | 用途 |
|-------|--------|------|
| `--shadow-sm` | `0 1px 2px rgba(0,0,0,0.4)` | 卡片静置 |
| `--shadow-md` | `0 8px 24px rgba(0,0,0,0.4)` | 悬停卡片、下拉 |
| `--shadow-lg` | `0 16px 48px rgba(0,0,0,0.5)` | 弹层 |
| `--shadow-xl`（新增） | `0 24px 64px rgba(0,0,0,0.55)` | QR 全屏浮层 |

悬停反馈用 `border-hover + shadow-sm→md`，**禁止 translateY 位移**（布局抖动反模式）。

---

## 6. 动效（Motion 4 — 标准，沿用现有 token）

现有 `--motion-fast 140ms / --motion-normal 220ms / --motion-slow 320ms` 与 `--ease-standard / --ease-emphasized` 达标，**全部保留**。cipher 不用 GSAP，脚本推荐的标准档 stagger 转译为 Svelte：

```svelte
<!-- 条目卡片入场：每项 35ms 递进，单向 stagger；reduced-motion 时直接渲染终态 -->
{#each entries as entry, i (entry.id)}
  <div in:fly={{ y: 12, duration: 350, delay: prefersReducedMotion ? 0 : Math.min(i, 12) * 35,
                  easing: cubicOut }}>
    <EntryCard {entry} />
  </div>
{/each}
```

- stagger 每项 **30–40ms**，封顶 12 项后同时入场（长列表不做全量 stagger）。
- 退出动画时长 = 入场的 60–70%（`--anim-entry-duration 0.35s` 的退出取 0.22s）。
- 动画一律 transform/opacity；可中断；`prefers-reduced-motion` 全局短路（现有机制保留）。
- 弹层从触发源方向进场（scale+fade），关闭方向相反。

---

## 7. 组件规范

### 按钮

```css
.btn-primary {
  background: var(--accent);            /* #047857 */
  color: #fff;
  font-weight: 600;
  border-radius: var(--radius-md);
  min-height: 44px;                     /* 触控/键盘目标 */
  transition: background var(--motion-fast) var(--ease-standard),
              box-shadow var(--motion-fast) var(--ease-standard);
}
.btn-primary:hover  { background: var(--accent-hover); }
.btn-primary:active { transform: scale(0.98); }   /* 仅 transform，无布局位移 */
.btn-primary:focus-visible {
  outline: none;
  box-shadow: 0 0 0 3px var(--accent-soft), 0 0 0 1.5px var(--accent-text);
}
```

- 每屏只有一个 primary（绿）；其余动作 ghost/outline（`--border-strong` 描边 + `--text`）。
- 危险动作红系、与主按钮**空间隔离**（destructive-emphasis）。
- 异步提交时禁用 + 内联 spinner（loading-buttons）。

### 输入框

```css
.input {
  background: var(--field);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-md);
  font-size: var(--text-md);
  min-height: 44px;
}
.input:focus {
  border-color: var(--accent-text);
  box-shadow: 0 0 0 3px var(--accent-soft);
  outline: none;
}
```

- 可见 label（禁 placeholder-only）、复杂字段带持久 helper text、错误就近显示 + `aria-describedby`。
- 密码字段保留显隐切换与粘贴支持（accessible-authentication）。

### 条目卡片（EntryCard）

- 实心 `--surface-solid` + `--border`；悬停 `--border-hover + --shadow-md`，无位移。
- 图标区：站点 favicon 或首字母块；首字母块底色取 `--selection-tint` 系（蓝）而非彩虹随机色。
- 健康标记 = 语义色点 + 图标 + 文本（color-not-only），见 §8。
- 星标/复制按钮命中区 ≥44px，`cursor: pointer`。

### 健康徽章

沿用现有 6 色板（weak/reused/similar/expired/stale/pwned），on card 对比度全部 5.8–10.9 ✓。徽章必须「色点 + SVG 图标 + 文案」三件套；新主题只需换 soft 底色透明度基值。

### TOTP / 密码展示

- `--font-mono` + `tabular-nums`；剩余秒数环形进度用 `--accent-text`，≤5s 转 `--warn`。
- 复制反馈：图标短暂切换为对勾 + 1 次 `--success` 闪烁（success-feedback）。

---

## 8. 健康语义色板（保持不变，已验证）

```
--health-weak     #F87171   5.8 ✓     --health-reused  #FBBF24   9.6 ✓
--health-similar  #E879F9   6.5 ✓     --health-expired #60A5FA   6.3 ✓
--health-stale    #5EEAD4  10.9 ✓     --health-pwned   #EF4444   5.9 ✓
```

（对 `--surface-solid #192134`，深色主题。亮色主题沿用现有加深规则。）

---

## 9. 信任感原则（落地页 Pattern 的桌面转译）

1. **状态可见即信任**：锁定态、自动锁倒计时、剪贴板清除倒计时、备份状态全部显性化，不用含糊的小图标。
2. **危险操作有摩擦**：删除/导出/改主密码走 SensitiveActionConfirm，红色 + 输入确认，绿色永不出现。
3. **空状态有出路**：空保险库/无搜索结果给出「下一步动作」按钮，不放插画自嗨。
4. **一次一个强调**：任何视图里绿色只指向当前最重要的行动。

---

## 10. 图标

- 沿用 `Icon.svelte` 自有 SVG 体系；同层一致 stroke（1.5px）、同层一种风格（线性为主）。
- 新增图标优先 Phosphor（线性），备选 Heroicons，保持 stroke/圆角一致。
- **禁止** emoji 当图标、位图图标、混用填充/线性于同层级。
- 图标尺寸 token 化：16 / 20 / 24 三档，语义图标对相邻色 ≥3:1。

---

## 11. 主题体系收敛：移除清单

用户决策（2026-12-22）：移除旧主题体系，Vault Steel 为唯一视觉体系。**保留**「深色 / 亮色 / 跟随系统」模式切换与 macOS 窗口玻璃（vibrancy）开关——后者是窗口属性，不属于主题。

| 移除对象 | 位置 | 说明 |
|----------|------|------|
| 4 主题变体块 | `app.css` `[data-theme="dark-green" / "dark-amber" / "warm" / "gray"]` 及其衍生规则 | 含重复密码组徽章等变体覆盖 |
| 皮肤系统 | `src/lib/skins.ts`（删文件）、`data-skin` 属性应用链、`app.css` 全部 `[data-skin=…]` 块（含 `.particle` 粒子样式） | 10 皮肤一并移除 |
| 外观预设包 | `appearance.ts`：`APPEARANCE_PRESETS`（10 项）、`resolveAppearance` 预设分支、`selectAppearancePreset`；组件 `AppearancePresetCard.svelte` | 预设 = 皮肤 + 主题配方，随皮肤一起走 |
| 皮肤/强调色设置项 | `settings.skin`、`settings.accent`、`settings.appearance_preset` 字段；AppearancePanel「皮肤」「强调色」两行 | 自定义强调色与「一个强调色原则」（§1.1）冲突，一并移除 |
| 分皮肤吉祥物 | `pet/mascot-assets.ts` 分皮肤素材表（`MASCOT_ASSETS: Record<Skin, …>`） | 吉祥物功能保留：固定单一形象（沿用现默认素材），`pet-store` / `mascot-mood` 逻辑不动 |

**设置迁移**（实施时）：读到旧字段 → 清空并回落 Vault Steel 默认，用户原有的 light/dark/system 模式选择保留；`Settings` 类型删三字段，持久化层做一次幂等清理。

**连带更新**：`+page.svelte` 删除 `applySkin` / `applyAccent` 调用；`AmbientLayer.svelte` 删皮肤分支，氛围光改为基座 token 驱动的单一 Vault Steel 层（深/亮各一份参数）；`theme-invariant` / `skins` / `appearance` 相关测试重写为两主题断言。

**吉祥物一致性**：Fluent Emoji 素材 MIT 许可保留（`static/mascots/LICENSE.txt` 不动）；固定形象须同时过深/亮两主题观感检查。

---

## 12. 反模式（本项目特定）

- ❌ Google Fonts CDN / 任何运行时网络请求（离线产品）
- ❌ 玻璃用于卡片/工具栏/按钮（§3 白名单外）
- ❌ `#059669` 作正文底色（白字 3.8 ✗）
- ❌ `#64748B` 作常规弱化文本（3.4 ✗，仅限禁用态）
- ❌ 仅靠颜色表达健康状态/选中态
- ❌ hover 用 translateY / 布局属性动画
- ❌ 紫罗兰残留：`#8577f0` 系逐出全部交互态与氛围层
- ❌ 皮肤/外观预设/自定义强调色入口残留（设置面板死链接、设置字段僵尸值）
- ❌ 弹层白底出现在深色主题（脚本通用模板的 bug，勿抄）
- ❌ 图标混风格 / emoji 图标

---

## 13. Pre-Delivery Checklist

- [ ] 深色 & 亮色分别实测对比度（勿用单主题推断）
- [ ] 键盘导航：Tab 序 = 视觉序，焦点环可见且不被浮层遮挡
- [ ] `prefers-reduced-motion` 下无入场动画、无光晕呼吸
- [ ] 交互目标 ≥44px、间距 ≥8px
- [ ] 弹层有 Esc/关闭钮；危险操作有确认
- [ ] 表单：可见 label、blur 校验、错误就近 + `aria-live`
- [ ] 图标统一体系；无 emoji 图标
- [ ] 窄窗（<768px，zoom=1 档）不横向滚动、抽屉布局正常
- [ ] Svelte 动态内容 `aria-live="polite"`；transition 用 `|local` 防祖先误触发

---

## 14. 实施路线图（批准后执行，本档不实施）

1. **令牌层**（1 个 PR）：`app.css` `:root` 按 §1/§4/§5 换值，主题块收敛为 dark/light 两块（§1.3），零组件改动，theme-invariant 测试护航。
2. **玻璃收窄**（1 个 PR）：EntryCard/Toolbar/面板去玻璃，弹层白名单保留玻璃；macOS vibrancy 兜底逻辑核对。
3. **组件刷新**（按组件拆 PR）：按钮/输入 → EntryCard → 设置面板 → 空状态/反馈动效。
4. **移除与迁移**（1 个 PR）：按 §11 清单删除皮肤系统、外观预设包、分皮肤吉祥物素材，settings 旧字段迁移，相关测试重写为两主题断言。
