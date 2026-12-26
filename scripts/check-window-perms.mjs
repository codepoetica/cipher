// 断言 capabilities 里每个权限标识符都存在于 acl-manifests.json（tauri 运行时以此校验）
import { readFileSync } from "node:fs";
const cap = JSON.parse(readFileSync("src-tauri/capabilities/default.json", "utf8"));
const acl = JSON.parse(readFileSync("src-tauri/gen/schemas/acl-manifests.json", "utf8"));
const known = new Set();
for (const [plugin, def] of Object.entries(acl)) {
  if (def?.permissions) for (const id of Object.keys(def.permissions)) known.add(`${plugin}:${id}`);
  if (def?.default_permission) known.add(`${plugin}:${def.default_permission.identifier}`);
}
const missing = cap.permissions.filter((id) => !known.has(id));
if (missing.length) { console.error("未知权限标识符:", missing); process.exit(1); }
console.log("PASS: 全部权限标识符有效");
