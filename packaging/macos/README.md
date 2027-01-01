# Sculta Lab for macOS

This folder is an unsigned Mac app. It is not notarized and it is not code-signed. The packaged binaries are universal Mach-O files for Apple silicon and Intel Macs.

## What is inside

- `Sculta Lab.app` starts the local viewer server on `http://127.0.0.1:8765/` and shows the Three.js viewer in the app's own window.
- The project UI is that web page, hosted in a macOS web view. Launching the app does not open Safari or another external browser.
- The app bundle includes:
  - the local viewer server (`sculta-viewer`)
  - the web viewer files
  - `sculta.wasm` (the pinned Sculta engine compiled to WebAssembly)
  - the pinned native Sculta engine (`sculta`)
  - `game-sculta`

On first launch the app copies its files to `~/Library/Application Support/Sculta Lab/lab` so `game-sculta` can write run logs.

## Open the unsigned app

macOS Gatekeeper blocks unsigned apps until you allow them.

1. Unzip this archive.
2. Control-click `Sculta Lab.app`, then choose **Open**.
3. In the dialog, choose **Open** again.

If macOS still refuses:

1. Open **System Settings → Privacy & Security**.
2. Find the message that `Sculta Lab` was blocked, then choose **Open Anyway**.
3. Confirm **Open**.

If the app is still quarantined after download, you can also run:

```bash
xattr -dr com.apple.quarantine "Sculta Lab.app"
```

Then open the app again.

## Use `game-sculta`

After the app has been opened once:

```bash
"$HOME/Library/Application Support/Sculta Lab/lab/bin/game-sculta" --help
```

The viewer stays in the Sculta Lab window while the app is running. Quit **Sculta Lab** to close the window and stop the local server.
