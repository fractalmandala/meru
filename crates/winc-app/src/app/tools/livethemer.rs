//! Live Themer right-panel tool: state and logic.
//!
//! The panel lists the active theme's token variables (the JSON `colors` keys). With live mode on,
//! dragging a color box opens the shared color picker popup and every drag is written into a
//! working copy of the theme's tokens; the palette is rebuilt from that copy and swapped onto the
//! whole UI, so the entire app repaints in real time. Toggling live off discards the copy and
//! restores the theme's palette exactly. The working colors can be saved over the active theme
//! file (user themes only) or written out as a new theme.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cpui_render::{Color, Rect};
use winit::window::Theme;

use super::{ToolFocus, ToolHit};
use crate::app::{App, Focus, NoticeKind};
use crate::field::TextField;
use crate::theme::{ThemeEntry, Tokens, VarId, VarRow, var_rows};

/// Persistent state for the Live Themer panel.
pub struct LiveThemerState {
    /// Whether edits apply to the running UI. Off: the color boxes are inert.
    pub live: bool,
    /// The working copy of the theme's tokens with overrides applied; `None` while live is off
    /// or before it was first turned on.
    pub working: Option<Tokens>,
    /// The theme id `working` was captured from; the active theme changing rebases onto it.
    pub base_id: String,
    /// The row whose color the picker is editing.
    pub selected: Option<usize>,
    /// Name field for "save as a new theme".
    pub name_field: TextField,
    /// All variable rows, in theme-file order.
    pub rows: Vec<VarRow>,
    /// Vertical scroll offset (logical pixels).
    pub scroll: f32,
    /// Maximum scroll computed during the last frame.
    pub max_scroll: f32,
    /// Each row's swatch rect from the last frame; the picker anchors to it.
    pub swatch_rects: Vec<Rect>,
    /// The color the open picker's variable had when it opened; `Escape` restores it.
    pub picker_undo: Option<(VarId, Color)>,
}

impl Default for LiveThemerState {
    fn default() -> Self {
        Self {
            live: false,
            working: None,
            base_id: String::new(),
            selected: None,
            name_field: TextField::default(),
            rows: var_rows(),
            scroll: 0.0,
            max_scroll: 0.0,
            swatch_rects: Vec::new(),
            picker_undo: None,
        }
    }
}

impl App {
    /// The theme the Live Themer edits: the active theme of the current appearance.
    pub(super) fn live_themer_entry(&self) -> Option<&ThemeEntry> {
        let dark = self.palette.dark;
        self.themes.list(dark).get(self.theme_slot(dark))
    }

    /// Make the working copy match the active theme: with live on it holds the active theme's
    /// tokens (captured again when the active theme changed); with live off it holds nothing.
    pub(crate) fn live_themer_sync(&mut self) {
        let Some((id, tokens)) = self
            .live_themer_entry()
            .map(|entry| (entry.id.to_string(), entry.tokens()))
        else {
            return;
        };
        let state = &mut self.tools.livethemer;
        if !state.live {
            state.working = None;
        } else if state.working.is_none() || state.base_id != id {
            state.working = Some(tokens);
            state.base_id = id;
        }
    }

    /// Toggle live mode. On: capture the active theme's tokens as the working copy. Off: discard
    /// every override and restore the theme's own palette exactly.
    pub(super) fn live_themer_toggle(&mut self) {
        if self.tools.livethemer.live {
            self.tools.livethemer.live = false;
            self.tools.livethemer.working = None;
            self.tools.livethemer.selected = None;
            self.close_color_picker(false);
            let theme = if self.palette.dark {
                Theme::Dark
            } else {
                Theme::Light
            };
            self.set_theme(theme);
            self.flash("Live Themer: reverted to the theme colors");
        } else {
            self.tools.livethemer.live = true;
            self.live_themer_sync();
            self.flash("Live Themer: live editing on — drag a color");
        }
        self.set_focus(Focus::Tool(ToolFocus::LiveThemerPanel));
        self.request_redraw();
    }

