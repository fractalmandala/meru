//! `meru-canvas`, the command line the agent uses on a project's design (sprint 007, B13/B14).
//!
//! Meru's chat agent reaches the design service through this binary: it reads a design, applies
//! one typed intent, undoes or redoes, and exports a frame as Svelte — the same service and
//! transactions the Canvas window uses, so an agent edit and a window edit undo alike.
//!
//!   meru-canvas --db <canvas.db> --links <links.json> read <project>
//!   meru-canvas --db <canvas.db> --links <links.json> apply <project> '<intent json>'
//!   meru-canvas --db <canvas.db> --links <links.json> undo <project>
//!   meru-canvas --db <canvas.db> --links <links.json> redo <project>
//!   meru-canvas --db <canvas.db> --links <links.json> export <project> <rootId|-> <out.svelte>
//!
//! An intent is one of: {"move":{"node":..,"x":..,"y":..}},
//! {"resize":{"node":..,"w":..,"h":..}}, {"rename":{"node":..,"name":..}},
//! {"text":{"node":..,"text":..}}.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use meru_canvas_db::service::{
    CanvasIntent, CanvasService, intent_transaction, summarize_document,
};

fn load_links(path: &Path) -> BTreeMap<PathBuf, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => BTreeMap::new(),
    }
}

fn save_links(path: &Path, links: &BTreeMap<PathBuf, String>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(links).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

fn intent(json: &str) -> Result<CanvasIntent, String> {
    let value: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let obj = value.as_object().ok_or("intent must be a JSON object")?;
    let (kind, body) = obj.iter().next().ok_or("intent is empty")?;
    let text = |k: &str| body.get(k).and_then(|v| v.as_str()).map(str::to_owned);
    let num = |k: &str| body.get(k).and_then(|v| v.as_f64()).map(|n| n as f32);
    let node = text("node").ok_or("intent has no node")?;
    match kind.as_str() {
        "move" => Ok(CanvasIntent::Move {
            node,
            x: num("x").ok_or("move needs x")?,
            y: num("y").ok_or("move needs y")?,
        }),
        "resize" => Ok(CanvasIntent::Resize {
            node,
            w: num("w").ok_or("resize needs w")?,
            h: num("h").ok_or("resize needs h")?,
        }),
        "rename" => Ok(CanvasIntent::Rename {
            node,
            name: text("name").ok_or("rename needs name")?,
        }),
        "text" => Ok(CanvasIntent::SetText {
            node,
            text: text("text").ok_or("text needs text")?,
        }),
        other => Err(format!("unknown intent `{other}`")),
    }
}

fn run() -> Result<String, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut db_path: Option<PathBuf> = None;
    let mut links_path: Option<PathBuf> = None;
    let mut rest: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => {
                db_path = Some(PathBuf::from(args.get(i + 1).ok_or("--db needs a path")?));
                i += 2;
            }
            "--links" => {
                links_path = Some(PathBuf::from(
                    args.get(i + 1).ok_or("--links needs a path")?,
                ));
                i += 2;
            }
            other => {
                rest.push(other.to_owned());
                i += 1;
            }
        }
    }
    let db_path = db_path.ok_or("--db needs a path")?;
    let links_path = links_path.ok_or("--links needs a path")?;
    let service = CanvasService::open(&db_path).map_err(|e| e.to_string())?;
    let mut links = load_links(&links_path);
    let cmd = rest.first().map(String::as_str).unwrap_or("");
    let project = rest.get(1).ok_or("a project path is needed")?;
    let project = PathBuf::from(project);
    match cmd {
        "read" => {
            let summary = service
                .open_or_create_for_project(&project, &mut links)
                .map_err(|e| e.to_string())?;
            save_links(&links_path, &links)?;
            let (_, doc) = service.document(&summary.id).map_err(|e| e.to_string())?;
            Ok(format!(
                "design {}: {}",
                summary.id,
                summarize_document(&doc, summary.revision)
            ))
        }
        "apply" => {
            let json = rest.get(2).ok_or("apply needs an intent JSON")?;
            let intent = intent(json)?;
            let summary = service
                .open_or_create_for_project(&project, &mut links)
                .map_err(|e| e.to_string())?;
            save_links(&links_path, &links)?;
            let (_, doc) = service.document(&summary.id).map_err(|e| e.to_string())?;
            let before = summarize_document(&doc, summary.revision);
            let tx = intent_transaction(&doc, &intent)?;
            let applied = service.apply(&summary.id, &tx).map_err(|e| e.to_string())?;
            let (_, after) = service.document(&summary.id).map_err(|e| e.to_string())?;
            Ok(format!(
                "{} (design {}, rev {} -> {}): {}\n{}",
                applied.label,
                applied.design,
                applied.revision_before,
                applied.revision_after,
                before,
                summarize_document(&after, applied.revision_after)
            ))
        }
        "undo" | "redo" => {
            let summary = service
                .design_for_project(&project, &links)
                .map_err(|e| e.to_string())?;
            let applied = if cmd == "undo" {
                service.undo(&summary.id)
            } else {
                service.redo(&summary.id)
            }
            .map_err(|e| e.to_string())?;
            let (_, doc) = service.document(&summary.id).map_err(|e| e.to_string())?;
            Ok(format!(
                "{} (design {}, rev {}): {}",
                applied.label,
                applied.design,
                applied.revision_after,
                summarize_document(&doc, applied.revision_after)
            ))
        }
        "export" => {
            let root = rest.get(2).filter(|r| r.as_str() != "-");
            let out = rest.get(3).ok_or("export needs an output .svelte path")?;
            let summary = service
                .open_or_create_for_project(&project, &mut links)
                .map_err(|e| e.to_string())?;
            save_links(&links_path, &links)?;
            let written = service
                .export_svelte(&summary.id, root.map(String::as_str), Path::new(out))
                .map_err(|e| e.to_string())?;
            Ok(format!("wrote {}", written.display()))
        }
        other => Err(format!(
            "unknown command `{other}` (read, apply, undo, redo, export)"
        )),
    }
}

fn main() {
    match run() {
        Ok(out) => println!("{out}"),
        Err(err) => {
            eprintln!("meru-canvas: {err}");
            std::process::exit(1);
        }
    }
}
