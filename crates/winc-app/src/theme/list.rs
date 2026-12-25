//! 按外观分组的主题列表。

use std::borrow::Cow;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use winc_i18n::t;

use super::*;

/// 主题的配置标识及其共享配色。
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeEntry {
    /// 配置文件中的主题 id（如 `winc-night`）。
    pub id: Cow<'static, str>,
    /// 主题的配色，各窗口共用。
    pub palette: Arc<Palette>,
    /// 用户主题文件中的 `name`；内置主题为 `None`，显示名随界面语言取译文。
    display_name: Option<String>,
    /// 推算配色所用的基本颜色，以此主题为起点新建主题时写进文件。
    tokens: Tokens,
    /// 推算后做调整的内置主题 id：内置主题是自身，用户主题是其 `base`。
    base: &'static str,
    /// 用户主题的文件；内置主题为 `None`。
    path: Option<PathBuf>,
}

impl ThemeEntry {
    /// 从插件目录读取主题，插件主题的标识包含插件标识和主题路径。
    ///
    /// # Errors
    ///
    /// 路径超出插件目录、文件无法读取或主题无效时返回错误。
    pub(crate) fn load_plugin(
        root: &Path,
        relative: &Path,
        plugin: &str,
    ) -> Result<(Self, Vec<String>), String> {
        let path = winc_config::files::canonicalize(root.join(relative)).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                t!(
                    "settings-plugin-file-missing",
                    path = relative.to_string_lossy()
                )
            } else {
                error.to_string()
            }
        })?;
        let root = winc_config::files::canonicalize(root).map_err(|error| error.to_string())?;
        if !path.starts_with(&root) || !winc_backend::fs::is_file(&path) {
            return Err(t!("settings-plugin-invalid-package").to_owned());
        }
        let text = winc_backend::fs::read_to_string(&path).map_err(|error| error.to_string())?;
        let id = format!(
            "plugin:{plugin}/{}",
            relative.to_string_lossy().replace('\\', "/")
        );
        let (theme, warnings) = super::custom::parse_theme(&id, &text)?;
        let entry = Self {
            id: Cow::Owned(theme.id),
            palette: Arc::new(theme.palette),
            display_name: Some(theme.name),
            tokens: theme.tokens,
            base: theme.base,
            path: None,
        };
        Ok((entry, warnings))
    }

    /// 返回用户主题的文件；内置主题返回 `None`。
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// 返回推算这套配色所用的基本颜色；Live Themer 以此为起点现场改色。
    pub(crate) fn tokens(&self) -> Tokens {
        self.tokens
    }

    /// 以 `tokens` 为基本颜色重建配色：内置基底 [`Self::base`] 的调整与解析主题文件时的规则
    /// 相同（外观与基底不同时不套用调整）。
    pub(crate) fn build(&self, tokens: Tokens) -> Palette {
        match BuiltIn::by_id(self.base) {
            Some(base) if base.tokens.dark == tokens.dark => base.build(tokens),
            _ => Palette::build(tokens),
        }
    }

    /// 返回以此主题为起点、显示名为 `name`、颜色取自 `tokens` 的新主题文件的内容。
    pub(crate) fn template_with(&self, name: &str, tokens: &Tokens) -> String {
        super::custom::theme_file(name, self.base, tokens)
    }

    /// 返回以此主题为起点、显示名为 `name` 的新主题文件的内容。
    pub fn template(&self, name: &str) -> String {
        super::custom::theme_file(name, self.base, &self.tokens)
    }

    /// 返回设置里显示的主题名。
    pub fn name(&self) -> &str {
        self.display_name.as_deref().unwrap_or_else(|| {
            BuiltIn::by_id(&self.id).map_or(self.id.as_ref(), |theme| (theme.name)())
        })
    }
}

