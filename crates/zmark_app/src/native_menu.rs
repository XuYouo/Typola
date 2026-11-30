//! macOS menus share the same preference setters and dirty-document exit flow
//! as the workspace. Global handlers also work while Settings has focus.
use crate::{actions, state::SettingsTab, theme::ALL_PALETTES, views::workspace::WorkspaceView};
use gpui::*;
use zmark_core::{
    config::{Preferences, ThemeMode, CUSTOM_PALETTE_ID},
    i18n::{I18nStrings, SupportedLocale},
};

#[derive(Clone, PartialEq)]
enum Command {
    Settings(SettingsTab),
    Theme(ThemeMode),
    Palette(String),
    Locale(SupportedLocale),
    BodyFont(String),
    CodeFont(String),
    FontSize(f32),
    LineHeight(f32),
    ColumnWidth(f32),
    TabSize(usize),
    AutoSave(bool),
    SaveOnBlur(bool),
    LineNumbers(bool),
    TabBar(bool),
    ReduceMotion(bool),
    CheckUpdates,
    Welcome,
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = zmark, no_json)]
struct NativeCommand(Command);

pub fn init(workspace: &Entity<WorkspaceView>, window: &Window, cx: &mut App) {
    let main_window = window.window_handle();
    let quit_workspace = workspace.downgrade();
    cx.on_action(move |_: &actions::Quit, cx| {
        let Some(workspace) = quit_workspace.upgrade() else {
            return;
        };
        // Global actions may bubble out of the main window while it is borrowed.
        // Defer before updating that window to work from every focused view.
        cx.defer(move |cx| {
            let _ = main_window.update(cx, |_, window, cx| {
                window.activate_window();
                workspace.update(cx, |this, cx| this.request_quit(window, cx));
            });
        });
    });

    let settings_workspace = workspace.downgrade();
    cx.on_action(move |_: &actions::ToggleSettings, cx| {
        if let Some(workspace) = settings_workspace.upgrade() {
            cx.defer(move |cx| {
                let _ = main_window.update(cx, |_, window, cx| {
                    window.activate_window();
                    workspace.update(cx, |this, cx| this.open_settings(window, cx));
                });
            });
        }
    });
    let menu_workspace = workspace.downgrade();
    cx.on_action(move |action: &NativeCommand, cx| {
        if let Some(workspace) = menu_workspace.upgrade() {
            let action = action.clone();
            cx.defer(move |cx| {
                let _ = main_window.update(cx, |_, window, cx| {
                    workspace.update(cx, |this, cx| {
                        match &action.0 {
                            Command::Settings(tab) => {
                                this.state.set_settings_tab(*tab);
                                window.activate_window();
                                this.open_settings(window, cx);
                            }
                            Command::Theme(value) => this.state.set_theme_mode(*value),
                            Command::Palette(value) => this.state.set_palette(value),
                            Command::Locale(value) => this.state.set_locale(*value),
                            Command::BodyFont(value) => this.state.set_body_font(value),
                            Command::CodeFont(value) => this.state.set_code_font(value),
                            Command::FontSize(value) => {
                                this.state.preferences.font_size = *value;
                                this.state.save_preferences();
                            }
                            Command::LineHeight(value) => this.state.set_line_height(*value),
                            Command::ColumnWidth(value) => {
                                this.state.set_column_width(*value);
                                this.state.save_preferences();
                            }
                            Command::TabSize(value) => this.state.set_tab_size(*value),
                            Command::AutoSave(value) => this.state.set_auto_save(*value),
                            Command::SaveOnBlur(value) => this.state.set_auto_save_on_blur(*value),
                            Command::LineNumbers(value) => this.state.set_show_line_numbers(*value),
                            Command::TabBar(value) => this.state.set_show_tab_bar(*value),
                            Command::ReduceMotion(value) => this.state.set_reduce_motion(*value),
                            Command::CheckUpdates => this.check_for_updates(cx, true),
                            Command::Welcome => this.restore_welcome_guide(window, cx),
                        }
                        cx.notify();
                    });
                });
                cx.refresh_windows();
            });
        }
    });

    let mut fonts = window.text_system().all_font_names();
    fonts.retain(|name| !name.starts_with('.'));
    fonts.sort_unstable();
    fonts.dedup();
    let state = &workspace.read(cx).state;
    rebuild(&state.preferences, state.strings, &fonts, cx);
    let mut last = state.preferences.clone();
    cx.observe(workspace, move |workspace, cx| {
        let state = &workspace.read(cx).state;
        // Neither drag changes a menu item. Avoid rebuilding the entire system
        // font menu on every pointer move while the sidebar is resized or tinted.
        last.drawer_width = state.preferences.drawer_width;
        last.sidebar_glass = state.preferences.sidebar_glass;
        if last != state.preferences {
            rebuild(&state.preferences, state.strings, &fonts, cx);
            last = state.preferences.clone();
        }
    })
    .detach();
}

fn item(label: impl Into<SharedString>, command: Command, checked: bool) -> MenuItem {
    MenuItem::action(label, NativeCommand(command)).checked(checked)
}

fn submenu(label: impl Into<SharedString>, items: impl IntoIterator<Item = MenuItem>) -> MenuItem {
    MenuItem::submenu(Menu::new(label).items(items))
}

fn font_menu(
    label: &'static str,
    current: &str,
    code: bool,
    fonts: &[String],
    strings: &I18nStrings,
) -> MenuItem {
    let command = |name: String| {
        if code {
            Command::CodeFont(name)
        } else {
            Command::BodyFont(name)
        }
    };
    let mut items = vec![item(
        strings.font_system_default,
        command(String::new()),
        current.is_empty() || current == "system-ui",
    )];
    // Group large installed-font lists into short native submenus.
    for group in fonts.chunks(30) {
        let title = format!("{} – {}", group.first().unwrap(), group.last().unwrap());
        items.push(submenu(
            title,
            group
                .iter()
                .map(|name| item(name.clone(), command(name.clone()), name == current)),
        ));
    }
    submenu(label, items)
}

