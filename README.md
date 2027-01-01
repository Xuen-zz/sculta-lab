# Sculta 试验仓库

本仓库用来测试 Sculta（面向智能体的 Rust 三维建模引擎），之后也可能让智能体用它建模。

**本仓库自己的代码用 Rust 编写。** 查看模型时可以使用其他工具。本地网页只作为查看器，由 Rust 进程在本机提供。桥接和服务保持 Rust。

项目仓库：https://github.com/Xuen-zz/sculta-lab

- 给后续智能体的操作说明：[`AGENTS.md`](AGENTS.md)
- 查看器路线图：[`ROADMAP.md`](ROADMAP.md)
- 钉住的上游版本：[`vendor/SCULTA_PIN.md`](vendor/SCULTA_PIN.md)
- 建模任务目录：[`models/`](models/README.md)
- Rust 模型查看器：[`viewer/`](viewer/README.md)

上游 Sculta 在 [wrong-nebula/sculta](https://github.com/wrong-nebula/sculta)，只读。完整命令见上游文档，不要向该仓库推送。

## 运行查看器

先按 [`AGENTS.md`](AGENTS.md) 编译钉住的 Sculta。

桌面查看器：

```bash
git submodule update --init --recursive
(cd vendor/sculta && cargo build --release --locked)
cargo run -p sculta-viewer --release
```

本地网页查看器（Rust 进程提供页面和相机模型）：

```bash
cargo run -p sculta-viewer --release -- --web
```

然后打开 http://127.0.0.1:8765/ 。页面显示复古相机，可环绕、缩放和平移。Phase 2 会显示顶部数值参数滑条，单击面后给出可复制的语义选择器。Phase 3 由 Rust 桥接处理装配辅助，并报告未声明的漂浮壳体。Phase 4 由智能体通过本机 HTTP 接口控制建模，页面继续作为查看器，底部时间线可查看各轮四视图。命令见 [`AGENTS.md`](AGENTS.md)。