/// 内置主题的基本颜色、配色调整和显示名称。
pub(super) struct BuiltIn {
    /// 配置文件中的主题 id。
    pub(super) id: &'static str,
    /// 推算配色所用的基本颜色；用户主题以 `base` 继承时从这组颜色开始修改。
    pub(super) tokens: Tokens,
    /// 推算之后对配色的调整；没有调整时为 `None`。
    adjust: Option<fn(Palette) -> Palette>,
    /// 编译期算好的配色，等于 `tokens` 推算并调整的结果。
    pub(super) palette: &'static Palette,
    /// 返回当前界面语言下的显示名。
    name: fn() -> &'static str,
}

impl BuiltIn {
    const fn new(
        id: &'static str,
        tokens: Tokens,
        adjust: Option<fn(Palette) -> Palette>,
        palette: &'static Palette,
        name: fn() -> &'static str,
    ) -> Self {
        Self {
            id,
            tokens,
            adjust,
            palette,
            name,
        }
    }

    /// 按配置标识查找内置主题。
    pub(super) fn by_id(id: &str) -> Option<&'static Self> {
        BUILT_INS.iter().find(|theme| theme.id == id)
    }

    /// 返回对应外观的首个内置主题。
    pub(super) fn default_for(dark: bool) -> &'static Self {
        BUILT_INS
            .iter()
            .find(|theme| theme.tokens.dark == dark)
            .expect("每种外观都应包含内置主题")
    }

    /// 返回外观为 `dark` 的内置主题中卡片底色与 `card` 最接近的一个。
    ///
    /// 为背景图设计的「幕」系列不参与比较。没有给出底色时返回该外观的默认主题。
    pub(super) fn closest(dark: bool, card: Option<Color>) -> &'static Self {
        let Some(card) = card else {
            return Self::default_for(dark);
        };
        let distance = |theme: &Self| {
            let c = theme.tokens.card;
            (c.r - card.r).powi(2) + (c.g - card.g).powi(2) + (c.b - card.b).powi(2)
        };
        BUILT_INS
            .iter()
            .filter(|theme| theme.tokens.dark == dark && !theme.id.starts_with("veil-"))
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .unwrap_or_else(|| Self::default_for(dark))
    }

    /// 从给定的基本颜色生成配色，再应用此主题的调整。
    pub(super) fn build(&self, tokens: Tokens) -> Palette {
        let palette = Palette::build(tokens);
        match self.adjust {
            Some(adjust) => adjust(palette),
            None => palette,
        }
    }
}

static BUILT_INS: [BuiltIn; 16] = [
    BuiltIn::new("winc-day", WINC_DAY_TOKENS, None, &WINC_DAY, || {
        t!("settings-theme-name-winc-day")
    }),
    BuiltIn::new("winc-paper", WINC_PAPER_TOKENS, None, &WINC_PAPER, || {
        t!("settings-theme-name-winc-paper")
    }),
    BuiltIn::new("sky", LIGHT_TOKENS, Some(adjust_light), &LIGHT, || {
        t!("settings-theme-name-sky")
    }),
    BuiltIn::new("paper", PAPER_TOKENS, None, &PAPER, || {
        t!("settings-theme-name-paper")
    }),
    BuiltIn::new("vermilion", VERMILION_TOKENS, None, &VERMILION, || {
        t!("settings-theme-name-vermilion")
    }),
    BuiltIn::new("mist", MIST_TOKENS, None, &MIST, || {
        t!("settings-theme-name-mist")
    }),
    BuiltIn::new("veil-snow", VEIL_SNOW_TOKENS, None, &VEIL_SNOW, || {
        t!("settings-theme-name-veil-snow")
    }),
    BuiltIn::new("veil-linen", VEIL_LINEN_TOKENS, None, &VEIL_LINEN, || {
        t!("settings-theme-name-veil-linen")
    }),
    BuiltIn::new("winc-night", WINC_NIGHT_TOKENS, None, &WINC_NIGHT, || {
        t!("settings-theme-name-winc-night")
    }),
    BuiltIn::new("winc-slate", WINC_SLATE_TOKENS, None, &WINC_SLATE, || {
        t!("settings-theme-name-winc-slate")
    }),
    BuiltIn::new("ink", DARK_TOKENS, None, &DARK, || {
        t!("settings-theme-name-ink")
    }),
    BuiltIn::new("ember", EMBER_TOKENS, Some(adjust_ember), &EMBER, || {
        t!("settings-theme-name-ember")
    }),
    BuiltIn::new("midnight", MIDNIGHT_TOKENS, None, &MIDNIGHT, || {
        t!("settings-theme-name-midnight")
    }),
    BuiltIn::new("dusk", DUSK_TOKENS, None, &DUSK, || {
        t!("settings-theme-name-dusk")
    }),
    BuiltIn::new("veil-night", VEIL_NIGHT_TOKENS, None, &VEIL_NIGHT, || {
        t!("settings-theme-name-veil-night")
    }),
    BuiltIn::new("veil-umber", VEIL_UMBER_TOKENS, None, &VEIL_UMBER, || {
        t!("settings-theme-name-veil-umber")
    }),
];

