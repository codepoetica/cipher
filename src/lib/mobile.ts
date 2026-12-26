import { detectPlatform } from "./platform";

/// 移动端适配唯一开关:按 platform.ts 的 isMobile 挂载/摘除 body.mobile 类。
/// resize/orientationchange 时按当前宽度实时更新(应对 iPad 旋转)。
/// 桌面端 isMobile=false → body 无 mobile 类 → app.css 中所有 body.mobile 规则不生效。
/// 同时负责移动端 1:1 渲染:覆盖桌面 html { zoom: 1.35 } 与强制 viewport —— 见 forceMobileViewport。

/** 纯函数:给定平台信息,决定 body 是否应挂 mobile 类(便于 node 测试) */
export function shouldApplyMobile(info: { isMobile: boolean }): boolean {
  return info.isMobile;
}

/** 移动端强制 viewport=device-width。Tauri iOS WKWebView 的媒体查询宽度可能是 980(默认布局视口),
    导致 `@media (max-width:768px)` 不触发 → html { zoom:1.35 } 不取消 → 弹窗按 1.35× 渲染超出物理屏。
    JS 在运行时覆写 meta,不依赖 WebView 对初始 meta 的解析时序。 */
function forceMobileViewport(doc: Document) {
  const meta = doc.querySelector<HTMLMetaElement>('meta[name="viewport"]');
  if (meta) {
    meta.setAttribute(
      "content",
      "width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover",
    );
  }
}

/** 挂载/更新 body.mobile 类,覆盖桌面 zoom 与 viewport,并监听尺寸变化;返回清理函数 */
export function setupMobileClass(): () => void {
  const doc = typeof document === "undefined" ? null : document;
  const win = typeof window === "undefined" ? null : window;
  if (!doc || !win) return () => {};

  const apply = () => {
    const mobile = shouldApplyMobile(detectPlatform());
    doc.body.classList.toggle("mobile", mobile);
    // 桌面 zoom:1.35 只在桌面生效;移动端内联覆盖为 1(内联 > 样式表),脱离宽度媒体查询,
    // 一并覆盖 iPad 横屏(1024px > 768px 时宽度媒体查询不触发的场景)。
    doc.documentElement.style.setProperty("zoom", mobile ? "1" : "");
    if (mobile) forceMobileViewport(doc);
  };

  let raf = 0;
  const schedule = () => {
    if (raf) return;
    raf = win.requestAnimationFrame(() => {
      raf = 0;
      apply();
    });
  };

  apply();
  win.addEventListener("resize", schedule);
  win.addEventListener("orientationchange", schedule);

  return () => {
    win.removeEventListener("resize", schedule);
    win.removeEventListener("orientationchange", schedule);
    if (raf) win.cancelAnimationFrame(raf);
  };
}
