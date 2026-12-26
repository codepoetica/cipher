// extension/e2e-test.ts — manual E2E test steps for Cipher browser extension
//
// Prerequisites:
//   1. Build Cipher: npm run tauri build
//   2. Build nm-host: cd src-tauri && cargo build -p nm-host
//   3. Install NM host manifest: scripts/install-nm-host.sh
//   4. Load extension in Chrome:
//      chrome://extensions → 开发者模式 → 加载已解压的扩展 → 选择 extension/ 目录
//   5. Start Cipher and unlock the vault
//
// Manual Test Steps:
//
// Step 6: Open any login page, observe the 🔑 button appears next to password fields
//         - Expected: The extension detects password fields and shows a 🔑 icon
//
// Step 7: Click 🔑 to verify autofill
//         - Expected: The username and password are automatically filled in
//
// Step 8: Click the extension icon, verify the popup panel shows the entry list
//         - Expected: The popup displays all vault entries with search bar
//
// Step 9: Type a query in the search bar, verify search results
//         - Expected: Results are filtered to match the query (title, username, URL)
//
// Step 10: Click "填充" on a search result entry
//          - Expected: The password is autofilled on the current page
//
// Step 11: Graded fill — unique exact match
//          - Vault has exactly ONE entry whose URL host matches the current page
//          - Click 🔑
//          - Expected: The entry fills directly (after the desktop biometric confirmation)
//
// Step 12: Graded fill — multiple candidates show the in-page chooser
//          - Vault has TWO entries matching the current site (e.g. two accounts)
//          - Click 🔑
//          - Expected: An in-page panel lists both accounts ("选择要填充的条目");
//            no password is fetched until one is explicitly picked; "取消" closes the panel
//
// Step 13: Graded fill — registrable-domain (parent) match
//          - Vault entry is on a sibling subdomain (e.g. entry mail.google.com, page drive.google.com)
//          - Click 🔑
//          - Expected: Chooser panel shows the candidate tagged "父域匹配";
//            filling only happens after explicit selection
//
// Step 14: Graded fill — mismatch is rejected
//          - Vault has only entries for other registrable domains
//          - Click 🔑
//          - Expected: Toast "未找到匹配的条目"; no fill button appears in the popup
//            for these entries ("站点不匹配"); nothing is sent to the page
//
// Step 15: Locked state unlocks directly from 🔑
//          - Lock the vault (popup 🔒 锁定保险库), then click 🔑 on a login page
//          - Expected: The biometric prompt appears IMMEDIATELY (no intermediate chip/button);
//            one Touch ID confirmation unlocks and completes the fill.
//            If the prompt is cancelled/failed, a chip "🔒 保险库已锁定 [解锁并继续]"
//            appears as the retry affordance; clicking it re-triggers the prompt.
//          - Popup variant: unlock in the popup refreshes the site section in place;
//            a subsequent 填充 click needs NO second biometric confirm within 30s (one-shot auth)
//
// Step 16: Desktop not connected
//          - Quit the Cipher desktop app, then click 🔑
//          - Expected: A chip shows "📴 未连接密语 · 请启动 Cipher 桌面应用";
//            no credentials are cached; popup shows "❌ 未连接"
//
// Step 17: Connection restored without page reload
//          - While the Step 16 chip is visible, start the Cipher desktop app
//            (wait for the service worker reconnect, ≤10 s)
//          - Expected: The chip disappears and the search/fill retries automatically;
//            the page must NOT reload; the same fill flow completes
//            If the vault is still LOCKED at reconnect, the stale retry never auto-prompts
//            the biometric unlock: the locked chip stays — click 解锁并继续 explicitly;
//            after the unlock the retry completes the fill automatically as usual
//
// Step 18: Popup is context-first
//          - Open the popup on a login page whose host has matching entries
//          - Expected: Heading "当前站点 · <host>" lists site candidates above the search box;
//            global search still works; mismatched entries never show a 填充 button
//
// Step 19: Save prompt — new entry (AJAX/SPA logins; see limitation note)
//          - Submit a login form on a site that has NO entry in the vault yet
//          - Expected: A bar shows "🔑 将此登录保存到密语？"; NO entry is created until the
//            user clicks 保存; clicking it triggers one biometric confirmation, then the desktop
//            app's list refreshes showing the new "登录" entry; the prompt disappears either way;
//            the typed password never appears anywhere in the page DOM.
//            LIMITATION (by design): on full-page-navigation login sites the prompt dies with the
//            page (pagehide clears the in-memory candidate) — no save offer. Caching plaintext
//            credentials across navigations is forbidden by the security constraints, so this
//            scenario is intentionally UNSUPPORTED rather than silently flaky.
//
// Step 20: Save prompt — update existing
//          - Change the password on a login form for a site that already has an entry with the
//            SAME username (the NEW-password field must be captured: autocomplete="new-password",
//            name/id hint (new/repeat/confirm/新密码), else the LAST filled password box;
//            www. / port / path differences must NOT create duplicates)
//          - Expected: The bar shows "🔑 该站点已有条目，更新密码？" with an 更新 button;
//            confirming updates the entry in place (old password moves into its password history);
//            the CURRENT-password value must never be captured as the new password
//
// Step 21: Save prompt is fail-closed
//          - a) Lock the vault, then submit a login form
//            Expected: no save bar appears
//          - b) On the prompt bar, call click() on the buttons from devtools console
//            (synthetic event, isTrusted=false)
//            Expected: nothing happens — no save message is sent
//          - c) Click 忽略 or navigate away (pagehide)
//            Expected: prompt gone; pressing browser Back does not resurrect it or save anything
//          - d) Quit the Cipher desktop app so Native Messaging disconnects, then submit a login
//            Expected: save fails immediately with a disconnected error; after restarting Cipher,
//            NOTHING is auto-sent and no new entry appears — plaintext is never queued for retry
//
// Step 22: Theme follow — desktop dark → popup dark
//          - Switch the desktop app to a dark theme, reopen the extension popup
//          - Expected: popup renders in the dark mini-theme (dark ambient body, glass header)
//            with no light→dark flash on open, except possibly a brief correction flash
//            on the first open after a service worker restart (stale cache re-checks late)
//          - Quit the desktop app, reopen the popup
//          - Expected: popup falls back to the cached theme without blocking or error
//            (dark while the service worker stays warm; light after a service worker
//            restart resets the in-memory cache — the desktop app refreshes it on reconnect)
//
// Troubleshooting:
//   - If the 🔑 button does not appear, check that Cipher is running and unlocked
//   - If the popup shows "No entries", verify the vault has entries added
//   - If autofill fails, check the popup console for errors (F12 → Console)