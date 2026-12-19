# Prebuilt D3D11 Shaders

本目录存放供 CNB Linux 交叉编译（`cargo xwin build --release --target x86_64-pc-windows-msvc`）使用的预编译 D3D11 HLSL 着色器（`.cso`），由 `.cnb.yml` 通过 `GPUI_SHADERS_DIR="$PWD/shaders"` 注入。

## 对应依赖版本

- `gpui-kit`: `1.0.0`
- `gpui` / `gpui_renderer_d3d11`: `0.3.0`

## 升级说明

每次升级 `gpui-kit` 或 `gpui_renderer_d3d11` 时，若上游修改了 D3D11 HLSL 着色器源码，必须在安装了 Windows SDK（含 `fxc.exe`）的 Windows 环境中执行一次 `cargo build --release`，并从 `target/release/build/gpui_renderer_d3d11-*/out/` 中重新提取全部 `.cso` 文件覆盖本目录。
