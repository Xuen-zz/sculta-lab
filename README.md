# Sculta 试验仓库

本仓库用来测试 Sculta（面向智能体的 Rust 三维建模引擎），之后也可能让智能体用它建模。

**建模核心的 CLI、MCP 和 WASM 保持纯 Rust，核心体积目标不超过 5MB。** 现在不要加入 UV 或 LOD 库。查看器和参数控制是 Three.js 网页。建模核心编成 WASM 后在浏览器里运行。本仓库的 Rust 进程提供本地服务、智能体 HTTP 接口、装配辅助改写和连通性检查。多轮视觉复查和智能体编排可以用 TypeScript 或 Python。不要在应用里再放一个模型。

项目仓库：https://github.com/Xuen-zz/sculta-lab

- 给后续智能体的操作说明：[`AGENTS.md`](AGENTS.md)
- 查看器路线图：[`ROADMAP.md`](ROADMAP.md)
- 外部智能体建模与一次构建：[`AGENT_GUIDE.md`](AGENT_GUIDE.md)
- 钉住的上游版本：[`vendor/SCULTA_PIN.md`](vendor/SCULTA_PIN.md)
- 建模任务目录：[`models/`](models/README.md)
- 网页查看器：[`viewer/`](viewer/README.md)

外部智能体用本仓库的 Rust 命令做一次完整构建（先编译钉住的引擎和 `game-sculta`）：

```bash
git submodule update --init --recursive
(cd vendor/sculta && cargo build --release --locked)
cargo build --release -p game-sculta
./target/release/game-sculta build models/sci-fi-smg/model.sculta --name sci_fi_smg --out /tmp/sci_fi_smg --json --category weapon
```

构建后运行 `./target/release/game-sculta verify /tmp/sci_fi_smg`。`blocking_errors` 为空且 `verify` 通过才算完成，规则见 [`AGENTS.md`](AGENTS.md)。

`--json` 时标准输出只有 JSON 回执。每次构建还会写入 `logs/runs/<时间戳>_<名称>/`。MCP 工具名是 `build_game_asset`，服务命令是 `./target/release/game-sculta mcp --root .`。

在 macOS 上打包未签名的 `Sculta Lab.app`：先编译钉住的引擎和 WASM，再运行 [`packaging/macos/build.sh`](packaging/macos/build.sh)。启动后，Three.js 查看器显示在应用自己的窗口里。该应用未做公证，也未做代码签名。

> **macOS 26 首次打开说明（Gatekeeper）**：在 macOS 26 上，仅靠右键点击「打开」已无法绕过未签名应用的拦截。首次打开提示被阻止后，请任选以下方式放行：
> 1. 打开 **系统设置 > 隐私与安全性**，在底部找到 `Sculta Lab` 的拦截提示并点击 **仍要打开**；
> 2. 或在终端移除隔离属性：
>    - 解压目录内：`xattr -dr com.apple.quarantine "Sculta Lab.app"`
>    - 移入应用程序后：`xattr -dr com.apple.quarantine "/Applications/Sculta Lab.app"`

本仓库的引擎子模块来自 [Xuen-zz/sculta-game](https://github.com/Xuen-zz/sculta-game) 的 `game-engine-v0.4`（标签 `v0.4.1`），钉住提交见 [`vendor/SCULTA_PIN.md`](vendor/SCULTA_PIN.md)。上游 Sculta 在 [wrong-nebula/sculta](https://github.com/wrong-nebula/sculta)，只读。不要向 `wrong-nebula/sculta` 推送。

## 运行查看器

先按 [`AGENTS.md`](AGENTS.md) 编译钉住的 Sculta，并编译 WASM：

```bash
git submodule update --init --recursive
(cd vendor/sculta && cargo build --release --locked)
rustup target add wasm32-unknown-unknown
(cd vendor/sculta && RUSTFLAGS="-C target-feature=+simd128" cargo build --locked --profile wasm-release --target wasm32-unknown-unknown -p sculta-wasm)
cargo run -p sculta-viewer --release
```

然后打开 http://127.0.0.1:8765/ 。页面显示复古相机，可环绕、缩放和平移。浏览器加载 `/sculta.wasm` 并导出场景。页面显示顶部数值参数滑条，单击面后给出可复制的语义选择器。Rust 服务处理装配辅助，并报告未声明的漂浮壳体。智能体通过本机 HTTP 接口控制建模。底部时间线可查看各轮四视图。命令见 [`AGENTS.md`](AGENTS.md)。
