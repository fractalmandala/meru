//! 项目文件与组件引用解析：支持 `⌘` 单击（其他平台为 `Ctrl` 单击）在引号路径、
//! 注释/文档路径、类型别名、`tsconfig.json` / `jsconfig.json` 映射、ESM `.js -> .ts`、
//! Sass 局部文件、标记语言组件标签（`<TitlebarApp/>`、`<Accordion.Item>`）、
//! `import` / `export ... from` 语句、Rust `mod foo;` 以及按文件名回退之间跳转。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use winc_config::Json;

use super::definition::{Place, PlacesKind};
use super::*;

/// 解析出的项目文件目标及其可选的 0 起始行列号。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedFileTarget {
    /// 目标文件的绝对路径（或远端虚拟路径）。
    pub path: PathBuf,
    /// 目标行号（从 0 起）。
    pub line: Option<usize>,
    /// 目标列号（从 0 起）。
    pub col: Option<usize>,
}

/// 从 `tsconfig.json` 或 `jsconfig.json` 缓存的路径别名配置。
#[derive(Debug, Default)]
pub(crate) struct TsPathsConfig {
    /// `compilerOptions.baseUrl` 解析后的绝对目录。
    base_url: Option<PathBuf>,
    /// `compilerOptions.paths` 中的映射列表：`(模式, 替换目标列表)`。
    paths: Vec<(String, Vec<String>)>,
}

/// 标记语言中光标所在的组件标签信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MarkupTagAt {
    /// 整个标签名在当前行内的字符范围（如 `Accordion.Item`）。
    pub full_span: Range<usize>,
    /// 完整标签名。
    pub full_name: String,
    /// 基础组件名（复合标签中 `.` 之前的部分，如 `Accordion`）。
    pub base_name: String,
    /// 复合标签中光标所在的成员名（如 `Some("Item")`）。
    pub member_name: Option<String>,
    /// 光标所在片段在当前行内的字符范围。
    pub segment_span: Range<usize>,
}

/// 按文件名回退查找到的项目文件匹配项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SymbolFileMatch {
    /// 目标文件的绝对路径。
    pub path: PathBuf,
    /// 匹配等级：`0` 为区分大小写的精确主干名匹配，`1` 为忽略大小写或命名风格归一化匹配。
    pub tier: u8,
}

/// 解析后的引用路径与其可选行列号。
struct ParsedSpecifier<'a> {
    spec: &'a str,
    line: Option<usize>,
    col: Option<usize>,
}

/// 从单条 `import` / `export ... from` / 动态导入中提取的符号绑定。
struct ImportBinding {
    imported_name: String,
    specifier: String,
    /// 该绑定声明本身是否位于当前光标行上。
    at_caret: bool,
}

/// 无扩展名引用时依次尝试的文件扩展名。
const PROBE_EXTENSIONS: &[&str] = &[
    ".svelte", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".vue", ".astro", ".rs", ".sass", ".scss",
    ".css", ".json", ".md", ".toml", ".yaml", ".yml", ".py", ".go", ".html",
];

/// 目录引用时依次尝试的入口文件。
const INDEX_FILES: &[&str] = &[
    "index.ts",
    "index.tsx",
    "index.js",
    "index.svelte",
    "+page.svelte",
    "mod.rs",
    "lib.rs",
];

/// 索引文件所在的目录名也可参与符号名匹配。
const INDEX_STEM_FILES: &[&str] = &[
    "index.svelte",
    "index.ts",
    "index.tsx",
    "index.js",
    "index.jsx",
    "mod.rs",
];

/// 1 级 barrel 文件跟随与导入扫描最多读取的字节数。
const MAX_SCAN_BYTES: usize = 64 * 1024;

/// 向上查找 `tsconfig.json` / `package.json` 的最大目录层数。
const MAX_ROOT_DEPTH: usize = 16;

/// 判断引用字符串是否必须被安全守卫拒绝。
pub(super) fn is_rejected_specifier(raw: &str) -> bool {
    raw.is_empty()
        || raw.contains('\0')
        || raw.contains("://")
        || raw.contains("mailto:")
        || raw.contains("data:")
        || winc_backend::names_host(raw)
}

/// 判断地址中是否带有 `#L<行>` 或 `#L<行>C<列>` 形式的行号锚点。
pub(super) fn has_line_fragment(raw: &str) -> bool {
    raw.rsplit_once('#')
        .is_some_and(|(head, frag)| !head.is_empty() && parse_line_fragment(frag).is_some())
}

/// 判断路径是否存在明显的文件扩展名（长度 1..=12 的 ASCII 字母数字）。
pub(super) fn has_explicit_extension(spec: &str) -> bool {
    let parsed = parse_specifier_suffix(spec);
    let base = parsed.spec;
    let file_name = base.rsplit(['/', '\\']).next().unwrap_or(base);
    let Some((stem, ext)) = file_name.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && (1..=12).contains(&ext.len())
        && ext.chars().all(|c| c.is_ascii_alphanumeric())
}

/// 从行 `line` 的字符列 `col` 处以 `O(line_len)` 识别大写开头的标记语言组件标签。
///
/// 支持 `<TitlebarApp/>`、`<TitlebarApp prop={x}>`、`</TitlebarApp>` 和 `<Accordion.Item>`。
pub(crate) fn detect_markup_component_at(line: &str, col: usize) -> Option<MarkupTagAt> {
    let chars: Vec<char> = line.chars().collect();
    if col >= chars.len() {
        return None;
    }
    let is_tag_char = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
    if !is_tag_char(chars[col]) {
        return None;
    }
    let mut start = col;
    while start > 0 && is_tag_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = col + 1;
    while end < chars.len() && is_tag_char(chars[end]) {
        end += 1;
    }
    // 前面必须是 `<` 或 `</`，且 `<` 前不能紧跟标识符字符（排除泛型 `Array<Foo>` 与比较 `a<MAX`）。
    let open_idx = if start >= 2 && chars[start - 1] == '/' && chars[start - 2] == '<' {
        start - 2
    } else if start >= 1 && chars[start - 1] == '<' {
        start - 1
    } else {
        return None;
    };
    if open_idx > 0 {
        let prev = chars[open_idx - 1];
        if prev.is_alphanumeric() || prev == '_' || prev == '$' {
            return None;
        }
    }
    // 后面必须是行尾、空白、`/` 或 `>`。
    let valid_after = end == chars.len() || matches!(chars[end], ' ' | '\t' | '\r' | '/' | '>');
    if !valid_after {
        return None;
    }
    let first = chars[start];
    if !first.is_ascii_uppercase() {
        return None;
    }
    let full_name: String = chars[start..end].iter().collect();
    if full_name.ends_with('.') || full_name.contains("..") {
        return None;
    }
    if let Some(dot_offset) = full_name.find('.') {
        let dot = start + dot_offset;
        let base_name = full_name[..dot_offset].to_owned();
        let member = &full_name[dot_offset + 1..];
        let (member_name, segment_span) = if col > dot && !member.is_empty() {
            (Some(member.to_owned()), dot + 1..end)
        } else {
            (None, start..dot)
        };
        Some(MarkupTagAt {
            full_span: start..end,
            full_name,
            base_name,
            member_name,
            segment_span,
        })
    } else {
        Some(MarkupTagAt {
            full_span: start..end,
            base_name: full_name.clone(),
            full_name,
            member_name: None,
            segment_span: start..end,
        })
    }
}