fn rebuild(p: &Preferences, s: &I18nStrings, fonts: &[String], cx: &App) {
    let zh = matches!(
        p.locale.resolve(),
        SupportedLocale::ZhCn | SupportedLocale::ZhTw
    );
    let label = |cn: &'static str, en: &'static str| if zh { cn } else { en };
    let mut palettes: Vec<_> = ALL_PALETTES
        .iter()
        .map(|palette| {
            item(
                zmark_core::i18n::localize_palette_name(palette.id, s),
                Command::Palette(palette.id.into()),
                p.palette == palette.id,
            )
        })
        .collect();
    palettes.push(item(
        label("自定义", "Custom"),
        Command::Palette(CUSTOM_PALETTE_ID.into()),
        p.palette == CUSTOM_PALETTE_ID,
    ));
    palettes.push(MenuItem::separator());
    palettes.push(item(
        label("编辑自定义配色…", "Edit Custom Colors…"),
        Command::Settings(SettingsTab::Appearance),
        false,
    ));
    let mut languages = vec![item(
        s.theme_auto,
        Command::Locale(SupportedLocale::Auto),
        p.locale == SupportedLocale::Auto,
    )];
    languages.extend(
        SupportedLocale::all()
            .iter()
            .map(|(locale, _, name)| item(*name, Command::Locale(*locale), p.locale == *locale)),
    );

    cx.set_menus([
        Menu::new("ZMark").items([
            item(
                format!("{} ZMark", s.about),
                Command::Settings(SettingsTab::About),
                false,
            ),
            item(s.check_updates, Command::CheckUpdates, false),
            MenuItem::separator(),
            MenuItem::action(format!("{}…", s.settings), actions::ToggleSettings),
            item(
                format!("{}…", s.shortcuts_label),
                Command::Settings(SettingsTab::Shortcuts),
                false,
            ),
            MenuItem::separator(),
            MenuItem::os_submenu(label("服务", "Services"), SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(label("退出 ZMark", "Quit ZMark"), actions::Quit),
        ]),
        Menu::new(label("文件", "File")).items([
            MenuItem::action(s.new_file, actions::NewDraft),
            MenuItem::action(s.open_file, actions::OpenFileDialog),
            MenuItem::action(s.save_file, actions::SaveFile),
            MenuItem::action(s.export_document, actions::ExportHtml),
            MenuItem::separator(),
            MenuItem::action(label("关闭文档", "Close Document"), actions::CloseActiveDoc),
        ]),
        Menu::new(s.appearance).items([
            submenu(
                s.theme_mode_label,
                [
                    item(
                        s.theme_auto,
                        Command::Theme(ThemeMode::Auto),
                        p.theme == ThemeMode::Auto,
                    ),
                    item(
                        s.theme_light,
                        Command::Theme(ThemeMode::Light),
                        p.theme == ThemeMode::Light,
                    ),
                    item(
                        s.theme_dark,
                        Command::Theme(ThemeMode::Dark),
                        p.theme == ThemeMode::Dark,
                    ),
                ],
            ),
            submenu(s.palette, palettes),
            font_menu(s.body_font_label, &p.font_family, false, fonts, s),
            font_menu(s.code_font_label, &p.code_font_family, true, fonts, s),
            submenu(
                s.font_size,
                [12., 14., 16., 18., 20., 24., 28., 32.]
                    .into_iter()
                    .map(|v| item(format!("{v:.0}"), Command::FontSize(v), p.font_size == v)),
            ),
            MenuItem::separator(),
            item(
                s.reduce_motion_label,
                Command::ReduceMotion(!p.reduce_motion),
                p.reduce_motion,
            ),
        ]),
        Menu::new(s.editor_and_save).items([
            item(
                s.auto_save_label,
                Command::AutoSave(!p.auto_save),
                p.auto_save,
            ),
            item(
                s.auto_save_on_blur_label,
                Command::SaveOnBlur(!p.auto_save_on_blur),
                p.auto_save_on_blur,
            ),
            MenuItem::separator(),
            item(
                s.show_line_numbers_label,
                Command::LineNumbers(!p.show_line_numbers),
                p.show_line_numbers,
            ),
            item(
                s.show_tab_bar_label,
                Command::TabBar(!p.show_tab_bar),
                p.show_tab_bar,
            ),
            submenu(
                s.tab_size_label,
                [2, 4]
                    .into_iter()
                    .map(|v| item(v.to_string(), Command::TabSize(v), p.tab_size == v)),
            ),
            submenu(
                s.line_height_label,
                [1.3, 1.4, 1.5, 1.6, 1.7].into_iter().map(|v| {
                    item(
                        format!("{v:.1}"),
                        Command::LineHeight(v),
                        (p.line_height - v).abs() < 0.01,
                    )
                }),
            ),
            submenu(
                s.column_width,
                [640., 760., 960., 1200.].into_iter().map(|v| {
                    item(
                        format!("{v:.0}"),
                        Command::ColumnWidth(v),
                        p.max_column_width == v,
                    )
                }),
            ),
        ]),
        Menu::new(s.language).items(languages),
        Menu::new(s.help_section_label).items([
            item(s.welcome_guide_restore, Command::Welcome, false),
            item(
                s.licenses_label,
                Command::Settings(SettingsTab::About),
                false,
            ),
        ]),
    ]);
}
