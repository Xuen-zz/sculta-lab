# Sculta 查看器路线图

本仓库自己的代码用 Rust 编写。桥接和服务保持 Rust。本地网页可以作为查看器，由 Rust 进程在本机提供。

Phase 1 和 Phase 2 已完成。当前进行 **Phase 3**。Phase 4 尚未开始。

验收脚本：`models/vintage-camera/model.sculta` 或 `models/vintage-bicycle/model.sculta`。

## Phase 1 — MVP（已完成）

- 桥接采用方案 A：本地 Rust 程序调用已编译的 `sculta` 二进制。把脚本交给引擎，取回 GLB，以及耗时、三角面数、顶点数和原始 inspect/eval 文本。只有方案 A 无法运行时，才考虑把 Sculta 编成 WASM。
- Rust 视口：环绕、缩放、平移；一键前视、右视、顶视、ISO；渲染模式为 PBR 实体、线框、法线；世界坐标轴；地面网格；按包围盒适配窗口。
- 左侧简易代码编辑器。Ctrl+S 重新计算。底部状态栏显示引擎耗时（毫秒）、三角面数、顶点数，以及原始拓扑/inspect 信息。
- 不做 AI 对话、参数滑条、面拾取和时间线。

## Phase 2 — 已完成

- 从脚本顶部的数值变量生成参数滑条，50ms 防抖后经 Rust 桥接重新计算。
- 导出网格时附上面映射。视口点选面后高亮，并显示可复制的 Sculta 语义选择器。

## Phase 3 — 进行中

- 装配辅助：`align_face`、`align_axis`、`stack_on`。钉住的引擎没有这些语法，由本仓库 Rust 桥接先改写成 `move`，再调用 Sculta。
- 连通性检查：找出未声明的漂浮壳体，警告里写零件名和坐标。

## Phase 4 — 未开始

- LLM + inspect + 四视图 + VLM 自检循环。
- 每一轮保存快照时间线。
