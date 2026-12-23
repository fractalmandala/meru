//! 语言服务器的状态文案、菜单和按文件分组的问题列表。

use winc_core::Lines;
use winc_lsp::{Position, PositionEncoding, Severity};

use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuLabel};

use super::*;

/// 问题条目（LSP、插件、终端运行命令共用）。
#[derive(Debug, Clone)]
pub(crate) struct Problem {
    /// 提供未打开文件诊断的服务器。
    pub(in crate::app) source: Option<LspSource>,
    /// 文件路径。
    pub(crate) path: PathBuf,
    /// 协议位置。
    pub(crate) position: Position,
    /// 当前文档中的字符偏移，文档未打开时为空。
    pub(in crate::app) offset: Option<usize>,
    /// 字符偏移所对应的文档版本。
    pub(in crate::app) revision: Option<u64>,
    /// 服务器协商的位置编码。
    pub(in crate::app) encoding: PositionEncoding,
    /// 诊断说明。
    pub(crate) message: String,
    /// 诊断级别；条数超过上限时先舍去级别低的。
    pub(crate) severity: Option<Severity>,
}

impl App {
    /// 语言服务器模块开启，并且有适用于该语言的内置命令或配置覆盖。
    fn lsp_language(&self, doc: &Document) -> bool {
        let language = doc.highlighter.language().id;
        self.lsp_enabled()
            && !self.lsp_off(language)
            && (self
                .lsp_commands_at(language, doc.path.as_deref())
                .is_some()
                || winc_lsp::servers_for(language).next().is_some())
    }

