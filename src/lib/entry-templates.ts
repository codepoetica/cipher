import type { CustomField } from "./types";

/**
 * 条目模板库(起步包,2026-08-28 Task 1)。
 *
 * 纯数据 + 纯函数,后端零改动:entry_type 本为自由字符串,未知值前端已按登录降级
 * (见 entry-fields.ts isLogin);server/database/wifi 为纯前端新增类型映射。
 *
 * 模板是**起步包**而非约束:applyTemplate 只产 entryType/字段骨架/notesHint,
 * **不产也不覆盖 title/username/notes**——已输入内容由 EntryForm 侧保留(契约见
 * applyTemplate)。字段值留空由用户填,模板只定义字段骨架;预填后用户可增删任意字段。
 *
 * T2 起本模块是**字段骨架与用户可见名的单一事实源**:entry-fields.ts 的
 * templateFields/ENTRY_TYPE_LABELS 由这里派生(在役名「安全码」「证件号码」「身份」
 * 已合并进骨架,见各 presetFields 注释)。
 */
export interface EntryTemplate {
  /** entry_type 值("" 视为登录) */
  type: string;
  /** 中文名(模板选择卡标签) */
  label: string;
  /** 推荐 Icon 组件名(仅作新建默认值,用户可改;须为 common/Icon.svelte 既有名) */
  icon: string;
  /** 该类型隐藏主密码/URL 输入(note:笔记聚焦) */
  hiddenPassword?: boolean;
  /** 预填自定义字段骨架;hidden=掩码字段,落库为 CustomField.field_type:"password" */
  presetFields: { label: string; hidden?: boolean }[];
  /** 备注区引导文案(提示各主字段语义,如 WiFi 的 SSID→用户名) */
  notesHint?: string;
}

/** 七模板,login 居首(默认选中) */
export const ENTRY_TEMPLATES: EntryTemplate[] = [
  {
    type: "login",
    label: "登录",
    icon: "key",
    presetFields: [],
  },
  {
    type: "note",
    label: "安全笔记",
    icon: "pencil",
    hiddenPassword: true,
    presetFields: [],
    notesHint: "记录恢复码、助记词等敏感文本;本类型隐藏密码与网址输入。",
  },
  {
    type: "card",
    label: "银行卡",
    icon: "copy",
    // T2 合并裁定:用户可见名以在役 entry-fields.ts 为准(CVV→「安全码」);
    // 修复轮裁定:在役骨架字段「持卡人」并入
    presetFields: [
      { label: "卡号" },
      { label: "持卡人" },
      { label: "有效期" },
      { label: "安全码", hidden: true },
      { label: "发卡行" },
    ],
  },
  {
    type: "identity",
    // T2 合并裁定:显示名照在役 UI(「身份」,非「身份信息」)
    label: "身份",
    icon: "info",
    // T2 合并裁定:姓名居首(entryTypeMeta 按「姓名」取主字段,缺失会回退 title);
    // 证件号码为 password 型(掩码语义对齐在役模板,原「证件号」text 为语义倒退);
    // 修复轮裁定:在役骨架字段 手机号码/邮箱/地址 并入,签发机关/有效期为新模块追加
    presetFields: [
      { label: "姓名" },
      { label: "证件号码", hidden: true },
      { label: "手机号码" },
      { label: "邮箱" },
      { label: "地址" },
      { label: "签发机关" },
      { label: "有效期" },
    ],
  },
  {
    type: "server",
    label: "服务器",
    icon: "settings",
    presetFields: [{ label: "主机" }, { label: "端口" }],
    notesHint: "「用户名」填登录名,「密码」填密码或 SSH 密钥口令。",
  },
  {
    type: "database",
    label: "数据库",
    icon: "archive",
    presetFields: [{ label: "引擎" }, { label: "连接串" }, { label: "端口" }],
  },
  {
    type: "wifi",
    label: "WiFi",
    // T2:Icon.svelte 补真 wifi 字形,不再借用雪花(T1 审查 Minor 1)
    icon: "wifi",
    presetFields: [{ label: "加密方式" }],
    notesHint: "SSID 填入「用户名」,WiFi 密码填入「密码」。",
  },
];

/** applyTemplate 产出的 EntryForm 预填包:结构上无 title/username/notes,已填值不可能被覆盖 */
export interface TemplatePreset {
  /** 目标 entry_type */
  entryType: string;
  /** 预填自定义字段骨架(值全空,field_type 按 hidden 映射) */
  fields: CustomField[];
  /** 备注区引导文案(模板未提供则缺省) */
  notesHint?: string;
}

/**
 * 按模板生成预填包。
 *
 * @param tpl 模板(来自 ENTRY_TEMPLATES)
 * @param existing 表单当前已填值——契约上仅作调用方表达,本函数不读取其内容:
 *                预填包不产 title/username/notes,已填值由 EntryForm 原样保留,
 *                切换模板只影响尚未填写的部分。
 */
export function applyTemplate(
  tpl: EntryTemplate,
  existing?: { title?: string; username?: string; notes?: string }
): TemplatePreset {
  void existing;
  const preset: TemplatePreset = {
    entryType: tpl.type,
    fields: tpl.presetFields.map(
      (f): CustomField => ({ label: f.label, value: "", field_type: f.hidden ? "password" : "text" })
    ),
  };
  if (tpl.notesHint !== undefined) preset.notesHint = tpl.notesHint;
  return preset;
}
