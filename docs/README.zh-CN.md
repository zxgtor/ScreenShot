# ScreenShot

[English](../README.md)

ScreenShot 是用 Rust 编写的 Windows 托盘截图工具。按 **Ctrl + Print Screen** 框选区域，画箭头或添加文字气泡，再按 **Ctrl + C**，就可以把截图粘贴到聊天窗口或文档里。

![截图选区、红色箭头、文字气泡和顶部工具栏](preview.png)

## 使用方法

1. 双击 `ScreenShot.exe` 开始截图。拖动鼠标框选区域，拖动四角调整大小。
2. 框选后默认启用箭头工具，可以连续画多支箭头。选择 **Note** 后，从要指向的位置拖出气泡，直接在框内输入文字。右键单击工具图标可分别选色。
3. 按 **Esc** 回到选择模式。拖动标注可移动整个对象，拖动箭头两端、气泡四角或尖角可以调整形状和指向。双击已有气泡可修改文字。
4. 点击保存图标或使用快捷键导出。图片不包含工具栏、选区边框和控制点。复制或保存成功后程序回到托盘待命。

| 快捷键 | 功能 |
| --- | --- |
| Ctrl + Print Screen | 程序运行时开始截图 |
| Ctrl + C | 将带标注的图片复制到剪贴板 |
| Ctrl + S | 另存为 PNG |
| Ctrl + Z / Ctrl + Y | 撤销或重做标注及选区修改 |
| Enter / Shift + Enter | 确认文字或换行 |
| Esc | 退出绘制工具，选择模式下再按一次取消截图。修改已有文字时先取消本次编辑。 |

截图在本机处理。复制会替换 Windows 剪贴板中的内容，保存时由你选择文件位置。

## 托盘与登录启动

运行 `ScreenShot.exe --tray` 可直接在后台待命。左键单击托盘图标开始截图，右键选择“退出”完全关闭程序。若快捷键被其他工具占用，请先释放快捷键，再重启 ScreenShot。

需要登录后自动启动时，按 **Win + R** 打开 `shell:startup`，创建指向程序的快捷方式，在目标路径的引号后加上空格和 `--tray`。删除此快捷方式即可取消自动启动。需要开始菜单搜索时，在 `shell:programs` 中另建一个不带参数的快捷方式。

## 从源码构建

在 Windows x64 上安装 [Rust](https://rustup.rs/) 的 MSVC 工具链、Visual Studio Build Tools 的 C++ 桌面开发组件和 Windows SDK。在项目根目录打开 PowerShell。

```powershell
cargo build --release --locked
.\target\release\ScreenShot.exe --tray
```

要生成静态链接 C 运行库的单文件便携版，在新的 PowerShell 窗口运行以下命令。

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --release --locked --target x86_64-pc-windows-msvc
```

便携版位于 `target\x86_64-pc-windows-msvc\release\ScreenShot.exe`。快捷方式指向固定路径，移动程序后需要更新快捷方式。

项目采用 [MIT 许可证](../LICENSE)。另见[第三方许可声明](../THIRD_PARTY_NOTICES.md)和[贡献指南](../CONTRIBUTING.md)。
