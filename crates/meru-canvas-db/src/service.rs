//! The service layer Meru's Canvas window and agent use (sprint 007, piece B).
//!
//! One entry point over [`Db`](super::Db) and the taken document model: open or
//! create the one design of a project folder, read its document, apply a typed
//! [`Transaction`](meru_canvas_model::Transaction) (persisted, with its inverse kept
//! for undo), and export one frame or component as a Svelte 5 file. The native
//! Canvas window (piece A) and the agent function in `winc-app` both go through
//! here, so a user edit and an agent edit undo the same way.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use meru_canvas_model::ops::{NodePatch, Operation};
use meru_canvas_model::{Document, NAME_ATTRIBUTE, Node, NodeId, Transaction};

use super::{Db, DbError, DesignSummary};

/// What the service can return instead of a result.
#[derive(Debug)]
pub enum ServiceError {
    /// The database refused or failed (see [`DbError`]).
    Db(DbError),
    /// A transaction did not apply; nothing was written.
    Apply(meru_canvas_model::ApplyError),
    /// The Svelte export failed (no such root, or the writer refused it).
    Export(String),
    /// Writing the exported file failed.
    Io(std::io::Error),
    /// The project has no linked design and this call must not create one.
    MissingLink(PathBuf),
    /// There is nothing to undo (or redo) for this design.
    NothingToUndo(String),
}

impl std::fmt::Display for ServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServiceError::Db(e) => write!(f, "{e}"),
            ServiceError::Apply(e) => write!(f, "the change was not applied: {e}"),
            ServiceError::Export(msg) => f.write_str(msg),
            ServiceError::Io(e) => write!(f, "the exported file could not be written ({e})"),
            ServiceError::MissingLink(project) => write!(
                f,
                "project {} has no linked design; open its Canvas once to create one",
                project.display()
            ),
            ServiceError::NothingToUndo(design) => {
                write!(f, "design `{design}` has no change to undo")
            }
        }
    }
}

impl std::error::Error for ServiceError {}

impl From<DbError> for ServiceError {
    fn from(e: DbError) -> ServiceError {
        ServiceError::Db(e)
    }
}

impl From<meru_canvas_model::ApplyError> for ServiceError {
    fn from(e: meru_canvas_model::ApplyError) -> ServiceError {
        ServiceError::Apply(e)
    }
}

impl From<std::io::Error> for ServiceError {
    fn from(e: std::io::Error) -> ServiceError {
        ServiceError::Io(e)
    }
}

/// One applied transaction, as the caller (window or agent) reports it.
#[derive(Clone, Debug)]
pub struct AppliedChange {
    /// The design that changed.
    pub design: String,
    /// The transaction's label.
    pub label: String,
    /// Revision before the change.
    pub revision_before: i64,
    /// Revision after the change (persisted).
    pub revision_after: i64,
    /// The inverse transaction: applying it undoes this change.
    pub inverse: Transaction,
    /// Nodes the transaction changed.
    pub changed: HashSet<NodeId>,
}

/// A one-design-per-project service over the Canvas database.
pub struct CanvasService {
    db: Db,
    /// Undo/redo stacks of inverse transactions, per design id. In memory only:
    /// the persisted document is the truth; a restart starts with empty stacks.
    undo: RefCell<HashMap<String, Vec<Transaction>>>,
    redo: RefCell<HashMap<String, Vec<Transaction>>>,
}

impl CanvasService {
    /// Opens (creating the schema if needed) the database at `path`.
    ///
    /// # Errors
    /// [`ServiceError::Db`] when the database cannot be opened.
    pub fn open(path: &Path) -> Result<CanvasService, ServiceError> {
        Ok(CanvasService {
            db: Db::open(path)?,
            undo: RefCell::new(HashMap::new()),
            redo: RefCell::new(HashMap::new()),
        })
    }

    /// A service over a throwaway in-memory database (tests).
    ///
    /// # Errors
    /// [`ServiceError::Db`] when the in-memory database cannot be initialized.
    pub fn in_memory() -> Result<CanvasService, ServiceError> {
        Ok(CanvasService {
            db: Db::in_memory()?,
            undo: RefCell::new(HashMap::new()),
            redo: RefCell::new(HashMap::new()),
        })
    }

