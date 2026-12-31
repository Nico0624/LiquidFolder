# DesktopBubbles 简体中文版

Windows 11 上的 **iPhone 风格桌面应用文件夹**：把快捷方式收进圆角毛玻璃「泡泡」，收起时直接显示 2×2 / 1:1 图标预览，点开选应用，鼠标离开可自动合上。支持 Liquid Glass / 磨砂 / 清透、多页翻页、长按抖动排序。

## 本汉化版的增强

- **图标下方显示原名**：展开文件夹后每个图标下方显示快捷方式原本的名字（过长自动省略）
- **Windows 原生文件右键菜单**：在图标上右键即可使用系统菜单（打开、打开文件所在的位置、以管理员身份运行、复制文件地址、压缩、剪切 / 复制 / 删除 / 重命名 / 属性等）；`Shift + 右键` 或点空白处仍打开本应用自己的菜单
- **Win11 系统字体**：名称使用 `Microsoft YaHei UI`（中文）与 `Segoe UI Variable Text`（英文），缺失时回退到 `Segoe UI`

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
| `src/ui/flyout.rs` | 图标下方显示原名、右键调用原生菜单、菜单消息转发 |
| `src/win/shellmenu.rs` | 新增：`IContextMenu3` 原生 Shell 文件菜单封装 |
| `src/win/gfx.rs` | 新增 Win11 系统字体选择 `label_font`（微软雅黑 UI / Segoe UI Variable） |
| `src/app.rs`、`src/core/model.rs` | 托管条目安全重命名、`entry_mut` |

## 许可与致谢

- 源码遵循 **MIT License**，版权归原作者 Hendrik4K 及本汉化版贡献者，详见 `LICENSE`
- 本项目不包含上游的官方 Logo、演示 GIF 与桌面截图（上游明确将其排除在 MIT 许可之外）；`assets\` 中的图标为本汉化版自绘
- 界面文案翻译基于上游英文原文，未改动任何功能逻辑
