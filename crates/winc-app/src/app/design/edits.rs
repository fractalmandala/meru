//! Surgical, undoable AST buffer edits from `meru-design` (`edit.apply`) into Winc [`Document`]s.

use std::path::Path;

use meru_design::{ByteChange, EditResult};
use ropey::Rope;
use winc_core::{Change, EditKind, Selection, Transaction};

use super::*;

/// In-flight `edit.apply` RPC request tracked by [`DesignState`].
#[derive(Debug, Clone)]
pub(crate) struct PendingEdit {
    /// Project-relative file path passed to `edit.apply`.
    pub(crate) rel_file: String,
    /// 1-based line of the edited element.
    pub(crate) line: u32,
    /// 1-based column of the edited element.
    pub(crate) col: u32,
    /// Whether to automatically re-run `inspect.at` after applying the edit (**BF-002**).
    pub(crate) should_reinspect: bool,
    /// Whether this edit operation was `"remove"` (clears selection on success).
    pub(crate) is_remove: bool,
}

/// Converts engine UTF-16 code-unit [`ByteChange`] spans on `rope` into reverse-ordered
/// [`Change`]s for a single undoable [`Transaction`].
///
/// Returns `None` if any offset is out of bounds, splits a UTF-16 surrogate pair, has
/// `start > end`, or if any two spans overlap (**BF-001**).
#[must_use]
pub(crate) fn utf16_changes_to_core(rope: &Rope, changes: &[ByteChange]) -> Option<Vec<Change>> {
    let mut spans = Vec::with_capacity(changes.len());
    for (order, change) in changes.iter().enumerate() {
        if change.start > change.end {
            return None;
        }
        let char_start = rope.try_utf16_cu_to_char(change.start).ok()?;
        let char_end = rope.try_utf16_cu_to_char(change.end).ok()?;
        if rope.char_to_utf16_cu(char_start) != change.start
            || rope.char_to_utf16_cu(char_end) != change.end
        {
            return None;
        }
        spans.push((char_start..char_end, order, change.text.as_str()));
    }
    spans.sort_unstable_by_key(|(span, order, _)| (span.start, *order));

    let mut end = rope.len_chars();
    let mut out = Vec::with_capacity(spans.len());
    for (span, _, inserted) in spans.into_iter().rev() {
        if span.end > end {
            return None;
        }
        end = span.start;
        let removed = rope.slice(span).to_string();
        if removed != inserted {
            out.push(Change {
                start: end,
                removed,
                inserted: inserted.to_owned(),
            });
        }
    }
    Some(out)
}

impl App {
    /// Sends an `edit.apply` request for `(file, line, col)` and records it in `pending_edits`.
    ///
    /// Pass `should_reinspect = false` for structural edits (`remove`, `duplicate`, `move`,
    /// `insert`) and `true` for in-place edits (`setText`, `setClasses`, `setAttr`, `patchStyle`,
    /// `setStateClasses`) (**BF-002**).
    pub(crate) fn request_design_edit(
        &mut self,
        file: &str,
        line: u32,
        col: u32,
        edit: serde_json::Value,
        should_reinspect: bool,
    ) {
        let Some(client) = &self.design.client else {
            return;
        };
        let is_remove = edit.get("op").and_then(|v| v.as_str()) == Some("remove");
        let params = serde_json::json!({
            "file": file,
            "line": line,
            "col": col,
            "edit": edit,
        });
        match client.send("edit.apply", params) {
            Ok(id) => {
                self.design.last_edit_error = None;
                self.design.pending_edits.insert(
                    id,
                    PendingEdit {
                        rel_file: file.to_owned(),
                        line,
                        col,
                        should_reinspect,
                        is_remove,
                    },
                );
            }
            Err(err) => {
                self.design.last_edit_error = Some(err);
                self.request_redraw();
            }
        }
    }

    /// Sends `edit.apply` targeting the currently selected element in [`DesignState::selected_ref`].
    pub(crate) fn request_design_edit_at_selected(
        &mut self,
        edit: serde_json::Value,
        should_reinspect: bool,
    ) {
        let Some(sel) = self.design.selected_ref.clone() else {
            return;
        };
        self.request_design_edit(&sel.file, sel.line, sel.col, edit, should_reinspect);
    }

