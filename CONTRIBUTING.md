# Contributing to ScreenShot

Open an issue with the Windows version, display scaling, monitor layout, reproduction steps and expected result. Use a blank test window for screenshots and remove private information before posting.

## Local checks

Follow the [Windows build instructions](README.md#build-on-windows-x64). Run these checks in an interactive Windows desktop session. The tests exercise Win32 windows, desktop capture and clipboard access.

```powershell
cargo fmt --check
cargo clippy --locked --all-targets --release -- -D warnings
cargo test --locked --release
```

## Manual checks for UI changes

Quit any running copy from its tray menu before testing another build. Launching a second instance requests a capture from the first.

- Start with `--tray`, press Ctrl + Print Screen and resize the region from a corner.
- Draw two arrows and two notes. Edit an existing note and move its pointer.
- Check undo and redo. Copy into Paint and save a PNG. Verify the annotations and dimensions, and check that no editing controls appear in either output.
- Trigger another capture from the tray and cancel it.

Keep changes focused. Include relevant test results with a pull request. Keep executables and local test captures out of commits. If dependencies change, review `Cargo.lock` and update [third-party notices](THIRD_PARTY_NOTICES.md).
