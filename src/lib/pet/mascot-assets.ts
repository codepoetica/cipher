/**
 * 宠物吉祥物素材（Vault Steel 固定单一形象，MASTER §11）。
 * 素材来自 Microsoft Fluent Emoji(MIT License),
 * https://github.com/microsoft/fluentui-emoji —— 许可全文见 static/mascots/LICENSE.txt。
 * 原分皮肤素材表（MASCOT_ASSETS: Record<Skin, …>）随皮肤系统一并移除；
 * 其余 png 留在 static/mascots 供后续活动形象复用，不参与打包裁剪。
 */
export interface MascotAsset {
  /** 静态资源路径,`/mascots/*.png`(SvelteKit static,同源,CSP 安全) */
  src: string;
  /** 撞脸区分用的 CSS filter(叠加在包装层 drop-shadow 之后);无则省略 */
  tint?: string;
}

/** 固定吉祥物：狐（守库者意象），原色不过滤。 */
export const MASCOT: MascotAsset = { src: "/mascots/fox_3d.png" };
