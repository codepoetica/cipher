// Tauri doesn't have a Node.js server to do proper SSR
// so we use adapter-static with a fallback to index.html to put the site in SPA mode
// See: https://svelte.dev/docs/kit/single-page-apps
// See: https://v2.tauri.app/start/frontend/sveltekit/ for more info
export const ssr = false;

// 4c 动态调试防护：生产构建禁用 console.log/debug/info（副作用导入，最早阶段生效）
import "$lib/security";
