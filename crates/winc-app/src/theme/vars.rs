//! Live Themer 可编辑的主题变量：`colors` JSON 里每个颜色键的分组、读写和大写十六进制文本。
//!
//! 只列出写入主题文件的基本颜色（[`super::custom`] 的键表）；由基本颜色推算出的其余配色
//! （悬停、边线、差异底色……）不在此列，改基本颜色即可。

use super::custom::{
    ANSI_KEYS, COLOR_KEYS, DIFF_KEYS, GIT_KEYS, GUTTER_KEYS, SYNTAX_KEYS, color_mut,
};
use super::{Color, Tokens};

/// 一组主题变量，对应主题文件 `colors` 里的一层键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VarGroup {
    /// 顶层的基本颜色（`frame`、`card`、`accent`……）。
    Color,
    /// `colors.gutter`：行号栏。
    Gutter,
    /// `colors.git`：Git 状态。
    Git,
    /// `colors.diff`：差异视图。
    Diff,
    /// `colors.syntax`：语法高亮。
    Syntax,
    /// `colors.ansi`：终端 16 色。
    Ansi,
}

impl VarGroup {
    /// 面板上这一组的标题。
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Color => "Colors",
            Self::Gutter => "Gutter",
            Self::Git => "Git",
            Self::Diff => "Diff",
            Self::Syntax => "Syntax",
            Self::Ansi => "ANSI 16",
        }
    }
}

/// 一个可编辑的主题变量：分组加组内下标，下标同键表中的位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VarId {
    /// 所在分组。
    pub(crate) group: VarGroup,
    /// 组内下标。
    pub(crate) index: usize,
}

/// 面板上的一行：变量及其 JSON 键名。
#[derive(Debug, Clone, Copy)]
pub(crate) struct VarRow {
    /// 行对应的变量。
    pub(crate) id: VarId,
    /// 行上显示的键名，同主题文件。
    pub(crate) key: &'static str,
}

/// 全部可编辑的变量，顺序同新建主题文件中的顺序。
pub(crate) fn rows() -> Vec<VarRow> {
    fn group(group: VarGroup, keys: &'static [&'static str]) -> impl Iterator<Item = VarRow> {
        keys.iter().enumerate().map(move |(index, &key)| VarRow {
            id: VarId { group, index },
            key,
        })
    }
    group(VarGroup::Color, &COLOR_KEYS)
        .chain(group(VarGroup::Gutter, &GUTTER_KEYS))
        .chain(group(VarGroup::Git, &GIT_KEYS))
        .chain(group(VarGroup::Diff, &DIFF_KEYS))
        .chain(group(VarGroup::Syntax, &SYNTAX_KEYS))
        .chain(group(VarGroup::Ansi, &ANSI_KEYS))
        .collect()
}

impl VarId {
    /// 读取 `tokens` 中此变量的当前颜色；`diff` 未覆盖时沿用对应的 Git 色。
    pub(crate) fn get(self, tokens: &Tokens) -> Color {
        match self.group {
            VarGroup::Color => {
                let key = COLOR_KEYS[self.index];
                let mut copy = *tokens;
                *color_mut(&mut copy, key).expect("下标与键表一致")
            }
            VarGroup::Gutter => tokens.gutter[self.index],
            VarGroup::Git => tokens.git[self.index],
            VarGroup::Diff => tokens.diff[self.index].unwrap_or(tokens.git[self.index]),
            VarGroup::Syntax => tokens.resolved_syntax()[self.index],
            VarGroup::Ansi => tokens.ansi[self.index],
        }
    }

    /// 把 `color` 写入 `tokens` 的此变量；`diff` 写入后即为显式覆盖。
    pub(crate) fn set(self, tokens: &mut Tokens, color: Color) {
        match self.group {
            VarGroup::Color => {
                let key = COLOR_KEYS[self.index];
                *color_mut(tokens, key).expect("下标与键表一致") = color;
            }
            VarGroup::Gutter => tokens.gutter[self.index] = color,
            VarGroup::Git => tokens.git[self.index] = color,
            VarGroup::Diff => tokens.diff[self.index] = Some(color),
            VarGroup::Syntax => tokens.set_syntax(self.index, color),
            VarGroup::Ansi => tokens.ansi[self.index] = color,
        }
    }
}

/// 颜色的大写 `#RRGGBB` 文本，同主题文件中的写法。
pub(crate) fn hex(color: Color) -> String {
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02X}{:02X}{:02X}",
        byte(color.r),
        byte(color.g),
        byte(color.b)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Themes;

    /// 行数与键名同键表一致；每行都能读出并写回其颜色。
    #[test]
    fn rows_cover_every_json_color_key() {
        let rows = rows();
        assert_eq!(rows.len(), 11 + 2 + 5 + 3 + 19 + 16);
        assert_eq!(rows[0].key, "frame");
        assert_eq!(rows[6].key, "accent");
        assert_eq!(rows[11].key, "normal");
        assert_eq!(rows[13].key, "modified");
        assert_eq!(rows[18].key, "modified");
        assert_eq!(rows[21].key, "text");
        assert_eq!(rows[40].key, "black");
        assert_eq!(rows[55].key, "brightWhite");

        let (themes, _) = Themes::load(None);
        let entry = &themes.list(true)[0];
        let mut tokens = entry.tokens();
        let accent = rows[6].id;
        let changed = Color::hex(0x13579B);
        accent.set(&mut tokens, changed);
        assert_eq!(accent.get(&tokens), changed);
        assert_eq!(tokens.accent, changed);
    }

    /// `diff` 变量读出解析后的颜色：未覆盖时是 Git 色，覆盖后是所写颜色。
    #[test]
    fn diff_vars_read_resolved_colors() {
        let (themes, _) = Themes::load(None);
        let mut tokens = themes.list(true)[0].tokens();
        let modified = VarId {
            group: VarGroup::Diff,
            index: 0,
        };
        assert_eq!(modified.get(&tokens), tokens.git[0]);
        let changed = Color::hex(0x2468AC);
        modified.set(&mut tokens, changed);
        assert_eq!(tokens.diff[0], Some(changed));
        assert_eq!(modified.get(&tokens), changed);
    }

    /// 十六进制文本同主题文件中的写法：大写、补零、按 8 位取整。
    #[test]
    fn hex_text_matches_theme_file_style() {
        assert_eq!(hex(Color::hex(0)), "#000000");
        assert_eq!(hex(Color::hex(0xFFFFFF)), "#FFFFFF");
        assert_eq!(hex(Color::hex(0xAB12EF)), "#AB12EF");
    }
}
