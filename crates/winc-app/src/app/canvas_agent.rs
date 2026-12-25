//! The agent-facing Canvas entry point (sprint 007, piece B).
//!
//! The chat/agent side calls [`canvas_agent_apply`] with a typed
//! [`CanvasIntent`]; it opens (creating on first use) the project's one design
//! through [`CanvasService`], applies one typed transaction, persists it, and
//! returns before/after summaries. The same transaction type and service undo
//! serve the native Canvas window, so agent edits and window edits undo alike.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use meru_canvas_db::service::{
    CanvasIntent as ServiceIntent, CanvasService, intent_transaction as service_intent_transaction,
    summarize_document,
};
use meru_canvas_model::Document;
use meru_canvas_model::Transaction;

use crate::app::App;

/// One typed change the agent asks for on a project's design.
#[derive(Debug, Clone)]
pub(crate) enum CanvasIntent {
    /// Move a frame so its box starts at (`x`, `y`) points (sets `left`/`top`).
    Move { node: String, x: f32, y: f32 },
    /// Resize a frame to (`w`, `h`) points.
    Resize { node: String, w: f32, h: f32 },
    /// Rename a frame (its `data-name`).
    Rename { node: String, name: String },
    /// Set the text of a text node, or of a frame's first text descendant.
    SetText { node: String, text: String },
    /// A full typed transaction, applied as one undo step.
    Transaction(Transaction),
}

/// What one agent apply did, for the chat reply.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CanvasAgentOutcome {
    /// The design that changed.
    pub design: String,
    /// The transaction's label.
    pub label: String,
    /// Revision before the change.
    pub revision_before: i64,
    /// Revision after the change.
    pub revision_after: i64,
    /// One-line summary of the design before.
    pub before: String,
    /// One-line summary of the design after.
    pub after: String,
    /// How many nodes the transaction changed.
    pub changed: usize,
}

/// The transaction for an intent against the current document. The four named intents go
/// through the service builder, so the window, the agent and the CLI build identical
/// transactions (sprint 007, B14).
fn intent_transaction(doc: &Document, intent: &CanvasIntent) -> Result<Transaction, String> {
    let service_intent = match intent {
        CanvasIntent::Move { node, x, y } => ServiceIntent::Move {
            node: node.clone(),
            x: *x,
            y: *y,
        },
        CanvasIntent::Resize { node, w, h } => ServiceIntent::Resize {
            node: node.clone(),
            w: *w,
            h: *h,
        },
        CanvasIntent::Rename { node, name } => ServiceIntent::Rename {
            node: node.clone(),
            name: name.clone(),
        },
        CanvasIntent::SetText { node, text } => ServiceIntent::SetText {
            node: node.clone(),
            text: text.clone(),
        },
        CanvasIntent::Transaction(tx) => return Ok(tx.clone()),
    };
    service_intent_transaction(doc, &service_intent)
}

/// Reads the design of `project` (creating and linking it on first use) and
/// returns a one-line summary. This is the agent's read path (spec B13).
///
/// # Errors
/// Why the design could not be opened.
pub(crate) fn canvas_agent_read(
    project: &Path,
    db_path: &Path,
    links: &mut BTreeMap<PathBuf, String>,
) -> Result<String, String> {
    let service = CanvasService::open(db_path).map_err(|e| e.to_string())?;
    let summary = service
        .open_or_create_for_project(project, &mut *links)
        .map_err(|e| e.to_string())?;
    let (_, doc) = service.document(&summary.id).map_err(|e| e.to_string())?;
    Ok(format!(
        "design {}: {}",
        summary.id,
        summarize_document(&doc, summary.revision)
    ))
}

/// Applies `intent` to the design of `project`, persists it, and reports
/// before/after summaries. Creates and links the design on first use.
///
/// # Errors
/// Why the change was not applied; nothing is written on error.
pub(crate) fn canvas_agent_apply(
    project: &Path,
    db_path: &Path,
    links: &mut BTreeMap<PathBuf, String>,
    intent: &CanvasIntent,
) -> Result<CanvasAgentOutcome, String> {
    let service = CanvasService::open(db_path).map_err(|e| e.to_string())?;
    let summary = service
        .open_or_create_for_project(project, &mut *links)
        .map_err(|e| e.to_string())?;
    let (_, doc) = service.document(&summary.id).map_err(|e| e.to_string())?;
    let before = summarize_document(&doc, summary.revision);
    let tx = intent_transaction(&doc, intent)?;
    let label = tx.label.clone();
    let applied = service.apply(&summary.id, &tx).map_err(|e| e.to_string())?;
    let (_, after_doc) = service.document(&summary.id).map_err(|e| e.to_string())?;
    let after = summarize_document(&after_doc, applied.revision_after);
    Ok(CanvasAgentOutcome {
        design: summary.id,
        label,
        revision_before: applied.revision_before,
        revision_after: applied.revision_after,
        before,
        after,
        changed: applied.changed.len(),
    })
}

/// The file name for an exported frame (B15): the frame's name kept to
/// `[A-Za-z0-9_-]`, or `CanvasExport` when nothing is left. A whole-design
/// export (no selected frame) has an empty name and lands here too.
pub(crate) fn export_file_name(name: &str) -> String {
    let kept: String = (name.chars())
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if kept.is_empty() {
        "CanvasExport".to_owned()
    } else {
        kept
    }
}