    /// The design of `project`: the linked one, or a new one created and linked
    /// in `links` on first open. A link whose design is gone is an error, never a
    /// silent second design (spec B20).
    ///
    /// # Errors
    /// [`ServiceError::Db`] when the linked design cannot be read or created.
    pub fn open_or_create_for_project(
        &self,
        project: &Path,
        links: &mut BTreeMap<PathBuf, String>,
    ) -> Result<DesignSummary, ServiceError> {
        if let Some(id) = links.get(project) {
            let (summary, _) = self.db.current_design(id)?;
            if summary.archived_at.is_some() {
                return Err(ServiceError::Db(DbError::Invalid(format!(
                    "the design linked to {} is archived; unarchive it before opening its \
                     Canvas",
                    project.display()
                ))));
            }
            return Ok(summary);
        }
        let name = project
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Canvas".to_owned());
        let summary = self.db.create(&name)?;
        links.insert(project.to_path_buf(), summary.id.clone());
        Ok(summary)
    }

    /// The linked design of `project`, or [`ServiceError::MissingLink`]. Never creates.
    ///
    /// # Errors
    /// [`ServiceError::MissingLink`] or [`ServiceError::Db`].
    pub fn design_for_project(
        &self,
        project: &Path,
        links: &BTreeMap<PathBuf, String>,
    ) -> Result<DesignSummary, ServiceError> {
        let id = links
            .get(project)
            .ok_or_else(|| ServiceError::MissingLink(project.to_path_buf()))?;
        Ok(self.db.current_design(id)?.0)
    }

    /// Reads a design's summary and document.
    ///
    /// # Errors
    /// [`ServiceError::Db`] when the design does not exist or cannot be read.
    pub fn document(&self, design: &str) -> Result<(DesignSummary, Document), ServiceError> {
        let (summary, doc) = self.db.current_design(design)?;
        Ok((summary, (*doc).clone()))
    }

    /// Applies `tx` to `design` and persists the result in one store write.
    /// The inverse is kept for [`undo`](Self::undo).
    ///
    /// # Errors
    /// [`ServiceError::Apply`] (nothing written) or [`ServiceError::Db`]
    /// (including a revision conflict).
    pub fn apply(&self, design: &str, tx: &Transaction) -> Result<AppliedChange, ServiceError> {
        let (summary, doc) = self.db.current_design(design)?;
        let expected = summary.revision;
        let result = (*doc)
            .clone()
            .apply_indexed(tx)
            .map_err(|(_, e)| ServiceError::Apply(e))?;
        let revision_after = self.db.save(design, &result.document, expected)?;
        self.undo
            .borrow_mut()
            .entry(design.to_owned())
            .or_default()
            .push(result.inverse.clone());
        self.redo.borrow_mut().remove(design);
        Ok(AppliedChange {
            design: design.to_owned(),
            label: tx.label.clone(),
            revision_before: expected,
            revision_after,
            inverse: result.inverse,
            changed: result.changed,
        })
    }

    /// Undoes the last change this service applied to `design`.
    ///
    /// # Errors
    /// [`ServiceError::NothingToUndo`] when the undo stack is empty.
    pub fn undo(&self, design: &str) -> Result<AppliedChange, ServiceError> {
        let inverse = self
            .undo
            .borrow_mut()
            .get_mut(design)
            .and_then(Vec::pop)
            .ok_or_else(|| ServiceError::NothingToUndo(design.to_owned()))?;
        // `apply` would push this undo's own inverse onto the undo stack; route it
        // to the redo stack instead by swapping stacks around the call.
        let applied = self.apply(design, &inverse)?;
        self.undo.borrow_mut().get_mut(design).map(Vec::pop);
        self.redo
            .borrow_mut()
            .entry(design.to_owned())
            .or_default()
            .push(applied.inverse.clone());
        Ok(applied)
    }

    /// Redoes the last change [`undo`](Self::undo) took back.
    ///
    /// # Errors
    /// [`ServiceError::NothingToUndo`] when the redo stack is empty.
    pub fn redo(&self, design: &str) -> Result<AppliedChange, ServiceError> {
        let tx = self
            .redo
            .borrow_mut()
            .get_mut(design)
            .and_then(Vec::pop)
            .ok_or_else(|| ServiceError::NothingToUndo(design.to_owned()))?;
        self.apply(design, &tx)
    }

