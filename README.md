# Sculta 试验仓库

本仓库用来测试 Sculta（面向智能体的 Rust 三维建模引擎），之后也可能让智能体用它建模。

**本仓库只用 Rust 开发。** 不要加入 JavaScript、TypeScript 或其他前端技术栈。查看器、本地桥接和编辑器都用 Rust 实现。

项目仓库：https://github.com/Xuen-zz/sculta-lab

- 给后续智能体的操作说明：[`AGENTS.md`](AGENTS.md)
- 查看器路线图：[`ROADMAP.md`](ROADMAP.md)
- 钉住的上游版本：[`vendor/SCULTA_PIN.md`](vendor/SCULTA_PIN.md)
- 建模任务目录：[`models/`](models/README.md)
- Rust 模型查看器：[`viewer/`](viewer/README.md)

上游 Sculta 在 [wrong-nebula/sculta](https://github.com/wrong-nebula/sculta)，只读。完整命令见上游文档，不要向该仓库推送。

## 运行 Phase 1 查看器

先按 [`AGENTS.md`](AGENTS.md) 编译钉住的 Sculta，再启动 Rust 查看器：

```bash
git submodule update --init --recursive
(cd vendor/sculta && cargo build --release --locked)
cargo run -p sculta-viewer --release
```
