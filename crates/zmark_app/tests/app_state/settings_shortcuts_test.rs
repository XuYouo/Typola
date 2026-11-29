use zmark_app::views::settings::shortcut_rows;
use zmark_core::i18n::{get_strings, SupportedLocale};

#[test]
fn source_session_keeps_context_across_scroll_and_does_not_reuse_other_documents() {
    use zmark_app::syntax::SourceSyntaxSession;
    use zmark_core::syntax::{CodeKey, ParseResult, SyntaxRole};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("context.rs");
    let source = format!("/*\n{}*/\nfn tail() {{}}", "inside comment\n".repeat(90));
    std::fs::write(&path, &source).unwrap();
    let doc = zmark_core::document::Document::from_file(path.clone()).unwrap();
    let blocks = &doc.parsed.code_blocks;
    let mut session = SourceSyntaxSession::default();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    for block in blocks.iter() {
        let result = session.parse_visible(blocks, &[block.key.clone()], &cancel);
        assert_eq!(result.len(), 1);
        let ParseResult::Ready(spans) = &result[0].1 else { panic!("visible chunk should highlight"); };
        assert_eq!(spans[0].role, SyntaxRole::Comment);
    }
    // Backward scrolling can rebuild grammar, while identical local bytes in another document cannot share cached tokens.
    let back = session.parse_visible(blocks, &[blocks[1].key.clone()], &cancel);
    assert!(back[0].1.is_ready());
    std::fs::write(&path, source.replacen("/*", "//", 1)).unwrap();
    let other = zmark_core::document::Document::from_file(path).unwrap();
    assert_ne!(blocks[1].key, other.parsed.code_blocks[1].key);
    let other_result = session.parse_visible(&other.parsed.code_blocks, &[other.parsed.code_blocks[1].key.clone()], &cancel);
    assert!(other_result[0].1.is_ready());
    assert_eq!(CodeKey::new(Some("Rust"), "x".into()), CodeKey::new(Some("Rust"), "x".into()));
}

#[test]
fn explicit_open_accepts_utf8_text_and_unknown_extensions_but_not_binary() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = zmark_app::state::AppState::new_isolated(zmark_core::document::Document::new_scratch());
    for name in ["notes.text", "LICENSE", "notes.custom"] {
        let path = dir.path().join(name);
        std::fs::write(&path, "中文🙂\r\ntext").unwrap();
        state.open_file(path.clone()).unwrap();
        assert_eq!(state.editor.to_text(), "中文🙂\r\ntext");
        state.editor.set_cursor(1, 4);
        state.editor.insert_text("!");
        state.save().unwrap();
        assert!(std::fs::read_to_string(path).unwrap().ends_with('!'));
    }
    for data in [b"binary\0data".as_slice(), &[255, 254, 253]] {
        let path = dir.path().join("bad.bin");
        std::fs::write(&path, data).unwrap();
        let before = state.editor.clone();
        assert!(state.open_file(path).is_err());
        assert_eq!(state.editor, before);
    }
}

#[gpui::test]
fn settings_click_persists_only_the_workspace_owned_preferences(cx: &mut gpui::TestAppContext) {
    use gpui::{AppContext, Modifiers};
    use zmark_app::{state::AppState, views::{settings::SettingsPage, workspace::WorkspaceView}};
    use zmark_core::{config::{Preferences, ThemeMode}, document::Document};
    let mut fixture = None;
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| WorkspaceView::new(AppState::new_isolated(Document::new_scratch()), cx));
        let strings = workspace.read(cx).state.strings;
        let settings = workspace.update(cx, |ws, cx| cx.new(|cx| SettingsPage::new(&workspace, ws, cx)));
        let root = gpui_component::Root::new(settings.clone(), window, cx);
        fixture = Some((workspace, settings, strings.theme_dark));
        root
    });
    let (workspace, settings, label) = fixture.unwrap();
    let path = workspace.read_with(cx, |ws, _| ws.state.preferences_path.clone());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let button = cx.debug_bounds(label).expect("real theme button").center();
    cx.simulate_click(button, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(workspace.read_with(cx, |ws, _| ws.state.preferences.theme), ThemeMode::Dark);
    assert_eq!(settings.read_with(cx, |settings, _| settings.preferences.theme), ThemeMode::Dark);
    assert_eq!(Preferences::load_or_default_from_path(&path).theme, ThemeMode::Dark);
}

