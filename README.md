# ScreenShot

[简体中文](docs/README.zh-CN.md)

ScreenShot is a small Windows tray app written in Rust. Press **Ctrl + Print Screen**, drag a rectangle, draw an arrow, then press **Ctrl + C** to paste the annotated image into a chat or document.

![A selected region with a red arrow, an editable note and a three-button toolbar](docs/preview.png)

## Capture and annotate

1. Run `ScreenShot.exe` to start a capture. Drag to select a region. Drag a corner to resize it.
2. Draw as many arrows as you need. Choose **Note** to drag from the point you want to highlight toward the opposite corner of a text bubble. Type directly in the bubble.
3. Press **Esc** to switch from drawing to selection. Drag an arrow or note to move it. Drag an arrow endpoint, a note corner or its pointer to adjust it. Double-click a note to edit the text.
4. Copy the result or save a PNG. The toolbar and selection handles stay out of the image. The app returns to the tray.

Right-click the arrow or note button to choose its color. The tray menu and system messages are in Chinese.

| Shortcut | Action |
| --- | --- |
| Ctrl + Print Screen | Start a capture while the app is running |
| Ctrl + C | Copy the annotated region as an image |
| Ctrl + S | Save a PNG, also available from the toolbar |
| Ctrl + Z / Ctrl + Y | Undo / redo annotation and region changes |
| Enter / Shift + Enter | Finish a note / insert a line break |
| Esc | Leave the drawing tool, then cancel the capture from selection mode. When editing an existing note, cancel the edit first. |

## Run at sign-in

Run `ScreenShot.exe --tray` to start in the background. To enable this for your Windows account, press **Win + R**, open `shell:startup` and create a shortcut to the executable with `--tray` after the quoted path. Remove the shortcut to disable it. For Start menu search, add a separate shortcut without arguments in `shell:programs`.

Left-click the tray icon to capture. Right-click and choose **退出** to quit. If another app owns the hotkey, release it and restart ScreenShot.

Screenshots are processed locally. Copying puts the image on the Windows clipboard. Saving writes a PNG to the location you choose.

## Build on Windows x64

Install [Rust](https://rustup.rs/) with the MSVC toolchain, Visual Studio Build Tools with Desktop development with C++, and the Windows SDK. In PowerShell, run the following commands from the repository root.

```powershell
cargo build --release --locked
.\target\release\ScreenShot.exe --tray
```

For a single EXE with the C runtime linked statically, run this in a fresh PowerShell session.

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --release --locked --target x86_64-pc-windows-msvc
```

The portable executable is `target\x86_64-pc-windows-msvc\release\ScreenShot.exe`. Keep it in a stable location if you use shortcuts. Build outputs are excluded from Git.

## Development and licensing

See [CONTRIBUTING.md](CONTRIBUTING.md) for checks and manual tests. ScreenShot uses the [MIT License](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md) for dependency licenses.
