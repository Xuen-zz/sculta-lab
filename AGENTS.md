# 给后续智能体的说明

本仓库用来测试 Sculta：一个面向智能体的纯 Rust 三维建模引擎，定位接近无界面的 Blender 核心。用户之后可能会让智能体在这里用 Sculta 建模。先按本文把引擎编译并跑通，再开始建模。完整语言和命令表以钉住的上游文档为准，不要把本文当成命令手册。

## 技术栈

- 建模核心的 CLI、MCP 和 WASM 保持纯 Rust。核心体积目标是不超过 5MB。现在不要加入 UV 或 LOD 库。
- 查看器和参数控制是网页，使用 Three.js。用户打开的是这个网页，不是原生窗口。
- 建模核心编成 WASM 后，浏览器直接运行引擎。本仓库的 Rust 进程负责本地服务、智能体 HTTP 接口、装配辅助改写和连通性检查。
- 多轮视觉复查和智能体编排可以用 TypeScript 或 Python。不要在应用里再放一个模型，也不要索取 API 密钥。
- 路线图见 [`ROADMAP.md`](ROADMAP.md)。

## 上游只读

- 本仓库：`https://github.com/Xuen-zz/sculta-lab`
- 引擎源码：子模块 `vendor/sculta`，来自 `https://github.com/Xuen-zz/sculta-game`，分支 `game-engine-v0.2`
- 钉住的提交：`b95dde2a4e5e3784c9392564f20f1a369ab01041`（记录在 `vendor/SCULTA_PIN.md` 和子模块指针里）。该提交包含引擎提交 `cf1f5f27bb6e70d99ae9093251c5fd548e992177`
- 上游仍是 `https://github.com/wrong-nebula/sculta`。不要向 `wrong-nebula/sculta` 推送，不要改子模块里的源码。
- 不要使用名称相近的 `https://github.com/ndbs-prj/sculta`。

## 外部智能体一次构建

项目自己的代码用 Rust。外部智能体的建模规则、坐标和示例脚本见 [`AGENT_GUIDE.md`](AGENT_GUIDE.md)。

先编译钉住的引擎，再编译本仓库的 `game-sculta`：

```bash
git submodule update --init --recursive
(cd vendor/sculta && cargo build --release --locked)
cargo build --release --workspace
```

一次构建会执行脚本、做几何检查、导出 `model.glb`、渲染 `four_view.png`，并写运行记录：

```bash
./target/release/game-sculta build <script_path> --name <asset_name> --out <output_dir> --json
```

带 `--json` 时，标准输出只有 JSON 回执，调试日志在标准错误。每次构建写入 `logs/runs/<YYYYMMDD_HHMMSS>_<asset_name>/`，其中有 `script.txt`、`result.json`、`four_view.png` 和 `model.glb`。时间戳用机器时钟，本环境是 UTC。

MCP：

```bash
./target/release/game-sculta mcp --root .
```

工具名是 `build_game_asset`。输入为 snake_case 的 `name`、类别 `category`、完整 `script`，以及默认 `false` 的 `allow_multi_part`。它和命令行走同一条构建路径，并在可以时返回四视图 PNG。

钉住引擎的场景是右手系、Z 向上、前方为 `-Y`，默认单位是米。本仓库的游戏脚本使用 `units("mm")`。

## 获取源码并编译

需要 Rust 1.82 或更新版本。当前钉住版本是 Sculta `0.6.0`。

```bash
git submodule update --init --recursive
git -C vendor/sculta rev-parse HEAD
# 必须输出 b95dde2a4e5e3784c9392564f20f1a369ab01041

cd vendor/sculta
cargo build --release --locked
```

编译产物：

- `vendor/sculta/target/release/sculta`：命令行
- `vendor/sculta/target/release/sculta-mcp`：标准输入输出上的 MCP 服务

默认 `cargo build --release` 只编译工作区默认成员，已经包含上面两个程序。不必先装 npm 包。本仓库以从源码编译为准，这样测试的是钉住的提交。

确认程序能跑：