/// 拆分引用路径后的 `?query`、`#L12[C5]` 与 `:12[:5]` 后缀（1 起始转为 0 起始）。
fn parse_specifier_suffix(raw: &str) -> ParsedSpecifier<'_> {
    let mut spec = raw.trim();
    let mut line = None;
    let mut col = None;

    // 去掉查询字符串（如 `?raw`、`?url`、`?inline`）。
    if let Some((before_q, after_q)) = spec.split_once('?') {
        spec = before_q;
        if let Some((_, frag)) = after_q.split_once('#')
            && let Some((l, c)) = parse_line_fragment(frag)
        {
            line = Some(l);
            col = c;
        }
    }

    // 仅当 `#` 不在开头时才解析行号锚点，避免破坏 Node `#utils/foo` 子路径导入。
    if let Some((before_h, frag)) = spec.rsplit_once('#')
        && !before_h.is_empty()
    {
        if let Some((l, c)) = parse_line_fragment(frag) {
            spec = before_h;
            line = Some(l);
            col = c;
        } else {
            spec = before_h;
        }
    }

    // 解析末尾的 `:line` 或 `:line:col`（避开 Windows 盘符 `C:\...`）。
    if line.is_none()
        && let Some((base, l, c)) = split_colon_position(spec)
    {
        spec = base;
        line = Some(l);
        col = c;
    }

    ParsedSpecifier { spec, line, col }
}

/// 解析 `L12` 或 `L12C5`（1 起始，返回 0 起始）。
fn parse_line_fragment(frag: &str) -> Option<(usize, Option<usize>)> {
    let rest = frag.strip_prefix('L').or_else(|| frag.strip_prefix('l'))?;
    if rest.is_empty() {
        return None;
    }
    let (line_str, col_str) = match rest.find(['C', 'c']) {
        Some(idx) => (&rest[..idx], Some(&rest[idx + 1..])),
        None => (rest, None),
    };
    let line: usize = line_str.parse().ok()?;
    if line == 0 || !line_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let col = match col_str {
        Some(cs) if !cs.is_empty() && cs.bytes().all(|b| b.is_ascii_digit()) => {
            let c: usize = cs.parse().ok()?;
            Some(c.saturating_sub(1))
        }
        Some(_) => return None,
        None => None,
    };
    Some((line - 1, col))
}

/// 拆分末尾 `:line` 或 `:line:col`（1 起始，返回 0 起始）。
fn split_colon_position(spec: &str) -> Option<(&str, usize, Option<usize>)> {
    let (prefix, last) = spec.rsplit_once(':')?;
    if prefix.is_empty() || last.is_empty() || !last.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let last_num: usize = last.parse().ok()?;
    if let Some((base, mid)) = prefix.rsplit_once(':')
        && !base.is_empty()
        && !mid.is_empty()
        && mid.bytes().all(|b| b.is_ascii_digit())
    {
        let mid_num: usize = mid.parse().ok()?;
        if mid_num > 0 {
            return Some((base, mid_num - 1, Some(last_num.saturating_sub(1))));
        }
    }
    // 排除形如 `C` 的 Windows 盘符前缀。
    if prefix.len() == 1 && prefix.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }
    if last_num == 0 {
        return None;
    }
    Some((prefix, last_num - 1, None))
}

/// 对路径的 `.` 和 `..` 分量做纯词法归一化，不访问文件系统。
pub(super) fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => out.push(comp.as_os_str()),
            },
            Component::Normal(s) => out.push(s),
        }
    }
    out
}

/// 从 `tsconfig.json` / `jsconfig.json` 文本中解析 `compilerOptions.baseUrl` 与 `paths`。
fn parse_ts_paths(pkg_root: &Path, text: &str) -> TsPathsConfig {
    let Some((Json::Object(root), _)) = Json::parse_jsonc(text) else {
        return TsPathsConfig::default();
    };
    let Some(Json::Object(opts)) = root.get("compilerOptions") else {
        return TsPathsConfig::default();
    };
    let base_url = opts
        .get("baseUrl")
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty() && !is_rejected_specifier(s))
        .map(|s| normalize_lexical(&pkg_root.join(s)));
    let mut paths = Vec::new();
    if let Some(Json::Object(map)) = opts.get("paths") {
        for (pattern, value) in map {
            if let Json::Array(arr) = value {
                let targets: Vec<String> = arr
                    .iter()
                    .filter_map(Json::as_str)
                    .filter(|s| !s.is_empty() && !is_rejected_specifier(s))
                    .map(str::to_owned)
                    .collect();
                if !targets.is_empty() {
                    paths.push((pattern.clone(), targets));
                }
            }
        }
    }
    TsPathsConfig { base_url, paths }
}

/// 根据 `tsconfig` `paths` 配置将 `spec` 展开为候选路径。
fn expand_ts_paths(config: &TsPathsConfig, pkg_root: &Path, spec: &str) -> Vec<PathBuf> {
    let origin = config.base_url.as_deref().unwrap_or(pkg_root);
    let mut out = Vec::new();
    // 精确匹配优先。
    for (pattern, targets) in &config.paths {
        if !pattern.contains('*') && pattern == spec {
            for target in targets {
                out.push(normalize_lexical(&origin.join(target)));
            }
        }
    }
    // 通配符匹配按前缀长度降序尝试。
    let mut wildcard_matches: Vec<(usize, &str, &[String])> = Vec::new();
    for (pattern, targets) in &config.paths {
        if let Some((prefix, suffix)) = pattern.split_once('*')
            && let Some(after_prefix) = spec.strip_prefix(prefix)
            && let Some(matched) = after_prefix.strip_suffix(suffix)
        {
            wildcard_matches.push((prefix.len(), matched, targets));
        }
    }
    wildcard_matches.sort_by_key(|(len, _, _)| std::cmp::Reverse(*len));
    for (_, matched, targets) in wildcard_matches {
        for target in targets {
            let replaced = if let Some((tp, ts)) = target.split_once('*') {
                format!("{tp}{matched}{ts}")
            } else {
                target.clone()
            };
            out.push(normalize_lexical(&origin.join(replaced)));
        }
    }
    // 仅当设置了 `baseUrl` 时也按 `baseUrl/<spec>` 尝试。
    if let Some(base) = &config.base_url
        && !spec.starts_with('.')
        && !spec.starts_with('/')
    {
        out.push(normalize_lexical(&base.join(spec)));
    }
    out
}

