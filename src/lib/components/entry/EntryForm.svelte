<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import { api } from "$lib/api";
  import type { CustomField, Entry, KeyParseView, KeySecretView, PasswordRecord, SafeEntry } from "$lib/types";
  import Icon from "$lib/components/common/Icon.svelte";
  import KeyImportPanel from "$lib/components/entry/KeyImportPanel.svelte";
  import StrengthMeter from "$lib/components/common/StrengthMeter.svelte";
  import { writeClipboard } from "$lib/clipboard";
  import { generateTotpSecret, normalizeTotp, parseOtpauth, totpValidity } from "$lib/otpauth";
  import { historyReuse } from "$lib/domain";
  import { prepareZXingModule, readBarcodes } from "zxing-wasm/reader";
  import { isLogin, typeLabel } from "$lib/entry-fields";
  import { applyTemplate, ENTRY_TEMPLATES, type EntryTemplate } from "$lib/entry-templates";
  import { categoryChips } from "$lib/categories";

  let { editing, categories, initialPassword, onclose, onsaved, clearSeconds = 30 }: {
    editing: Entry | null;
    categories: string[];
    initialPassword: string | null;
    onclose: () => void;
    onsaved: () => void;
    clearSeconds?: number;
  } = $props();

  /** 记住上次新建条目的分类（localStorage 可能抛 SecurityError，统一防御） */
  function lastCategory(): string {
    try {
      return localStorage.getItem("cipher.last-category") ?? "";
    } catch {
      return "";
    }
  }
  function rememberCategory(c: string) {
    try {
      localStorage.setItem("cipher.last-category", c);
    } catch {
      // 存储不可用时仅本次生效
    }
  }

  let title = $state(untrack(() => editing?.title ?? ""));
  let username = $state(untrack(() => editing?.username ?? ""));
  let password = $state(untrack(() => initialPassword ?? editing?.password ?? ""));
  let url = $state(untrack(() => editing?.url ?? ""));
  let notes = $state(untrack(() => editing?.notes ?? ""));
  // 新建条目默认沿用上次用的分类（编辑时不受影响）
  let cats = $state<string[]>(untrack(() => editing ? [...(editing.categories ?? [])] : (lastCategory() ? [lastCategory()] : [])));
  let newCat = $state("");
  /** chip 列表：全局分类 ∪ 本条目已选的新增分类，保证「新增分类」在表单内即时可见 */
  let chipCategories = $derived(categoryChips(categories, cats));

  function toggleCat(c: string) {
    cats = cats.includes(c) ? cats.filter((x) => x !== c) : [...cats, c];
  }
  function addCat() {
    const c = newCat.trim();
    if (!c) { newCat = ""; return; }
    if (c.includes(";")) {
      error = "分类名不能包含分号（;）——导出 CSV 用 ; 分隔分类";
      return;
    }
    if (!cats.includes(c)) cats = [...cats, c];
    error = "";
    newCat = "";
  }

  let totpSecret = $state(untrack(() => editing?.totp_secret ?? ""));
  let totpAlgorithm = $state(untrack(() => editing?.totp_algorithm ?? ""));
  let totpDigits = $state<number | null>(untrack(() => editing?.totp_digits ?? null));
  let totpPeriod = $state<number | null>(untrack(() => editing?.totp_period ?? null));
  let totpStatus = $derived(totpValidity(totpSecret));
  let totpHint = $state("");
  let customFields = $state<CustomField[]>(untrack(() => [...(editing?.custom_fields ?? [])]));
  let newFieldLabel = $state("");
  let newFieldType = $state<"text" | "password" | "url">("text");
  let error = $state("");
  /** 密钥导入（Task 2）：解析成功待保存的密钥材料（KeyImportPanel bind 写入，
   *  保存成功随条目落库后即刻置空——blob 在前端内存的驻留压缩到导入确认流内） */
  let pendingKey = $state<KeyParseView | null>(null);
  /** 条目当前库内密钥元数据（审查 I2）：本地态而非直读 editing——「移除密钥」后仅清这里，
   *  表单保持打开、用户未保存的其余修改不丢 */
  let currentKey = $state<KeySecretView | KeyParseView | null>(untrack(() => editing?.key ?? null));
  /** 条目类型：新建由模板卡驱动；编辑只读（显示为标签，防字段语义迁移） */
  let entryType = $state(untrack(() => editing?.entry_type ?? ""));
  /** 模板卡高亮：entryType ""（登录缺省，落库不改写）对齐 login 模板 */
  const activeTemplate = $derived(entryType === "" ? "login" : entryType);
  /** 当前模板的备注区引导文案（无则不显示） */
  const activeNotesHint = $derived(ENTRY_TEMPLATES.find((t) => t.type === activeTemplate)?.notesHint);
  /** 当前模板注入的骨架字段 label——切换模板时区分「占位」（可被新骨架替换）与「用户已输入」（保留） */
  let tplFieldLabels = $state<string[]>([]);

  /**
   * 新建态模板卡（条目模板库 Task 2）：应用模板预填类型/字段骨架/引导文案。
   * 契约：applyTemplate 结构上不产 title/username/notes，已输入内容原样保留；
   * 换模板只替换仍为空的旧骨架占位字段，非空字段与用户自增字段一律保留。
   * 编辑态不渲染模板卡，这里对 editing 直接短路。
   */
  function chooseTemplate(tpl: EntryTemplate) {
    if (editing || activeTemplate === tpl.type) return;
    const preset = applyTemplate(tpl, { title, username, notes });
    entryType = preset.entryType;
    const kept = customFields.filter((f) => f.value.trim() !== "" || !tplFieldLabels.includes(f.label));
    const keptLabels = new Set(kept.map((f) => f.label));
    tplFieldLabels = preset.fields.map((f) => f.label);
    customFields = [...kept, ...preset.fields.filter((f) => !keptLabels.has(f.label))];
    // 切离登录类型时清空登录专属字段，避免笔记/卡片残留密码（延续原类型切换的安全语义）
    if (!isLogin({ entry_type: preset.entryType })) {
      username = "";
      password = "";
      url = "";
      totpSecret = "";
      totpStatus = totpValidity(totpSecret);
    }
  }
  let syncPrompt: { siblings: SafeEntry[]; password: string } | null = $state(null);
  let history: PasswordRecord[] = $state([]);
  let historyOpen = $state(false);
  let revealedHistory: number | null = $state(null);
  let historyModalOpen = $state(false);
  let historyWarn = $state("");
  /** C18：历史密码复制后按设置秒数清空剪贴板 */
  let historyClearTimer: ReturnType<typeof setTimeout> | undefined;
  function copyHistoryPw(pw: string) {
    void writeClipboard(pw);
    clearTimeout(historyClearTimer);
    if (clearSeconds > 0) {
      historyClearTimer = setTimeout(async () => { await writeClipboard(""); }, clearSeconds * 1000);
    }
    api.notifyCopied("历史密码", clearSeconds);
  }
  // 历史复用警告：编辑且密码被修改时，实时提示新密码是否与历史任一密码相同（非阻塞）
  $effect(() => {
    if (editing && password && password !== editing.password) {
      const reuse = historyReuse(history, password);
      historyWarn = reuse ? `该密码曾在 ${new Date(reuse.changed_at * 1000).toLocaleString("zh-CN")} 使用过，建议更换` : "";
    } else {
      historyWarn = "";
    }
  });

  onMount(() => {
    void (async () => {
      if (editing) {
        try {
          history = await api.entryHistory(editing.id);
        } catch {
          history = [];
        }
      }
    })();
  });

  function onTotpInput() {
    const parsed = parseOtpauth(totpSecret);
    if (parsed) {
      totpSecret = parsed.secret;
      totpAlgorithm = parsed.algorithm;
      totpDigits = parsed.digits;
      totpPeriod = parsed.period;
      if (!title.trim()) title = parsed.issuer;
      if (!username.trim()) username = parsed.account;
      const extra = parsed.algorithm !== "SHA1" || parsed.digits !== 6 || parsed.period !== 30
        ? ` · ${parsed.algorithm}/${parsed.digits}位/${parsed.period}s`
        : "";
      totpHint = `已从 otpauth:// 解析${parsed.issuer ? "：" + parsed.issuer : ""}${parsed.account ? " / " + parsed.account : ""}${extra}`;
    } else {
      totpHint = "";
    }
    totpStatus = totpValidity(totpSecret);
  }

  function genTotp() {
    totpSecret = generateTotpSecret();
    totpAlgorithm = "";
    totpDigits = null;
    totpPeriod = null;
    totpHint = "";
    totpStatus = totpValidity(totpSecret);
  }

  let qrFileInput: HTMLInputElement | undefined = $state(undefined);
  let qrScanning = $state(false);

  async function scanQrImage(file: File) {
    qrScanning = true;
    try {
      await prepareZXingModule({ overrides: { locateFile: () => "/wasm/zxing_reader.wasm" } });
      const img = new Image();
      const url = URL.createObjectURL(file);
      await new Promise<void>((resolve, reject) => {
        img.onload = () => {
          URL.revokeObjectURL(url);
          // 图片能触发 onload 但尺寸为 0（罕见）按失败处理
          if (!img.naturalWidth || !img.naturalHeight) reject(new Error("图片尺寸为空"));
          else resolve();
        };
        img.onerror = () => {
          URL.revokeObjectURL(url);
          reject(new Error("图片加载/解码失败，请确认图片文件有效"));
        };
        img.src = url;
      });
      const canvas = document.createElement("canvas");
      canvas.width = img.naturalWidth;
      canvas.height = img.naturalHeight;
      const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
      ctx.drawImage(img, 0, 0);
      const image = ctx.getImageData(0, 0, canvas.width, canvas.height);
      const results = await readBarcodes(image, { formats: ["QRCode"], textMode: "Plain" });
      const found = results.find((r) => r.isValid && r.bytes.length > 0);
      if (found) {
        const text = new TextDecoder().decode(found.bytes);
        totpSecret = text;
        onTotpInput();
      } else {
        totpHint = "⚠ 未识别到二维码，请确认图片清晰";
      }
    } catch (e) {
      totpHint = `⚠ 识别失败：${String(e)}`;
    } finally {
      qrScanning = false;
    }
  }

  function onQrFileChange(e: Event) {
    const file = (e.target as HTMLInputElement).files?.[0];
    if (file) void scanQrImage(file);
  }

  function currentTotpFields() {
    const hasTotp = !!normalizeTotp(totpSecret);
    return {
      totp_secret: hasTotp ? normalizeTotp(totpSecret) : null,
      totp_algorithm: hasTotp ? totpAlgorithm || null : null,
      totp_digits: hasTotp ? totpDigits : null,
      totp_period: hasTotp ? totpPeriod : null,
    };
  }

  async function doSave(fields: ReturnType<typeof currentTotpFields>) {
    try {
      if (editing) {
        // 编辑：key 只回传元数据（未导入新密钥时）→ 后端按「未提供密钥」保留库内材料；
        // 解析过新密钥则以解析视图整体替换
        await api.updateEntry({ ...editing, entry_type: entryType, title, username, password, url, notes, categories: cats.filter(Boolean), ...fields, custom_fields: customFields, key: pendingKey ?? currentKey ?? null });
      } else {
        // 审查 I1：新建一次性 create_entry（载荷直接含 key），不再 create→update 两段写——
        // 两段写非原子，第二写失败会留下「已建未挂」的重复条目
        await api.createEntry({ entry_type: entryType, title, username, password, url, notes, categories: cats.filter(Boolean), ...fields, custom_fields: customFields, key: pendingKey ?? null });
      }
      pendingKey = null; // blob 随保存写库即弃，前端内存不留密钥材料
      onsaved();
    } catch (e) {
      error = String(e);
    }
  }

  async function save() {
    error = "";
    const isLoginType = isLogin({ entry_type: entryType });
    if (!title.trim() && (isLoginType ? !url.trim() : true)) {
      error = isLoginType ? "请填写标题或网址" : "请填写标题";
      return;
    }
    if (isLoginType && totpSecret.trim() && totpStatus === "invalid") {
      error = "TOTP 密钥格式无效（应为 base32：A-Z 和 2-7，至少 8 位）；如不需要可清空该字段";
      return;
    }
    if (!editing) rememberCategory(cats[0] ?? "");
    const fields = currentTotpFields();
    // 重复项联动：编辑且密码改变时，找同组其他重复项（后端聚合，SafeEntry，V20）
    if (editing && password !== editing.password) {
      const sibs = await api.duplicateSiblings(editing.id);
      if (sibs.length > 0) {
        syncPrompt = { siblings: sibs, password };
        return; // 等用户三选一，不直接保存
      }
    }
    await doSave(fields);
  }

  // ponytail: overlay blocks form interaction, so title/url/TOTP validation from save() still holds
  async function saveOnlyThis() {
    const fields = currentTotpFields();
    syncPrompt = null;
    await doSave(fields);
  }

  // ponytail: overlay blocks form interaction, so title/url/TOTP validation from save() still holds
  async function saveWithSiblings() {
    if (!syncPrompt || !editing) return;
    const { siblings, password: newPw } = syncPrompt;
    const fields = currentTotpFields();
    syncPrompt = null;
    try {
      await api.updateEntry({ ...editing, entry_type: entryType, title, username, password: newPw, url, notes, categories: cats.filter(Boolean), ...fields, custom_fields: customFields });
      await api.updateEntriesPassword(siblings.map((s) => s.id), newPw);
      onsaved();
    } catch (e) {
      error = String(e);
    }
  }
