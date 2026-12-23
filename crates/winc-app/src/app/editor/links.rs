//! 源代码中的链接：`⌘` 单击（其他平台为 `Ctrl` 单击）、右键菜单和命令打开光标处的网址、
//! Markdown 链接、维基链接，或引号中指向现有文件的路径；按住修饰键时鼠标下的链接加下划线，
//! 代码中可以转到定义的名字同样加下划线。

use super::*;
use crate::app::preview::markdown::local_target;
use winc_editor::links::{Link, Target as LinkTarget, link_at, quoted_at};
use winc_i18n::t;
use winc_preview::markdown::syntax::WIKI;
use winc_syntax::TokenKind;

/// 查找链接时一行最多读取的字符数；更长的行不查找。
///
/// 取自调参：远长于常见的网址和 Markdown 行，限制鼠标每次移动时读取的文字。
const LINE_MAX: usize = 4096;

/// 没有可转到定义的名字的语言：纯文本、文档、数据和配置格式。接入语言服务器时不受此限。
const NAMELESS: &[&str] = &[
    "apache",
    "asciidoc",
    "caddy",
    "codeowners",
    "csv",
    "diff",
    "dotenv",
    "gitattributes",
    "http",
    "ignore",
    "ini",
    "json",
    "kdl",
    "latex",
    "log",
    "markdown",
    "mdx",
    "mermaid",
    "nginx",
    "properties",
    "restructuredtext",
    "svg",
    "text",
    "toml",
    "tsv",
    "typst",
    "xml",
    "yaml",
];

/// 判断标记文档中的一行是否属于内嵌代码时，高亮状态未缓存的情况下最多推算的行数。
const EMBED_SCAN: usize = 2000;

/// 源代码中的一处链接。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TextLink {
    /// 所在的文档及其版本号；文档修改后位置不再有效。
    pub doc: DocumentId,
    pub revision: u64,
    /// 链接的起止位置（字符偏移）。
    pub from: usize,
    pub to: usize,
    /// 地址，写法同预览中链接的地址：维基链接以 [`WIKI`] 开头；为 `None` 时是名字或已解析的
    /// 项目文件目标。
    pub url: Option<String>,
    /// 由项目引用解析器直接定位的目标文件及其可选行列号。
    pub target: Option<project_refs::ResolvedFileTarget>,
}

/// 上一次鼠标悬停链接或名字的查询结果。
#[derive(Debug, Clone)]
pub(crate) struct HoverLinkMemo {
    doc: DocumentId,
    revision: u64,
    pos: usize,
    index_len: usize,
    lsp_attached: bool,
    tokens_ready: bool,
    doc_path: Option<PathBuf>,
    root: Option<PathBuf>,
    extra_folders: Vec<PathBuf>,
    plugin_root: Option<PathBuf>,
    link: Option<TextLink>,
}

impl App {
    /// 打开链接的修饰键是否按下：macOS 上是 `⌘`，其他平台是 `Ctrl`。
    pub(in crate::app) fn link_modifier(&self) -> bool {
        if cfg!(target_os = "macos") {
            self.pointer.modifiers.super_key()
        } else {
            self.pointer.modifiers.control_key()
        }
    }

    /// 返回当前文档中位置 `pos` 处的链接；Markdown 链接和维基链接只在 Markdown 文件中查找。
    pub(in crate::app) fn text_link_at(&self, pos: usize) -> Option<TextLink> {
        let doc = self.editor.active().filter(|doc| doc.shows_text())?;
        let text = doc.text();
        let (line, col) = text.pos_to_line_col(pos);
        let len = text.line_len(line);
        if len > LINE_MAX {
            return None;
        }
        let start = pos - col;
        let content = doc.text_range(start, start + len)?;
        let markdown = doc.highlighter.language().id == "markdown";
        if let Some(link) = link_at(&content, col, markdown) {
            let url = match link.target {
                LinkTarget::Address(address) => address,
                LinkTarget::Wiki(name) => format!("{WIKI}{name}"),
            };
            return Some(TextLink {
                doc: doc.id,
                revision: doc.revision,
                from: start + link.cols.start,
                to: start + link.cols.end,
                url: Some(url),
                target: None,
            });
        }
        if let Some(from) = doc.path.as_deref()
            && let Some((link, target)) = self.quoted_file_at(from, &content, col)
        {
            let url = match link.target {
                LinkTarget::Address(address) => address,
                LinkTarget::Wiki(name) => format!("{WIKI}{name}"),
            };
            return Some(TextLink {
                doc: doc.id,
                revision: doc.revision,
                from: start + link.cols.start,
                to: start + link.cols.end,
                url: Some(url),
                target,
            });
        }
        self.unquoted_file_at(doc, line, start, &content, col)
    }

