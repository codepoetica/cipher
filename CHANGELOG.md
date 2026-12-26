# 更新日志

## 0.1.0 — 2026-08-05

### 新增
- 密码泄露检测（HIBP）：健康检查新增泄露密码检测，使用 k-anonymity API 不泄露完整密码
- Chrome CSV 导入：直接导入 Chrome 导出的密码文件，自动识别字段映射
- Touch ID 自动弹出：解锁页聚焦时自动弹出生物识别验证

### 修复
- Touch ID 支持：替换 security-framework 为 objc2 直调 LocalAuthentication 框架
- 健康检查卡死：reqwest blocking 改为 async，避免阻塞 UI 线程
- 隐私遮罩误触发：Touch ID 验证期间不触发失焦遮罩
- 长域名截断：条目卡片域名过长时自动省略号，不遮盖操作按钮
- 托盘恢复窗口：主线程调度确保点击托盘图标可恢复窗口

### 优化
- 密码泄露检测异步运行：健康面板先展示本地检查结果，再异步加载泄露数据