    /// Write `color` into the working copy of variable `var`, rebuild the palette from the copy
    /// and swap it onto the whole UI. Only acts while live mode is on.
    pub(in crate::app) fn live_themer_apply(&mut self, var: VarId, color: Color) {
        if !self.tools.livethemer.live {
            return;
        }
        self.live_themer_sync();
        let Some(mut tokens) = self.tools.livethemer.working else {
            return;
        };
        var.set(&mut tokens, color);
        self.tools.livethemer.working = Some(tokens);
        let Some(entry) = self.live_themer_entry() else {
            return;
        };
        self.set_theme_palette(Arc::new(entry.build(tokens)));
    }

    /// The theme-var picker closed: `revert` restores the variable to the color it had when the
    /// picker opened (Escape), and the undo slot is dropped either way.
    pub(in crate::app) fn live_themer_picker_closed(&mut self, revert: bool) {
        if let Some((var, color)) = self.tools.livethemer.picker_undo.take()
            && revert
        {
            self.live_themer_apply(var, color);
        }
    }

    /// Handle pointer press inside Live Themer.
    pub(super) fn press_livethemer_hit(&mut self, hit: ToolHit, x: f32, y: f32, clicks: u8) {
        match hit {
            ToolHit::LiveThemerPanel => {
                self.set_focus(Focus::Tool(ToolFocus::LiveThemerPanel));
            }
            ToolHit::LiveThemerToggle => self.live_themer_toggle(),
            ToolHit::LiveThemerProbe => self.toggle_design_probe(),
            ToolHit::LiveThemerVar(index) => {
                self.set_focus(Focus::Tool(ToolFocus::LiveThemerPanel));
                self.live_themer_sync();
                let Some(row) = self.tools.livethemer.rows.get(index).copied() else {
                    return;
                };
                let Some(tokens) = self.tools.livethemer.working else {
                    return;
                };
                let color = row.id.get(&tokens);
                self.tools.livethemer.selected = Some(index);
                let anchor = self
                    .tools
                    .livethemer
                    .swatch_rects
                    .get(index)
                    .copied()
                    .unwrap_or_else(|| Rect::new(x - 10.0, y - 10.0, 20.0, 20.0));
                self.open_theme_color_picker(row.id, color, anchor);
            }
            ToolHit::LiveThemerSave => self.live_themer_save_existing(),
            ToolHit::LiveThemerNewField => {
                self.set_focus(Focus::Tool(ToolFocus::LiveThemerName));
                if clicks >= 2 {
                    self.tools.livethemer.name_field.select_all();
                } else {
                    let pos = self.tools.livethemer.name_field.view.position_at(x);
                    self.tools.livethemer.name_field.set_caret(pos, false);
                    self.pointer.drag = crate::app::Drag::Field;
                }
            }
            ToolHit::LiveThemerNewSave => {
                self.live_themer_save_new();
                self.set_focus(Focus::Tool(ToolFocus::LiveThemerPanel));
            }
            _ => {}
        }
        self.reset_blink();
        self.request_redraw();
    }