/// 剥离字符串中连字符与下划线，用于风格无关的 ASCII 忽略大小写比较。
fn normalized_stem(s: &str) -> String {
    s.chars()
        .filter(|&c| c != '-' && c != '_')
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// 计算两个路径的公共目录分量数量。
fn shared_dir_components(a: &Path, b: &Path) -> usize {
    let ap = a.parent().unwrap_or(a);
    let bp = b.parent().unwrap_or(b);
    ap.components()
        .zip(bp.components())
        .take_while(|(x, y)| x == y)
        .count()
}

/// 判断目标扩展名是否符合调用方语言的偏好顺序。
fn is_preferred_ext_for_caller(caller: &Path, target: &Path) -> bool {
    let caller_ext = caller
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let target_ext = target
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match (caller_ext.as_deref(), target_ext.as_deref()) {
        (Some("svelte"), Some("svelte")) => true,
        (Some("rs"), Some("rs")) => true,
        (Some("vue"), Some("vue")) => true,
        (Some("astro"), Some("astro")) => true,
        (
            Some("ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts"),
            Some("ts" | "tsx" | "svelte" | "js" | "jsx"),
        ) => true,
        (
            None | Some(_),
            Some("svelte" | "ts" | "tsx" | "rs" | "js" | "jsx" | "vue" | "astro"),
        ) if !matches!(
            caller_ext.as_deref(),
            Some("svelte" | "rs" | "vue" | "astro")
        ) =>
        {
            true
        }
        _ => false,
    }
}

/// 在文件文本中匹配 `symbol` 对应的 JS/TS/Svelte/Vue/Astro 导入或重导出绑定。
fn find_js_import_bindings(text: &str, symbol: &str, caret_line: usize) -> Vec<ImportBinding> {
    let mut bindings = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    let mut scanned = 0usize;
    while i < lines.len() && scanned < MAX_SCAN_BYTES {
        let line = lines[i];
        scanned += line.len() + 1;
        let trimmed = line.trim_start();

        // 收集单行或多行 `import ... from '...'` / `export ... from '...'` 语句。
        let is_import_export = (trimmed.starts_with("import ")
            || trimmed.starts_with("import{")
            || trimmed.starts_with("import*")
            || trimmed.starts_with("export ")
            || trimmed.starts_with("export{")
            || trimmed.starts_with("export*"))
            && !trimmed.starts_with("import(");
        if is_import_export {
            let start_line = i;
            let mut stmt = trimmed.to_owned();
            while !stmt.contains(';')
                && !has_from_specifier(&stmt)
                && !is_side_effect_import(&stmt)
                && i + 1 < lines.len()
                && i - start_line < 64
                && scanned < MAX_SCAN_BYTES
            {
                i += 1;
                let next = lines[i];
                scanned += next.len() + 1;
                stmt.push(' ');
                stmt.push_str(next.trim());
            }
            if let Some(mut binding) = parse_import_statement(&stmt, symbol) {
                binding.at_caret = (start_line..=i).contains(&caret_line);
                if binding.at_caret {
                    bindings.insert(0, binding);
                } else {
                    bindings.push(binding);
                }
            }
        }

        // 动态 `import('...')` 或 `require('...')`：剥离行尾注释并解析真实绑定标识符。
        let code = strip_js_line_comment(line);
        if (code.contains("import(") || code.contains("require("))
            && let Some(mut binding) = parse_dynamic_import_binding(code, symbol)
        {
            binding.at_caret = i == caret_line;
            if binding.at_caret {
                bindings.insert(0, binding);
            } else {
                bindings.push(binding);
            }
        }
        i += 1;
    }
    bindings
}

/// 剥离引号之外的 `//` 单行注释。
fn strip_js_line_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'\'' || b == b'"' || b == b'`' {
            quote = Some(b);
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

/// 判断字符是否可出现在 JS/TS 标识符中。
fn is_js_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// 判断字符串是否为合法 JS/TS 标识符。
fn is_js_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' || first == '$' => {
            chars.all(is_js_ident_char)
        }
        _ => false,
    }
}

/// 剥离前导的 `export`、`const`、`let`、`var` 关键字（要求词边界）。
fn strip_leading_binding_keywords(mut s: &str) -> &str {
    loop {
        let trimmed = s.trim_start();
        let mut stripped = None;
        for kw in ["export", "const", "let", "var"] {
            if let Some(rest) = trimmed.strip_prefix(kw)
                && rest.starts_with(|c: char| c.is_whitespace() || c == '{')
            {
                stripped = Some(rest);
                break;
            }
        }
        match stripped {
            Some(rest) => s = rest,
            None => return trimmed,
        }
    }
}

