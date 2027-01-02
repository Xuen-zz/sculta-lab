# Sculta Lab for macOS

This folder is an unsigned Mac app, version 0.4.1. It is not notarized and it is not code-signed. The packaged binaries are universal Mach-O files for Apple silicon and Intel Macs.

## Install

1. Download `sculta-lab-macos.zip` from the GitHub Releases page.
2. Unzip the archive. You should see a folder named `Sculta Lab` containing `Sculta Lab.app` and this README.
3. Drag `Sculta Lab.app` to Applications, or leave it in the unzipped folder.
4. Double-click `Sculta Lab.app` to launch it.

> **macOS 26 Gatekeeper note（重要）**：On macOS 26 and newer, **Control-click → Open (右键打开) no longer bypasses Gatekeeper** for unsigned apps. When macOS blocks the first launch, allow it via either method below:

### Option A: System Settings（系统设置）

1. Dismiss the first Gatekeeper prompt.
2. Open **System Settings → Privacy & Security**（**系统设置 > 隐私与安全性**）.
3. Scroll to the `Sculta Lab` blocked message and click **Open Anyway**（**仍要打开**）, then confirm **Open**.

### Option B: Terminal（终端移除隔离属性）

Run the command matching where you placed `Sculta Lab.app`:

- Inside the unzipped folder（解压目录内）：

```bash
xattr -dr com.apple.quarantine "Sculta Lab.app"
```

- After moving to Applications（移入应用程序后）：

```bash
xattr -dr com.apple.quarantine "/Applications/Sculta Lab.app"
```

Then double-click `Sculta Lab.app` again. The app window opens the viewer directly (it does not open Safari or another external browser).

## What the app does

- Starts the local viewer server and shows the Three.js viewer in the app window. The default address is `http://127.0.0.1:8765/`. If that port is an older viewer that does not match this app's version, commit, and working directory, the app starts this viewer on a free port. The page shows the connected version.
- Opens a model you choose: drag in a `.sculta` or `.glb`, use Open File for `.sculta`, `.glb`, or `.gltf`, or click an item under `models/` or `logs/runs/`. Preview mode is the default. Engineering mode shows the script and detailed checks.
- **Update** pulls `https://github.com/Xuen-zz/sculta-lab` at the latest `v*` release tag. It replaces the viewer page and the model scripts that came from that tag. It keeps model folders you added yourself. It does not replace the compiled viewer, `game-sculta`, Sculta engine, or `sculta.wasm`; install a newer app package for those.

On first launch the app copies its files to `~/Library/Application Support/Sculta Lab/lab`. A later app package refresh keeps user model folders that are not part of the new package.

## Use `game-sculta`

After the app has been opened once:

```bash
"$HOME/Library/Application Support/Sculta Lab/lab/bin/game-sculta" --help
```

An agent should work from that `lab` folder and read its `AGENTS.md` first. A model is done only when `build` has no `blocking_errors` and `verify` exits 0:

```bash
cd "$HOME/Library/Application Support/Sculta Lab/lab"
./bin/game-sculta build <script_path> --name <asset_name> --out <output_dir> --json &&
./bin/game-sculta verify <output_dir>
```

Quit **Sculta Lab** to close the window and stop the local server.