    /// 返回文档 `from` 中一行 `line` 第 `col` 列处引号内指向现有文件的路径，相对路径按文档
    /// 所在目录解析；未命中时再走项目引用解析器。远端只认文件树和已打开的文档中已知的文件。
    fn quoted_file_at(
        &self,
        from: &Path,
        line: &str,
        col: usize,
    ) -> Option<(Link, Option<project_refs::ResolvedFileTarget>)> {
        let link = quoted_at(line, col)?;
        let LinkTarget::Address(address) = &link.target else {
            return None;
        };
        if !project_refs::has_line_fragment(address)
            && let Some(path) = local_target(from, address)
            && self.project_file_exists(&path)
        {
            return Some((link, None));
        }
        let target = self.resolve_project_specifier(from, address)?;
        Some((link, Some(target)))
    }

    /// 在非代码上下文（`NAMELESS` 语言或词法已缓存的注释）中识别无引号的项目文件路径。
    fn unquoted_file_at(
        &self,
        doc: &winc_editor::Document,
        line: usize,
        line_start: usize,
        content: &str,
        col: usize,
    ) -> Option<TextLink> {
        if self.plugin_doc_root().is_some() {
            return None;
        }
        let from = doc.path.as_deref()?;
        let language = doc.highlighter.language();
        if !NAMELESS.contains(&language.id) {
            let mut tokens = Vec::new();
            if !doc.highlighter.known_code_tokens(line, &mut tokens) {
                return None;
            }
            let in_comment = tokens
                .iter()
                .any(|t| t.kind == TokenKind::Comment && (t.start..t.end).contains(&col));
            if !in_comment {
                return None;
            }
        }
        let chars: Vec<char> = content.chars().collect();
        if col >= chars.len() {
            return None;
        }
        let is_delim = |c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '`' | ',' | ';'
                        | '=' | '|' | '*' | '!'
                )
        };
        if is_delim(chars[col]) {
            return None;
        }
        let mut s = col;
        while s > 0 && !is_delim(chars[s - 1]) {
            s -= 1;
        }
        let mut e = col + 1;
        while e < chars.len() && !is_delim(chars[e]) {
            e += 1;
        }
        // 去掉句末紧跟的 `.` 或 `:`，避免误吞路径后缀。
        while e > s && matches!(chars[e - 1], '.' | ':') {
            e -= 1;
        }
        if col < s || col >= e {
            return None;
        }
        let raw: String = chars[s..e].iter().collect();
        if project_refs::is_rejected_specifier(&raw) {
            return None;
        }
        if !raw.contains('/') && !project_refs::has_explicit_extension(&raw) {
            return None;
        }
        let target = self.resolve_project_specifier_confined(from, &raw)?;
        Some(TextLink {
            doc: doc.id,
            revision: doc.revision,
            from: line_start + s,
            to: line_start + e,
            url: None,
            target: Some(target),
        })
    }

    /// 返回代码中位置 `pos` 处可以转到定义的名字；关键字、注释、字符串和数字中的不算。
    ///
    /// 标记语言优先直接识别大写开头的组件标签（如 `<TitlebarApp/>`、`<Accordion.Item>`），
    /// 无需依赖缓存的词法分析；其余情况只在内嵌脚本和样式中查找。
    fn definition_name_at(&self, pos: usize) -> Option<TextLink> {
        let doc = self.editor.active().filter(|doc| doc.shows_text())?;
        let language = doc.highlighter.language();
        let text = doc.text();
        let (line, col) = text.pos_to_line_col(pos);
        let len = text.line_len(line);
        if len > LINE_MAX {
            return None;
        }
        let start = pos - col;
        let line_text = doc.text_range(start, start + len)?;
        if let Some(tag) = self.markup_component_at(doc, line, col, &line_text, true) {
            return Some(TextLink {
                doc: doc.id,
                revision: doc.revision,
                from: start + tag.segment_span.start,
                to: start + tag.segment_span.end,
                url: None,
                target: None,
            });
        }
        if !doc.lsp_attached() {
            if NAMELESS.contains(&language.id) {
                return None;
            }
            let caret = Selection::new(pos, pos);
            let code = || (doc.highlighter).comment_scope(text, caret, EMBED_SCAN).1;
            if language.tag_indent && code().id == language.id {
                return None;
            }
        }
        let chars: Vec<char> = line_text.chars().collect();
        let range = language.name_range(&chars, col)?;
        let mut tokens = Vec::new();
        if !doc.highlighter.known_code_tokens(line, &mut tokens) {
            return None;
        }
        let kind = tokens
            .iter()
            .find(|t| (t.start..t.end).contains(&range.start));
        if kind.is_some_and(|t| {
            matches!(
                t.kind,
                TokenKind::Keyword
                    | TokenKind::Comment
                    | TokenKind::String
                    | TokenKind::Escape
                    | TokenKind::Number
            )
        }) {
            return None;
        }
        Some(TextLink {
            doc: doc.id,
            revision: doc.revision,
            from: start + range.start,
            to: start + range.end,
            url: None,
            target: None,
        })
    }

    /// 返回光标处的链接。
    pub(in crate::app) fn link_at_caret(&self) -> Option<TextLink> {
        let caret = self.editor.active()?.selection.head;
        self.text_link_at(caret)
    }

    /// 打开光标处的链接，返回光标是否在链接上。
    pub(in crate::app) fn open_link_at_caret(&mut self) -> bool {
        let Some(link) = self.link_at_caret() else {
            return false;
        };
        if let Some(resolved) = link.target {
            if self.plugin_doc_root().is_some() {
                return false;
            }
            self.open_resolved_file_target(&resolved);
            return true;
        }
        let Some(url) = link.url else {
            return false;
        };
        self.open_link(&url);
        true
    }

    /// 打开光标处的链接；光标不在链接上时提示。
    pub(in crate::app) fn open_caret_link(&mut self) {
        if !self.open_link_at_caret() {
            self.flash(t!("editor-no-link"));
        }
    }

    /// 记下按住修饰键时鼠标下的链接或名字，供绘制下划线和切换指针；鼠标移动、修饰键变化时
    /// 调用，按住修饰键期间每绘制完一帧也调用（滚动、输入会改变鼠标下的文字）。
    pub(in crate::app) fn update_text_link(&mut self) {
        let link = (self.link_modifier())
            .then(|| self.in_hovered_pane(|app| app.link_under_mouse()))
            .flatten();
        if self.pointer.link != link {
            self.pointer.link = link;
            self.update_cursor_icon();
            self.request_redraw();
        }
    }

    /// 返回搜索结果标签页中位置 `pos` 所在可跳转行的整行范围，供按住修饰键时加下划线和切换指针。
    fn result_link_at(&self, pos: usize) -> Option<TextLink> {
        let doc = self.editor.active().filter(|doc| doc.shows_text())?;
        let links = self
            .panels
            .global
            .result_editors
            .get(&doc.id)
            .filter(|links| links.revision == doc.revision)?;
        let text = doc.text();
        let (line, _) = text.pos_to_line_col(pos);
        links.lines.get(line)?.as_ref()?;
        let from = text.line_start(line);
        let to = if line + 1 < text.line_count() {
            text.line_start(line + 1).saturating_sub(1)
        } else {
            text.end_pos()
        };
        Some(TextLink {
            doc: doc.id,
            revision: doc.revision,
            from,
            to,
            url: None,
            target: None,
        })
    }

    /// 返回前台窗格中鼠标指着的链接或名字；鼠标在行尾之后的空白处时没有。
    ///
    /// 按 `(doc.id, doc.revision, pos, picker.index.len(), ...)` 记忆最近一次结果，
    /// 避免按住 `⌘` 时每帧重复访问文件系统。
    fn link_under_mouse(&self) -> Option<TextLink> {
        let (x, y) = self.pointer.mouse;
        if !self.over_editor_text() {
            return None;
        }
        let pos = self.pos_under(x, y)?;
        let doc = self.editor.active().filter(|doc| doc.shows_text())?;
        let index_len = self.overlays.picker.index.len();
        let lsp_attached = doc.lsp_attached();
        let (line, _) = doc.text().pos_to_line_col(pos);
        let tokens_ready = doc.highlighter.known_code_tokens(line, &mut Vec::new());
        let root = self.editor.root();
        let extra_folders = self.extra_folders();
        let plugin_root = self.plugin_doc_root();
        if let Some(memo) = self.caches.hover_link.borrow().as_ref()
            && memo.doc == doc.id
            && memo.revision == doc.revision
            && memo.pos == pos
            && memo.index_len == index_len
            && memo.lsp_attached == lsp_attached
            && memo.tokens_ready == tokens_ready
            && memo.doc_path == doc.path
            && memo.root.as_deref() == root
            && memo.extra_folders == extra_folders
            && memo.plugin_root == plugin_root
        {
            return memo.link.clone();
        }
        let link = (self.result_link_at(pos))
            .or_else(|| self.text_link_at(pos))
            .or_else(|| self.definition_name_at(pos))
            .filter(|link| (link.from..link.to).contains(&pos));
        *self.caches.hover_link.borrow_mut() = Some(HoverLinkMemo {
            doc: doc.id,
            revision: doc.revision,
            pos,
            index_len,
            lsp_attached,
            tokens_ready,
            doc_path: doc.path.clone(),
            root: root.map(Path::to_path_buf),
            extra_folders,
            plugin_root,
            link: link.clone(),
        });
        link
    }

    /// 在源代码中跳到锚点 `anchor` 对应的标题行，返回是否找到；锚点的算法同预览。
    pub(in crate::app) fn go_to_heading(&mut self, anchor: &str) -> bool {
        let Some(text) = self
            .editor
            .active()
            .and_then(|doc| doc.text_range(0, usize::MAX))
        else {
            return false;
        };
        let wanted = crate::app::preview::markdown::percent_decode(anchor).to_lowercase();
        let md = winc_preview::markdown::parse(&text);
        let Some(block) = (md.heading_keys().iter()).position(|key| key.as_ref() == Some(&wanted))
        else {
            return false;
        };
        let line = md.lines[block];
        self.go_to(line, 0, 0);
        true
    }
}
