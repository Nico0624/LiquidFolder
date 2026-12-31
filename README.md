# DesktopBubbles 简体中文版

Windows 11 上的 **iPhone 风格桌面应用文件夹**：把快捷方式收进圆角毛玻璃「泡泡」，收起时直接显示 2×2 / 1:1 图标预览，点开选应用，鼠标离开可自动合上。支持 Liquid Glass / 磨砂 / 清透、多页翻页、长按抖动排序。

本项目是 [Hendrik4K/DesktopBubbles](https://github.com/Hendrik4K/DesktopBubbles)（MIT）的**简体中文汉化版**，基于 v26.12.30 源码，完整翻译了 267 条界面文案与 29 条带参数提示，并加入中/英一键切换。

## 下载与运行

- 在 **Releases** 下载已编译的便携版 `DesktopBubbles-zh-CN.zip`（免安装，无需管理员权限），解压后运行 `DesktopBubbles.exe`
- 数据保存在 exe 同目录的 `data\`（便携模式），不会动你的程序文件
- 卸载前请先到「设置 → 启动与桌面 → 将快捷方式放回桌面」

## 从源码编译

需要 Windows 11 x64、Rust `stable-x86_64-pc-windows-gnullvm` 以及 llvm-mingw（UCRT, x86_64）加入 PATH：

```powershell
.\Build.ps1 -NoZip
```

生成的 exe 在 `target\release\DesktopBubbles.exe`。

## 语言切换

- 简体中文系统默认中文
- 点设置窗口右上角的「English」切英文，英文界面点「简体中文」切回
- 配置保存在 `data\groups.json` 的 `Settings.Language`（`"zh"` / `"en"` / `"de"`）

## 汉化实现

| 文件 | 改动 |
|---|---|
| `src/core/zh.rs` | 简体中文文案表（267 条 `t()` + 29 条 `tr!` 模板） |
| `src/core/loc.rs` | 三语状态、中文查表、`format_zh` |
| `src/lib.rs` | `tr!` 宏支持中文模板 |
| `src/infra/store.rs` | 允许 `"zh"` 语言值持久化 |
| `src/ui/settings.rs` | 中/英切换按钮、自绘中文旗图标 |
| `src/core/mod.rs` | 注册 `zh` 模块 |

## 许可与致谢

- 源码遵循 **MIT License**，版权归原作者 Hendrik4K 及本汉化版贡献者，详见 `LICENSE`
- 本项目不包含上游的官方 Logo、演示 GIF 与桌面截图（上游明确将其排除在 MIT 许可之外）；`assets\` 中的图标为本汉化版自绘
- 界面文案翻译基于上游英文原文，未改动任何功能逻辑