    /// Write the working colors back into the active theme's own file (user themes only), reload
    /// the themes, and keep editing live with the saved values as the new base. Built-in themes
    /// have no file; the button is not offered for them.
    #[allow(
        clippy::disallowed_methods,
        reason = "只访问本机：用户主题存放在本机的配置目录"
    )]
    pub(super) fn live_themer_save_existing(&mut self) {
        if !self.tools.livethemer.live {
            return;
        }
        self.live_themer_sync();
        let Some(entry) = self.live_themer_entry() else {
            return;
        };
        let Some(path) = entry.path().map(PathBuf::from) else {
            self.flash("Live Themer: built-in theme — save as new instead");
            return;
        };
        let Some(working) = self.tools.livethemer.working else {
            return;
        };
        let name = entry.name().to_owned();
        let content = entry.template_with(&name, &working);
        if let Err(error) = fs::write(&path, content) {
            self.notify(
                NoticeKind::Error,
                format!(
                    "Live Themer: {} — {}",
                    winc_editor::display_name(&path),
                    error
                ),
            );
            return;
        }
        self.live_themer_reload();
        self.notify(NoticeKind::Done, "Theme saved");
    }

    /// Write the working colors to `<themes dir>/<slug>.json` as a new theme, reload the themes,
    /// switch the current appearance to the new theme, and keep editing live from it.
    pub(super) fn live_themer_save_new(&mut self) {
        if !self.tools.livethemer.live {
            return;
        }
        self.live_themer_sync();
        let name = self.tools.livethemer.name_field.text().trim().to_owned();
        if name.is_empty() {
            self.flash("Live Themer: type a name for the new theme");
            self.set_focus(Focus::Tool(ToolFocus::LiveThemerName));
            return;
        }
        let Some(dir) = self.themes_dir() else {
            self.flash("Live Themer: no config folder to write themes to");
            return;
        };
        let Some(working) = self.tools.livethemer.working else {
            return;
        };
        let Some(entry) = self.live_themer_entry() else {
            return;
        };
        let content = entry.template_with(&name, &working);
        let id = match write_new_theme(&dir, &theme_slug(&name), &content) {
            Ok(id) => id,
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    format!("Live Themer: {dir:?} — {error}"),
                );
                return;
            }
        };
        let dark = self.palette.dark;
        self.live_themer_reload();
        if let Some(index) = self.themes.index_of(dark, &id) {
            self.set_named_theme(dark, index);
        }
        self.live_themer_sync();
        self.tools.livethemer.name_field.set_text("");
        self.notify(NoticeKind::Done, format!("Saved as {name}"));
    }

    /// Reload the themes from the themes dir and rebase live editing onto the reloaded active
    /// theme, so the saved values become the new base.
    fn live_themer_reload(&mut self) {
        let Some(dir) = self.themes_dir() else {
            return;
        };
        let (themes, problems) = crate::theme::Themes::load(Some(&dir));
        self.reload_themes(Arc::new(themes));
        if let Some(problem) = problems.first() {
            self.notify(NoticeKind::Warning, problem.clone());
        }
        self.tools.livethemer.base_id.clear();
        self.live_themer_sync();
    }
}

/// Turn a theme display name into a file id: ascii letters and digits in lower case, everything
/// else a single dash; empty results fall back to `theme`.
fn theme_slug(name: &str) -> String {
    let mut slug = String::new();
    let mut dash = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
            dash = false;
        } else if !dash && !slug.is_empty() {
            slug.push('-');
            dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_owned();
    if slug.is_empty() {
        "theme".to_owned()
    } else {
        slug
    }
}

/// Write `content` to a fresh `<dir>/<slug>.json`, appending `-2`, `-3`… while the name is taken.
/// Returns the new theme id (the file stem).
///
/// # Errors
///
/// The themes dir cannot be created or the file cannot be written.
#[allow(
    clippy::disallowed_methods,
    reason = "只访问本机：用户主题存放在本机的配置目录"
)]
fn write_new_theme(dir: &Path, slug: &str, content: &str) -> io::Result<String> {
    fs::create_dir_all(dir)?;
    for n in 1.. {
        let id = if n == 1 {
            slug.to_owned()
        } else {
            format!("{slug}-{n}")
        };
        let path = dir.join(format!("{id}.json"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(content.as_bytes())?;
                return Ok(id);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    unreachable!("the loop returns or errors on its first iteration")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_slug_to_file_ids() {
        assert_eq!(theme_slug("My Paper Theme"), "my-paper-theme");
        assert_eq!(theme_slug("  Winc--Night  "), "winc-night");
        assert_eq!(theme_slug("深色"), "theme");
        assert_eq!(theme_slug("A/B\\C"), "a-b-c");
    }
}
