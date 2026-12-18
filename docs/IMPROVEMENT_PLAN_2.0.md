# Takt 2.0.0（GPUI Kit）后续改进与打磨规划

> 参考项目：[l0ng-ai/tty7](https://github.com/l0ng-ai/tty7)（Apache-2.0，纯 Rust + GPUI + `alacritty_terminal` + `russh`）

---

## 1. 借鉴边界（保持 Takt 极简定位）

`tty7` 的常驻 daemon、CLI、Agent 感知与 SFTP 不在 Takt 需求范围内（遵守 `AGENTS.md` 需求冻结）。只借鉴其在 **GPUI + `alacritty_terminal`** 上的 4 项工程实践：
1. **`terminal/input.rs`**：Windows/GPUI 下的键盘与 IME 路由（避免英文直输、Shift 标点、控制键与微软拼音之间漏键或双发）。
2. **`terminal/size.rs` + `ui/rounding.rs`**：物理像素取整与单元格度量（消除 HiDPI 下背景 1px 缝隙与文字发虚）。
3. **`terminal/element/` + `terminal/boxdraw.rs`**：行级 `ShapedLine` 缓存与盒绘字符精确绘制。
4. **`ui/tab_strip.rs` + `ui/keymap.rs`**：标签栏滚动/截断与焦点上下文分层隔离。

---

## 2. 分阶段改进计划

### Phase 1 · 止血修 Bug（最高优先级）
- [x] **根治 Header 按钮点击无效**：`TitleBar` 将整个子区域标记为 `WindowControlArea::Drag`，Windows `WM_NCHITTEST` 将其当成标题栏拖拽吞掉点击。改为自建 `40px` 顶栏，交互区（地址栏、标签、工具按钮）与拖拽空白区彻底分离，窗口三键保留原生 `WindowControlArea::Min/Max/Close`（维持 Win11 Snap 布局）。
- [x] **修复块状光标在行尾空位消失**：`element.rs` 的 `paint_cursor` 在 `CursorStyle::Block` 下补全实心光标绘制（当光标格不在非空 cell 或为空格时兜底渲染）。
- [x] **修复标签关闭后的订阅堆积**：将 `TerminalView` 订阅挂载到 `TabSession` 生命周期，关标签时自动释放。
- [x] **修复地址栏下拉坐标与交互**：对齐到 `40px` 顶栏地址栏正下方，优化焦点与 `↑`/`↓`/`Enter`/`Esc` 处理。
- [ ] **校准键盘 + IME 输入链路**（对照 `tty7/terminal/input.rs` 逐项验证英文、标点、控制键与微软拼音）。

### Phase 2 · 终端渲染与事件驱动升级
- [ ] 引入物理像素取整与按行 `ShapedLine` 缓存（以 `term_generation()` 与尺寸失效），降低刷屏和 9 格平铺 CPU。
- [ ] 盒绘字符（`─│┌┐└┘`）精确绘制与 CJK 宽字符对齐微调。
- [ ] 关闭“右键直接粘贴”时弹出 GPUI 原生右键菜单（复制/粘贴/清屏/搜索）；支持可拖拽滚动条。
- [ ] 将 `TaktApp` 120ms 轮询替换为事件驱动唤醒，消除状态栏与 Lua 确认延迟。

### Phase 3 · 深度 UI/UX 打磨
- [x] 顶栏放宽至 `40px`，工具区与窗口三键之间加入垂直分隔线，提升呼吸感与对齐精度。
- [x] 调和欢迎页主按钮与暗色画布的视觉对比（柔和冷青主强调，不再刺眼纯白），提升整体暗色协调度。
- [ ] 命令抽屉与连接编辑页补齐“未保存改动时关闭二次确认”。
- [ ] 标签页补齐完整 `user@host:port` Tooltip 与切换自动滚入可见；平铺窗格支持双击放大。

### Phase 4 · 体积瘦身与 CI 发布
- [ ] 用 `icon_assets!` + `Assets` 替换全量 `AllAssets`，仅嵌入实际用到的 ~25 个 Lucide 图标，减小 exe 体积。
- [ ] 实测 Release 体积与 200×60 刷屏性能。
- [ ] 落地 Windows MSVC 构建（先测 CNB `cargo-xwin`，不行切 GitHub Actions `windows-latest`）。
- [ ] 同步更新 `SPEC.md` 与 `README.md`。