```bash
./vendor/sculta/target/release/sculta --version
# sculta 0.6.0

./vendor/sculta/target/release/sculta spec | head
```

从仓库根目录做一次最小建模检查（路径按你的当前目录调整）：

```bash
mkdir -p /tmp/sculta-check
cat > /tmp/sculta-check/box.sculta <<'EOF'
units("mm")
part = box(40, 20, 4, z0=0)
EOF
./vendor/sculta/target/release/sculta eval --strict --out /tmp/sculta-check/box.glb --render /tmp/sculta-check/box.png /tmp/sculta-check/box.sculta
```

成功时标准输出以 `OK` 开头，并写出 `.glb` 和 `.png`。

MCP 服务：

```bash
./vendor/sculta/target/release/sculta-mcp --root /workspace --log /tmp/sculta-mcp.jsonl
```

`--root` 把读写限制在项目目录内。`--log` 可选，写入 JSONL 会话日志。工具名是 `eval`、`inspect`、`tx`、`export`。协议是按行分隔的 JSON-RPC 2.0。多部件脚本导出或渲染时加上 `scene: true`（命令行是 `--scene`），否则只处理最后一个部件。

命令行最小用法：

```bash
./vendor/sculta/target/release/sculta spec
./vendor/sculta/target/release/sculta eval --strict --scene --out models/<任务>/exports/scene.glb --render models/<任务>/exports/preview.png models/<任务>/model.sculta
./vendor/sculta/target/release/sculta inspect models/<任务>/exports/scene.glb
```

## 建模工作放在哪里

每个任务一个目录：`models/<任务名>/`。

| 路径 | 作用 |
| --- | --- |
| `models/<任务名>/model.sculta` | 主脚本。这是场景的源。 |
| `models/<任务名>/notes.md` | 尺寸、单位、约束和验收（需要时再写） |
| `models/<任务名>/exports/` | 生成的网格、图纸和预览。本地查看用，不提交。 |
| 脚本 `load()` 用到的外来网格 | 放在同一任务目录，并提交。它们是输入。 |

用 MCP 逐步改模型时，结束前把能重建当前结果的完整脚本写回 `model.sculta`。MCP 里的检查点和撤销只存在于这一次进程，进程退出后不能从内存恢复。

先读语言摘要：运行 `sculta spec`。进阶主题用 `sculta spec --topic <name>`。完整说明在上游：

- `vendor/sculta/AGENTS.md`
- `vendor/sculta/docs/reference/cli.md`
- `vendor/sculta/docs/reference/apis.md`
- `vendor/sculta/docs/reference/language-and-formats.md`
- `vendor/sculta/skills/sculta/SKILL.md`

## 智能体控制查看器

不要在查看器里再放一个模型，也不要设置或索取 API 密钥。建模由你直接调用本机 HTTP 接口完成。网页只负责显示。

先编译 WASM，再在仓库根目录启动查看器，并保持进程运行：

```bash
rustup target add wasm32-unknown-unknown
(cd vendor/sculta && RUSTFLAGS="-C target-feature=+simd128" cargo build --locked --profile wasm-release --target wasm32-unknown-unknown -p sculta-wasm)
cargo run -p sculta-viewer --release
```

默认地址是 `http://127.0.0.1:8765`。接口：

| 方法 | 路径 | 作用 |
| --- | --- | --- |
| `GET` | `/agent/state` | 当前脚本、inspect 文本、三角面数、顶点数、漂浮壳体警告、参数、上次面拾取选择器 |
| `GET` | `/agent/script` | 当前 `.sculta` 脚本 |
| `GET` | `/agent/selector` | 上次面拾取选择器 |
| `POST` | `/agent/selector` | 写入选择器。页面点选面时也会调用 |
| `POST` | `/agent/script` | 载入或替换脚本并重新计算。JSON 用 `path`（仓库内相对路径）或 `script` |
| `POST` | `/agent/recompute` | 按当前脚本重新计算 |
| `POST` | `/agent/param` | 修改一个顶部数值参数并重新计算。JSON：`{"name":"w","value":148}` |
| `POST` | `/agent/render` | 渲染前视、右视、顶视、ISO。可传 `{"views":["front","right","top","iso"]}` |
| `GET` | `/agent/view/front.png` | 以及 `right`、`top`、`iso`。没有缓存时现场渲染 |

