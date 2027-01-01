# Sculta 模型查看器

这是本仓库的查看器。桥接和服务用 Rust 编写。桌面界面继续用 Rust。本地网页只作为查看器，由同一个 Rust 进程提供。

## 运行

在仓库根目录：

```bash
git submodule update --init --recursive
(cd vendor/sculta && cargo build --release --locked)
cargo run -p sculta-viewer --release
```

查看器会调用 `vendor/sculta/target/release/sculta`。也可以用环境变量 `SCULTA` 指向该二进制。

本地网页查看器：

```bash
cargo run -p sculta-viewer --release -- --web
```

打开 http://127.0.0.1:8765/ 。启动时载入 `models/vintage-camera/model.sculta`。左键拖拽环绕，滚轮缩放，右键拖拽平移。可用环境变量 `SCULTA_VIEWER_ADDR` 改监听地址，默认 `127.0.0.1:8765`。

Phase 2：左侧滑条对应脚本顶部的数值变量。拖动后 50ms 防抖，再由 Rust 桥接重新计算。单击视口中的面会高亮，右侧显示选择器，例如 `top_plate.top`，并可复制。

## 操作

- 左侧编辑 `.sculta` 脚本，Ctrl+S 重新计算
- 可载入复古相机或复古自行车脚本
- 视口：左键拖拽环绕，滚轮缩放，右键拖拽平移
- 前视 / 右视 / 顶视 / ISO，适配窗口
- 渲染模式：PBR 实体、线框、法线
- 底部状态栏显示引擎耗时、三角面数、顶点数和原始 inspect 文本

Phase 3：脚本可写 `stack_on(lid, base)`、`align_face(pin, base, bottom, top)`、`align_axis(pin, lid, axis=z)`。桥接会先改写再调用 Sculta。计算后按网格包围盒检查未声明的漂浮壳体。可用页面上的“装配检查”和“漂浮检查”载入 `models/assembly-check/model.sculta` 与 `models/floating-check/model.sculta`。有意悬空的零件在该行写 `# floating`。钉住的引擎不接受 `intent("floating")`，桥接会在计算前去掉这一写法，并把它当作已声明。

Phase 4：智能体通过本机 HTTP 接口控制查看器。接口和命令见仓库根目录 [`AGENTS.md`](../AGENTS.md)。网页继续只做查看。自检由 Rust 做 inspect，失败则拒绝；通过后保存前视、右视、顶视和 ISO，供控制本软件的智能体判断。底部时间线可用滑条查看各轮四视图，对比上一轮，或恢复该轮脚本。

当前路线图进行到 Phase 4，见仓库根目录 [`ROADMAP.md`](../ROADMAP.md)。