/// 浅色和深色主题的有序列表，每组的首项为默认主题。
#[derive(Debug, Clone, PartialEq)]
pub struct Themes {
    /// 浅色主题：内置主题在前，用户主题按 id 排在其后。
    light: Vec<ThemeEntry>,
    /// 深色主题，顺序同 `light`。
    dark: Vec<ThemeEntry>,
}

impl Themes {
    /// 构建内置主题列表。每组先列出 Winc 系列，最后列出为背景图设计的「幕」系列。
    pub fn built_in() -> Self {
        let mut themes = Self {
            light: Vec::new(),
            dark: Vec::new(),
        };
        for theme in &BUILT_INS {
            let list = if theme.tokens.dark {
                &mut themes.dark
            } else {
                &mut themes.light
            };
            list.push(ThemeEntry {
                id: Cow::Borrowed(theme.id),
                palette: Arc::new(theme.palette.clone()),
                display_name: None,
                tokens: theme.tokens,
                base: theme.id,
                path: None,
            });
        }
        themes
    }

    /// 读取主题目录中的 JSON 文件，在每组内置主题之后按标识追加用户主题。
    ///
    /// 目录不存在时只返回内置主题。读取及解析问题随列表返回。
    #[allow(
        clippy::disallowed_methods,
        reason = "只访问本机：用户主题存放在本机的配置目录"
    )]
    pub fn load(dir: Option<&Path>) -> (Self, Vec<String>) {
        let mut themes = Self::built_in();
        let mut problems = Vec::new();
        let Some(dir) = dir else {
            return (themes, problems);
        };
        let read_problem = |path: &Path, error: io::Error| {
            let message = t!("config-custom-theme-read-failed", error = error.to_string());
            format!("{}: {message}", path.display())
        };
        let entries = match winc_config::files::canonicalize(dir).and_then(fs::read_dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return (themes, problems),
            Err(error) => return (themes, vec![read_problem(dir, error)]),
        };
        let mut custom = Vec::new();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    problems.push(read_problem(dir, error));
                    continue;
                }
            };
            let path = entry.path();
            if path.extension() != Some("json".as_ref()) {
                continue;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_file() => {}
                Ok(_) => continue,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    problems.push(read_problem(&path, error));
                    continue;
                }
            }
            let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else {
                let message = t!("config-custom-theme-invalid-id");
                problems.push(format!("{}: {message}", path.display()));
                continue;
            };
            if BuiltIn::by_id(id).is_some() {
                let message = t!("config-custom-theme-built-in-id");
                problems.push(format!("{}: {message}", path.display()));
                continue;
            }
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    problems.push(read_problem(&path, error));
                    continue;
                }
            };
            match super::custom::parse_theme(id, &text) {
                Ok((theme, warnings)) => {
                    problems.extend(
                        warnings
                            .into_iter()
                            .map(|warning| format!("{}: {warning}", path.display())),
                    );
                    custom.push((theme, path));
                }
                Err(message) => problems.push(format!("{}: {message}", path.display())),
            }
        }
        custom.sort_unstable_by(|(a, _), (b, _)| a.id.cmp(&b.id));
        for (theme, path) in custom {
            let list = if theme.dark {
                &mut themes.dark
            } else {
                &mut themes.light
            };
            list.push(ThemeEntry {
                id: Cow::Owned(theme.id),
                palette: Arc::new(theme.palette),
                display_name: Some(theme.name),
                tokens: theme.tokens,
                base: theme.base,
                path: Some(path),
            });
        }
        (themes, problems)
    }

    /// 返回加入插件主题的列表。用户主题在插件主题之前。
    pub(crate) fn with_plugins(&self, entries: &[ThemeEntry]) -> Self {
        let mut themes = self.clone();
        for theme in entries {
            let list = if theme.palette.dark {
                &mut themes.dark
            } else {
                &mut themes.light
            };
            list.push(theme.clone());
        }
        themes
    }

    /// 返回对应外观的主题列表。
    pub fn list(&self, dark: bool) -> &[ThemeEntry] {
        if dark { &self.dark } else { &self.light }
    }

    /// 返回 id 为 `id` 的主题在对应外观列表中的位置；没有时返回 `None`。
    pub fn index_of(&self, dark: bool, id: &str) -> Option<usize> {
        self.list(dark).iter().position(|theme| theme.id == id)
    }

    /// 返回指定主题在列表中的位置。配置未指定或列表中没有该标识时返回 0。
    pub fn index(&self, dark: bool, id: Option<&str>) -> usize {
        id.and_then(|id| self.index_of(dark, id)).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(color: Color) -> String {
        let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!(
            "#{:02x}{:02x}{:02x}",
            byte(color.r),
            byte(color.g),
            byte(color.b)
        )
    }

    /// Loads the real converter output in `assets/themes` and compares it with the raw sets.
    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "the test reads files of this repository"
    )]
    fn theme_sets_load_without_problems() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let started = std::time::Instant::now();
        let (themes, problems) = Themes::load(Some(&root.join("assets/themes")));
        let elapsed = started.elapsed();
        eprintln!("Themes::load read the theme sets in {elapsed:?}");
        assert!(problems.is_empty(), "{problems:#?}");

        // The built-in themes come first and do not change.
        let built_in = Themes::built_in();
        for dark in [false, true] {
            let first = &themes.list(dark)[..built_in.list(dark).len()];
            assert_eq!(first, built_in.list(dark));
        }
        let user: Vec<&ThemeEntry> = [false, true]
            .into_iter()
            .flat_map(|dark| themes.list(dark).iter().filter(|t| t.path().is_some()))
            .collect();
        assert_eq!(user.len(), 452);

        let sets = [
            ("themesBase16.json", "Base16 ", "base00"),
            ("themesFracta.json", "Fracta ", "bg"),
            ("themesVecta.json", "Vecta ", "bg"),
        ];
        let mut seen = 0;
        for (file, prefix, card) in sets {
            let text = fs::read_to_string(root.join("docs/themes-raw").join(file)).unwrap();
            let raw: serde_json::Value = serde_json::from_str(&text).unwrap();
            for theme in raw["themes"].as_array().unwrap() {
                let id = theme["id"].as_str().unwrap().replace("theme-", "vecta-");
                let dark = theme["mode"] == "dark";
                let entry = themes.list(dark).iter().find(|t| t.id == id);
                let entry = entry.unwrap_or_else(|| panic!("{id} is in the dark={dark} list"));
                let name = format!("{prefix}{}", theme["name"].as_str().unwrap());
                assert_eq!(entry.name(), name);
                assert_eq!(entry.tokens.dark, dark, "{id}");
                let card_hex = (theme["colors"].as_array().unwrap().iter())
                    .find(|c| c["name"] == card)
                    .and_then(|c| c["hex"].as_str())
                    .unwrap()
                    .to_lowercase();
                assert_eq!(hex(entry.tokens.card), card_hex, "{id}");
                seen += 1;
            }
        }
        assert_eq!(seen, 452);
    }
}