/// 在已剥离注释的单行代码中查找引号之外的 `import('...')` / `require('...')`。
fn find_dynamic_import(code: &str) -> Option<(usize, &str)> {
    let bytes = code.as_bytes();
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'\'' || b == b'"' || b == b'`' {
            quote = Some(b);
            i += 1;
            continue;
        }
        for needle in ["import(", "require("] {
            if code[i..].starts_with(needle) {
                let before_ok = i == 0
                    || code[..i]
                        .chars()
                        .next_back()
                        .is_none_or(|c| !is_js_ident_char(c));
                if before_ok {
                    let tail = code[i + needle.len()..].trim_start();
                    if let Some(spec) = extract_quoted(tail) {
                        return Some((i, spec));
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// 解析单行 `const/let/var <lhs> = ... import('...') / require('...')` 中的精确绑定。
fn parse_dynamic_import_binding(code: &str, symbol: &str) -> Option<ImportBinding> {
    let (call_pos, spec) = find_dynamic_import(code)?;
    let before_call = &code[..call_pos];

    // 取最后一个顶层 `;` 之后的语句片段。
    let mut stmt_start = 0;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for (idx, b) in before_call.bytes().enumerate() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            continue;
        }
        if b == b'\'' || b == b'"' || b == b'`' {
            quote = Some(b);
        } else if b == b';' {
            stmt_start = idx + 1;
        }
    }
    let stmt = &before_call[stmt_start..];

    // 在顶层（深度为 0）寻找赋值符号 `=`（跳过 `==`/`!=`/`<=`/`>=`/`=>`）。
    let bytes = stmt.as_bytes();
    let mut depth = 0usize;
    let mut quote = None;
    let mut escaped = false;
    let mut eq_pos = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' | b'"' | b'`' => quote = Some(b),
            b'{' | b'[' | b'(' => depth += 1,
            b'}' | b']' | b')' => depth = depth.saturating_sub(1),
            b'=' if depth == 0 => {
                let prev = i.checked_sub(1).map(|p| bytes[p]);
                let next = bytes.get(i + 1).copied();
                let is_op = matches!(prev, Some(b'=' | b'!' | b'<' | b'>'))
                    || matches!(next, Some(b'=' | b'>'));
                if !is_op {
                    eq_pos = Some(i);
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let eq_pos = eq_pos?;
    let target = strip_leading_binding_keywords(&stmt[..eq_pos]).trim();

    if let Some(inner) = target.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        for raw_entry in split_top_level_commas(inner) {
            let entry = strip_default_value(raw_entry).trim();
            if entry.is_empty() {
                continue;
            }
            if let Some((orig, local)) = entry.split_once(':') {
                let orig = orig.trim();
                let local = local.trim();
                if is_js_ident(orig) && is_js_ident(local) && local == symbol {
                    return Some(ImportBinding {
                        imported_name: orig.to_owned(),
                        specifier: spec.to_owned(),
                        at_caret: false,
                    });
                }
            } else if is_js_ident(entry) && entry == symbol {
                return Some(ImportBinding {
                    imported_name: entry.to_owned(),
                    specifier: spec.to_owned(),
                    at_caret: false,
                });
            }
        }
        return None;
    }

    if is_js_ident(target) && target == symbol {
        return Some(ImportBinding {
            imported_name: "default".to_owned(),
            specifier: spec.to_owned(),
            at_caret: false,
        });
    }
    None
}

/// 按顶层 `,` 分割字符串（忽略引号与嵌套括号内的 `,`）。
fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for (idx, b) in s.bytes().enumerate() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'\'' | b'"' | b'`' => quote = Some(b),
            b'{' | b'[' | b'(' => depth += 1,
            b'}' | b']' | b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                parts.push(&s[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

/// 剥离解构项末尾的默认值 `= ...`（忽略引号与嵌套括号）。
fn strip_default_value(entry: &str) -> &str {
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for (idx, b) in entry.bytes().enumerate() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'\'' | b'"' | b'`' => quote = Some(b),
            b'{' | b'[' | b'(' => depth += 1,
            b'}' | b']' | b')' => depth = depth.saturating_sub(1),
            b'=' if depth == 0 => return &entry[..idx],
            _ => {}
        }
    }
    entry
}

/// 判断语句是否已包含 `from '<spec>'` 或 `from "<spec>"`。
fn has_from_specifier(stmt: &str) -> bool {
    find_from_keyword(stmt).is_some()
}

/// 判断是否为副作用导入 `import '<spec>'`。
fn is_side_effect_import(stmt: &str) -> bool {
    let rest = stmt.strip_prefix("import").map(str::trim_start);
    rest.is_some_and(|r| (r.starts_with('\'') || r.starts_with('"')) && extract_quoted(r).is_some())
}

/// 定位 `from` 关键字及其紧随的引号模块路径（避开路径字符串内部的 `/from/`）。
fn find_from_keyword(stmt: &str) -> Option<(usize, &str)> {
    let bytes = stmt.as_bytes();
    let mut idx = 0;
    let mut found = None;
    let mut quote: Option<u8> = None;
    while idx < bytes.len() {
        let b = bytes[idx];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            idx += 1;
            continue;
        }
        if b == b'\'' || b == b'"' {
            quote = Some(b);
            idx += 1;
            continue;
        }
        if idx + 4 <= bytes.len() && &bytes[idx..idx + 4] == b"from" {
            let before_ok =
                idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric() && bytes[idx - 1] != b'_';
            let after_ok = idx + 4 < bytes.len()
                && matches!(bytes[idx + 4], b' ' | b'\t' | b'\'' | b'"');
            if before_ok && after_ok {
                let tail = stmt[idx + 4..].trim_start();
                if let Some(spec) = extract_quoted(tail) {
                    found = Some((idx, spec));
                }
            }
        }
        idx += 1;
    }
    found
}

/// 从 `from '<spec>'` 中提取引号内的模块路径。
fn extract_from_specifier(stmt: &str) -> Option<&str> {
    find_from_keyword(stmt).map(|(_, spec)| spec)
}

/// 提取开头成对单引号或双引号中的内容。
fn extract_quoted(s: &str) -> Option<&str> {
    let quote = s.chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let rest = &s[1..];
    let end = rest.find(quote)?;
    let inner = &rest[..end];
    (!inner.is_empty()).then_some(inner)
}

/// 从单条 `import`/`export ... from` 语句中找出绑定到 `symbol` 的项。
fn parse_import_statement(stmt: &str, symbol: &str) -> Option<ImportBinding> {
    let (from_pos, spec) = find_from_keyword(stmt)?;
    let head = stmt[..from_pos]
        .trim()
        .strip_prefix("import")
        .or_else(|| stmt[..from_pos].trim().strip_prefix("export"))?
        .trim();
    let head = head.strip_prefix("type").map_or(head, |r| {
        if r.starts_with([' ', '{', '*']) {
            r.trim()
        } else {
            head
        }
    });

    // 解析花括号 `{ Orig as Alias, Foo }`。
    if let (Some(open), Some(close)) = (head.find('{'), head.rfind('}'))
        && open < close
    {
        let inside = &head[open + 1..close];
        for entry in inside.split(',') {
            let entry = entry.trim();
            let entry = entry.strip_prefix("type ").map_or(entry, str::trim);
            if entry.is_empty() {
                continue;
            }
            if let Some((orig, alias)) = split_as(entry) {
                if alias == symbol {
                    return Some(ImportBinding {
                        imported_name: orig.to_owned(),
                        specifier: spec.to_owned(),
                        at_caret: false,
                    });
                }
            } else if entry == symbol {
                return Some(ImportBinding {
                    imported_name: entry.to_owned(),
                    specifier: spec.to_owned(),
                    at_caret: false,
                });
            }
        }
        // 同时支持 `import Default, { Named } from '...'`。
        let before = head[..open].trim().trim_end_matches(',').trim();
        if before == symbol {
            return Some(ImportBinding {
                imported_name: "default".to_owned(),
                specifier: spec.to_owned(),
                at_caret: false,
            });
        }
        return None;
    }

    // 解析 `* as Ns`。
    if let Some(rest) = head.strip_prefix('*')
        && let Some(alias) = rest.trim().strip_prefix("as ")
        && alias.trim() == symbol
    {
        return Some(ImportBinding {
            imported_name: "*".to_owned(),
            specifier: spec.to_owned(),
            at_caret: false,
        });
    }

    // 解析默认导入 `import TitlebarApp from '...'`。
    if head == symbol {
        return Some(ImportBinding {
            imported_name: "default".to_owned(),
            specifier: spec.to_owned(),
            at_caret: false,
        });
    }
    None
}

/// 拆分 `Orig as Alias`。
fn split_as(entry: &str) -> Option<(&str, &str)> {
    let mut parts = entry.split_whitespace();
    let orig = parts.next()?;
    let kw = parts.next()?;
    let alias = parts.next()?;
    if kw == "as" && parts.next().is_none() {
        Some((orig, alias))
    } else {
        None
    }
}

/// 检查 Rust 源码中是否声明了 `mod <symbol>;`（排除内联 `mod foo {`），并返回所在行号（从 0 起）。
fn find_rust_mod_decl(text: &str, symbol: &str) -> Option<usize> {
    if symbol.is_empty() || !symbol.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    for (idx, line) in text.lines().enumerate() {
        let mut s = line.trim();
        if s.starts_with("//") {
            continue;
        }
        if let Some(rest) = s.strip_prefix("pub") {
            let rest = rest.trim_start();
            if let Some(after_paren) = rest.strip_prefix('(')
                && let Some(close) = after_paren.find(')')
            {
                s = after_paren[close + 1..].trim_start();
            } else {
                s = rest;
            }
        }
        if let Some(after_mod) = s.strip_prefix("mod ") {
            let after_mod = after_mod.trim_start();
            if let Some(tail) = after_mod.strip_prefix(symbol) {
                let tail = tail.trim_start();
                if tail.starts_with(';') {
                    return Some(idx);
                }
            }
        }
    }
    None
}

/// 判断路径是否为需要尝试 1 级 barrel 跟随的入口文件。
fn is_barrel_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| INDEX_STEM_FILES.iter().any(|f| name.eq_ignore_ascii_case(f)))
}

/// 在 barrel 文件内容中查找重导出 `wanted` 的子模块路径。
fn find_barrel_reexport<'a>(content: &'a str, wanted: &str) -> Option<&'a str> {
    for line in content.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("export") {
            continue;
        }
        if let Some(spec) = extract_from_specifier(trimmed)
            && let (Some(open), Some(close)) = (trimmed.find('{'), trimmed.rfind('}'))
            && open < close
        {
            for entry in trimmed[open + 1..close].split(',') {
                let entry = entry.trim();
                let entry = entry.strip_prefix("type ").map_or(entry, str::trim);
                if let Some((_, alias)) = split_as(entry) {
                    if alias == wanted {
                        return Some(spec);
                    }
                } else if entry == wanted {
                    return Some(spec);
                }
            }
        }
    }
    None
}

/// 收集 barrel 文件中所有的 `export * from '<spec>'` 目标。
fn find_barrel_star_exports(content: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if (trimmed.starts_with("export *") || trimmed.starts_with("export*"))
            && let Some(spec) = extract_from_specifier(trimmed)
        {
            out.push(spec);
        }
    }
    out
}

