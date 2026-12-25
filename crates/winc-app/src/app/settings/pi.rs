//! Pi 设置页：读写代理面板使用的 `pi-chat.json`，其它字段保持不变。

use pi_chat_core::settings::{AccessMode, ThinkingLevel};

use super::*;
use crate::app::tools::chat::save_settings_fields;

impl App {
    /// 打开设置时读入 `pi-chat.json`。没有文件时用默认值，绘制时不再读磁盘。
    pub(in crate::app) fn load_pi_settings(&mut self) {
        self.settings.pi =
            crate::app::tools::chat::load_chat_settings(self.chat_settings_file().as_deref());
    }

    /// 把 `fields` 写入 `pi-chat.json`，并让代理面板上已显示的权限、模型和思考级别跟上。
    pub(in crate::app) fn write_pi_fields(&mut self, fields: &[(&str, serde_json::Value)]) {
        let Some(path) = self.chat_settings_file() else {
            self.notify(NoticeKind::Warning, t!("settings-pi-no-file"));
            return;
        };
        if let Err(error) = save_settings_fields(&path, fields) {
            self.notify(NoticeKind::Error, error.to_string());
            return;
        }
        let pi = &self.settings.pi;
        self.tools.chat.access_mode = pi.access_mode;
        self.tools.chat.settings_model = pi.model.clone();
        self.tools.chat.settings_thinking = pi.thinking_level;
        self.tools.chat.access_loaded = true;
    }

    /// 提交程序、提供方或模型。空的程序名写回默认的 `pi`；空的提供方和模型写 `null`。
    pub(in crate::app) fn commit_pi_text(&mut self, setting: Setting, value: Option<String>) {
        let text = value.unwrap_or_default();
        let (key, json) = match setting {
            Setting::PiBinary => {
                let binary = if text.is_empty() {
                    "pi".to_owned()
                } else {
                    text
                };
                self.settings.pi.binary = binary.clone();
                ("binary", serde_json::json!(binary))
            }
            Setting::PiProvider => {
                let provider = (!text.is_empty()).then_some(text);
                self.settings.pi.provider = provider.clone();
                ("provider", serde_json::json!(provider))
            }
            Setting::PiModel => {
                let model = (!text.is_empty()).then_some(text);
                self.settings.pi.model = model.clone();
                ("model", serde_json::json!(model))
            }
            _ => return,
        };
        self.write_pi_fields(&[(key, json)]);
    }

    /// 把开关的当前值写入对应字段。
    pub(in crate::app) fn write_pi_switch(&mut self, setting: Setting) {
        let pi = &self.settings.pi;
        let (key, value) = match setting {
            Setting::PiAutoCompaction => ("auto_compaction", serde_json::json!(pi.auto_compaction)),
            Setting::PiAutoRetry => ("auto_retry", serde_json::json!(pi.auto_retry)),
            Setting::PiAutoTitles => (
                "auto_session_titles",
                serde_json::json!(pi.auto_session_titles),
            ),
            _ => return,
        };
        self.write_pi_fields(&[(key, value)]);
    }

    /// 选中思考级别、权限、回车行为或后续消息的第 `index` 项并写入文件。
    pub(in crate::app) fn set_pi_choice(&mut self, setting: Setting, index: usize) {
        let (key, value) = match setting {
            Setting::PiThinking => {
                let Some(&choice) = ThinkingLevel::ALL.get(index) else {
                    return;
                };
                self.settings.pi.thinking_level = choice;
                (
                    "thinking_level",
                    serde_json::to_value(choice).unwrap_or_default(),
                )
            }
            Setting::PiAccess => {
                let Some(&choice) = AccessMode::ALL.get(index) else {
                    return;
                };
                self.settings.pi.access_mode = choice;
                (
                    "access_mode",
                    serde_json::to_value(choice).unwrap_or_default(),
                )
            }
            Setting::PiEnter => {
                let Some(&choice) = crate::layout::PI_ENTER.get(index) else {
                    return;
                };
                self.settings.pi.enter_while_running = choice;
                (
                    "enter_while_running",
                    serde_json::to_value(choice).unwrap_or_default(),
                )
            }
            Setting::PiFollowUp => {
                let Some(&choice) = crate::layout::PI_FOLLOW.get(index) else {
                    return;
                };
                self.settings.pi.follow_up_mode = choice;
                (
                    "follow_up_mode",
                    serde_json::to_value(choice).unwrap_or_default(),
                )
            }
            _ => return,
        };
        self.write_pi_fields(&[(key, value)]);
        self.request_redraw();
    }
}

/// 思考级别菜单的项，顺序同 [`ThinkingLevel::ALL`]。
pub(crate) fn pi_thinking_menu() -> Vec<crate::app::input::context_menu::MenuEntry> {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    (0..ThinkingLevel::ALL.len())
        .map(|i| MenuEntry::Item(MenuCommand::PiChoice(Setting::PiThinking, i), true))
        .collect()
}

/// 权限菜单的项，顺序同 [`AccessMode::ALL`]。
pub(crate) fn pi_access_menu() -> Vec<crate::app::input::context_menu::MenuEntry> {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    (0..AccessMode::ALL.len())
        .map(|i| MenuEntry::Item(MenuCommand::PiChoice(Setting::PiAccess, i), true))
        .collect()
}

/// 回车行为菜单的项，顺序同 [`crate::layout::PI_ENTER`]。
pub(crate) fn pi_enter_menu() -> Vec<crate::app::input::context_menu::MenuEntry> {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    (0..crate::layout::PI_ENTER.len())
        .map(|i| MenuEntry::Item(MenuCommand::PiChoice(Setting::PiEnter, i), true))
        .collect()
}

/// 后续消息菜单的项，顺序同 [`crate::layout::PI_FOLLOW`]。
pub(crate) fn pi_follow_menu() -> Vec<crate::app::input::context_menu::MenuEntry> {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    (0..crate::layout::PI_FOLLOW.len())
        .map(|i| MenuEntry::Item(MenuCommand::PiChoice(Setting::PiFollowUp, i), true))
        .collect()
}

/// 当前选中的选项是否是菜单里的第 `index` 项。
pub(crate) fn pi_choice_checked(app: &App, setting: Setting, index: usize) -> bool {
    match setting {
        Setting::PiThinking => {
            ThinkingLevel::ALL.get(index) == Some(&app.settings.pi.thinking_level)
        }
        Setting::PiAccess => AccessMode::ALL.get(index) == Some(&app.settings.pi.access_mode),
        Setting::PiEnter => {
            crate::layout::PI_ENTER.get(index) == Some(&app.settings.pi.enter_while_running)
        }
        Setting::PiFollowUp => {
            crate::layout::PI_FOLLOW.get(index) == Some(&app.settings.pi.follow_up_mode)
        }
        _ => false,
    }
}

/// 菜单项的名称。
pub(crate) fn pi_choice_label(setting: Setting, index: usize) -> &'static str {
    match setting {
        Setting::PiThinking => ThinkingLevel::ALL
            .get(index)
            .map_or("", |&choice| crate::layout::pi_thinking_label(choice)),
        Setting::PiAccess => AccessMode::ALL
            .get(index)
            .map_or("", |&choice| crate::layout::pi_access_label(choice)),
        Setting::PiEnter => crate::layout::PI_ENTER
            .get(index)
            .map_or("", |&choice| crate::layout::pi_enter_label(choice)),
        Setting::PiFollowUp => crate::layout::PI_FOLLOW
            .get(index)
            .map_or("", |&choice| crate::layout::pi_follow_label(choice)),
        _ => "",
    }
}
