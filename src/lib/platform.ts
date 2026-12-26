/// 平台检测：iOS/移动端/桌面端判断的唯一来源。
/// 桌面版（isDesktop=true）行为不变，所有移动端适配通过此处布尔值条件触发。
/// detectPlatform 接受可选参数便于 node 环境测试；默认从全局读取。

export interface PlatformInfo {
  isIOS: boolean;
  isMobile: boolean;
  isMac: boolean;
  isWindows: boolean;
}

export interface DetectOptions {
  ua?: string;
  width?: number;
  maxTouchPoints?: number;
}

export function detectPlatform(opts: DetectOptions = {}): PlatformInfo {
  const ua = opts.ua ?? (typeof navigator !== "undefined" ? navigator.userAgent || "" : "");
  const width = opts.width ?? (typeof window !== "undefined" ? window.innerWidth : 1200);
  const maxTouchPoints =
    opts.maxTouchPoints ?? (typeof navigator !== "undefined" ? navigator.maxTouchPoints ?? 0 : 0);
  const isIOS = /iPhone|iPad|iPod/.test(ua);
  const isMobile = isIOS || width < 768 || maxTouchPoints > 0;
  // UA 含 Mac OS X/Macintosh 即桌面 macOS；iPhone/iPad UA 也含 "like Mac OS X"，必须先排除 iOS
  const isMac = /Mac OS X|Macintosh/.test(ua) && !isIOS;
  const isWindows = /Windows NT/.test(ua);
  return { isIOS, isMobile, isMac, isWindows };
}

const platform = detectPlatform();

export const isIOS = platform.isIOS;
export const isMobile = platform.isMobile;
export const isMac = platform.isMac;
export const isWindows = platform.isWindows;
export const isDesktop = !platform.isMobile;