载入复古相机、改宽度、重新计算并取四视图：

```bash
curl -s http://127.0.0.1:8765/agent/state
curl -s -X POST http://127.0.0.1:8765/agent/script -H 'Content-Type: application/json' -d '{"path":"models/vintage-camera/model.sculta"}'
curl -s -X POST http://127.0.0.1:8765/agent/param -H 'Content-Type: application/json' -d '{"name":"w","value":148}'
curl -s -X POST http://127.0.0.1:8765/agent/recompute
curl -s -X POST http://127.0.0.1:8765/agent/render -H 'Content-Type: application/json' -d '{"views":["front","right","top","iso"]}'
curl -s -o /tmp/camera-front.png http://127.0.0.1:8765/agent/view/front.png
curl -s -o /tmp/camera-right.png http://127.0.0.1:8765/agent/view/right.png
curl -s -o /tmp/camera-top.png http://127.0.0.1:8765/agent/view/top.png
curl -s -o /tmp/camera-iso.png http://127.0.0.1:8765/agent/view/iso.png
curl -s http://127.0.0.1:8765/agent/script
curl -s http://127.0.0.1:8765/agent/selector
```

`path` 必须是仓库内相对路径，不能包含 `..`。inspect 失败时接口返回错误，页面仍保留上一份通过的模型。改参数、替换脚本或重新计算后，`revision` 会增加，查看页会刷新。先看 inspect 文本、面数和漂浮警告，再取四视图判断外形。

## Git 策略

需要版本管理，但提交的是配方，不是导出网格。

Sculta 没有单独的可编辑场景工程文件。场景由 `.sculta` 文本脚本生成。脚本很短：上游夹具大约几十到几百字节，稍复杂的例子大约 1–2 KB。导出物是派生产物：小零件的 `.glb` 大约 25 KB，预览 PNG 大约 15–35 KB，尺寸图 SVG 大约 70 KB；面数上去以后 STEP 等文件可以到数 MB。同一脚本重复导出，测试和本仓库的抽查都得到相同的 `.glb` 字节。把网格提交进 git 会让历史膨胀，而且 diff 看不出建模意图。

因此：

1. **提交** `.sculta` 脚本、任务说明，以及无法再生成的导入资源。
2. **不要提交** `exports/`、预览图、`.glb` / `.stl` / `.3mf` / `.step` / `.obj` / `.svg` 等导出，以及 `*.jsonl` 会话日志。这些文件由 `.gitignore` 排除。
3. **回放建模历史**靠重新运行已提交的脚本：`sculta eval --strict --scene ... model.sculta`。MCP 日志可以事后核对某次会话调用过什么，但它记录的是工具参数和观察文本，不是场景源，所以默认不进仓库。
4. 只有用户明确要求把某一份交付文件留在仓库里时，再对该路径取消忽略并单独提交。默认交付物是脚本，需要网格时在本地重新导出。
5. 不要把 `vendor/sculta/target/` 或本仓库的编译产物提交进来。

## 不要做的事

- 不要修改、提交或推送 `vendor/sculta` 里的上游代码。需要更新引擎版本时，只改子模块指针和 `vendor/SCULTA_PIN.md`，并重新编译确认。
- 不要把建模核心的 CLI、MCP 或 WASM 改成非 Rust 实现。查看器页面使用 Three.js。多轮视觉复查和智能体编排可以用 TypeScript 或 Python。本地 Rust 进程只做服务和桥接。
- 不要加入 UV 或 LOD 库。
- 不要把生成网格当成唯一源。脚本丢了就无法可靠改尺寸、改孔位或回放历史。
- 不要把上游 README、语言规范和基准报告整段复制进本仓库。需要细节时直接读 `vendor/sculta` 里的文档。
