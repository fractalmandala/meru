//! Pi 设置页：打开设置、显示这一页、改一个字段，磁盘上的 pi-chat.json 记下这一项并保留其它字段。

use super::*;

#[test]
fn pi_settings_page_writes_the_field() {
    let dir = std::env::temp_dir().join(format!("meru-pi-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("pi-chat.json");
    std::fs::write(
        &path,
        "{\n  \"favorite_models\": [\"keep/me\"],\n  \"auto_compaction\": true\n}\n",
    )
    .unwrap();

    let mut app = blank_app(false);
    app.tools.chat.settings_path = Some(path.clone());
    app.frame.renderer = Some(offscreen(&app, (860.0, 720.0), SCALE));
    app.relayout();
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Pi);
    paint(&mut app);

    let layout = app.settings_layout();
    assert_eq!(layout.page, SettingsPage::Pi);
    assert!(
        layout
            .pages
            .iter()
            .any(|(page, _)| *page == SettingsPage::Pi)
    );
    assert!(layout.row(Setting::PiBinary).is_some());
    assert!(layout.row(Setting::PiAutoCompaction).is_some());
    assert!(app.switch_on(Setting::PiAutoCompaction));

    let row = layout.row(Setting::PiAutoCompaction).unwrap().row;
    if row.bottom() > layout.body.bottom() {
        app.settings.scroll = (row.bottom() - layout.body.bottom()).clamp(0.0, layout.max_scroll());
        paint(&mut app);
    }
    let point = settings_point(&app, SettingsPart::Switch(Setting::PiAutoCompaction));
    click(&mut app, point);

    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["auto_compaction"], false);
    assert_eq!(saved["favorite_models"][0], "keep/me");
    assert!(!app.switch_on(Setting::PiAutoCompaction));

    let _ = std::fs::remove_dir_all(&dir);
}
