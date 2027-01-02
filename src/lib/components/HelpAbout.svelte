<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import { getVersion } from "@tauri-apps/api/app";
  import { api } from "$lib/api";
  import Icon from "$lib/components/common/Icon.svelte";
  import Logo from "$lib/components/common/Logo.svelte";
  import GlyphField from "$lib/components/common/GlyphField.svelte";

  let { onclose, initialTab = "help" }: { onclose: () => void; initialTab?: "help" | "about" } =
    $props();

  let tab: "help" | "about" = $state(untrack(() => initialTab));
  let version = $state("");
  let vaultPath = $state("");

  onMount(() => {
    void getVersion()
      .then((v) => (version = v))
      .catch(() => (version = "0.1.0"));
    void api
      .getVaultPath()
      .then((p) => (vaultPath = p))
      .catch(() => {});
  });

  const shortcuts: { keys: string; desc: string }[] = [
    { keys: "Ctrl + Shift + Space", desc: "全局速查面板：任意界面唤起，输入即搜" },
    { keys: "Ctrl + F", desc: "聚焦搜索框，快速搜索条目" },
    { keys: "Ctrl + N", desc: "新增密码条目" },
    { keys: "Ctrl + L", desc: "锁定保险库" },
    { keys: "Ctrl + Shift + F", desc: "切换仅星标筛选" },
    { keys: "Ctrl + D", desc: "复制选中条目为新条目" },
    { keys: "↑ / ↓", desc: "条目列表移动选中" },
    { keys: "Enter", desc: "打开当前选中条目详情" },
    { keys: "Delete", desc: "选中条目移入垃圾箱" },
    { keys: "Esc", desc: "关闭弹窗 / 退出多选 / 速查面板" },
    { keys: "?", desc: "显示快捷键帮助" },
  ];

  const faqs: { q: string; a: string }[] = [
    {
      q: "主密码忘记了怎么办？",
      a: "主密码不可找回（这是设计保证：密码数据只由主密码加密）。若已生成恢复码，可用「恢复码重置主密码」重新获得访问权；没有恢复码则数据无法解密。",
    },
    {
      q: "数据存在哪里？",
      a: "所有数据加密后仅保存在本机（保险库文件 + 加密备份）。不上传任何服务器，完全离线可用。",
    },
    {
      q: "如何防止数据丢失？",
      a: "建议在「设置 → 加密备份」导出备份文件并妥善保管（可放入网盘或移动硬盘）。备份与保险库相互独立，密码丢失时可用备份恢复。",
    },
    {
      q: "生物识别解锁是什么？",
      a: "解锁后可用人脸 / 指纹 / PIN 代替主密码快速解锁，提升日常使用便利性。首次使用需在主密码解锁状态下开启。",
    },
    {
      q: "密码多久未变更会提醒？",
      a: "按「久未变更提醒天数」设置，密码超过该天数未变更会列在健康报告的「久未变更」分类中，并给出更换建议。",
    },
  ];

  const guides: { title: string; icon: string; steps: string[] }[] = [
    {
      title: "快速入门",
      icon: "check-circle",
      steps: [
        "首次启动：设置主密码（≥8 位，建议 12 位以上并含大小写字母和数字）",
        "点击「新增」创建第一条密码条目，填写标题、用户名、密码、网址等信息",
        "使用搜索框或快捷键 Ctrl+F 快速查找条目",
        "单击卡片打开详情查看完整字段；也可直接点卡片上的「复制密码」（自动定时清除）",
      ],
    },
    {
      title: "管理密码",
      icon: "key",
      steps: [
        "详情与编辑：单击卡片打开详情弹窗（可点「编辑」修改）；方向键移动选中后按 Enter 也可打开详情",
        "删除：卡片右上角菜单 →「移入垃圾箱」，可随时在垃圾箱恢复",
        "多选操作：点击「多选」或按住 Ctrl/⌘ 点击卡片批量勾选",
        "星标收藏：卡片右上角菜单 →「星标（置顶优先）」",
        "密码历史：详情弹窗底部可查看历史密码与变更时间",
      ],
    },
    {
      title: "搜索与筛选",
      icon: "search",
      steps: [
        "搜索框支持标题、用户名、网址、备注与自定义字段搜索，支持拼音（全拼/首字母）与模糊匹配；速查面板（Ctrl+Shift+Space）可在任意界面快速唤起搜索",
        "搜索语法：category:银行 限定分类，weak/expired/reused 过滤健康维度，favorite:true 仅星标",
        "点击搜索框右侧「筛选」打开过滤抽屉，可按分类、类型与健康状态组合筛选",
        "健康报告中的分类（弱密码、重复、久未变更等）点击可跳转到对应条目",
        "排序方式：默认（收藏置顶+最近更新）、名称、最近使用、最近更新、创建时间",
      ],
    },
    {
      title: "两步验证码（TOTP）",
      icon: "clock",
      steps: [
        "在编辑条目时，将网站提供的 otpauth:// 链接或 base32 密钥粘贴到 TOTP 字段",
        "也可点击「扫码」按钮，选择二维码图片自动识别",
        "保存后卡片上会显示动态验证码，按周期自动刷新",
        "点击验证码旁的复制按钮，粘贴到网站登录框即可",
      ],
    },
    {
      title: "密码安全健康",
      icon: "shield",
      steps: [
        "左侧「健康报告」打开安全仪表盘，查看弱密码、重复密码、相似密码、久未变更与冷门密码",
        "点击「检测泄露密码」可检查密码是否在已知数据泄露中暴露（需联网）",
        "健康报告中的每个分类点击可展开问题条目列表，方便逐一修复",
        "建议定期检查健康报告，及时更新不安全的密码",
      ],
    },
    {
      title: "备份与恢复",
      icon: "download",
      steps: [
        "自动备份：每次修改数据后自动生成每日备份，保留最近若干份",
        "加密备份：在「设置 → 数据与备份」手动导出备份文件，用主密码保护",
        "恢复备份：导入备份文件，按提示验证备份密码（可能是当前或历史主密码）",
        "恢复码：生成后请立即抄写保存，主密码遗忘时可用恢复码重置",
        "二维码传输：可在无网场景下通过扫码方式传输数据",
      ],
    },
    {
      title: "窗口与安全",
      icon: "lock",
      steps: [
        "防窥模式：开启后窗口失焦自动隐藏所有密码（不显示遮罩提示）",
        "防截屏：开启后截图、录屏采集不到窗口内容（macOS / Windows）",
        "自动锁定：设置空闲分钟数，超时自动锁定保险库",
        "剪贴板自动清除：复制密码后指定秒数自动清空剪贴板",
        "显示密码需确认：开启后查看密码需先通过生物识别验证",
      ],
    },
  ];
