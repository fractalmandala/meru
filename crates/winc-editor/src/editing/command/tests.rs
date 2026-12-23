//! [`Document::execute`] 的测试：缩进跟随文件、括号补全和成对删除、粘贴调整缩进、撤销、选区扩大与
//! 缩小、上下移动保持显示列、只读文档。

use super::*;
use crate::DocumentId;

fn doc(file: &str, text: &str, pos: usize) -> Document {
    let mut doc = Document::from_text(DocumentId(1), text);
    doc.selection = Selection::point(pos);
    doc.set_language(file);
    doc
}

fn text(doc: &Document) -> String {
    doc.text_range(0, usize::MAX).unwrap()
}

fn backspace(file: &str, content: &str, pos: usize) -> (String, usize) {
    let mut d = doc(file, content, pos);
    d.execute(Command::Backspace { word: false }, 10, 4);
    (text(&d), d.selection.head)
}

#[test]
fn backspace_keeps_what_is_not_an_empty_pair() {
    // 括号内有内容，或光标不在左右括号之间。
    assert_eq!(backspace("a.py", "(a)", 1), ("a)".to_owned(), 0));
    assert_eq!(backspace("a.py", "()", 2), ("(".to_owned(), 1));
    // 左右括号不匹配。
    assert_eq!(backspace("a.py", "(]", 1), ("]".to_owned(), 0));
    // 光标两侧的引号分属两个字符串。
    assert_eq!(
        backspace("a.py", "\"a\"\"b\"", 3),
        ("\"a\"b\"".to_owned(), 2)
    );
    // 该引号不是当前语言的字符串定界符。
    assert_eq!(backspace("a.rs", "\'\'", 1), ("\'".to_owned(), 0));
    // 三引号字符串的引号逐个删除。
    assert_eq!(backspace("a.py", "\"\"\"\"", 2), ("\"\"\"".to_owned(), 1));
}

#[test]
fn paste_normalizes_line_endings() {
    let mut d = doc("a.py", "", 0);
    d.line_ending = winc_core::LineEnding::CrLf;
    d.execute(Command::Paste("a\nb\r\nc".into()), 10, 4);
    assert_eq!(text(&d), "a\r\nb\r\nc");

    // 调整缩进后粘贴：一次撤销即可还原。
    let mut d = doc("a.py", "if x:\n    ", 10);
    d.execute(Command::Paste("        a()\n        b()\n".into()), 10, 4);
    assert_eq!(text(&d), "if x:\n    a()\n    b()\n");
    d.execute(Command::Undo, 10, 4);
    assert_eq!(text(&d), "if x:\n    ");
}

#[test]
fn readonly_rejects_edits_but_moves() {
    let mut d = doc("a.py", "abc", 0);
    d.readonly = true;
    d.execute(Command::Insert("x".into()), 10, 4);
    d.execute(
        Command::MoveRight {
            word: false,
            extend: false,
        },
        10,
        4,
    );
    assert_eq!(text(&d), "abc");
    assert_eq!(d.selection, Selection::point(1));
}

/// 完整折叠和行号栏使用同一组边界。缩进、外层括号和注释后的语句不属于导入。
#[test]
fn import_folds_stop_at_the_last_complete_declaration() {
    for (file, source, start, end) in [
        (
            "x.cpp",
            "namespace x {\n#include <a>\n#include <b>\n}\n",
            1,
            2,
        ),
        (
            "x.ts",
            "import {\na,\nb,\n} from 'a';\nimport 'b';\n  run();",
            0,
            4,
        ),
        (
            "x.ts",
            "import 'a';\n/* note */\nimport 'b';\n/* end */ run();\nimport 'c';",
            0,
            2,
        ),
        (
            "x.go",
            "import (\n  \"a\"\n  \"b\"\n)\nimport \"c\"\nimport \"d\"",
            0,
            5,
        ),
    ] {
        let mut doc = doc(file, source, 0);
        let ranges = doc.fold_ranges(4);
        let [range] = ranges.as_ref() else {
            panic!("{source}: {ranges:?}")
        };
        assert_eq!((range.start, range.end), (start, end), "{source}");
        assert_eq!(
            doc.block_starts(0..source.lines().count(), 4),
            [start],
            "{source}"
        );
    }
}

#[test]
fn auto_closes_html_svelte_and_jsx_tags_on_gt() {
    // Basic HTML / Svelte tag auto-close places caret between tags.
    let mut svelte = doc("App.svelte", "<div", 4);
    svelte.execute(Command::Insert(">".into()), 20, 2);
    assert_eq!(svelte.text().substring(0, svelte.text().end_pos()), "<div></div>");
    assert_eq!(svelte.selection, Selection::point(5));

    // Multiline opening tag with arrow function attribute (`=>`) still closes properly.
    let multi = "<Button\n  on:click={() => run()}\n  class=\"row\"";
    let mut svelte_multi = doc("App.svelte", multi, multi.chars().count());
    svelte_multi.execute(Command::Insert(">".into()), 20, 2);
    assert!(
        svelte_multi
            .text()
            .substring(0, svelte_multi.text().end_pos())
            .ends_with("></Button>")
    );

    // Void elements and self-closing tags do NOT auto-close.
    let mut img = doc("index.html", "<img src=\"a.png\"", 16);
    img.execute(Command::Insert(">".into()), 20, 2);
    assert_eq!(img.text().substring(0, img.text().end_pos()), "<img src=\"a.png\">");

    let mut self_close = doc("App.svelte", "<Card /", 7);
    self_close.execute(Command::Insert(">".into()), 20, 2);
    assert_eq!(self_close.text().substring(0, self_close.text().end_pos()), "<Card />");

    // `<script>` itself closes, while TS generics inside `<script>` do NOT close.
    let mut script_open = doc("App.svelte", "<script lang=\"ts\"", 17);
    script_open.execute(Command::Insert(">".into()), 20, 2);
    assert_eq!(
        script_open.text().substring(0, script_open.text().end_pos()),
        "<script lang=\"ts\"></script>"
    );

    let in_script = "<script lang=\"ts\">\nconst xs: Array<string";
    let mut ts_generic = doc("App.svelte", in_script, in_script.chars().count());
    ts_generic.execute(Command::Insert(">".into()), 20, 2);
    assert_eq!(
        ts_generic.text().substring(0, ts_generic.text().end_pos()),
        "<script lang=\"ts\">\nconst xs: Array<string>"
    );

    // TSX component closes, while TS generic `Array<number>` does not.
    let mut tsx = doc("Page.tsx", "return <Card", 12);
    tsx.execute(Command::Insert(">".into()), 20, 2);
    assert_eq!(tsx.text().substring(0, tsx.text().end_pos()), "return <Card></Card>");

    let mut tsx_gen = doc("Page.tsx", "type X = Array<number", 21);
    tsx_gen.execute(Command::Insert(">".into()), 20, 2);
    assert_eq!(tsx_gen.text().substring(0, tsx_gen.text().end_pos()), "type X = Array<number>");
}