    /// Exports `root` of `design` (or Page 1 when `root` is `None`) as a Svelte 5
    /// file at `out`, creating parent folders. Returns `out`.
    ///
    /// # Errors
    /// [`ServiceError::Export`] when the root is not in the design, or
    /// [`ServiceError::Io`] when the file cannot be written.
    pub fn export_svelte(
        &self,
        design: &str,
        root: Option<&str>,
        out: &Path,
    ) -> Result<PathBuf, ServiceError> {
        let (_, doc) = self.document(design)?;
        self.export_document(&doc, root, out)
    }

    /// Exports from an already-read document (the Canvas window exports what it shows).
    ///
    /// # Errors
    /// [`ServiceError::Export`] or [`ServiceError::Io`].
    pub fn export_document(
        &self,
        doc: &Document,
        root: Option<&str>,
        out: &Path,
    ) -> Result<PathBuf, ServiceError> {
        let source = doc
            .to_svelte(root, meru_canvas_model::code::Styling::Inline)
            .map_err(ServiceError::Export)?;
        if let Some(parent) = out.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(out, source)?;
        Ok(out.to_path_buf())
    }
}

/// One typed change to a design, as the agent or the CLI asks for it.
#[derive(Debug, Clone)]
pub enum CanvasIntent {
    /// Move a frame so its box starts at (`x`, `y`) points (sets `left`/`top`).
    Move { node: String, x: f32, y: f32 },
    /// Resize a frame to (`w`, `h`) points.
    Resize { node: String, w: f32, h: f32 },
    /// Rename a frame (its `data-name`).
    Rename { node: String, name: String },
    /// Set the text of a text node, or of a frame's first text descendant.
    SetText { node: String, text: String },
}

/// The transaction for an intent against the current document. One undo step.
///
/// # Errors
/// Why the intent cannot be expressed (unknown node, no text to set).
pub fn intent_transaction(doc: &Document, intent: &CanvasIntent) -> Result<Transaction, String> {
    fn styles_tx(label: &str, node: &str, styles: BTreeMap<String, String>) -> Transaction {
        let patch: BTreeMap<String, Option<String>> =
            styles.into_iter().map(|(k, v)| (k, Some(v))).collect();
        Transaction::new(
            label,
            vec![Operation::NodePatch {
                id: node.to_owned(),
                patch: NodePatch::Element {
                    tag: None,
                    attributes: BTreeMap::new(),
                    styles: patch,
                },
            }],
        )
    }
    match intent {
        CanvasIntent::Move { node, x, y } => {
            let el = doc
                .element(node)
                .ok_or_else(|| format!("node `{node}` is not an element in this design"))?;
            let mut styles: BTreeMap<String, String> = BTreeMap::from([
                ("left".into(), format!("{x:.1}px")),
                ("top".into(), format!("{y:.1}px")),
            ]);
            if !el.styles.get("position").is_some_and(|p| p != "static") {
                styles.insert("position".into(), "absolute".into());
            }
            Ok(styles_tx("Move frame", node, styles))
        }
        CanvasIntent::Resize { node, w, h } => {
            if doc.element(node).is_none() {
                return Err(format!("node `{node}` is not an element in this design"));
            }
            Ok(styles_tx(
                "Resize frame",
                node,
                BTreeMap::from([
                    ("width".into(), format!("{w:.1}px")),
                    ("height".into(), format!("{h:.1}px")),
                ]),
            ))
        }
        CanvasIntent::Rename { node, name } => {
            if doc.element(node).is_none() {
                return Err(format!("node `{node}` is not an element in this design"));
            }
            let mut attributes = BTreeMap::new();
            attributes.insert(
                NAME_ATTRIBUTE.into(),
                (!name.trim().is_empty()).then(|| name.trim().to_owned()),
            );
            Ok(Transaction::new(
                "Rename frame",
                vec![Operation::NodePatch {
                    id: node.clone(),
                    patch: NodePatch::Element {
                        tag: None,
                        attributes,
                        styles: BTreeMap::new(),
                    },
                }],
            ))
        }
        CanvasIntent::SetText { node, text } => {
            let target = match doc.nodes.get(node) {
                Some(Node::Text(_)) => node.clone(),
                Some(Node::Element(_)) => {
                    let index = doc.index();
                    doc.descendants(&index, node)
                        .into_iter()
                        .find(|d| matches!(doc.nodes.get(d), Some(Node::Text(_))))
                        .ok_or_else(|| format!("node `{node}` has no text to set"))?
                }
                None => return Err(format!("node `{node}` is not in this design")),
            };
            Ok(Transaction::new(
                "Edit text",
                vec![Operation::NodePatch {
                    id: target,
                    patch: NodePatch::Text { text: text.clone() },
                }],
            ))
        }
    }
}