</script>

<div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="modal entry-form-modal" onclick={(e) => e.stopPropagation()}>
    <div class="modal-head">
      <h2>{editing ? "编辑条目" : "新增条目"}</h2>
      <button class="btn-icon" title="关闭" aria-label="关闭" onclick={onclose}><Icon name="x" size={15} /></button>
    </div>
    <div class="modal-scroll-body">
    {#if editing}
      <div class="field"><span class="field-label">类型</span><span class="meta-chip">{typeLabel(entryType)}</span></div>
    {:else}
      <!-- 模板选择卡（条目模板库 Task 2）：仅新建态渲染，编辑态不出现 -->
      <div class="field">
        <span class="field-label">模板</span>
        <div class="filter-chips">
          {#each ENTRY_TEMPLATES as tpl (tpl.type)}
            <button type="button" class="chip" class:active={activeTemplate === tpl.type} onclick={() => chooseTemplate(tpl)}>
              <Icon name={tpl.icon} size={13} />
              {tpl.label}
            </button>
          {/each}
        </div>
        {#if activeNotesHint}
          <span class="tpl-hint">{activeNotesHint}</span>
        {/if}
      </div>
    {/if}
    <label class="field">标题<input bind:value={title} placeholder="如 GitHub" /></label>
    {#if isLogin({ entry_type: entryType })}
      <label class="field">用户名<input bind:value={username} placeholder="邮箱或用户名" /></label>
      <label class="field">密码
        <input class="mono" bind:value={password} placeholder="密码" />
        <StrengthMeter value={password} />
        {#if historyWarn}
          <div class="history-warn">⚠ {historyWarn}</div>
        {/if}
      </label>
      <label class="field">网址<input bind:value={url} placeholder="https://…" /></label>
      <label class="field">TOTP 密钥
        <div class="row input-row">
          <input class="mono" bind:value={totpSecret} oninput={onTotpInput} placeholder="otpauth://… 或 base32 密钥（可选）" />
          <button class="btn-ghost" title="生成随机密钥（32 位 base32，注册网站两步验证时使用）" onclick={genTotp}>生成</button>
          <button class="btn-ghost" title="扫描二维码图片识别 TOTP 密钥" onclick={() => qrFileInput?.click()} disabled={qrScanning}>
            {qrScanning ? "扫描中…" : "扫码"}
          </button>
          <input type="file" accept="image/*" bind:this={qrFileInput} onchange={onQrFileChange} hidden />
        </div>
        {#if totpHint}
          <span class="totp-feedback valid">{totpHint}</span>
        {:else if totpStatus === "invalid"}
          <span class="totp-feedback invalid">⚠ 密钥格式无效（应为 base32：A-Z 和 2-7）</span>
        {:else if totpStatus === "valid"}
          <span class="totp-feedback valid">✓ 密钥格式有效</span>
        {/if}
      </label>
    {/if}
    {#if entryType === "note"}
      <label class="field">备注<textarea bind:value={notes} rows={6} placeholder="记录任意安全笔记…"></textarea></label>
    {:else}
      <label class="field">备注<input bind:value={notes} placeholder="备注" /></label>
    {/if}
    {#if customFields.length > 0}
      <div class="field">
        <span class="field-label">自定义字段</span>
        {#each customFields as f, i (i)}
          <div class="cf-row">
            <span class="cf-badge"><Icon name={f.field_type === "password" ? "key" : f.field_type === "url" ? "link" : "file-text"} size={12} /></span>
            <input class="cf-label-input" bind:value={f.label} placeholder="字段名" />
            <input class="cf-value-input" bind:value={f.value} placeholder={f.field_type === "password" ? "密码值" : f.field_type === "url" ? "https://…" : "值"} type={f.field_type === "password" ? "password" : "text"} />
            <button class="btn-ghost btn-icon" title="移除" onclick={() => { customFields = customFields.filter((_, j) => j !== i); }}><Icon name="x" size={13} /></button>
          </div>
        {/each}
      </div>
    {/if}
    <div class="field">
      <span class="field-label">添加自定义字段</span>
      <div class="cf-add-row">
        <input bind:value={newFieldLabel} placeholder="字段名（如 安全提问、PIN 码）" />
        <select bind:value={newFieldType}>
          <option value="text">文本</option>
          <option value="password">密码</option>
          <option value="url">网址</option>
        </select>
        <button class="btn-ghost" disabled={!newFieldLabel.trim()} onclick={() => { customFields = [...customFields, { label: newFieldLabel.trim(), value: "", field_type: newFieldType }]; newFieldLabel = ""; }}>添加</button>
      </div>
    </div>
    <!-- SSH/GPG 密钥导入（Task 2）：任意条目类型均可附加密钥材料；「密钥」类型筛选按 entry.key 判定。
         onremoved（审查 I2）独立于 onsaved：移除后表单保持打开，仅清密钥相关 UI 状态 -->
    <KeyImportPanel
      entryId={editing?.id ?? null}
      currentKey={currentKey}
      bind:pendingKey
      onremoved={() => { currentKey = null; }}
    />
    <label class="field">分类（可多选）
      <div class="filter-chips">
        {#each chipCategories as c}
          <button type="button" class="chip" class:active={cats.includes(c)} onclick={() => toggleCat(c)}>{c}</button>
        {/each}
      </div>
      <div class="row input-row">
        <input bind:value={newCat} placeholder="新增分类" />
        <button type="button" class="btn-ghost" disabled={!newCat.trim()} onclick={addCat}>添加</button>
      </div>
    </label>
    {#if editing && history.length > 0}
      <label class="field">密码历史（最近 {history.length} 次）
        <button class="btn-ghost" onclick={() => (historyModalOpen = true)}>
          查看历史密码
        </button>
      </label>
    {/if}
    </div>
    {#if syncPrompt}
      <div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
        <div class="modal prompt-modal" onclick={(e) => e.stopPropagation()}>
          <div class="modal-head">
            <h2>一并修改重复项密码</h2>
            <button class="btn-icon" title="关闭" onclick={() => (syncPrompt = null)}><Icon name="x" size={15} /></button>
          </div>
          <p class="confirm-text">
            该条目与另外 {syncPrompt.siblings.length} 条密码相同（
            {syncPrompt.siblings.slice(0, 3).map((s) => s.title || s.url || "（无标题）").join("、")}
            {syncPrompt.siblings.length > 3 ? " 等" : ""}），是否一并修改它们的密码？
          </p>
          <div class="row">
            <button class="btn-secondary" onclick={() => (syncPrompt = null)}>取消</button>
            <button class="btn-secondary" onclick={() => void saveOnlyThis()}>仅修改本条</button>
            <button class="btn-primary" onclick={() => void saveWithSiblings()}>一并修改（{syncPrompt.siblings.length} 条）</button>
          </div>
        </div>
      </div>
    {/if}
    {#if error}<div class="error" role="alert">{error}</div>{/if}
    <div class="form-foot">
      <button class="btn-primary" onclick={save}>保存</button>
      <button class="btn-secondary" onclick={onclose}>取消</button>
    </div>
  </div>
</div>

{#if historyModalOpen}
  <div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="modal" onclick={(e) => e.stopPropagation()}>
      <div class="modal-head">
        <h2>历史密码（{history.length} 次）</h2>
        <button class="btn-icon" title="关闭" onclick={() => (historyModalOpen = false)}><Icon name="x" size={15} /></button>
      </div>
      <div class="history-list">
        {#each history as h, i (i)}
          <div class="history-row">
            <span class="history-date">{new Date(h.changed_at * 1000).toLocaleString()}</span>
            <span class="history-pw">{revealedHistory === i ? h.password : "•".repeat(Math.min(Math.max(h.password.length, 4), 12))}</span>
            <button
              class="btn-ghost btn-icon"
              title={revealedHistory === i ? "隐藏" : "显示"}
              onclick={() => (revealedHistory = revealedHistory === i ? null : i)}
            >
              <Icon name={revealedHistory === i ? "eye-off" : "eye"} size={13} />
            </button>
            <button class="btn-ghost btn-icon" title="复制" onclick={() => copyHistoryPw(h.password)}>
              <Icon name="copy" size={13} />
            </button>
          </div>
        {/each}
      </div>
    </div>
  </div>
{/if}

<style>
  textarea {
    width: 100%;
    resize: vertical;
    font: inherit;
  }

  .history-warn {
    font-size: 12px;
    color: var(--health-reused);
    margin-top: 4px;
  }

  /* 模板卡的引导文案：紧跟卡行，说明该类型主字段语义（如 WiFi 的 SSID→用户名） */
  .tpl-hint {
    display: block;
    margin-top: 6px;
    font-size: 12px;
    color: var(--text-secondary);
  }
</style>