/// 若词法分析已将组件标签（或其 `<` 起始符）归类为注释或字符串，则拒绝将其视作模板组件标签。
fn tokens_reject_tag(tag: &MarkupTagAt, tokens: &[winc_syntax::Token]) -> bool {
    let span = &tag.full_span;
    tokens.iter().any(|t| {
        matches!(
            t.kind,
            winc_syntax::TokenKind::Comment | winc_syntax::TokenKind::String
        ) && t.start < span.end
            && t.end > span.start
    })
}

impl App {
    /// 判断项目文件是否存在；远端路径只查内存已知状态，绝不执行阻塞 RPC。
    pub(in crate::app) fn project_file_exists(&self, path: &Path) -> bool {
        if winc_backend::is_remote(path) {
            self.known_folder(path) == Some(false)
                || self.overlays.picker.index.position_of(path).is_some()
        } else {
            winc_backend::fs::is_file(path)
        }
    }

    /// 返回允许解析项目引用文件的根目录集合（工作区根目录、附加目录；无工作区时为当前文档目录）。
    fn allowed_project_roots(&self, from_doc: &Path) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        if let Some(root) = self.editor.root() {
            roots.push(normalize_lexical(root));
        }
        for extra in self.extra_folders() {
            let norm = normalize_lexical(&extra);
            if !roots.contains(&norm) {
                roots.push(norm);
            }
        }
        if roots.is_empty()
            && let Some(dir) = from_doc.parent()
        {
            roots.push(normalize_lexical(dir));
        }
        roots
    }

    /// 检查归一化路径是否落在允许的项目根目录之内。
    fn within_allowed_roots(&self, candidate: &Path, from_doc: &Path) -> bool {
        let norm = normalize_lexical(candidate);
        self.allowed_project_roots(from_doc)
            .iter()
            .any(|root| norm.starts_with(root))
    }

    /// 检查候选路径及其符号链接真实目标是否都落在允许的项目根目录之内。
    ///
    /// 远端路径退回到纯词法 [`Self::within_allowed_roots`]，避免执行阻塞 RPC。
    fn within_allowed_roots_canonical(&self, candidate: &Path, from_doc: &Path) -> bool {
        if !self.within_allowed_roots(candidate, from_doc) {
            return false;
        }
        if winc_backend::is_remote(candidate) || winc_backend::is_remote(from_doc) {
            return true;
        }
        let Ok(real_candidate) = winc_config::files::canonicalize(candidate) else {
            return true;
        };
        self.allowed_project_roots(from_doc).iter().any(|root| {
            let real_root =
                winc_config::files::canonicalize(root).unwrap_or_else(|_| root.clone());
            real_candidate.starts_with(&real_root)
        })
    }

    /// 查找距离 `from_doc` 最近的包根目录（包含 `tsconfig.json`、`jsconfig.json` 或 `package.json`）。
    fn nearest_package_root(&self, from_doc: &Path) -> PathBuf {
        let ws_root = self.editor.root().map(normalize_lexical);
        let fallback = ws_root
            .clone()
            .or_else(|| from_doc.parent().map(normalize_lexical))
            .unwrap_or_default();
        let Some(start_dir) = from_doc.parent() else {
            return fallback;
        };
        if winc_backend::is_remote(start_dir) {
            return fallback;
        }
        let mut cur = start_dir.to_path_buf();
        for _ in 0..MAX_ROOT_DEPTH {
            if winc_backend::fs::is_file(cur.join("tsconfig.json"))
                || winc_backend::fs::is_file(cur.join("jsconfig.json"))
                || winc_backend::fs::is_file(cur.join("package.json"))
            {
                return normalize_lexical(&cur);
            }
            if ws_root.as_deref() == Some(normalize_lexical(&cur).as_path()) {
                break;
            }
            if !cur.pop() {
                break;
            }
        }
        fallback
    }

    /// 获取（并缓存）包根目录对应的 `tsconfig.json` / `jsconfig.json` 路径别名配置。
    fn cached_ts_paths(&self, pkg_root: &Path) -> Arc<TsPathsConfig> {
        let key = normalize_lexical(pkg_root);
        let cache: &RefCell<HashMap<PathBuf, Arc<TsPathsConfig>>> = &self.caches.ts_paths;
        if let Some(existing) = cache.borrow().get(&key) {
            return Arc::clone(existing);
        }
        let mut config = TsPathsConfig::default();
        if !winc_backend::is_remote(&key) {
            for name in ["tsconfig.json", "jsconfig.json"] {
                let file = key.join(name);
                if let Ok(text) = winc_backend::fs::read_to_string(&file) {
                    let parsed = parse_ts_paths(&key, &text);
                    if config.base_url.is_none() {
                        config.base_url = parsed.base_url;
                    }
                    if config.paths.is_empty() {
                        config.paths = parsed.paths;
                    }
                }
            }
        }
        let arc = Arc::new(config);
        cache.borrow_mut().insert(key, Arc::clone(&arc));
        arc
    }

    /// 解析引号内的项目文件或模块引用。
    ///
    /// 显式相对路径（`./`、`../`）在非插件文档下可正常解析；别名、工作区相对路径与裸路径受工作区限制。
    pub(in crate::app) fn resolve_project_specifier(
        &self,
        from_doc: &Path,
        raw: &str,
    ) -> Option<ResolvedFileTarget> {
        self.resolve_project_specifier_inner(from_doc, raw, false)
    }

    /// 解析受工作区根目录限制的项目文件引用（用于注释/文档中的无引号路径）。
    pub(in crate::app) fn resolve_project_specifier_confined(
        &self,
        from_doc: &Path,
        raw: &str,
    ) -> Option<ResolvedFileTarget> {
        self.resolve_project_specifier_inner(from_doc, raw, true)
    }

    fn resolve_project_specifier_inner(
        &self,
        from_doc: &Path,
        raw: &str,
        confine_all: bool,
    ) -> Option<ResolvedFileTarget> {
        if self.plugin_doc_root().is_some() || is_rejected_specifier(raw) {
            return None;
        }
        let parsed = parse_specifier_suffix(raw);
        let spec = parsed.spec;
        if spec.is_empty() || is_rejected_specifier(spec) {
            return None;
        }
        let from_dir = from_doc.parent()?;
        let pkg_root = self.nearest_package_root(from_doc);
        let ws_root = self.editor.root().map(normalize_lexical);

        let mut candidates: Vec<(PathBuf, bool)> = Vec::new();
        let is_relative = spec.starts_with("./") || spec.starts_with("../");

        // 1. 显式相对路径。
        if is_relative {
            candidates.push((normalize_lexical(&from_dir.join(spec)), !confine_all));
        }

        // 2. SvelteKit / Web 内置别名与 `tsconfig.json` / `jsconfig.json` `paths`。
        let ts_cfg = self.cached_ts_paths(&pkg_root);
        for p in expand_ts_paths(&ts_cfg, &pkg_root, spec) {
            candidates.push((p, false));
        }
        let mut alias_roots = vec![pkg_root.clone()];
        if let Some(ws) = &ws_root
            && ws != &pkg_root
        {
            alias_roots.push(ws.clone());
        }
        for root in &alias_roots {
            if let Some(rest) = spec.strip_prefix("$lib/") {
                candidates.push((normalize_lexical(&root.join("src/lib").join(rest)), false));
            } else if spec == "$lib" {
                candidates.push((normalize_lexical(&root.join("src/lib")), false));
            } else if let Some(rest) = spec.strip_prefix("$components/") {
                candidates.push((
                    normalize_lexical(&root.join("src/lib/components").join(rest)),
                    false,
                ));
                candidates.push((
                    normalize_lexical(&root.join("src/components").join(rest)),
                    false,
                ));
            } else if let Some(rest) = spec.strip_prefix("@/") {
                candidates.push((normalize_lexical(&root.join("src").join(rest)), false));
                candidates.push((normalize_lexical(&root.join(rest)), false));
            } else if let Some(rest) = spec.strip_prefix("~/") {
                candidates.push((normalize_lexical(&root.join("src").join(rest)), false));
                candidates.push((normalize_lexical(&root.join(rest)), false));
            } else if let Some(rest) = spec.strip_prefix('#')
                && !rest.is_empty()
            {
                candidates.push((normalize_lexical(&root.join("src").join(rest)), false));
                candidates.push((normalize_lexical(&root.join(rest)), false));
            }
        }

        // 3. 工作区根目录相对路径（如 `src/...`、`crates/...`、`/src/...`）。
        if !is_relative {
            let trimmed = spec.trim_start_matches('/');
            if let Some(ws) = &ws_root {
                candidates.push((normalize_lexical(&ws.join(trimmed)), false));
            }
            for extra in self.extra_folders() {
                candidates.push((normalize_lexical(&extra.join(trimmed)), false));
            }
            // 4. 同目录下的裸文件名/子路径。
            candidates.push((normalize_lexical(&from_dir.join(spec)), false));
        }

        for (cand, allow_escape) in candidates {
            if !allow_escape && !self.within_allowed_roots(&cand, from_doc) {
                continue;
            }
            if let Some(path) = self.probe_candidate_file(&cand) {
                let confined = if confine_all {
                    self.within_allowed_roots_canonical(&path, from_doc)
                } else {
                    self.within_allowed_roots(&path, from_doc)
                };
                if !allow_escape && !confined {
                    continue;
                }
                return Some(ResolvedFileTarget {
                    path,
                    line: parsed.line,
                    col: parsed.col,
                });
            }
        }

        // 5. 回退到文件索引的路径后缀匹配（需含 `/` 或显式扩展名）。
        if (spec.contains('/') || has_explicit_extension(spec))
            && let Some(path) = self.index_suffix_fallback(from_doc, spec)
            && if confine_all {
                self.within_allowed_roots_canonical(&path, from_doc)
            } else {
                self.within_allowed_roots(&path, from_doc)
            }
        {
            return Some(ResolvedFileTarget {
                path,
                line: parsed.line,
                col: parsed.col,
            });
        }
        None
    }

    /// 按精确文件、ESM `.js -> .ts`、无扩展名、目录入口与 Sass partial 顺序探测候选路径。
    fn probe_candidate_file(&self, cand: &Path) -> Option<PathBuf> {
        // 1. 精确文件。
        if self.project_file_exists(cand) {
            return Some(cand.to_path_buf());
        }

        // 2. TypeScript / Svelte ESM 扩展名重映射（保留 `routes.svelte.js -> routes.svelte.ts`）。
        if let Some(ext) = cand.extension().and_then(|e| e.to_str()) {
            let remaps: &[&str] = match ext.to_ascii_lowercase().as_str() {
                "js" => &["ts", "tsx"],
                "jsx" => &["tsx", "ts"],
                "mjs" => &["mts", "ts"],
                "cjs" => &["cts", "ts"],
                _ => &[],
            };
            for next in remaps {
                let mapped = cand.with_extension(next);
                if self.project_file_exists(&mapped) {
                    return Some(mapped);
                }
            }
        }

        // 3. 无扩展名探测（附加扩展名，避免破坏带 `.svelte` 的双扩展名）。
        let raw_os = cand.as_os_str();
        for ext in PROBE_EXTENSIONS {
            let mut joined = raw_os.to_os_string();
            joined.push(ext);
            let with_ext = PathBuf::from(joined);
            if self.project_file_exists(&with_ext) {
                return Some(with_ext);
            }
        }

        // 4. 目录入口 / barrel 探测。
        for index in INDEX_FILES {
            let entry = cand.join(index);
            if self.project_file_exists(&entry) {
                return Some(entry);
            }
        }

        // 5. Sass / SCSS partial 探测。
        if let (Some(parent), Some(file_name)) =
            (cand.parent(), cand.file_name().and_then(|n| n.to_str()))
        {
            let stem = file_name
                .strip_suffix(".sass")
                .or_else(|| file_name.strip_suffix(".scss"))
                .unwrap_or(file_name);
            for partial in [
                format!("_{stem}.sass"),
                format!("_{stem}.scss"),
                format!("{stem}.sass"),
                format!("{stem}.scss"),
            ] {
                let p = parent.join(partial);
                if self.project_file_exists(&p) {
                    return Some(p);
                }
            }
            for partial in ["_index.sass", "_index.scss"] {
                let p = cand.join(partial);
                if self.project_file_exists(&p) {
                    return Some(p);
                }
            }
        }

        None
    }

    /// 在 `picker.index` 中按路径后缀匹配引用目标。
    fn index_suffix_fallback(&self, from_doc: &Path, spec: &str) -> Option<PathBuf> {
        let index = &self.overlays.picker.index;
        if index.is_empty() {
            return None;
        }
        let cleaned = spec.replace('\\', "/");
        let cleaned = cleaned.trim_start_matches("./").trim_start_matches('/');
        let mut suffixes: Vec<String> = vec![cleaned.to_owned()];
        if !has_explicit_extension(cleaned) {
            for ext in [".svelte", ".ts", ".tsx", ".js", ".jsx", ".rs"] {
                suffixes.push(format!("{cleaned}{ext}"));
            }
            for idx in ["index.ts", "index.tsx", "index.js", "index.svelte", "mod.rs"] {
                suffixes.push(format!("{cleaned}/{idx}"));
            }
        }
        // 处理形如 `@scope/pkg/button` 的包内子路径。
        if cleaned.starts_with('@') {
            let parts: Vec<&str> = cleaned.split('/').collect();
            if parts.len() >= 3 {
                let tail = parts[2..].join("/");
                suffixes.push(tail.clone());
                for idx in ["index.ts", "index.tsx", "index.js", "index.svelte"] {
                    suffixes.push(format!("{tail}/{idx}"));
                }
                for ext in [".ts", ".tsx", ".svelte", ".js"] {
                    suffixes.push(format!("{tail}{ext}"));
                }
            }
        }

        let here = from_doc.parent();
        let mut best: Option<(std::cmp::Reverse<usize>, usize, PathBuf)> = None;
        for i in 0..index.len() {
            let Some(file) = index.file(i) else {
                continue;
            };
            let matched = suffixes.iter().any(|suffix| {
                let Some(at) = file.path.len().checked_sub(suffix.len()) else {
                    return false;
                };
                (at == 0 || file.path.as_bytes()[at - 1] == b'/')
                    && file.path.is_char_boundary(at)
                    && file.path[at..].eq_ignore_ascii_case(suffix)
            });
            if !matched {
                continue;
            }
            let Some(abs) = index.absolute(i) else {
                continue;
            };
            let shared = here.map_or(0, |h| {
                abs.components()
                    .zip(h.components())
                    .take_while(|(a, b)| a == b)
                    .count()
            });
            let key = (std::cmp::Reverse(shared), abs.components().count());
            if best
                .as_ref()
                .is_none_or(|(bs, bl, _)| key < (*bs, *bl))
            {
                best = Some((key.0, key.1, abs));
            }
        }
        best.map(|(_, _, p)| p)
    }

    /// 打开已解析的项目文件目标，并在新标签上记录来源标签与行列跳转。
    pub(in crate::app) fn open_resolved_file_target(&mut self, target: &ResolvedFileTarget) {
        if self.plugin_doc_root().is_some() {
            return;
        }
        let opener = self.editor.active().map(|d| d.id);
        let count = self.editor.documents.len();
        let (line, col) = (target.line, target.col);
        self.open_path_then(&target.path, move |app| {
            if let Some(ln) = line {
                app.jump_to(ln, col.unwrap_or(0), 0);
            }
        });
        if self.editor.documents.len() > count
            && let Some(id) = opener
        {
            self.editor.set_tab_opener(id);
        }
    }

    /// 从当前文档的导入语句或 Rust `mod` 声明解析符号对应的目标文件（支持 1 级 barrel 跟随）。
    fn resolve_imported_file_for_symbol(
        &self,
        text: &str,
        from_path: &Path,
        symbol: &str,
        member: Option<&str>,
        caret_line: usize,
        direct_only: bool,
    ) -> Option<ResolvedFileTarget> {
        if self.plugin_doc_root().is_some() || symbol.is_empty() {
            return None;
        }

        // 1. JS / TS / Svelte / Vue / Astro 导入与重导出。
        for binding in find_js_import_bindings(text, symbol, caret_line) {
            if direct_only && !binding.at_caret {
                continue;
            }
            if let Some(resolved) = self.resolve_project_specifier(from_path, &binding.specifier) {
                let target_path = if member.is_some() || is_barrel_file(&resolved.path) {
                    self.follow_barrel_once(
                        &resolved.path,
                        symbol,
                        &binding.imported_name,
                        member,
                    )
                    .unwrap_or(resolved.path)
                } else {
                    resolved.path
                };
                if target_path != from_path {
                    return Some(ResolvedFileTarget {
                        path: target_path,
                        line: resolved.line,
                        col: resolved.col,
                    });
                }
            }
        }

        // 2. Rust `mod <symbol>;` 声明。
        if let Some(mod_line) = find_rust_mod_decl(text, symbol)
            && (!direct_only || mod_line == caret_line)
            && let Some(from_dir) = from_path.parent()
        {
            let mut candidates = vec![
                from_dir.join(format!("{symbol}.rs")),
                from_dir.join(symbol).join("mod.rs"),
            ];
            if let Some(stem) = from_path.file_stem().and_then(|s| s.to_str())
                && !matches!(stem, "mod" | "lib" | "main")
            {
                candidates.push(from_dir.join(stem).join(format!("{symbol}.rs")));
                candidates.push(from_dir.join(stem).join(symbol).join("mod.rs"));
            }
            for cand in candidates {
                if self.project_file_exists(&cand) && cand != from_path {
                    return Some(ResolvedFileTarget {
                        path: normalize_lexical(&cand),
                        line: None,
                        col: None,
                    });
                }
            }
        }

        None
    }

    /// 跟随 1 级 barrel 文件（如 `index.ts`、`mod.rs`）查找实际导出子模块或复合组件文件。
    fn follow_barrel_once(
        &self,
        barrel: &Path,
        base: &str,
        imported_name: &str,
        member: Option<&str>,
    ) -> Option<PathBuf> {
        if winc_backend::is_remote(barrel) {
            return None;
        }
        let wanted = member.unwrap_or(imported_name);
        if wanted == "default" || wanted == "*" {
            return None;
        }
        let barrel_dir = barrel.parent()?;
        let (bytes, _) = winc_backend::fs::read_range(barrel, 0, MAX_SCAN_BYTES as u32).ok()?;
        let content = String::from_utf8_lossy(&bytes);

        // 显式重导出 `export { default as Orig } from './Orig.svelte'` / `export { Orig } from './Orig.js'`。
        if let Some(subspec) = find_barrel_reexport(&content, wanted)
            && let Some(target) = self.resolve_project_specifier(barrel, subspec)
        {
            return Some(target.path);
        }

        // 复合组件直接按文件名探测：`AccordionItem.svelte`、`Item.svelte`、`Orig.svelte`。
        let mut names = Vec::new();
        if let Some(m) = member {
            names.push(format!("{base}{m}"));
            names.push(m.to_owned());
        } else {
            names.push(wanted.to_owned());
        }
        for name in &names {
            for ext in [".svelte", ".ts", ".tsx", ".js", ".jsx"] {
                let p = barrel_dir.join(format!("{name}{ext}"));
                if self.project_file_exists(&p) {
                    return Some(normalize_lexical(&p));
                }
            }
        }

        // `export * from './AccordionItem.svelte'`。
        for subspec in find_barrel_star_exports(&content) {
            if let Some(target) = self.resolve_project_specifier(barrel, subspec) {
                let stem = target
                    .path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default();
                if names.iter().any(|n| n.eq_ignore_ascii_case(stem)) {
                    return Some(target.path);
                }
            }
        }

        None
    }

    /// 判断标记语言行 `line` 的第 `col` 列是否位于真实模板标记的组件标签上。
    ///
    /// 会排除内嵌脚本/样式（`comment_scope` 的语言不具备 `tag_indent`）、`svg` 以及
    /// 注释或字符串词法区间内的 `<Tag>` 文本。
    /// `require_cached_tokens` 为 `true` 时，若该行词法尚未缓存则返回 `None`。
    pub(in crate::app) fn markup_component_at(
        &self,
        doc: &winc_editor::Document,
        line: usize,
        col: usize,
        line_text: &str,
        require_cached_tokens: bool,
    ) -> Option<MarkupTagAt> {
        let language = doc.highlighter.language();
        if !language.tag_indent || language.id == "svg" {
            return None;
        }
        let tag = detect_markup_component_at(line_text, col)?;
        let line_start = doc.text().line_start(line);
        let caret = Selection::new(line_start, line_start);
        let (_, scope_lang) = doc.highlighter.comment_scope(doc.text(), caret, 2000);
        if !scope_lang.tag_indent {
            return None;
        }
        let mut tokens = Vec::new();
        let has_tokens = doc.highlighter.known_code_tokens(line, &mut tokens);
        if require_cached_tokens && !has_tokens {
            return None;
        }
        if has_tokens && tokens_reject_tag(&tag, &tokens) {
            return None;
        }
        Some(tag)
    }

    /// 仅当光标直接位于 `import`/`export ... from`/`require` 绑定声明、Rust `mod foo;`
    /// 或真实模板标记组件标签上时打开目标文件。
    pub(in crate::app) fn open_direct_import_or_tag_at_caret(&mut self) -> bool {
        self.open_imported_file_at_caret_inner(true)
    }

    /// 尝试按导入语句、Rust `mod` 声明或标记语言组件标签直接打开目标文件。
    pub(in crate::app) fn open_imported_file_at_caret(&mut self) -> bool {
        self.open_imported_file_at_caret_inner(false)
    }

    fn open_imported_file_at_caret_inner(&mut self, direct_only: bool) -> bool {
        if self.plugin_doc_root().is_some() {
            return false;
        }
        let (caret_line, caret_col, needs_tokens) = {
            let Some(doc) = self.editor.active() else {
                return false;
            };
            if !doc.shows_text() || doc.path.is_none() {
                return false;
            }
            let text_obj = doc.text();
            let (caret_line, caret_col) = text_obj.pos_to_line_col(doc.selection.head);
            let needs_tokens = doc.highlighter.language().tag_indent
                && doc.highlighter.language().id != "svg"
                && !doc.highlighter.known_code_tokens(caret_line, &mut Vec::new());
            (caret_line, caret_col, needs_tokens)
        };
        if needs_tokens && let Some(doc) = self.editor.active_mut() {
            doc.highlight_tokens(caret_line, &mut Vec::new());
        }
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(from_path) = doc.path.clone() else {
            return false;
        };
        let text_obj = doc.text();
        let line_len = text_obj.line_len(caret_line);
        let line_start = doc.selection.head - caret_col;
        let line_text = doc.text_range(line_start, line_start + line_len);

        let markup_tag = line_text
            .as_deref()
            .and_then(|line| self.markup_component_at(doc, caret_line, caret_col, line, false));
        let (symbol, member, is_markup_tag) = if let Some(tag) = markup_tag {
            (tag.base_name, tag.member_name, true)
        } else {
            let word = self
                .name_span()
                .and_then(|(from, to)| doc.text_range(from, to))
                .unwrap_or_default();
            if word.is_empty() {
                return false;
            }
            (word, None, false)
        };

        let Some(full_text) = doc.text_range(0, usize::MAX) else {
            return false;
        };
        let target = self.resolve_imported_file_for_symbol(
            &full_text,
            &from_path,
            &symbol,
            member.as_deref(),
            caret_line,
            direct_only && !is_markup_tag,
        );
        let Some(target) = target else {
            return false;
        };
        if target.path == from_path {
            return false;
        }
        self.open_resolved_file_target(&target);
        true
    }

    /// 光标位于标记语言大写组件标签上时返回该标签的 `(base_name, member_name)`。
    pub(in crate::app) fn markup_component_at_caret(&self) -> Option<(String, Option<String>)> {
        let doc = self.editor.active().filter(|d| d.shows_text())?;
        let text = doc.text();
        let (line, col) = text.pos_to_line_col(doc.selection.head);
        let len = text.line_len(line);
        let start = doc.selection.head - col;
        let content = doc.text_range(start, start + len)?;
        let tag = self.markup_component_at(doc, line, col, &content, false)?;
        Some((tag.base_name, tag.member_name))
    }

    /// 按文件名在项目中查找与 `symbol` 匹配的文件（不执行无界目录遍历）。
    pub(in crate::app) fn find_project_files_for_symbol(
        &self,
        symbol: &str,
        from_path: &Path,
    ) -> Vec<SymbolFileMatch> {
        if self.plugin_doc_root().is_some() || symbol.is_empty() {
            return Vec::new();
        }
        let sym_norm = normalized_stem(symbol);
        if sym_norm.is_empty() {
            return Vec::new();
        }
        let from_norm = normalize_lexical(from_path);
        let allowed_roots = self.allowed_project_roots(from_path);
        let mut seen: HashSet<PathBuf> = HashSet::new();
        let mut candidates: Vec<PathBuf> = Vec::new();

        let mut push_path = |p: PathBuf| {
            let norm = normalize_lexical(&p);
            if norm != from_norm
                && allowed_roots.iter().any(|r| norm.starts_with(r))
                && seen.insert(norm.clone())
            {
                candidates.push(norm);
            }
        };

        // 1. 工作区文件索引。
        let index = &self.overlays.picker.index;
        for i in 0..index.len() {
            if let Some(abs) = index.absolute(i) {
                push_path(abs);
            }
        }

        // 2. 已打开的文档。
        for doc in &self.editor.documents {
            if let Some(path) = &doc.path {
                push_path(path.clone());
            }
        }

        // 3. 仅当索引尚未构建完成时，扫描有限个直属目录（非递归、仅本机）。
        if index.is_empty() && !winc_backend::is_remote(from_path) {
            let mut dirs = Vec::new();
            if let Some(from_dir) = from_path.parent() {
                dirs.push(from_dir.to_path_buf());
                dirs.push(from_dir.join("components"));
            }
            if let Some(root) = self.editor.root() {
                dirs.push(root.join("src/lib"));
                dirs.push(root.join("src/lib/components"));
                dirs.push(root.join("src/components"));
                dirs.push(root.join("src"));
            }
            for dir in dirs {
                if let Ok(entries) = winc_backend::fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        if entry.kind.is_file()
                            || (entry.kind.is_symlink() && winc_backend::fs::is_file(entry.path()))
                        {
                            push_path(entry.path());
                        }
                    }
                }
            }
        }

        let mut matches: Vec<SymbolFileMatch> = Vec::new();
        for path in candidates {
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let is_index = INDEX_STEM_FILES
                .iter()
                .any(|f| file_name.eq_ignore_ascii_case(f));
            let stem = if is_index {
                path.parent()
                    .and_then(|d| d.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or_default()
            } else {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
            };
            let tier = if stem == symbol {
                Some(0)
            } else if stem.eq_ignore_ascii_case(symbol) || normalized_stem(stem) == sym_norm {
                Some(1)
            } else {
                None
            };
            if let Some(tier) = tier
                && self.within_allowed_roots_canonical(&path, from_path)
            {
                matches.push(SymbolFileMatch { path, tier });
            }
        }

        let rel_of = |p: &Path| winc_editor::display_path(p, self.editor.root());
        matches.sort_by_key(|m| {
            (
                m.tier,
                !is_preferred_ext_for_caller(from_path, &m.path),
                std::cmp::Reverse(shared_dir_components(from_path, &m.path)),
                m.path.components().count(),
                rel_of(&m.path),
            )
        });
        matches
    }

    /// 按符号名直接打开匹配到的项目文件（无唯一结果时弹出选择列表）。
    pub(in crate::app) fn open_project_file_by_symbol(
        &mut self,
        symbol: &str,
        from_path: &Path,
    ) -> bool {
        let matches = self.find_project_files_for_symbol(symbol, from_path);
        if matches.is_empty() {
            return false;
        }
        self.open_or_show_symbol_files(symbol, &matches);
        true
    }

    /// 打开单个（或唯一精确）符号文件匹配项，或在多处匹配时列出选择器。
    pub(in crate::app) fn open_or_show_symbol_files(
        &mut self,
        symbol: &str,
        matches: &[SymbolFileMatch],
    ) {
        let tier0: Vec<&SymbolFileMatch> = matches.iter().filter(|m| m.tier == 0).collect();
        let chosen: Vec<&SymbolFileMatch> = if !tier0.is_empty() {
            tier0
        } else {
            matches.iter().collect()
        };
        if chosen.len() == 1 {
            let place = self.symbol_file_place(chosen[0]);
            let opener = self.editor.active().map(|d| d.id);
            let count = self.editor.documents.len();
            self.open_place(&place, symbol);
            if self.editor.documents.len() > count
                && let Some(id) = opener
            {
                self.editor.set_tab_opener(id);
            }
        } else {
            let items: Vec<Place> = chosen.iter().map(|m| self.symbol_file_place(m)).collect();
            self.show_places(PlacesKind::Definitions, symbol.to_owned(), items);
        }
    }

    fn symbol_file_place(&self, m: &SymbolFileMatch) -> Place {
        let relative = winc_editor::display_path(&m.path, self.editor.root());
        Place {
            path: m.path.clone(),
            preview: relative.clone(),
            relative,
            line: 0,
            col: Some(0),
            protocol_range: None,
            marks: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests;