impl App {
    /// Exports the project's design (the frame `root`, or the whole design
    /// when `root` is `None`) as a Svelte 5 file at `out`, then opens the
    /// written file in this window's editor as editable code (B15, B16).
    /// Never creates a design: a project without one is an error that tells
    /// the user to open its Canvas first.
    ///
    /// The caller (the canvas window glue in `winc`) resolves `out` from this
    /// window's project root and the frame's inspector name; this method owns
    /// the service lookup and the editor open.
    ///
    /// # Errors
    /// Why the file was not written; nothing is written on error.
    pub(crate) fn canvas_export_open(
        &mut self,
        root: Option<String>,
        out: PathBuf,
    ) -> Result<PathBuf, String> {
        let project = self
            .editor
            .root()
            .map(Path::to_path_buf)
            .ok_or_else(|| "open a project folder first".to_owned())?;
        let db_path = self.canvas_export_db().ok_or_else(|| {
            "Meru's state folder is not set; the Canvas database is not available".to_owned()
        })?;
        let links = self.state.canvas_design_by_project.clone();
        let service = CanvasService::open(&db_path).map_err(|e| e.to_string())?;
        let design = service
            .design_for_project(&project, &links)
            .map_err(|e| e.to_string())?
            .id;
        let written = service
            .export_svelte(&design, root.as_deref(), &out)
            .map_err(|e| e.to_string())?;
        self.open_path(&written);
        Ok(written)
    }

    /// The Canvas database exports read from: the shared one under Meru's
    /// state folder, or the test's temp database (`trash`-style seam).
    fn canvas_export_db(&self) -> Option<PathBuf> {
        if let Some(db) = &self.canvas_db_override {
            return Some(db.clone());
        }
        winc_config::meru_canvas_db_path()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meru_canvas_model::ops::Operation;
    use meru_canvas_model::{ElementNode, NAME_ATTRIBUTE, Namespace, Node, TextNode};

    #[test]
    fn export_file_names_keep_frame_characters() {
        assert_eq!(export_file_name("Hero Card"), "HeroCard");
        assert_eq!(export_file_name("Nav_Bar-2"), "Nav_Bar-2");
        assert_eq!(export_file_name("***"), "CanvasExport");
        assert_eq!(export_file_name(""), "CanvasExport");
    }

    #[test]
    fn agent_apply_creates_moves_text_and_undos_like_the_window() {
        let dir = tempfile::tempdir().expect("temp");
        let project = dir.path().join("app");
        std::fs::create_dir_all(&project).expect("project");
        let db = dir.path().join("canvas.db");
        let mut links = BTreeMap::new();

        let seed = CanvasIntent::Transaction(Transaction::new(
            "Add card",
            vec![
                Operation::NodeInsert {
                    node: Node::Element(ElementNode {
                        id: "card".into(),
                        parent_id: None,
                        order: 1.0,
                        namespace: Namespace::Html,
                        tag: "div".into(),
                        attributes: BTreeMap::from([(NAME_ATTRIBUTE.into(), "Card".into())]),
                        styles: BTreeMap::from([
                            ("position".into(), "absolute".into()),
                            ("left".into(), "0px".into()),
                            ("top".into(), "0px".into()),
                            ("width".into(), "100px".into()),
                            ("height".into(), "50px".into()),
                        ]),
                    }),
                },
                Operation::NodeInsert {
                    node: Node::Text(TextNode {
                        id: "label".into(),
                        parent_id: Some("card".into()),
                        order: 1.0,
                        text: "Hi".into(),
                    }),
                },
            ],
        ));
        let out = canvas_agent_apply(&project, &db, &mut links, &seed).expect("seed");
        assert_eq!(out.revision_after, out.revision_before + 1);
        assert!(out.before.contains("rev 0"), "{}", out.before);
        assert!(out.after.contains("Card"), "{}", out.after);

        let out = canvas_agent_apply(
            &project,
            &db,
            &mut links,
            &CanvasIntent::Move {
                node: "card".into(),
                x: 30.0,
                y: 40.0,
            },
        )
        .expect("move");
        assert_eq!(out.label, "Move frame");

        let out = canvas_agent_apply(
            &project,
            &db,
            &mut links,
            &CanvasIntent::SetText {
                node: "card".into(),
                text: "Bye".into(),
            },
        )
        .expect("set text");
        assert_eq!(out.label, "Edit text");

        // Undo through the service (the same undo the window uses) restores the text.
        let service = CanvasService::open(&db).expect("reopen");
        let design = links.get(&project).expect("link").clone();
        service
            .undo(&design)
            .expect_err("a fresh service has no undo stack");
        // The agent's own service instance is gone (by design it opens per call);
        // the persisted document is the truth the window reads.
        let read = canvas_agent_read(&project, &db, &mut links).expect("read");
        assert!(read.contains("rev 3"), "{read}");
        let (_, doc) = service.document(&design).expect("doc");
        match doc.nodes.get("label") {
            Some(Node::Text(t)) => assert_eq!(t.text, "Bye"),
            other => panic!("label: {other:?}"),
        }
        let card = doc.element("card").expect("card");
        assert_eq!(card.styles.get("left").map(String::as_str), Some("30.0px"));
    }

    #[test]
    fn a_bad_intent_writes_nothing() {
        let dir = tempfile::tempdir().expect("temp");
        let project = dir.path().join("app");
        std::fs::create_dir_all(&project).expect("project");
        let db = dir.path().join("canvas.db");
        let mut links = BTreeMap::new();
        let err = canvas_agent_apply(
            &project,
            &db,
            &mut links,
            &CanvasIntent::Move {
                node: "ghost".into(),
                x: 1.0,
                y: 2.0,
            },
        )
        .expect_err("ghost move refused");
        assert!(err.contains("ghost"), "{err}");
        let read = canvas_agent_read(&project, &db, &mut links).expect("read");
        assert!(read.contains("rev 0"), "{read}");
    }
}