    /// 说明当前文档不适合交给服务器的原因。
    fn lsp_unavailable(&self, doc: &Document) -> &'static str {
        if doc.is_large() {
            t!("lsp-large-file")
        } else {
            t!("lsp-unavailable")
        }
    }

    /// 返回当前文档的状态栏文案：「名称 · 状态」，尚未确定服务器时名称为「语言服务器」。
    ///
    /// 服务器就绪时只有服务器名称，诊断计数由状态栏的 [`StatusKey::Problems`] 单独显示；
    /// 进度的标题和失败的原因见 [`Self::lsp_status_tip`]。文档使用多个服务器时显示最需要注意的
    /// 一个；都已就绪时为主服务器的名称加其余服务器的个数。
    pub(crate) fn lsp_status(&self) -> Option<String> {
        let (state, others) = self.lsp_state()?;
        Some(match state {
            LspState::Ready(key, _) if others > 0 => {
                t!("lsp-ready-more", server = key.name(), count = others)
            }
            state => state_text(&state),
        })
    }

    /// 返回状态项的悬停提示：状态栏省略的原因、进度标题、诊断条数和失败原因。文档使用多个
    /// 服务器时逐一列出。导航目标在状态下方注明所用服务器的项目。
    pub(crate) fn lsp_status_tip(&self) -> Option<String> {
        let doc = self.editor.active()?;
        let (state, _) = self.lsp_state()?;
        let probe = self.lsp.probes.get(&doc.id);
        let origin = self
            .lsp
            .navigation_origin(doc.id)
            .and_then(NavigationOrigin::borrowed_source)
            .map(|key| key.as_ref())
            .filter(|key| self.lsp.uses(doc.id, key));
        let status_for = |key: &ServerKey| {
            let state = self.server_state(doc, key);
            let status = state_tip(self, &state).unwrap_or_else(|| state_text(&state));
            if origin == Some(key) {
                let project = winc_editor::display_path(&key.root, None);
                let source = t!("lsp-origin-project", project = project.as_str());
                format!("{status}\n{source}")
            } else {
                status
            }
        };
        if origin.is_some() {
            return Some(
                self.lsp
                    .keys(doc.id)
                    .map(status_for)
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
        let several = probe.is_some_and(|probe| probe.servers.len() > 1);
        if !several {
            return Some(match state {
                LspState::Unavailable => self.lsp_unavailable(doc).to_owned(),
                LspState::Missing => match probe.and_then(|p| p.servers.first()) {
                    Some(Found {
                        server: Err(error), ..
                    }) => error.clone(),
                    _ => t!("lsp-missing").to_owned(),
                },
                state => state_tip(self, &state).unwrap_or_else(|| state_text(&state)),
            });
        }
        let lines = probe.into_iter().flat_map(|p| &p.servers).map(|found| {
            match (&found.server, found.selected()) {
                (_, Some(key)) => status_for(key),
                (Err(error), _) => error.clone(),
                (Ok(key), None) => state_text(&LspState::Idle(Some(key))),
            }
        });
        Some(lines.collect::<Vec<_>>().join("\n"))
    }

    /// 返回当前文档的语言服务器状态及其余服务器的个数；当前文档的语言没有可用的服务器时为
    /// `None`。
    ///
    /// 文档使用多个服务器时，取最需要注意的一个（见 [`LspState::urgency`]）；都已就绪时取主服务器，
    /// 错误和警告条数为各服务器之和。
    fn lsp_state(&self) -> Option<(LspState<'_>, usize)> {
        let doc = self.editor.active()?;
        if !self.lsp_language(doc) {
            return None;
        }
        // 无事件循环时不自动查找服务器，仅在已有查找记录或正在查找时显示状态项。
        if self.link.proxy.is_none()
            && !self.lsp.pending.contains_key(&doc.id)
            && !self.lsp.probes.contains_key(&doc.id)
        {
            return None;
        }
        if !doc.supports_lsp() {
            return Some((LspState::Unavailable, 0));
        }
        let keys = self.lsp.keys(doc.id);
        let mut states = keys.map(|key| self.server_state(doc, key)).peekable();
        if states.peek().is_none() {
            let state = if self.lsp.pending.contains_key(&doc.id) {
                LspState::Searching
            } else if let Some(key) = self.lsp.own_keys(doc.id).next() {
                LspState::Idle(Some(key))
            } else if self.lsp.probes.contains_key(&doc.id) {
                LspState::Missing
            } else {
                LspState::Idle(None)
            };
            return Some((state, 0));
        }
        let mut total = 0;
        let mut counts = (0, 0);
        let mut shown: Option<LspState<'_>> = None;
        for state in states {
            total += 1;
            if let LspState::Ready(_, (errors, warnings)) = state {
                counts = (counts.0 + errors, counts.1 + warnings);
            }
            if shown.as_ref().is_none_or(|s| state.urgency() < s.urgency()) {
                shown = Some(state);
            }
        }
        let shown = match shown? {
            LspState::Ready(key, _) => LspState::Ready(key, counts),
            state => state,
        };
        Some((shown, total - 1))
    }

    /// 返回文档 `doc` 与服务器 `key` 之间的状态。
    fn server_state<'a>(&self, doc: &Document, key: &'a ServerKey) -> LspState<'a> {
        let hub = self.link.shared.lsp.borrow();
        let Some(server) = hub.get(key) else {
            return LspState::Idle(Some(key));
        };
        if server.error.is_some() {
            LspState::Failed(key, server.failed_start.is_none())
        } else if server.client.is_none() {
            LspState::Idle(Some(key))
        } else if server.stopping {
            LspState::Stopping(key)
        } else if self.lsp.elsewhere.contains(&doc.id) {
            LspState::Elsewhere(key)
        } else if let Some((_, title, percent)) = server.progress.last() {
            LspState::Progress(key, title.clone(), *percent)
        } else if server.caps.is_some() {
            let sent = self
                .lsp
                .sessions
                .get(key)
                .and_then(|s| s.documents.get(&doc.id));
            let counts = sent.map_or((0, 0), |sent| {
                let (pushed, pulled) = (sent.counts, sent.pulled);
                (pushed.0 + pulled.0, pushed.1 + pulled.1)
            });
            LspState::Ready(key, counts)
        } else {
            LspState::Starting(key)
        }
    }

    /// 构造语言服务器菜单。借用导航来源时启动本项目的服务器，停止和重启作用于当前进程。
    ///
    /// 状态栏菜单末尾一组是对本项目的选择：服务器在运行或项目已启用时列出「停用此项目的语言
    /// 服务器」，以及「不再为此项目询问」。文档使用多个服务器时，日志按服务器列在子菜单中。
    pub(in crate::app) fn lsp_menu(&self, id: DocumentId, full: bool) -> Vec<MenuEntry> {
        let Some(doc) = self
            .editor
            .document(id)
            .filter(|doc| self.lsp_language(doc))
        else {
            return Vec::new();
        };
        let keys: Vec<&ServerKey> = self.lsp.keys(id).collect();
        let hub = self.link.shared.lsp.borrow();
        let servers: Vec<_> = keys.iter().map(|key| hub.get(key)).collect();
        let running = servers
            .iter()
            .any(|s| s.is_some_and(|s| s.client.is_some() && !s.stopping));
        let guarded = self.lsp.navigation_origin(id).is_some();
        let can_adopt = guarded && self.lsp.own_keys(id).any(|key| !keys.contains(&key));
        let stopped = self.lsp.project_servers(id).any(|key| {
            hub.get(key)
                .is_none_or(|s| s.client.is_none() && (guarded || s.error.is_none()))
        });
        let failed = servers.iter().any(|s| s.is_some_and(|s| s.error.is_some()));
        let logged: Vec<bool> = servers.iter().map(Option::is_some).collect();
        drop(hub);
        let eligible = doc.supports_lsp();
        let mut entries = Vec::new();
        if full && !keys.is_empty() {
            for i in 0..keys.len() {
                entries.push(MenuEntry::Item(MenuCommand::LspInfo(i), false));
            }
            entries.push(MenuEntry::Separator);
        }
        entries.extend([
            MenuEntry::Item(
                MenuCommand::LspStart,
                eligible && (keys.is_empty() || stopped || can_adopt),
            ),
            MenuEntry::Item(MenuCommand::LspStop, running),
            MenuEntry::Item(MenuCommand::LspRestart, eligible && (running || failed)),
        ]);
        if full {
            entries.push(MenuEntry::Separator);
            match logged.as_slice() {
                [_, _, ..] => {
                    let items = (logged.iter().enumerate())
                        .map(|(i, &logged)| MenuEntry::Item(MenuCommand::LspLogOf(i), logged))
                        .collect();
                    entries.push(MenuEntry::Submenu(t!("lsp-log").into(), items));
                }
                _ => entries.push(MenuEntry::Item(
                    MenuCommand::LspLog,
                    logged.first() == Some(&true),
                )),
            }
            entries.extend([
                MenuEntry::Item(MenuCommand::LspProblems, self.lsp_running()),
                MenuEntry::Separator,
            ]);
            // 已启用的项目不会再询问：此时提供停用，未启用时提供不再询问。
            if running || self.lsp_approved(id) {
                entries.push(MenuEntry::Item(MenuCommand::LspRevoke, true));
            } else {
                entries.push(MenuEntry::Item(MenuCommand::LspSilence, !keys.is_empty()));
            }
            entries
        } else if eligible {
            vec![MenuEntry::Submenu(t!("lsp-menu").into(), entries)]
        } else {
            Vec::new()
        }
    }

    /// 返回状态栏语言服务器菜单中第 `index` 个服务器的名称与运行版本号。
    pub(in crate::app) fn lsp_info_label(&self, id: DocumentId, index: usize) -> MenuLabel {
        let Some(key) = self.lsp.keys(id).nth(index) else {
            return MenuLabel::plain("");
        };
        let name = key.name();
        let hub = self.link.shared.lsp.borrow();
        let version = hub
            .get(key)
            .and_then(|server| server.caps.as_ref())
            .and_then(|caps| caps.server_version.as_deref());
        match version {
            Some(version)
                if version
                    .strip_prefix(&name)
                    .is_some_and(|rest| rest.starts_with(char::is_whitespace)) =>
            {
                MenuLabel::plain(version)
            }
            Some(version) => MenuLabel::plain(&format!("{name} {version}")),
            None => MenuLabel::plain(&name),
        }
    }

    /// 返回日志子菜单中第 `index` 个服务器（按文档使用的顺序）的名称。
    pub(in crate::app) fn lsp_log_label(&self, id: DocumentId, index: usize) -> MenuLabel {
        let name = self.lsp.keys(id).nth(index).map(ServerKey::name);
        MenuLabel::plain(name.as_deref().unwrap_or(""))
    }

    /// 执行语言服务器菜单命令。其余命令仍由原调用方处理。
    pub(in crate::app) fn run_lsp_command(&mut self, command: MenuCommand, id: DocumentId) -> bool {
        let keys: Vec<ServerKey> = self.lsp.keys(id).cloned().collect();
        match command {
            MenuCommand::LspStart => self.probe_lsp(id, true),
            MenuCommand::LspStop | MenuCommand::LspRestart => {
                for key in &keys {
                    self.stop_lsp(key, command == MenuCommand::LspRestart);
                }
            }
            MenuCommand::LspLog => {
                if let Some(key) = keys.first() {
                    self.show_lsp_log(key);
                }
            }
            MenuCommand::LspLogOf(index) => {
                if let Some(key) = keys.get(index) {
                    self.show_lsp_log(key);
                }
            }
            MenuCommand::LspProblems => self.show_tool_tab(crate::app::tools::ToolKind::Problems),
            MenuCommand::LspRevoke => self.revoke_lsp(id),
            MenuCommand::LspSilence => {
                let own = self.lsp.own_keys(id).next().cloned();
                if let Some(key) = own {
                    self.silence_lsp(key);
                    self.sync_lsp_documents();
                }
            }
            _ => return false,
        }
        true
    }

    /// 启动查找到的服务器。导航目标手动启动时只使用本项目的命令。
    pub(super) fn lsp_start_found(&mut self, id: DocumentId) {
        let Some(probe) = self.lsp.probes.get(&id) else {
            return;
        };
        let epoch = probe.epoch;
        let mut keys: Vec<ServerKey> = self.lsp.project_servers(id).cloned().collect();
        {
            let hub = self.link.shared.lsp.borrow();
            keys.retain(|key| hub.project_revocation(&key.root) <= epoch);
        }
        let errors: Vec<_> = (probe.servers.iter())
            .filter_map(|found| Some((found.server.as_ref().err()?.clone(), found.install.clone())))
            .collect();
        let (offered, keys): (Vec<_>, Vec<_>) = {
            let policy = self.link.shared.lsp_policy(&self.state).borrow();
            keys.into_iter()
                .partition(|key| key.project.is_some() && !key.approved(&policy))
        };
        for key in offered {
            self.post_lsp_offer(key, true);
        }
        self.start_project_servers(&keys, Some(id));
        for (error, install) in errors {
            if let Some(install) = install {
                self.notify_lsp_install(error, install);
            } else {
                self.notify(crate::app::NoticeKind::Error, error);
            }
        }
    }

    /// 将协议日志、标准错误和退出说明放入只读标签。
    pub(super) fn show_lsp_log(&mut self, key: &ServerKey) {
        let hub = self.lsp_hub();
        let hub = hub.borrow();
        let Some(server) = hub.get(key) else {
            return;
        };
        let mut text = server.log.join("\n");
        if let Some(client) = &server.client {
            text.push('\n');
            text.push_str(&client.stderr());
        }
        if let Some(error) = &server.error {
            text.push('\n');
            text.push_str(error);
        }
        drop(hub);
        self.editor
            .show_output(&t!("lsp-log-name", server = key.name()), text.trim());
        self.relayout();
        self.request_redraw();
    }

    /// 返回共享 Hub 与本窗口的诊断版本号，供问题面板缓存判定失效。
    pub(in crate::app) fn diagnostics_revisions(&self) -> (u64, u64) {
        (
            self.lsp_hub().borrow().diagnostics_revision(),
            self.lsp.diagnostics_revision,
        )
    }

    /// 收集当前窗口全部来源的诊断条目（已打开文档的合并诊断 + 未打开文件的 LSP、插件、终端运行诊断）。
    pub(in crate::app) fn collect_problems(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        let mut open_docs = std::collections::HashSet::new();
        let mut open_paths = std::collections::HashSet::new();

        // 1. 已打开文档：`doc.diagnostics(...)` 已合并该文档的 LSP、插件与终端运行诊断，
        //    其 `range.start` 为当前文档中的 UTF-32 字符偏移。
        for doc in self.editor.documents.iter().filter(|doc| !doc.is_pending()) {
            let Some(path) = &doc.path else { continue };
            open_docs.insert(doc.id);
            open_paths.insert(path.clone());
            let encoding = PositionEncoding::Utf32;
            let rope = doc.text().rope();
            for (range, item) in doc.diagnostics(0..usize::MAX) {
                problems.push(Problem {
                    source: None,
                    path: path.clone(),
                    position: rope
                        .and_then(|text| encoding.position(text, range.start))
                        .unwrap_or(item.range.start),
                    offset: Some(range.start),
                    revision: Some(doc.revision),
                    encoding,
                    message: item.message.clone(),
                    severity: item.severity,
                });
            }
        }

        // 2. 未打开文件的后台 LSP 诊断。
        let hub = self.lsp_hub();
        let hub = hub.borrow();
        let owner = self.lsp_owner();
        for (key, server) in hub.servers() {
            let Some(caps) = &server.caps else { continue };
            if server.stopping || !hub.uses(key, owner) {
                continue;
            }
            let documents = self.lsp.sessions.get(key).map(|s| &s.documents);
            let source = hub.running_key(key).map(LspSource);
            for diagnostics in server.diagnostics.values() {
                // 其他窗口打开的文件按该窗口中的文本定位，由该窗口列出。
                if hub
                    .owner(key, &diagnostics.uri)
                    .is_some_and(|(o, _)| o != owner)
                {
                    continue;
                }
                let is_open = (documents.into_iter().flatten())
                    .find(|(_, sent)| sent.uri == diagnostics.uri)
                    .is_some_and(|(&id, _)| open_docs.contains(&id));
                if is_open {
                    continue;
                }
                let Some(path) = winc_editor::shell::lsp_path(&key.root, &diagnostics.uri) else {
                    continue;
                };
                if open_paths.contains(&path) {
                    continue;
                }
                for item in &diagnostics.items {
                    problems.push(Problem {
                        source: source.clone(),
                        path: path.clone(),
                        position: item.range.start,
                        offset: None,
                        revision: None,
                        encoding: caps.encoding,
                        message: item.message.clone(),
                        severity: item.severity,
                    });
                }
            }
        }
        drop(hub);

        // 3. 未打开文件的插件与终端运行命令诊断。
        for (path, item) in self.plugin_problem_items().chain(self.run_problem_items()) {
            if !open_paths.contains(path) {
                problems.push(Problem {
                    source: None,
                    path: path.to_path_buf(),
                    position: item.range.start,
                    offset: None,
                    revision: None,
                    encoding: PositionEncoding::Utf8,
                    message: item.message.clone(),
                    severity: item.severity,
                });
            }
        }
        problems
    }

    /// 清除当前诊断悬停卡片与行内提示；服务器停止或退出后诊断不再有效。
    pub(super) fn close_lsp_problems(&mut self) {
        self.dismiss_hover_card();
        self.forget_diagnostic_hint();
    }

    /// 打开指定诊断所在的源码并定位到对应的行与列。
    pub(in crate::app) fn open_problem(&mut self, problem: &Problem) {
        let path = problem.path.clone();
        let (position, encoding, offset, revision) = (
            problem.position,
            problem.encoding,
            problem.offset,
            problem.revision,
        );
        self.open_lsp_path_then(&path, problem.source.clone(), move |app| {
            let Some(doc) = app.editor.active() else {
                return;
            };
            let (line, col) = if let Some(rope) = doc.text().rope() {
                let offset = offset
                    .filter(|_| revision == Some(doc.revision))
                    .or_else(|| encoding.offset(rope, position));
                let Some(offset) = offset else {
                    return;
                };
                let line = rope.line_of(offset);
                (line, offset - rope.line_start(line))
            } else if let Some(off) = offset.filter(|_| revision == Some(doc.revision)) {
                let line = doc.text().line_of(off);
                (line, off - doc.text().line_start(line))
            } else {
                (position.line, position.character)
            };
            app.jump_to(line, col, 0);
        });
    }
}

