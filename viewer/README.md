# Sculta 网页查看器

用户打开的是 Three.js 网页。参数滑条也在这个页面上。建模核心编成 WASM 后，浏览器直接计算脚本并导出 GLB。

Rust 进程只做本地服务：提供页面、智能体 HTTP 接口、装配辅助改写、连通性检查，以及 inspect 和四视图。它不再打开原生 three-d / egui 窗口。

## 运行

在仓库根目录：

```bash
git submodule update --init --recursive
(cd vendor/sculta && cargo build --release --locked)
rustup target add wasm32-unknown-unknown
(cd vendor/sculta && RUSTFLAGS="-C target-feature=+simd128" cargo build --locked --profile wasm-release --target wasm32-unknown-unknown -p sculta-wasm)
cargo run -p sculta-viewer --release
```

服务会调用 `vendor/sculta/target/release/sculta` 做 inspect、面映射和智能体四视图。也可以用环境变量 `SCULTA` 指向该二进制。浏览器从 `/sculta.wasm` 加载 `vendor/sculta/target/wasm32-unknown-unknown/wasm-release/sculta_wasm.wasm`。

打开 http://127.0.0.1:8765/ 。启动时不自动载入演示模型。把 `.sculta` 或 `.glb` 拖进窗口，或用“打开文件”选择 `.sculta`、`.glb`、`.gltf`。左侧资产列表按 `models/` 和 `logs/runs/` 分组，最新的运行记录在前，点击即载入。预览模式是默认界面；工程模式显示脚本和详细检查。左键拖拽环绕，滚轮缩放，右键拖拽平移。可用环境变量 `SCULTA_VIEWER_ADDR` 改监听地址，默认 `127.0.0.1:8765`。

Phase 2：左侧滑条对应脚本顶部的数值变量。拖动后 50ms 防抖，再由服务重新计算，页面再用浏览器里的 WASM 导出场景。单击视口中的面会高亮，右侧显示选择器，例如 `top_plate.top`，并可复制。

## 操作

- 左侧编辑 `.sculta` 脚本，Ctrl+S 重新计算
- 从资产列表打开 `models/` 或 `logs/runs/` 中的模型，或拖入、选择本地 `.sculta` / `.glb` / `.gltf`
- 预览模式隐藏脚本；工程模式显示脚本。脚本可用标题或 Cmd+J 收起，拖动上沿调整高度，运行或 Cmd+S 重新计算
- 参数注释 `# param label="宽度" unit=mm min=80 max=200 step=1 group="外形"` 会生成分组滑条
- 零件树可选中、高亮、显示局部轴，并暂时隐藏其他零件
- 重新计算失败时保留上一次通过的模型，并跳到引擎给出的行
- 导出检查从最终 GLB 的世界坐标顶点读回尺寸，包含嵌套枢轴、旋转节点和共享网格实例。源场景尺寸和导出尺寸超出公差时，检查不通过并报告差值
- 脚本可用 `# pivot bottom_center`、`# pivot ground="组名"` 或 `# pivot joint="关节名"` 声明枢轴。警告会写出期望位置和实际位置
- 选中节点后显示局部轴和枢轴。姿态滑条只临时转动该节点，恢复默认姿态回到导出朝向。两个连接点同时可见时画出连线
- 铺满窗口让视口占满应用窗口，返回布局回到原来的界面
- 更新会拉取 GitHub 仓库的最新 `v*` 标签，刷新查看器页面和仓库模型，并保留用户自己的模型目录
- 视口：左键拖拽环绕，滚轮缩放，右键拖拽平移
- 前视 / 右视 / 顶视 / ISO，适配窗口
- 渲染模式：PBR 实体、线框、法线
- 世界坐标轴和地面网格
- 底部状态栏显示引擎耗时、三角面数、顶点数，以及浏览器 WASM 是否完成计算

Phase 3：脚本可写 `stack_on(lid, base)`、`align_face(pin, base, bottom, top)`、`align_axis(pin, lid, axis=z)`。钉住的引擎没有这些语法，由 Rust 服务先改写成 `move`。计算后按网格包围盒检查未声明的漂浮壳体。可用页面上的“装配检查”和“漂浮检查”载入对应脚本。有意悬空的零件在该行写 `# floating`。

Phase 4：智能体通过本机 HTTP 接口控制查看器。接口和命令见仓库根目录 [`AGENTS.md`](../AGENTS.md)。自检由服务做 inspect，失败则拒绝；通过后保存前视、右视、顶视和 ISO，供控制本软件的智能体判断。底部时间线可用滑条查看各轮四视图，对比上一轮，或恢复该轮脚本。

当前路线图进行到 Phase 4，见仓库根目录 [`ROADMAP.md`](../ROADMAP.md)。