#[gpui::test]
fn settings_round_trip_preserves_the_document_in_one_window(cx: &mut gpui::TestAppContext) {
    use gpui::{point, px, AppContext, Modifiers, MouseButton};
    use zmark_app::{state::AppState, views::workspace::WorkspaceView};
    use zmark_core::document::Document;

    let mut fixture = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut state = AppState::new_isolated(Document::new_scratch_with_text("first line".into()));
        state.drawer_open = true;
        state.preferences.drawer_width = 218.0;
        state.editor.set_cursor(0, 5);
        state.editor.insert_text("!");
        let workspace = cx.new(|cx| WorkspaceView::new(state, cx));
        window.focus(&workspace.read(cx).focus_handle.clone(), cx);
        fixture = Some(workspace.clone());
        gpui_component::Root::new(workspace, window, cx)
    });
    let workspace = fixture.unwrap();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let before = workspace.read_with(cx, |ws, _| (ws.state.active.clone(), ws.state.editor.clone()));
    let original_edge = cx.debug_bounds("drawer_resize_handle").unwrap().center();
    let open = cx.debug_bounds("btn_settings").unwrap();
    cx.simulate_click(open.center(), Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert_eq!(cx.windows().len(), 1);
    });
    let edge = cx.debug_bounds("drawer_resize_handle").unwrap().center();
    assert_eq!(edge.x, original_edge.x);
    let wider = edge + point(px(36.), px(0.));
    cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(wider, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(wider, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(cx.debug_bounds("drawer_resize_handle").unwrap().center().x, wider.x);
    let back = cx.debug_bounds("settings_back").unwrap();
    assert!(cx.debug_bounds("btn_settings").is_none());
    cx.simulate_click(back.center(), Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let ws = workspace.read(cx);
        let saved = zmark_core::config::Preferences::load_from_path(&ws.state.preferences_path).unwrap();
        assert_eq!(saved.drawer_width, f32::from(wider.x));
        assert_eq!(ws.state.active, before.0);
        assert_eq!(ws.state.editor, before.1);
        assert!(ws.focus_handle.is_focused(window));
    });
    assert_eq!(cx.debug_bounds("drawer_resize_handle").unwrap().center().x, wider.x);
    assert!(cx.debug_bounds("settings_page").is_none());
    assert!(cx.debug_bounds("btn_settings").is_some());
}

