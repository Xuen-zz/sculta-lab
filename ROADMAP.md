# Sculta 查看器路线图

建模核心的 CLI、MCP 和 WASM 保持纯 Rust，核心体积目标不超过 5MB。查看器和参数控制是 Three.js 网页。建模核心编成 WASM 后在浏览器里运行。Rust 进程做本地服务和桥接。

Phase 1、Phase 2 和 Phase 3 已完成。当前进行 **Phase 4**。

验收脚本：`models/vintage-camera/model.sculta` 或 `models/vintage-bicycle/model.sculta`。

## Phase 1 — MVP（已完成）

- 桥接：本地 Rust 服务调用已编译的 `sculta` 做 inspect、面映射和智能体渲染。网页查看器加载 Sculta WASM，在浏览器里导出场景 GLB。
- Three.js 视口：环绕、缩放、平移；一键前视、右视、顶视、ISO；渲染模式为 PBR 实体、线框、法线；世界坐标轴；地面网格；按包围盒适配窗口。
- 左侧简易代码编辑器。Ctrl+S 重新计算。底部状态栏显示引擎耗时（毫秒）、三角面数、顶点数，以及原始拓扑/inspect 信息。
- 不做 AI 对话、参数滑条、面拾取和时间线。

## Phase 2 — 已完成

- 从脚本顶部的数值变量生成参数滑条，50ms 防抖后经 Rust 桥接重新计算。
- 导出网格时附上面映射。视口点选面后高亮，并显示可复制的 Sculta 语义选择器。

## Phase 3 — 已完成

- 装配辅助：`align_face`、`align_axis`、`stack_on`。钉住的引擎没有这些语法，由本仓库 Rust 桥接先改写成 `move`，再调用 Sculta。
- 连通性检查：找出未声明的漂浮壳体，警告里写零件名和坐标。

## Phase 4 — 进行中

- 智能体通过本机 HTTP 接口直接控制查看器：载入或替换脚本、重新计算、读取 inspect 与面数和漂浮警告、改参数、取前视/右视/顶视/ISO、读取当前脚本和上次面拾取选择器。查看器内部不再调用另一个模型，也不索取 API 密钥。
- 自检仍由 Rust 做 inspect，失败则拒绝。通过后保存四视图，供控制本软件的智能体判断。
- 查看器底部保存每一轮的脚本和四视图。滑条用于对比轮次或恢复其中一轮。
