# Sculta 模型查看器（Phase 1）

这是本仓库的 Rust 桌面查看器。界面、桥接和编辑器都用 Rust 编写，不使用 JavaScript 或其他前端栈。

## 运行

在仓库根目录：

```bash
git submodule update --init --recursive
(cd vendor/sculta && cargo build --release --locked)
cargo run -p sculta-viewer --release
```

查看器会调用 `vendor/sculta/target/release/sculta`。也可以用环境变量 `SCULTA` 指向该二进制。

## 操作

- 左侧编辑 `.sculta` 脚本，Ctrl+S 重新计算
- 可载入复古相机或复古自行车脚本
- 视口：左键拖拽环绕，滚轮缩放，右键拖拽平移
- 前视 / 右视 / 顶视 / ISO，适配窗口
- 渲染模式：PBR 实体、线框、法线
- 底部状态栏显示引擎耗时、三角面数、顶点数和原始 inspect 文本

当前路线图只做 Phase 1，见仓库根目录 [`ROADMAP.md`](../ROADMAP.md)。