/// A one-line summary of a design document (revision, size, named frames).
pub fn summarize_document(doc: &Document, revision: i64) -> String {
    let mut names: Vec<String> = doc
        .ordered_roots()
        .iter()
        .map(|id| doc.layer_name(id))
        .filter(|n| !n.is_empty())
        .collect();
    names.dedup();
    let shown = &names[..names.len().min(3)];
    format!(
        "rev {revision}, {} nodes, roots: {}",
        doc.node_count(),
        if shown.is_empty() {
            "(none)".to_owned()
        } else {
            shown.join(", ")
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use meru_canvas_model::ops::{NodePatch, Operation};
    use meru_canvas_model::{ElementNode, Namespace, Node, TextNode};

    fn sample_project() -> (
        tempfile::TempDir,
        PathBuf,
        BTreeMap<PathBuf, String>,
        CanvasService,
    ) {
        let dir = tempfile::tempdir().expect("temp project");
        let project = dir.path().join("demo-app");
        std::fs::create_dir_all(&project).expect("project folder");
        let service = CanvasService::in_memory().expect("service");
        (dir, project, BTreeMap::new(), service)
    }

    fn frame_with_text() -> (Node, Node) {
        (
            Node::Element(ElementNode {
                id: "frame".into(),
                parent_id: None,
                order: 1.0,
                namespace: Namespace::Html,
                tag: "div".into(),
                attributes: BTreeMap::from([("data-name".into(), "Card".into())]),
                styles: BTreeMap::from([
                    ("position".into(), "absolute".into()),
                    ("left".into(), "10px".into()),
                    ("top".into(), "20px".into()),
                    ("width".into(), "200px".into()),
                    ("height".into(), "120px".into()),
                ]),
            }),
            Node::Text(TextNode {
                id: "label".into(),
                parent_id: Some("frame".into()),
                order: 1.0,
                text: "Hello".into(),
            }),
        )
    }

    fn seed_frame(service: &CanvasService, design: &str) {
        let (frame, label) = frame_with_text();
        service
            .apply(
                design,
                &Transaction::new(
                    "Add card",
                    vec![
                        Operation::NodeInsert { node: frame },
                        Operation::NodeInsert { node: label },
                    ],
                ),
            )
            .expect("seed frame");
    }

    #[test]
    fn first_open_creates_and_links_one_design() {
        let (_dir, project, mut links, service) = sample_project();
        let first = service
            .open_or_create_for_project(&project, &mut links)
            .expect("first open");
        let second = service
            .open_or_create_for_project(&project, &mut links)
            .expect("second open");
        assert_eq!(first.id, second.id, "one design per project");
        assert_eq!(links.get(&project), Some(&first.id));
        assert_eq!(first.name, "demo-app");
        // A fresh service over the same links reads the same design back.
        let read = service
            .design_for_project(&project, &links)
            .expect("linked design");
        assert_eq!(read.id, first.id);
    }

    #[test]
    fn a_missing_linked_design_is_an_error_not_a_new_design() {
        let (_dir, project, mut links, service) = sample_project();
        links.insert(project.clone(), "design-gone".into());
        let err = service
            .open_or_create_for_project(&project, &mut links)
            .expect_err("gone design must error");
        assert!(
            matches!(err, ServiceError::Db(DbError::NotFound { .. })),
            "{err:?}"
        );
        assert_eq!(links.get(&project).map(String::as_str), Some("design-gone"));
    }

    #[test]
    fn apply_persists_and_undo_restores() {
        let (_dir, project, mut links, service) = sample_project();
        let design = service
            .open_or_create_for_project(&project, &mut links)
            .expect("open")
            .id;
        seed_frame(&service, &design);
        let rename = Transaction::new(
            "Rename label",
            vec![Operation::NodePatch {
                id: "label".into(),
                patch: NodePatch::Text {
                    text: "Goodbye".into(),
                },
            }],
        );
        let applied = service.apply(&design, &rename).expect("apply");
        assert_eq!(applied.revision_after, applied.revision_before + 1);
        let (_, doc) = service.document(&design).expect("read back");
        assert_eq!(
            doc.nodes.get("label"),
            Some(&Node::Text(TextNode {
                id: "label".into(),
                parent_id: Some("frame".into()),
                order: 1.0,
                text: "Goodbye".into(),
            }))
        );
        service.undo(&design).expect("undo");
        let (_, doc) = service.document(&design).expect("read after undo");
        match doc.nodes.get("label") {
            Some(Node::Text(t)) => assert_eq!(t.text, "Hello"),
            other => panic!("label after undo: {other:?}"),
        }
        service.redo(&design).expect("redo");
        let (_, doc) = service.document(&design).expect("read after redo");
        match doc.nodes.get("label") {
            Some(Node::Text(t)) => assert_eq!(t.text, "Goodbye"),
            other => panic!("label after redo: {other:?}"),
        }
    }

    #[test]
    fn an_unapplied_transaction_writes_nothing() {
        let (_dir, project, mut links, service) = sample_project();
        let design = service
            .open_or_create_for_project(&project, &mut links)
            .expect("open")
            .id;
        let bad = Transaction::new(
            "Patch a missing node",
            vec![Operation::NodePatch {
                id: "nope".into(),
                patch: NodePatch::Text { text: "x".into() },
            }],
        );
        assert!(service.apply(&design, &bad).is_err());
        let (summary, _) = service.document(&design).expect("read");
        assert_eq!(
            summary.revision, 0,
            "revision unchanged after a refused change"
        );
    }

    /// The exported file, compiled with the real Svelte compiler through the
    /// design engine's `loadSvelte`. Finds a project with `svelte` installed
    /// (`MERU_SVELTE_PROJECT_ROOT`, else the sibling fractalsvelte-ui checkout);
    /// without one it still checks the file's contents and says why it skipped.
    #[test]
    fn exported_svelte_compiles_with_the_real_compiler() {
        let (dir, project, mut links, service) = sample_project();
        let design = service
            .open_or_create_for_project(&project, &mut links)
            .expect("open")
            .id;
        seed_frame(&service, &design);
        let out = dir.path().join("src/Card.svelte");
        let written = service
            .export_svelte(&design, Some("frame"), &out)
            .expect("export");
        assert_eq!(written, out);
        let source = std::fs::read_to_string(&out).expect("read export");
        assert!(
            source.contains("Hello"),
            "export carries the text: {source}"
        );
        assert!(
            source.contains("<div"),
            "export is a component body: {source}"
        );

        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let repo = manifest.join("../..");
        let engine_ast = repo.join("engine/dist/svelte/ast.js");
        let roots = [
            std::env::var_os("MERU_SVELTE_PROJECT_ROOT").map(PathBuf::from),
            Some(manifest.join("../../../../packages/fractalsvelte-ui")),
            Some(manifest.join("../../../../packages/reelo")),
            Some(repo.join("engine")),
        ];
        let Some(root) = roots
            .into_iter()
            .flatten()
            .find(|r| r.join("node_modules/svelte/package.json").is_file())
        else {
            eprintln!("skipping the Svelte compile check: no project with svelte installed");
            return;
        };
        let script = format!(
            "import {{ loadSvelte }} from {ast};\
             import {{ readFileSync }} from 'node:fs';\
             const compiler = await loadSvelte({root});\
             const source = readFileSync({out}, 'utf8');\
             if (typeof compiler.compile === 'function') \
               compiler.compile(source, {{ generate: 'client' }});\
             else compiler.parse(source, {{ modernAst: true }});",
            ast = serde_json::to_string(&engine_ast.to_string_lossy()).unwrap(),
            root = serde_json::to_string(&root.to_string_lossy()).unwrap(),
            out = serde_json::to_string(&out.to_string_lossy()).unwrap(),
        );
        let output = std::process::Command::new("node")
            .arg("--input-type=module")
            .arg("-e")
            .arg(&script)
            .output()
            .expect("node runs");
        assert!(
            output.status.success(),
            "the real Svelte compiler refused the export:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
