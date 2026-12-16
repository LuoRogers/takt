# UI 组件与样式约定

界面代码统一使用 `src/ui/theme.rs` 的色板，以及 `src/ui/widgets.rs` 的轻量组件；不引入额外框架或全局状态。

## 现有共享原语

- 色板：`ui/theme.rs` 的 `BG_*`、`SURFACE_ELEVATED`、`BORDER_*`、`DANGER_BG`、`TEXT_*`、`COLOR_*`。视图、窗口和控件不再从 `window::top_bar` 或 `terminal::codec` 导入颜色。
- 按钮：`primary_btn`、`flat_button`、`ghost_btn`、`icon_btn`、`menu_item`、`toggle_switch`、`segmented_two`。只有确实不同的交互外观才保留专用按钮。
- 表单：`FormRow` 统一标签列宽、右对齐、间距和窄宽度下的堆叠；`TextField` 统一炭灰输入框、聚焦边框、提示文字、密码遮罩、字体和边距。
- 对齐：带行尾眼睛/文件夹图标的输入行先用 `field_width(ui)` 取得扣除 `FIELD_TRAILING_WIDTH` 后的外宽，再创建 `TextField`；所有行共用一个尾部列宽，因此输入框左右边缘一致。不要在各表单里自行减边距。
- 文件选择：`ui/file_picker.rs` 的 `FilePicker`，提供 `pick_file`、`pick_files`、`pick_folder`、`pick_lua_script`；`poll()` 返回 `PickResult`，`is_pending()` 用于屏蔽重复触发。
- 提示/分隔：`hairline_h`、`hairline_v`、`badge_pill`、`kbd_chip`、`pulse_alpha`。

## 使用规则

1. 新表单优先使用 `FormRow` 和 `TextField`。标签宽度按所在表单选择（设置页 96px、连接页 72px、命令编辑器 40px），不要复制标签/边框布局。
2. 输入框的 `width` 是包含外框边距的外宽。需要与有图标的行对齐时使用 `field_width(ui)`；没有图标的普通行如不需要对齐尾部占位，可直接使用可用宽度。
3. 异步文件选择只通过 `FilePicker`，不要在视图模块里重复 `std::thread::spawn` + `mpsc::channel`。
4. 真正被第三个地方复用、或者承载明确不变量（对齐/宽度/键盘规则）的代码才提升为共享组件；只在单一画面使用的专用布局保留为私有 helper。
5. 保持 `views -> widgets -> theme` 的单向依赖：`theme.rs` 不依赖视图/控件模块，`widgets.rs` 不依赖 `window` / `views` / `commands`。

## 验证

- `widgets.rs` 的离屏 egui 测试验证有无尾部附件的表单行拥有同样的输入框左右边缘。
- 修改表单或按钮视觉后，至少运行 `cargo test --offline`、`cargo clippy --offline --all-targets -- -D warnings`、`cargo check --offline` 和 `cargo fmt --check`。
- 若改动涉及窗口布局，可临时用离屏 `egui::Context::run_ui` 读取控件 `Response::rect` 做几何检查，但不要提交临时的 audit 模块。