/// 当前文档的语言服务器状态，供状态栏文案和悬停提示使用。
enum LspState<'a> {
    /// 文档不符合语言服务器的使用条件。
    Unavailable,
    /// 正在查找服务器。
    Searching,
    /// 未找到服务器。
    Missing,
    /// 服务器未启动；尚未确定服务器时为 `None`。
    Idle(Option<&'a ServerKey>),
    /// 服务器启动失败或异常退出，附带原因。
    Failed(&'a ServerKey, bool),
    /// 正在关闭。
    Stopping(&'a ServerKey),
    /// 同一文件已在另一个窗口中由该服务器提供功能，本窗口中的文档未关联。
    Elsewhere(&'a ServerKey),
    /// 服务器报告的进度：标题和百分比（0 到 100，未报告时为 `None`）。
    Progress(&'a ServerKey, String, Option<u32>),
    /// 已就绪，附带当前文档的错误和警告条数。
    Ready(&'a ServerKey, (usize, usize)),
    /// 正在启动。
    Starting(&'a ServerKey),
}

impl LspState<'_> {
    /// 返回文档使用多个服务器时状态的先后：数值小的更需要注意，状态栏显示最小的一个。
    fn urgency(&self) -> u8 {
        match self {
            Self::Failed(..) => 0,
            Self::Starting(_) => 1,
            Self::Progress(..) => 2,
            Self::Stopping(_) => 3,
            Self::Elsewhere(_) => 4,
            Self::Idle(_) => 5,
            Self::Ready(..) => 6,
            Self::Unavailable | Self::Searching | Self::Missing => 7,
        }
    }
}

/// 返回状态 `state` 在状态栏中的文案。
fn state_text(state: &LspState<'_>) -> String {
    match state {
        LspState::Unavailable => t!("lsp-unavailable-short").to_owned(),
        LspState::Searching => t!("lsp-status-searching").to_owned(),
        LspState::Missing => t!("lsp-status-missing").to_owned(),
        LspState::Idle(None) => t!("lsp-idle").to_owned(),
        LspState::Idle(Some(key)) => t!("lsp-idle-name", server = key.name()),
        LspState::Failed(key, true) => t!("lsp-status-crashed", server = key.name()),
        LspState::Failed(key, false) => t!("lsp-failed", server = key.name()),
        LspState::Elsewhere(key) => t!("lsp-elsewhere-short", server = key.name()),
        LspState::Stopping(key) => t!("lsp-stopping", server = key.name()),
        LspState::Progress(key, _, Some(percent)) => t!(
            "lsp-progress-percent",
            server = key.name(),
            percent = *percent
        ),
        LspState::Progress(key, _, None) => t!("lsp-progress", server = key.name()),
        LspState::Ready(key, _) => key.name(),
        LspState::Starting(key) => t!("lsp-starting", server = key.name()),
    }
}

/// 返回状态 `state` 在悬停提示中的文案；与状态栏相同的返回 `None`。
fn state_tip(app: &App, state: &LspState<'_>) -> Option<String> {
    Some(match state {
        LspState::Failed(key, crashed) => {
            let hub = app.link.shared.lsp.borrow();
            let error = hub.get(key)?.error.as_deref()?;
            format!("{}\n{error}", failure::title(key, *crashed))
        }
        LspState::Elsewhere(_) => t!("lsp-elsewhere").to_owned(),
        LspState::Progress(key, title, Some(percent)) => t!(
            "lsp-progress-title-percent",
            server = key.name(),
            title = title.as_str(),
            percent = *percent
        ),
        LspState::Progress(key, title, None) => {
            t!(
                "lsp-progress-title",
                server = key.name(),
                title = title.as_str()
            )
        }
        LspState::Ready(key, (errors, warnings)) => t!(
            "lsp-ready",
            server = key.name(),
            errors = *errors,
            warnings = *warnings
        ),
        _ => return None,
    })
}

/// 返回诊断级别的先后：错误在前，提示在后。未标明级别的按错误处理，与协议对客户端的建议一致。
pub(in crate::app) fn severity_rank(severity: Option<Severity>) -> u8 {
    match severity {
        None | Some(Severity::Error) => 0,
        Some(Severity::Warning) => 1,
        Some(Severity::Information) => 2,
        Some(Severity::Hint) => 3,
    }
}
