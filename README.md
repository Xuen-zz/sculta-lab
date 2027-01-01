# Sculta 试验仓库

本仓库用来测试 Sculta（面向智能体的 Rust 三维建模引擎），之后也可能让智能体用它建模。

项目仓库：https://github.com/Xuen-zz/sculta-lab

- 给后续智能体的操作说明：[`AGENTS.md`](AGENTS.md)
- 外部智能体建模与一次构建：[`AGENT_GUIDE.md`](AGENT_GUIDE.md)
- 钉住的上游版本：[`vendor/SCULTA_PIN.md`](vendor/SCULTA_PIN.md)
- 建模任务目录：[`models/`](models/README.md)

外部智能体用本仓库的 Rust 命令做一次完整构建（先编译钉住的引擎和 `game-sculta`）：

```bash
git submodule update --init --recursive
(cd vendor/sculta && cargo build --release --locked)
cargo build --release
./target/release/game-sculta build models/sci-fi-smg/model.sculta --name sci_fi_smg --out /tmp/sci_fi_smg --json --category weapon
```

`--json` 时标准输出只有 JSON 回执。每次构建还会写入 `logs/runs/<时间戳>_<名称>/`。MCP 工具名是 `build_game_asset`，服务命令是 `./target/release/game-sculta mcp --root .`。

上游 Sculta 在 [wrong-nebula/sculta](https://github.com/wrong-nebula/sculta)，只读。完整命令见上游文档，不要向该仓库推送。
