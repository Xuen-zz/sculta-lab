mod build;
mod engine;
mod error;
mod export_check;
mod gate;
mod geometry;
mod glb;
mod lint;
mod mcp;
mod paths;
mod receipt;
mod sha256;
mod verify;

use std::env;
use std::process;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("build") => build::run_cli(&args[1..]),
        Some("lint") => build::run_lint_cli(&args[1..]),
        Some("verify") => verify::run_cli(&args[1..]),
        Some("mcp") => mcp::run_stdio(&args[1..]),
        Some("--help") | Some("-h") | None => {
            print_help();
            0
        }
        Some("--version") | Some("-V") => {
            println!("game-sculta 0.1.0");
            0
        }
        Some(other) => {
            eprintln!("ERR: unknown command '{other}'. Run game-sculta --help.");
            2
        }
    };
    process::exit(code);
}

fn print_help() {
    println!(
        "\
game-sculta 0.1.0 — external-agent packaging for pinned Sculta 0.6.0

Usage:
  game-sculta build <script_path> --name <asset_name> --out <output_dir> [--json] [--category <cat>] [--allow-multi-part]
  game-sculta verify <output_dir|result.json> [--json]
  game-sculta lint <script_path>
  game-sculta mcp [--root <dir>]

build evaluates the script with the pinned engine, checks geometry, writes
model.glb and four_view.png, and records logs/runs/<YYYYMMDD_HHMMSS>_<asset_name>/.
The engine call is `sculta eval --game-ready --align-root-base --bake-textures`.
`--bake-textures` is accepted and always on. `--no-textures` remains an engine
escape hatch and is not used by this build path.
Any entry in blocking_errors makes the receipt ok=false and the exit code 1.
result.json carries a SHA-256 stamp over model.glb, script.txt, four_view.png
and the receipt. verify exits 1 unless the stamp matches the files on disk and
blocking_errors is empty.
With --json, stdout is only the JSON receipt. Debug logs and the lint summary go to stderr.
lint prints script warnings as JSON. Each warning has code, line, and suggestion.

mcp starts a newline-delimited JSON-RPC 2.0 server with tool build_game_asset.
"
    );
}