</script>

<div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="modal ha-modal" onclick={(e) => e.stopPropagation()}>
    <div class="modal-head">
      <div class="ha-tabs" role="tablist">
        <button
          class="ha-tab"
          class:active={tab === "help"}
          onclick={() => (tab = "help")}
        >
          <Icon name="help-circle" size={14} /> 帮助
        </button>
        <button
          class="ha-tab"
          class:active={tab === "about"}
          onclick={() => (tab = "about")}
        >
          <Icon name="info" size={14} /> 关于
        </button>
      </div>
      <button class="btn-icon" title="关闭" onclick={onclose}>
        <Icon name="x" size={15} />
      </button>
    </div>

    {#if tab === "help"}
      <div class="ha-body">
        <section class="ha-sec">
          <h3><Icon name="key" size={13} /> 键盘快捷键</h3>
          <div class="ha-rows">
            {#each shortcuts as s}
              <div class="ha-row">
                <kbd>{s.keys}</kbd>
                <span>{s.desc}</span>
              </div>
            {/each}
          </div>
        </section>

        <section class="ha-sec">
          <h3><Icon name="book" size={13} /> 使用指南</h3>
          <div class="ha-guides">
            {#each guides as g}
              <details class="ha-guide">
                <summary class="ha-guide-summary">
                  <span class="ha-guide-icon"><Icon name={g.icon} size={16} /></span>
                  <span class="ha-guide-title">{g.title}</span>
                  <span class="ha-guide-arrow"><Icon name="chevron-down" size={14} /></span>
                </summary>
                <div class="ha-guide-body">
                  <ol class="ha-guide-steps">
                    {#each g.steps as step}
                      <li>{step}</li>
                    {/each}
                  </ol>
                </div>
              </details>
            {/each}
          </div>
        </section>

        <section class="ha-sec">
          <h3><Icon name="help-circle" size={13} /> 常见问题</h3>
          <div class="ha-rows">
            {#each faqs as f}
              <div class="ha-faq">
                <div class="ha-q">{f.q}</div>
                <div class="ha-a">{f.a}</div>
              </div>
            {/each}
          </div>
        </section>

        <section class="ha-sec">
          <h3><Icon name="shield" size={13} /> 安全建议</h3>
          <ul class="ha-tips">
            <li>主密码使用长且唯一的短语（建议 12 位以上，可配合「生成密码」的短语功能）</li>
            <li>定期使用「健康报告」检查弱密码、重复密码与久未变更密码</li>
            <li>开启自动锁定，离开电脑时窗口失焦会自动隐藏</li>
            <li>启用生物识别解锁（Windows Hello / Touch ID）后，仍请牢记主密码——生物识别不可替代主密码</li>
          </ul>
        </section>
      </div>
    {:else}
      <div class="ha-body ha-about">
        <div class="ha-about-brand">
          <GlyphField seed={31} />
          <Logo size={64} showWord={false} />
          <div class="ha-about-name">密语</div>
          <div class="ha-about-en">CIPHER · PASSWORD VAULT</div>
          <div class="ha-about-ver">版本 {version || "0.1.0"}</div>
        </div>
        <div class="ha-about-desc">
          <p>
            密语是一款完全离线、本地加密的密码管理器。所有数据仅以主密码派生密钥加密后保存在您的电脑中，不经过任何服务器。
          </p>
          <p>
            内置密码强度评估、健康检查、TOTP 两步验证码、密码生成器、加密备份与恢复码等能力，让您安全、便捷地管理每一个账号。
          </p>
        </div>
        <div class="ha-about-meta">
          <div class="ha-row"><span class="ha-label">数据位置</span><span class="ha-mono">{vaultPath || "本机保险库"}</span></div>
          <div class="ha-row"><span class="ha-label">技术栈</span><span class="ha-mono">Tauri 2 · SvelteKit 5 · Rust</span></div>
          <div class="ha-row"><span class="ha-label">加密算法</span><span class="ha-mono">AES-256-GCM · Argon2id</span></div>
          <div class="ha-row"><span class="ha-label">平台</span><span class="ha-mono">Windows / macOS / Linux</span></div>
        </div>
        <p class="ha-about-foot">密语 · 保护您的每一把钥匙</p>
      </div>
    {/if}
  </div>
</div>

<style>
  .ha-modal {
    width: min(560px, 94vw);
    max-height: 82vh;
    display: flex;
    flex-direction: column;
  }
  .ha-tabs {
    display: flex;
    gap: 4px;
    background: var(--surface);
    border-radius: var(--radius-md);
    padding: 3px;
  }
  .ha-tab {
    background: transparent;
    border: none;
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 400;
    padding: 6px 14px;
    border-radius: calc(var(--radius-md) - 3px);
    gap: 5px;
  }
  .ha-tab:hover {
    color: var(--text);
  }
  .ha-tab.active {
    background: var(--accent-soft);
    color: var(--accent-text);
    font-weight: 500;
  }
  .ha-body {
    overflow: auto;
    padding: 6px 2px 2px;
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .ha-sec h3 {
    margin: 0 0 10px;
    font-size: 13px;
    font-weight: 400;
    letter-spacing: 0.06em;
    color: var(--text-muted);
    display: flex;
    align-items: center;
    gap: 6px;
    text-transform: uppercase;
  }
  .ha-rows {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .ha-row {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 13px;
  }
  .ha-row kbd {
    font-family: var(--font-mono);
    font-size: 11px;
    padding: 2px 8px;
    border-radius: 6px;
    background: var(--surface);
    border: 1px solid var(--border);
    color: var(--text);
    white-space: nowrap;
    min-width: 148px;
    text-align: center;
  }
  .ha-faq {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: var(--surface);
    border: 1px solid var(--border);
  }
  .ha-q {
    font-size: 13px;
    font-weight: 500;
    color: var(--text);
  }
  .ha-a {
    font-size: 12.5px;
    line-height: 1.7;
    color: var(--text-secondary);
  }
  .ha-tips {
    margin: 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
    color: var(--text-secondary);
    line-height: 1.6;
  }

  /* 使用指南（可折叠卡片） */
  .ha-guides {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .ha-guide {
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    overflow: hidden;
    background: var(--surface);
  }
  .ha-guide-summary {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px;
    cursor: pointer;
    font-size: 13px;
    font-weight: 500;
    color: var(--text);
    user-select: none;
    list-style: none;
  }
  .ha-guide-summary::-webkit-details-marker {
    display: none;
  }
  .ha-guide-icon {
    display: inline-flex;
    align-items: center;
    color: var(--accent-text);
    flex-shrink: 0;
  }
  .ha-guide-title {
    flex: 1;
  }
  .ha-guide-arrow {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    font-size: 11px;
    transition: transform 0.2s ease;
  }
  details[open] .ha-guide-arrow {
    transform: rotate(180deg);
  }
  .ha-guide-body {
    padding: 0 12px 12px 36px;
  }
  .ha-guide-steps {
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
    line-height: 1.7;
    color: var(--text-secondary);
  }
  .ha-guide-steps li {
    margin: 0;
  }
  /* 关于 */
  .ha-about {
    align-items: center;
    text-align: center;
  }
  .ha-about-brand {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 8px 0 4px;
  }
  .ha-about-name {
    font-family: var(--font-seal);
    font-size: 26px;
    font-weight: 400;
    letter-spacing: 0.22em;
    text-indent: 0.22em;
    line-height: 1;
    background: linear-gradient(120deg, var(--text) 30%, var(--accent) 130%);
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
  }
  .ha-about-en {
    font-family: var(--font-mono);
    font-size: 10px;
    letter-spacing: 0.42em;
    text-indent: 0.42em;
    color: var(--text-muted);
  }
  .ha-about-ver {
    font-size: 12px;
    color: var(--text-muted);
    margin-top: 4px;
  }
  .ha-about-desc {
    max-width: 440px;
    font-size: 13px;
    line-height: 1.8;
    color: var(--text-secondary);
    text-align: left;
  }
  .ha-about-desc p {
    margin: 0 0 10px;
  }
  .ha-about-meta {
    width: 100%;
    max-width: 440px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    border-radius: var(--radius-md);
    background: var(--surface);
    border: 1px solid var(--border);
    text-align: left;
  }
  .ha-about-meta .ha-row {
    justify-content: space-between;
    font-size: 12.5px;
  }
  .ha-label {
    color: var(--text-secondary);
  }
  .ha-mono {
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text);
    word-break: break-all;
    text-align: right;
  }
  .ha-about-foot {
    margin: 2px 0 4px;
    font-size: 12px;
    color: var(--text-muted);
    letter-spacing: 0.1em;
  }
</style>
