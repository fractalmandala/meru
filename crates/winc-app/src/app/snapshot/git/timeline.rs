//! File timeline under the outline: placement, fold, and opening a commit in the Git Log.

use crate::app::{OUTLINE_HEADER, TimelineTarget};
use crate::App;

use super::{click, git_app, git_in, paint};

/// The timeline sits under the outline for a file in a sample repository, folding hides the
/// rows, and a row click opens that commit in the existing Git Log.
#[test]
fn timeline_under_outline_folds_and_opens_the_log() {
    let Some((mut app, root)) = git_app("timeline-file", false) else {
        return;
    };
    let file = root.join("src/main.rs");
    std::fs::write(&file, "fn main() { println!(\"2\"); }\n").unwrap();
    git_in(&root, &["add", "src/main.rs"]);
    git_in(&root, &["commit", "-q", "-m", "second"]);
    app.open_path(&file);
    app.panels.outline.open = true;
    app.panels.timeline.open = true;
    paint(&mut app);

    assert!(
        app.layout.outline.h > OUTLINE_HEADER,
        "outline should be open under the file tree"
    );
    assert!(
        app.layout.timeline.h > OUTLINE_HEADER,
        "timeline should be open under the outline"
    );
    assert!(
        app.layout.timeline.y + 0.5 >= app.layout.outline.bottom(),
        "timeline y {} should be under outline bottom {}",
        app.layout.timeline.y,
        app.layout.outline.bottom()
    );
    assert!(
        app.layout.tree.h + 0.5 >= 3.0 * crate::theme::TREE_ROW,
        "the file tree should keep a minimum height"
    );
    assert!(
        app.panels.timeline.rows.len() >= 2,
        "expected the file's commits, got {:?}",
        app.panels.timeline
            .rows
            .iter()
            .map(|row| row.subject.as_str())
            .collect::<Vec<_>>()
    );
    assert_eq!(app.panels.timeline.rows[0].subject, "second");
    assert!(
        app.panels.timeline.rows[0].time >= app.panels.timeline.rows[1].time,
        "commits should be newest first"
    );
    assert!(!app.panels.timeline.rows[0].author.is_empty());

    let header = hit_center(&app, TimelineTarget::Header);
    click(&mut app, header);
    paint(&mut app);
    assert!(
        !app.hits
            .timeline
            .iter()
            .any(|(_, target)| matches!(target, TimelineTarget::Row(_))),
        "folding the timeline should hide the rows"
    );
    assert!(
        app.layout.timeline.h <= OUTLINE_HEADER + 0.5,
        "a folded timeline is only the header"
    );
    app.remember_session();
    assert!(
        !app.state.session_for(&root).unwrap().timeline_open,
        "the fold should be stored with the folder session"
    );

    let header = hit_center(&app, TimelineTarget::Header);
    click(&mut app, header);
    paint(&mut app);
    let oid = app.panels.timeline.rows[0].oid.clone();
    let row = hit_center(&app, TimelineTarget::Row(0));
    click(&mut app, row);
    let log = app
        .editor
        .documents
        .iter()
        .find_map(|doc| doc.log.as_deref())
        .expect("a row click should open the Git Log");
    let opened = log.commits.iter().any(|commit| commit.oid == oid)
        || log.details.as_ref().is_some_and(|details| details.oid == oid);
    assert!(opened, "the Git Log should show commit {oid}");
    let _ = std::fs::remove_dir_all(&root);
}

fn hit_center(app: &App, target: TimelineTarget) -> (f32, f32) {
    let (rect, _) = *app
        .hits
        .timeline
        .iter()
        .find(|(_, hit)| *hit == target)
        .unwrap_or_else(|| panic!("missing timeline hit {target:?}"));
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}