#[test]
fn shortcut_guide_has_the_six_canonical_entries() {
    let strings = get_strings(SupportedLocale::En);
    let rows = shortcut_rows(strings);
    assert_eq!(rows.len(), 6);
    let expected = |key: &str| zmark_app::platform::shortcut_hint(key);
    assert_eq!(rows[0].0, expected("O"));
    assert_eq!(rows[2].0, format!("⇧{}", expected("E")));
    assert_eq!(rows[5].0, expected(","));
    if cfg!(target_os = "macos") {
        assert_eq!(rows[0].0, "⌘O");
    } else {
        assert_eq!(rows[0].0, "Ctrl+O");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn native_source_worker_keeps_multiline_state_across_calling_threads() {
    use std::sync::{Arc, atomic::AtomicBool};
    use zmark_app::syntax::SourceSyntaxWorker;
    use zmark_core::syntax::{ParseResult, SyntaxRole};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("worker.rs");
    std::fs::write(
        &path,
        format!("/*\n{}*/\nfn tail() {{}}", "inside comment\n".repeat(90)),
    )
    .unwrap();
    let doc = zmark_core::document::Document::from_file(path).unwrap();
    let worker = Arc::new(SourceSyntaxWorker::default());
    for block in doc.parsed.code_blocks.iter() {
        let worker = worker.clone();
        let blocks = doc.parsed.code_blocks.clone();
        let wanted = vec![block.key.clone()];
        let results = std::thread::spawn(move || {
            worker.parse_visible(blocks, wanted, Arc::new(AtomicBool::new(false)))
        })
        .join()
        .unwrap();
        let ParseResult::Ready(spans) = &results[0].1 else {
            panic!("native worker must return highlighted spans");
        };
        assert_eq!(spans[0].role, SyntaxRole::Comment);
    }
    let cancelled = worker.parse_visible(
        doc.parsed.code_blocks.clone(),
        vec![doc.parsed.code_blocks[0].key.clone()],
        Arc::new(AtomicBool::new(true)),
    );
    assert!(
        cancelled.is_empty(),
        "cancelled work must not produce stale tokens"
    );
}

#[gpui::test]
fn toggle_sidebar_tab_expands_and_cycles_via_default_and_custom_shortcut(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{AppContext, Keystroke};
    use zmark_app::{
        actions,
        state::{AppState, DrawerTab, SettingsTab},
        views::{settings::SettingsPage, workspace::WorkspaceView},
    };
    use zmark_core::{
        config::{Preferences, ShortcutActionId},
        document::Document,
    };

    let mut fixture = None;
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let mut state = AppState::new_isolated(Document::new_scratch());
        state.drawer_open = false;
        state.drawer_tab = DrawerTab::Files;
        let workspace = cx.new(|cx| WorkspaceView::new(state, cx));
        window.focus(&workspace.read(cx).focus_handle.clone(), cx);
        let settings = workspace.update(cx, |ws, cx| {
            ws.state.set_settings_tab(SettingsTab::Shortcuts);
            cx.new(|cx| SettingsPage::new(&workspace, ws, cx))
        });
        let root = gpui_component::Root::new(workspace.clone(), window, cx);
        fixture = Some((workspace, settings));
        root
    });
    let (workspace, settings) = fixture.unwrap();
    let prefs_path = workspace.read_with(cx, |ws, _| ws.state.preferences_path.clone());
    cx.update(|window, cx| window.draw(cx).clear(cx));

    // Collapsed Files -> default shortcut expands drawer and switches straight to Outline.
    cx.simulate_keystrokes("secondary-shift-o");
    cx.run_until_parked();
    assert!(workspace.read_with(cx, |ws, _| ws.state.drawer_open));
    assert_eq!(
        workspace.read_with(cx, |ws, _| ws.state.drawer_tab),
        DrawerTab::Outline
    );

    // Pressing again switches back to Files.
    cx.simulate_keystrokes("secondary-shift-o");
    cx.run_until_parked();
    assert_eq!(
        workspace.read_with(cx, |ws, _| ws.state.drawer_tab),
        DrawerTab::Files
    );

    // Reject bare letter without modifiers, detect conflict against SaveFile, then rebind cleanly.
    cx.update(|_, cx| {
        let os = cx.platform_info().os;
        settings.update(cx, |s, cx| {
            s.recording_shortcut = Some(ShortcutActionId::ToggleSidebarTab);
            assert!(s.handle_recorded_keystroke(&Keystroke::parse("k").unwrap(), os, cx));
            assert!(s.shortcut_notice.is_some());
            assert_eq!(s.recording_shortcut, Some(ShortcutActionId::ToggleSidebarTab));

            assert!(s.handle_recorded_keystroke(&Keystroke::parse("secondary-s").unwrap_or_else(|_| Keystroke::parse_with_os("secondary-s", os).unwrap()), os, cx));
            assert_eq!(
                s.shortcut_conflict.as_ref().map(|(a, _, c)| (*a, *c)),
                Some((ShortcutActionId::ToggleSidebarTab, ShortcutActionId::SaveFile))
            );

            s.recording_shortcut = Some(ShortcutActionId::ToggleSidebarTab);
            let custom_ks = Keystroke::parse_with_os("secondary-shift-k", os).unwrap();
            assert!(s.handle_recorded_keystroke(&custom_ks, os, cx));
            assert!(s.shortcut_conflict.is_none());
        });
    });
    cx.run_until_parked();

    let saved = Preferences::load_or_default_from_path(&prefs_path);
    assert!(saved.is_shortcut_customized(ShortcutActionId::ToggleSidebarTab));

    // Old default shortcut no longer fires; new customized shortcut toggles immediately.
    cx.simulate_keystrokes("secondary-shift-o");
    cx.run_until_parked();
    assert_eq!(
        workspace.read_with(cx, |ws, _| ws.state.drawer_tab),
        DrawerTab::Files
    );

    cx.simulate_keystrokes("secondary-shift-k");
    cx.run_until_parked();
    assert_eq!(
        workspace.read_with(cx, |ws, _| ws.state.drawer_tab),
        DrawerTab::Outline
    );

    // Verify conflict replacement and unbind + reset all.
    cx.update(|_, cx| {
        let os = cx.platform_info().os;
        let conflict_spec =
            actions::recordable_shortcut_spec(&Keystroke::parse_with_os("secondary-s", os).unwrap(), ShortcutActionId::ToggleSidebarTab.default_spec(), os)
                .unwrap();
        settings.update(cx, |s, cx| {
            s.replace_shortcut_conflict(
                ShortcutActionId::ToggleSidebarTab,
                conflict_spec,
                ShortcutActionId::SaveFile,
                cx,
            );
            assert_eq!(s.preferences.shortcut_spec(ShortcutActionId::SaveFile), "");
            s.reset_all_shortcuts(cx);
            assert!(s.preferences.shortcuts.is_empty());
        });
    });
    cx.run_until_parked();
    assert!(Preferences::load_or_default_from_path(&prefs_path).shortcuts.is_empty());
}

#[test]
fn welcome_document_keeps_clean_status_with_localized_title() {
    use zmark_core::i18n::SupportedLocale;

    let welcome = zmark_app::welcome::initial_document(None, SupportedLocale::ZhCn);
    assert_eq!(welcome.display_name_with_fallback("未命名"), "欢迎使用 ZMark.md");
    assert_eq!(welcome.status, zmark_core::document::DocumentStatus::Clean);
}