    /// Handles a completed `edit.apply` JSON-RPC response (`BF-001`, `BF-002`, `BF-004`).
    pub(super) fn handle_edit_apply_response(&mut self, id: u64, result: serde_json::Value) {
        let Some(pending) = self.design.pending_edits.remove(&id) else {
            return;
        };

        let edit_result: EditResult = match serde_json::from_value(result) {
            Ok(res) => res,
            Err(err) => {
                self.design.last_edit_error = Some(format!("Invalid edit.apply response: {err}"));
                self.request_redraw();
                return;
            }
        };

        if !edit_result.changed {
            self.design.last_edit_label = Some(edit_result.label);
            self.design.last_edit_error = None;
            self.request_redraw();
            return;
        }

        let abs_path = self.resolve_design_file_path(&pending.rel_file);
        let Some(doc_idx) = self.ensure_design_document_idx(&abs_path) else {
            self.design.last_edit_error = Some("Unable to open target document buffer".to_owned());
            self.request_redraw();
            return;
        };

        let applied = {
            let doc = &mut self.editor.documents[doc_idx];
            if doc.readonly_reason().is_some() {
                Err("Document is read-only".to_owned())
            } else if let Some(rope) = doc.text().rope() {
                if let Some(core_changes) = utf16_changes_to_core(rope, &edit_result.changes) {
                    if !core_changes.is_empty() {
                        let before = doc.selection;
                        let mapped = winc_core::diff::map_positions(
                            &core_changes,
                            &[before.anchor, before.head],
                        );
                        let after = Selection::new(mapped[0], mapped[1]);
                        doc.apply(Transaction::new(
                            core_changes,
                            before,
                            after,
                            EditKind::Other,
                        ));
                    }
                    let updated_text = doc
                        .text()
                        .rope()
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    let doc_path = doc.path.clone().unwrap_or_else(|| abs_path.clone());
                    Ok((doc_path, doc.revision, updated_text))
                } else {
                    Err("Edit spans invalid or overlapping".to_owned())
                }
            } else {
                Err("Document text is unavailable".to_owned())
            }
        };

        match applied {
            Ok((doc_path, revision, updated_text)) => {
                self.design.doc_revisions.insert(doc_path.clone(), revision);
                self.design.pending_drafts.remove(&doc_path);
                if let Some(client) = &self.design.client
                    && client
                        .send(
                            "draft.sync",
                            serde_json::json!({
                                "file": pending.rel_file,
                                "content": updated_text,
                            }),
                        )
                        .is_ok()
                {
                    self.design.synced_drafts.insert(doc_path);
                }
                self.design.last_edit_label = Some(edit_result.label);
                self.design.last_edit_error = None;

                if pending.should_reinspect {
                    self.request_design_inspect(&pending.rel_file, pending.line, pending.col);
                } else if pending.is_remove {
                    self.design.selected_ref = None;
                    self.design.inspection = None;
                    self.design.computed_styles.clear();
                    self.sync_layer_selection();
                    self.relayout();
                    self.sync_design_webview();
                }
            }
            Err(err) => {
                self.design.last_edit_error = Some(err);
            }
        }
        self.request_redraw();
    }

    /// Handles a failed `edit.apply` JSON-RPC error response.
    pub(super) fn handle_edit_apply_error(&mut self, id: u64, message: String) {
        if self.design.pending_edits.remove(&id).is_some() {
            self.design.last_edit_error = Some(message);
            self.request_redraw();
        }
    }

    /// Opens `abs_path` in `self.editor` if not already open, without switching `design.mode` or
    /// changing keyboard focus (**BF-004**).
    fn ensure_design_document_idx(&mut self, abs_path: &Path) -> Option<usize> {
        let idx = self.editor.open_pending(abs_path);
        if self.editor.documents[idx].is_pending() {
            let _ = self.editor.load(idx);
        }
        (!self.editor.documents[idx].is_pending()).then_some(idx)
    }
}
