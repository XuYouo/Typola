use super::sidebar_layout;
use gpui::prelude::*;
use gpui::*;
use std::path::PathBuf;
use std::sync::Arc;
use zmark_core::ast::HeadingItem;
use zmark_core::i18n::I18nStrings;
use zmark_core::file_ops::{file_label, is_outline_metadata};

use crate::state::{root_label, DocKey, DrawerTab, FileTreeNode, OpenDoc, WorkspaceRoot};
use crate::theme::ThemeColors;
use gpui_component::{
    button::{Button, ButtonVariants},
    menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem},
    popover::Popover,
    IconName, Sizable,
};

pub use gpui_component::input::InputState as SearchInput;

#[derive(Clone, Default)]
pub struct DrawerSearchParams {
    pub on_new_latex: Option<Arc<dyn Fn(Option<&PathBuf>, &mut Window, &mut App)>>,
    pub search_query: String,
    pub has_search_matches: bool,
    pub latex_only: bool,
    pub search_in_progress: bool,
    pub search_truncated: bool,
    pub on_clear_search: Option<Arc<dyn Fn(&mut Window, &mut App)>>,
    pub on_focus_search: Option<Arc<dyn Fn(&mut Window, &mut App)>>,
    pub search_input: Option<Entity<SearchInput>>,
    pub focused: bool,
    pub selected_directory: Option<PathBuf>,
    pub selection: crate::views::sidebar_selection::SharedSelection,
    pub hidden_paths: Vec<PathBuf>,
    pub pinned_paths: Vec<PathBuf>,
    pub on_toggle_pin: Option<Arc<dyn Fn(&PathBuf, &mut Window, &mut App)>>,
    /// Context-menu actions on folder rows; the path is the folder.
    pub on_new_file: Option<Arc<dyn Fn(&PathBuf, &mut Window, &mut App)>>,
    pub on_new_outline: Option<Arc<dyn Fn(Option<&PathBuf>, &mut Window, &mut App)>>,
    pub on_new_folder: Option<Arc<dyn Fn(&PathBuf, &mut Window, &mut App)>>,
    pub reduce_motion: bool,
    pub on_row: Option<Arc<dyn Fn(&DocKey, &MouseDownEvent, bool, &mut Window, &mut App)>>,
    pub on_trash_directory: Option<Arc<dyn Fn(&PathBuf, &mut Window, &mut App)>>,
    pub on_remove_path: Option<Arc<dyn Fn(&PathBuf, &mut Window, &mut App)>>,
    pub undo_available: bool,
    pub on_undo: Option<Arc<dyn Fn(&mut Window, &mut App)>>,

    pub folder_values: std::collections::HashMap<PathBuf, f32>,
    pub rename_target: Option<DocKey>,
    pub rename_input: Option<Entity<SearchInput>>,
    pub on_select_directory: Option<Arc<dyn Fn(&PathBuf, bool, &mut Window, &mut App)>>,
    pub on_cancel_rename: Option<Arc<dyn Fn(&mut Window, &mut App)>>,
    pub switch_tab_shortcut_hint: Option<String>,
    pub new_draft_shortcut_hint: Option<String>,
}

pub fn render_drawer_with_search(
    is_fullscreen: bool,
    drawer_width: f32,
    active_tab: DrawerTab,
    workspace_roots: &[WorkspaceRoot],
    loose_docs: &[DocKey],
    open_docs: &[OpenDoc],
    active_key: Option<&DocKey>,
    headings: &[HeadingItem],
    theme: &ThemeColors,
    strings: &'static I18nStrings,
    scroll_handle: &ScrollHandle,
    search: &DrawerSearchParams,
    on_select_tab: Arc<dyn Fn(DrawerTab, &mut Window, &mut App)>,
    on_toggle_root: Arc<dyn Fn(usize, &mut Window, &mut App)>,
    _on_remove_root: Arc<dyn Fn(usize, &mut Window, &mut App)>,
    on_refresh_root: Arc<dyn Fn(usize, &mut Window, &mut App)>,
    on_toggle_folder: Arc<dyn Fn(usize, &PathBuf, &mut Window, &mut App)>,
    on_select_file: Arc<dyn Fn(&PathBuf, &mut Window, &mut App)>,
    on_rename_file: Arc<dyn Fn(&PathBuf, &mut Window, &mut App)>,
    on_select_doc: Arc<dyn Fn(&DocKey, bool, &mut Window, &mut App)>,
    on_close_doc: Arc<dyn Fn(&DocKey, &mut Window, &mut App)>,
    on_new_draft: Arc<dyn Fn(&mut Window, &mut App)>,
    on_select_heading: Arc<dyn Fn(usize, &mut Window, &mut App)>,
    on_open_folder: Arc<dyn Fn(&mut Window, &mut App)>,
) -> impl IntoElement {
    let t1 = on_select_tab.clone();
    let t2 = on_select_tab.clone();
    let t_folder = on_open_folder.clone();
    let new_file = search.on_new_file.clone();
    let new_outline = search.on_new_outline.clone();
    let new_latex = search.on_new_latex.clone();
    let new_directory = search.selected_directory.clone().filter(|p| p.is_dir())
        .or_else(|| active_key.and_then(DocKey::as_path).and_then(|p| p.parent()).map(|p| p.to_path_buf()))
        .or_else(|| workspace_roots.iter().find(|r| !r.is_missing).map(|r| r.path.clone()));

    let is_macos = cfg!(target_os = "macos");
    let drawer_header_pl = crate::views::workspace::adaptive_header_padding(is_macos, is_fullscreen, false);
    // Both the drawer frame and its content own a 1px right border. Reserve
    // the trailing gutter and the fixed 28px workspace toggle before sizing
    // the other three controls around the traffic lights.
    let header_room = (drawer_width - 2.0 - drawer_header_pl - 8.0).max(0.0);
    let header_gap = ((header_room - 4.0 * 28.0) / 3.0).clamp(2.0, 6.0);
    let header_button = ((header_room - 28.0 - 3.0 * header_gap) / 3.0).clamp(0.0, 28.0);

    let is_searching = !search.search_query.is_empty();

    let mut search_row = div()
        .id("drawer_search_container")
        .debug_selector(|| "drawer_search_container".to_string())
        .w_full()
        .h(px(28.))
        .px(px(8.))
        .rounded_full()
        .bg(theme.text_primary.opacity(0.04))
        .hover(|s| s.bg(theme.text_primary.opacity(0.06)))
        .when(search.focused, |s| {
            s.border(px(1.))
                .border_color(theme.text_primary.opacity(0.08))
        })
        .flex()
        .items_center()
        .justify_between()
        .gap_1p5();

    if let Some(ref on_focus) = search.on_focus_search {
        let on_focus_cb = on_focus.clone();
        search_row = search_row
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_e, window, cx| {
                on_focus_cb(window, cx);
            });
    }

    let search_left = div()
        .flex()
        .items_center()
        .gap_2()
        .min_w(px(0.))
        .text_color(theme.text_primary)
        .flex_1()
        .child(
            svg()
                .path("icons/search.svg")
                .size(px(14.))
                .text_color(theme.text_muted),
        )
        .child(if let Some(ref input) = search.search_input {
            div()
                .id("drawer_search_input_host")
                .min_w(px(0.))
                .flex_1()
                .child(render_input(input, false))
                .into_any_element()
        } else {
            div()
                .id("drawer_search_query_display")
                .min_w(px(0.))
                .flex_1()
                .truncate()
                .text_size(px(13.))
                .font_weight(FontWeight::NORMAL)
                .text_color(if is_searching {
                    theme.text_primary
                } else {
                    theme.text_muted
                })
                .child(if is_searching {
                    search.search_query.clone()
                } else {
                    strings.search_placeholder.to_string()
                })
                .into_any_element()
        });

    search_row = search_row.child(search_left);

    if is_searching {
        let on_clear = search.on_clear_search.clone();
        let clear_btn = div()
            .id("btn_clear_search")
            .w(px(20.))
            .h(px(20.))
            .rounded_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(theme.text_muted)
            .hover(|s| s.bg(theme.text_primary.opacity(0.08)).text_color(theme.text_primary))
            .on_mouse_down(MouseButton::Left, move |_e, window, cx| {
                cx.stop_propagation();
                if let Some(ref cb) = on_clear {
                    cb(window, cx);
                }
            })
            .child("×");
        search_row = search_row.child(clear_btn);
    }

    let mut fixed_search_area = div()
        .id("drawer_search_fixed_container")
        .px_2()
        .pt_2()
        .flex()
        .flex_col()
        .gap_1()
        .child(search_row);

    // Status indicators below search input
    if !search.search_in_progress && is_searching && !search.has_search_matches {
        fixed_search_area = fixed_search_area.child(
            div()
                .id("drawer_search_no_results")
                .px_2()
                .py_1()
                .text_size(px(11.))
                .text_color(theme.text_muted)
                .child(strings.search_no_results),
        );
    }

    if search.search_in_progress {
        fixed_search_area = fixed_search_area.child(
            div()
                .id("drawer_search_scanning")
                .px_2()
                .py_0p5()
                .text_size(px(11.))
                .text_color(theme.text_muted)
                .child(strings.search_scanning),
        );
    }

    if search.search_truncated {
        fixed_search_area = fixed_search_area.child(
            div()
                .id("drawer_search_incomplete")
                .px_2()
                .py_0p5()
                .text_size(px(11.))
                .text_color(theme.conflict_border)
                .child(strings.search_incomplete),
        );
    }

    let mut root_container = div()
        .w_full()
        .h_full()
        .flex()
        .flex_col()
        // Top Header: 38px matching right canvas header, seamless with no horizontal bottom border
        .child(
            div()
                .h(px(38.))
                .flex_shrink_0()
                .pl(px(drawer_header_pl))
                .pr_2()
                .flex()
                .items_center()
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(header_gap))
                        // The workspace paints the toggle above both panes.
                        .child(div().size(px(28.)).flex_shrink_0())
                        .child(
                            div()
                                .relative()
                                .flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap(px(header_gap))
                                .child(
                                    crate::views::slide_thumb::SlideThumb::new(
                                        "drawer_tab_thumb",
                                        usize::from(active_tab == DrawerTab::Outline),
                                        crate::views::slide_thumb::SlotLayout::Row {
                                            width: header_button,
                                        },
                                        div()
                                            .size_full()
                                            .rounded(px(6.))
                                            .bg(sidebar_layout::selection_fill(theme)),
                                    )
                                    .gap(header_gap),
                                )
                                .child(render_icon_btn(
                                    "drawer_tab_files",
                                    &match &search.switch_tab_shortcut_hint {
                                        Some(hint) => format!("{} ({hint})", strings.tab_files),
                                        None => strings.tab_files.to_string(),
                                    },
                                    "icons/folder.svg",
                                    active_tab == DrawerTab::Files,
                                    theme,
                                    header_button,
                                    move |_, window, cx| t1(DrawerTab::Files, window, cx),
                                ))
                                .child(render_icon_btn(
                                    "drawer_tab_outline",
                                    &match &search.switch_tab_shortcut_hint {
                                        Some(hint) => format!("{} ({hint})", strings.tab_outline),
                                        None => strings.tab_outline.to_string(),
                                    },
                                    "icons/list.svg",
                                    active_tab == DrawerTab::Outline,
                                    theme,
                                    header_button,
                                    move |_, window, cx| t2(DrawerTab::Outline, window, cx),
                                )),
                        ),
                )
                .child(
                    div()
                        .id("drawer_header_drag_area")
                        .flex_1()
                        .min_w(px(header_gap))
                        .h_full()
                        .occlude()
                        .window_control_area(WindowControlArea::Drag)
                        .when(!cfg!(target_os = "windows"), |el| {
                            el.on_mouse_down(MouseButton::Left, |_e, window, _| {
                                window.start_window_move();
                            })
                        }),
                )
                .child(
                    Button::new("drawer_add_btn")
                        .icon(IconName::Plus)
                        .ghost()
                        .small()
                        .size(px(header_button))
                        .flex_shrink_0()
                        .text_color(theme.text_muted)
                        .tooltip(strings.new_or_open)
                        .dropdown_menu(move |mut menu, _, _| {
                            let new_file = new_file.clone();
                            let on_new_draft = on_new_draft.clone();
                            let directory = new_directory.clone();
                            menu =
                                menu.item(PopupMenuItem::new(strings.new_markdown_note).on_click(
                                    move |_, window, cx| {
                                        if let (Some(callback), Some(dir)) = (&new_file, &directory)
                                        {
                                            callback(dir, window, cx);
                                        } else {
                                            on_new_draft(window, cx);
                                        }
                                    },
                                ));
                            if let Some(callback) = new_latex.clone() {
                                let dir = new_directory.clone();
                                menu = menu.item(PopupMenuItem::new(strings.new_latex).on_click(
                                    move |_, window, cx| callback(dir.as_ref(), window, cx)));
                            }
                            if let Some(callback) = &new_outline {
                                let callback = callback.clone();
                                let directory = new_directory.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(strings.new_outline_note).on_click(
                                        move |_, window, cx| {
                                            callback(directory.as_ref(), window, cx);
                                        },
                                    ),
                                );
                            }
                            let open = t_folder.clone();
                            menu.separator().item(
                                PopupMenuItem::new(strings.open_file_or_folder)
                                    .on_click(move |_, window, cx| open(window, cx)),
                            )
                        }),
                ),
        );

    if active_tab == DrawerTab::Files {
        root_container = root_container.child(fixed_search_area);
    }

    root_container.child(
        div()
            .id("drawer_content_scroll")
            .track_scroll(scroll_handle)
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .child(match active_tab {
                DrawerTab::Files => {
                    {
                        let mut selection = search.selection.lock().unwrap();
                        selection.rows.clear();
                        selection.row_masks.clear();
                    }
                    let mut content = div().relative().flex().flex_col().gap_1()
                        .child(crate::views::sidebar_selection::selection_layer(search.selection.clone(), sidebar_layout::selection_fill(theme), search.reduce_motion));

                    // ==========================================
                    // 1. Drafts (Markdown and outline notebooks share the file list)
                    // ==========================================
                    for draft_doc in open_docs.iter().filter(|d| !search.latex_only && d.key.is_scratch()) {
                        let full_title = draft_doc.doc.display_name_with_fallback(strings.untitled_file);
                        let draft_title = file_label(&full_title).to_owned();
                        let DocKey::Scratch(draft_id) = draft_doc.key else { continue; };
                        let show_draft = search.search_query.is_empty()
                            || full_title.to_lowercase().contains(&search.search_query.to_lowercase());
                        if show_draft {
                                let is_draft_active = active_key == Some(&draft_doc.key);
                                let d_key = draft_doc.key.clone();
                                let t_switch_draft = on_select_doc.clone();
                                let t_close_draft = on_close_doc.clone();

                                let close_key = d_key.clone();
                                let on_close = t_close_draft.clone();
                            let draft_right = div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .id(("btn_close_draft", draft_id))
                                        .w(px(16.))
                                        .h(px(16.))
                                        .rounded(px(3.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(12.))
                                        .text_color(theme.text_muted)
                                        .opacity(0.0)
                                        .group_hover("drawer_draft_row", |s| s.opacity(1.0))
                                        .hover(|s| s.bg(rgba(0xffffff20)).text_color(theme.text_primary))
                                        .on_mouse_down(MouseButton::Left, move |_e, window, cx| {
                                            cx.stop_propagation();
                                            on_close(&close_key, window, cx);
                                        })
                                        .child("×"),
                                );

                            let draft_tooltip_text = match &search.new_draft_shortcut_hint {
                                Some(hint) if draft_doc.doc.outline.is_none() => format!("{full_title}\n{} ({hint})", strings.draft_focus_hint),
                                _ => format!("{full_title}\n{}", strings.draft_unsaved_hint),
                            };
                            let sel_key = d_key.clone();
                            let row_handler = search.on_row.clone();
                            let mut draft_item = div().relative()
                                .child(crate::views::sidebar_selection::row_anchor(search.selection.clone(), d_key.clone()))
                                .id(("drawer_draft_item", draft_id))
                                .debug_selector(|| "drawer_draft_item".to_string())
                                .group("drawer_draft_row")
                                .when(is_macos, |el| el.hover(|s| s.bg(sidebar_layout::hover_fill(theme))))
                                .w_full()
                                .h(px(28.))
                                .px_2()
                                .rounded(px(6.))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(13.))
                                .font_weight(FontWeight::NORMAL)
                                .tooltip(move |_window, cx| {
                                    let t = draft_tooltip_text.clone();
                                    cx.new(|_| DrawerTooltipView { text: t }).into()
                                })
                                .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
                                    if event.click_count == 2 { cx.stop_propagation(); }
                                    if let Some(handler) = &row_handler { handler(&sel_key, event, true, window, cx); }
                                    else { t_switch_draft(&sel_key, event.click_count == 2, window, cx); }
                                });

                            if is_draft_active {
                                draft_item = draft_item

                                    .text_color(theme.selection_text())
                                    .font_weight(FontWeight::NORMAL);
                            } else {
                                draft_item = draft_item
                                    .text_color(theme.text_primary)
                                    ;
                            }

                            let draft_item = draft_item
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .min_w(px(0.))
                                        .child(
                                            svg()
                                                .path(note_icon(draft_doc.doc.outline.is_some()))
                                                .size(px(14.)).flex_shrink_0()
                                                .text_color(if is_draft_active {
                                                    theme.selection_text()
                                                } else {
                                                    theme.text_muted
                                                }),
                                        )
                                        .child(
                                            inline_rename(&d_key, search).unwrap_or_else(|| div()
                                                .min_w(px(0.)).truncate().child(draft_title).into_any_element()),
                                        ),
                                )
                                .child(draft_right);

                            content = content.child(draft_item);
                            }
                        }

                        // ==========================================
                        // 2. Section 2: Workspace Roots Group (工作区多根组)
                        // ==========================================
                        let mut roots_section = div()
                            .id("drawer_roots_section").debug_selector(|| "drawer_roots_section".into())
                            .flex()
                            .flex_col()
                            .gap_0p5();

                        if workspace_roots.is_empty() {
                            roots_section = roots_section.child(
                                div()
                                    .px_2()
                                    .py_2()
                                    .flex()
                                    .items_center()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(theme.text_muted)
                                    .child(strings.workspace_empty),
                            );
                        } else {
                            let mut root_order: Vec<_> = workspace_roots.iter().enumerate().collect();
                            root_order.sort_by_key(|(_, root)| pin_rank(&search.pinned_paths, &root.path));
                            for (root_idx, root) in root_order {
                                if search.hidden_paths.iter().any(|p| root.path.starts_with(p)) { continue; }
                                let root_path_str = root.path.to_string_lossy().to_string();
                                let root_name = root_label(workspace_roots, root_idx);
                                let is_missing = root.is_missing;
                                let is_deferred = root.deferred;
                                let is_expanded = root.is_expanded;
                                let value = search.folder_values.get(&root.path).copied().unwrap_or(if is_expanded { 1.0 } else { 0.0 });
                                let root_key = DocKey::Path(root.path.clone());
                                let select_directory = search.on_select_directory.clone();
                                let name_handler = search.on_row.clone();
                                let select_path = root.path.clone();
                                let is_truncated = root.truncated;
                                let on_toggle_r = on_toggle_root.clone();
                                let icon_handler = search.on_row.clone();
                                let icon_key = root_key.clone();
                                let on_refresh_r = on_refresh_root.clone();

                                let row_handler = search.on_row.clone();
                                let row_key = root_key.clone();
                                let mut root_header = div().relative()
                                    .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                                        if let Some(handler) = &row_handler { handler(&row_key, event, false, window, cx); }
                                    })
                                    .id(SharedString::from(format!("drawer_root_header_{}", root_idx)))
                                    .debug_selector(move || format!("drawer_root_header_{root_idx}"))

                                    .group("drawer_root_row")
                                    .w_full()
                                    .h(px(28.))
                                    .px_2()
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::NORMAL)

                                    .tooltip(move |_window, cx| {
                                        let t = root_path_str.clone();
                                        cx.new(|_| DrawerTooltipView { text: t }).into()
                                    });

                                let folder_icon = if is_expanded {
                                    "icons/folder-open.svg"
                                } else {
                                    "icons/folder.svg"
                                };

                                let left_part = div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .min_w(px(0.)).flex_1()
                                    .child(
                                        div().id(SharedString::from(format!("drawer_root_toggle_{root_idx}")))
                                            .debug_selector(move || format!("drawer_root_toggle_{root_idx}"))
                                            .size(px(16.)).flex_shrink_0().flex().items_center().justify_center()
                                            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                                                cx.stop_propagation();
                                                if let Some(handler) = &icon_handler { handler(&icon_key, event, false, window, cx); }
                                                else if !is_missing { on_toggle_r(root_idx, window, cx); }
                                            })
                                            .child(svg().path(folder_icon).size(px(14.)).flex_shrink_0().text_color(theme.text_muted)),
                                    )
                                    .child(
                                        inline_rename(&root_key, search).unwrap_or_else(|| div()
                                            .id(SharedString::from(format!("drawer_root_name_{root_idx}")))
                                            .debug_selector(move || format!("drawer_root_name_{root_idx}"))
                                            .min_w(px(0.)).truncate().text_size(px(13.)).font_weight(FontWeight::NORMAL)
                                            .text_color(if is_missing { theme.text_muted } else { theme.text_primary })
                                            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                                                cx.stop_propagation();
                                                if let Some(handler) = &name_handler { handler(&DocKey::Path(select_path.clone()), event, true, window, cx); }
                                                else if let Some(select) = &select_directory { select(&select_path, event.click_count == 2, window, cx); }
                                            }).child(root_name).into_any_element()),
                                    )
                                    .when(is_missing, |d| {
                                        d.child(
                                            div()
                                                .text_size(px(10.))
                                                .text_color(theme.text_muted)
                                                .child(format!("({})", strings.missing_root)),
                                        )
                                    })
                                    .when(is_deferred, |d| {
                                        d.child(
                                            div()
                                                .text_size(px(10.))
                                                .text_color(theme.accent)
                                                .child(format!("({})", strings.deferred_hint)),
                                        )
                                    });

                                let right_part = div()
                                    .child(path_actions(root.path.clone(), "drawer_root_row", search, strings))
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(folder_create_menu(root.path.clone(), "drawer_root_row", search, theme, strings))
                                    .when(search.pinned_paths.contains(&root.path), |el| el.child(pin_badge(&root.path, search, theme, strings)));

                                root_header = root_header.child(left_part).child(right_part);
                                roots_section = roots_section.child(path_context_menu(root_header, root.path.clone(), None, search, theme, strings));

                                if (is_expanded || value > 0.0) && !is_missing {
                                    let mut root_children_container = div().flex().flex_col().gap_0p5();

                                    if root.tree.is_empty() && !is_deferred {
                                        root_children_container = root_children_container.child(
                                            div()
                                                .pl(px(24.))
                                                .py_1()
                                                .text_size(px(11.))
                                                .text_color(theme.text_muted)
                                                .child(strings.no_markdown_files),
                                        );
                                    } else {
                                        let mut tree_elements = Vec::new();
                                        render_file_tree_nodes(
                                            &root.tree,
                                            0,
                                            root_idx,
                                            open_docs,
                                            active_key,
                                            theme,
                                            strings,
                                            &search.search_query,
                                            search,
                                            &on_toggle_folder,
                                            &on_select_file,
                                            &on_rename_file,
                                            &on_close_doc,
                                            &mut tree_elements,
                                        );
                                        root_children_container = root_children_container.children(tree_elements);
                                    }

                                    if is_truncated {
                                        let on_refresh = on_refresh_r.clone();
                                        root_children_container = root_children_container.child(
                                            div()
                                                .id(SharedString::from(format!("btn_retry_truncated_{}", root_idx)))
                                                .pl(px(24.))
                                                .pr_2()
                                                .py_1()
                                                .rounded(px(4.))
                                                .cursor_pointer()
                                                .flex()
                                                .items_center()
                                                .gap_1p5()

                                                .tooltip(move |_window, cx| {
                                                    let t = strings.retry_scan.to_string();
                                                    cx.new(|_| DrawerTooltipView { text: t }).into()
                                                })
                                                .on_mouse_down(MouseButton::Left, move |_e, window, cx| {
                                                    cx.stop_propagation();
                                                    on_refresh(root_idx, window, cx);
                                                })
                                                .child(
                                                    div()
                                                        .text_size(px(11.))
                                                        .text_color(theme.text_muted)
                                                        .child(format!("({})", strings.truncated_hint)),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.))
                                                        .font_weight(FontWeight::NORMAL)
                                                        .text_color(theme.accent)
                                                        .child(format!("· {}", strings.retry_scan)),
                                                ),
                                        );
                                    }

                                    roots_section = roots_section.child(revealing_children(root_children_container, is_expanded, value, root.path.clone()));
                                }
                            }
                        }

                        content = content.child(roots_section);

                        // ==========================================
                        // 3. Section 3: Loose Files Group (外部文件组)
                        // ==========================================
                        let loose_file_paths: Vec<&PathBuf> = loose_docs
                            .iter()
                            .filter_map(|k| match k {
                                DocKey::Path(p) => {
                                    if is_outline_metadata(p) || (search.latex_only && !zmark_core::file_ops::is_latex_source(p)) { return None; }
                                    if search.hidden_paths.iter().any(|hidden| p.starts_with(hidden)) { return None; }
                                    if !search.search_query.is_empty() {
                                        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                                        if !name.to_lowercase().contains(&search.search_query.to_lowercase()) {
                                            return None;
                                        }
                                    }
                                    Some(p)
                                }
                                DocKey::Scratch(_) => None,
                            })
                            .collect();
                        let mut loose_file_paths = loose_file_paths;
                        loose_file_paths.sort_by_key(|p| pin_rank(&search.pinned_paths, p));

                        if !loose_file_paths.is_empty() {
                            let mut loose_section = div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .px_2()
                                        .pt_3()
                                        .pb_0p5()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(theme.text_muted)
                                        .child(strings.loose_files),
                                );

                            for (idx, p) in loose_file_paths.iter().enumerate() {
                                let target_key = DocKey::Path((*p).clone());
                                let is_active = active_key == Some(&target_key);
                                let file_name = file_label(p
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or(strings.untitled_file))
                                    .to_string();
                                let is_outline = open_docs.iter().any(|doc| doc.key == target_key && doc.doc.outline.is_some());
                                let on_select = on_select_doc.clone();
                                let on_close = on_close_doc.clone();
                                let sel_key = target_key.clone();
                                let close_key = target_key.clone();

                                let row_handler = search.on_row.clone();
                                let mut item = div().relative()
                                    .child(crate::views::sidebar_selection::row_anchor(search.selection.clone(), target_key.clone()))
                                    .id(SharedString::from(format!("drawer_loose_file_{}", idx)))
                                    .group("drawer_loose_file_row")
                                    .w_full()
                                    .h(px(28.))
                                    .px_2()
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::NORMAL)
                                    .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
                                        if event.click_count == 2 { cx.stop_propagation(); }
                                        if let Some(handler) = &row_handler { handler(&sel_key, event, true, window, cx); }
                                        else { on_select(&sel_key, event.click_count == 2, window, cx); }
                                    });

                                if is_active {
                                    item = item

                                        .text_color(theme.selection_text())
                                        .font_weight(FontWeight::NORMAL);
                                } else {
                                    item = item
                                        .text_color(theme.text_primary)
                                        ;
                                }

                                let left_part = div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .min_w(px(0.))
                                    .child(
                                        svg()
                                            .path(note_icon(is_outline))
                                            .size(px(14.)).flex_shrink_0()
                                            .text_color(if is_active {
                                                theme.selection_text()
                                            } else {
                                                theme.text_muted
                                            }),
                                    )
                                    .child(
                                        inline_rename(&target_key, search).unwrap_or_else(|| div()
                                            .min_w(px(0.)).truncate().child(file_name).into_any_element()),
                                    );

                                let right_part = div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("btn_close_loose_file_{}", idx)))
                                            .w(px(16.))
                                            .h(px(16.))
                                            .rounded(px(3.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(12.))
                                            .text_color(theme.text_muted)
                                            .opacity(0.0)
                                            .group_hover("drawer_loose_file_row", |s| s.opacity(1.0))
                        .tooltip(move |_, cx| cx.new(|_| DrawerTooltipView { text: strings.trash_file.to_string() }).into())
                                            .hover(|s| s.bg(rgba(0xffffff20)).text_color(theme.text_primary))
                                            .on_mouse_down(MouseButton::Left, move |_e, window, cx| {
                                                cx.stop_propagation();
                                                on_close(&close_key, window, cx);
                                            })
                                            .child("×"),
                                    );

                                let right_part = if search.on_trash_directory.is_some() { path_actions((*p).clone(), "drawer_loose_file_row", search, strings) } else { right_part };
                                let right_part = if search.pinned_paths.contains(*p) { right_part.child(pin_badge(p, search, theme, strings)) } else { right_part };
                                loose_section = loose_section.child(path_context_menu(
                                    item.child(left_part).child(right_part), (*p).clone(), Some(on_rename_file.clone()), search, theme, strings,
                                ));
                            }

                            content = content.child(loose_section);
                        }

                        if search.undo_available {
                            if let Some(undo) = &search.on_undo {
                                let undo = undo.clone();
                                content = content.child(div().id("sidebar_undo").h(px(28.)).px_2().flex().items_center()
                                    .text_size(px(13.)).text_color(theme.text_primary).cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, move |_,window,cx| undo(window,cx))
                                    .gap_1p5()
                                    .child(svg().path("icons/undo.svg").size(px(14.)).text_color(theme.text_muted))
                                    .child(strings.undo_sidebar_remove)
                                    .child(div().text_size(px(11.)).text_color(theme.text_muted).child(if cfg!(target_os = "macos") { "⌘⌥Z / Ctrl+Alt+Z" } else { "Ctrl+Alt+Z" })));
                            }
                        }
                        content.into_any_element()
                    }
                    DrawerTab::Outline => {
                        if headings.is_empty() {
                            div()
                                .p_4()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(strings.outline_empty)
                                .into_any_element()
                        } else {
                            div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .children(headings.iter().enumerate().map(|(idx, h)| {
                                    let block_idx = h.block_index;
                                    let on_jump = on_select_heading.clone();
                                    let indent = ((h.level.saturating_sub(1) as f32) * 12.0).min(36.0);

                                    let (font_weight, text_color) = match h.level {
                                        1 => (FontWeight::BOLD, theme.text_primary),
                                        2 => (FontWeight::NORMAL, theme.text_primary),
                                        _ => (FontWeight::NORMAL, theme.text_muted),
                                    };

                                    let heading_text = h.text.clone();
                                    let tooltip_heading = heading_text.clone();

                                    div()
                                        .id(("drawer_heading_item", idx))
                                        .w_full()
                                        .min_w(px(0.))
                                        .pl(px(indent + 8.0))
                                        .pr_2()
                                        .py_1()
                                        .rounded_md()
                                        .text_size(px(13.))
                                        .line_height(px(20.))
                                        .font_weight(font_weight)
                                        .text_color(text_color)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.hover_bg()).text_color(theme.accent))
                                        .tooltip(move |_window, cx| {
                                            let t = tooltip_heading.clone();
                                            cx.new(|_| DrawerTooltipView { text: t }).into()
                                        })
                                        .on_mouse_down(MouseButton::Left, move |_event, window, cx| {
                                            on_jump(block_idx, window, cx);
                                        })
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w(px(0.))
                                                .truncate()
                                                .child(heading_text),
                                        )
                                }))
                                .into_any_element()
                        }
                    }
                }),
        )
}

pub fn render_input(input: &Entity<SearchInput>, title: bool) -> gpui_component::input::Input {
    // Input::h only configures multiline editors; single-line frames need Styled::h.
    Styled::h(gpui_component::input::Input::new(input), px(24.))
        .appearance(false).bordered(false).focus_bordered(false)
        .w_full().min_w(px(0.)).px_0().py_0()
        .line_height(px(if title { 24. } else { 20. }))
        .text_size(px(if title { 18. } else { 13. }))
        .font_family(crate::platform::ui_font())
        .font_weight(if title { FontWeight::BOLD } else { FontWeight::NORMAL })
}

fn inline_rename(key: &DocKey, params: &DrawerSearchParams) -> Option<AnyElement> {
    if params.rename_target.as_ref() != Some(key) { return None; }
    let input = params.rename_input.as_ref()?;
    Some(div().id("sidebar_rename_box").debug_selector(|| "sidebar_rename_box".into())
        .key_context("InlineRename")
        .min_w(px(0.)).w_full().h(px(20.))
        .text_size(px(13.)).font_weight(FontWeight::NORMAL).line_height(px(20.))
        .child(Styled::h(render_input(input, false), px(20.)))
        .when_some(params.on_cancel_rename.clone(), |el, cancel| {
            el.on_mouse_down_out(move |_, window, cx| cancel(window, cx))
        }).into_any_element())
}

const TREE_DIR_ROW_H: f32 = 28.0;
const TREE_FILE_ROW_H: f32 = 48.0;

/// Native measured reveal owns height; settled closed children are not built.
fn revealing_children(children: Div, expanded: bool, value: f32, path: PathBuf) -> AnyElement {
    // Keep the reveal and its measured-height state mounted at progress 1.
    // Replacing it with bare children resets the height on the next collapse.
    div().relative().w_full().flex_shrink_0().overflow_hidden()
        // Animate the parent's gap_0p5 too, so mounting at zero height does
        // not immediately push the following folder down by a full gap.
        .mt(rems(-0.125 * (1.0 - value)))
        .child(gpui_base::Collapsible::new().w_full().open(expanded)
            .reveal(SharedString::from(format!("folder-reveal:{}", path.display())), value)
            .content(children.w_full().flex_shrink_0()))
        .when(!expanded, |el| {
            el.child(div().absolute().inset_0().occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation()))
        }).into_any_element()
}

fn dir_matches_search(node: &FileTreeNode, q_lower: &str, latex_only: bool) -> bool {
    if node.name.to_lowercase().contains(q_lower) {
        return true;
    }
    crate::state::node_tree_has_visible_match(&node.children, q_lower, latex_only)
}

fn render_file_tree_nodes(
    nodes: &[FileTreeNode],
    depth: usize,
    root_idx: usize,
    open_docs: &[OpenDoc],
    active_key: Option<&DocKey>,
    theme: &ThemeColors,
    strings: &'static I18nStrings,
    search_query: &str,
    params: &DrawerSearchParams,
    on_toggle_folder: &Arc<dyn Fn(usize, &PathBuf, &mut Window, &mut App)>,
    on_select_file: &Arc<dyn Fn(&PathBuf, &mut Window, &mut App)>,
    on_rename_file: &Arc<dyn Fn(&PathBuf, &mut Window, &mut App)>,
    on_close_doc: &Arc<dyn Fn(&DocKey, &mut Window, &mut App)>,
    out: &mut Vec<AnyElement>,
) {
    let q_lower = search_query.to_lowercase();
    let mut order: Vec<(usize, &FileTreeNode)> = nodes.iter().enumerate().collect();
    // Pinned entries lead their folder in pin order; the rest keep folders-then-files scan order.
    order.sort_by_key(|(_, node)| pin_rank(&params.pinned_paths, &node.path));
    for (node_idx, node) in order {
        if params.hidden_paths.iter().any(|p| node.path.starts_with(p)) { continue; }
        let depth_indent = (depth as f32 + 1.0) * 12.0;
        if node.is_dir {
            if !search_query.is_empty() && !dir_matches_search(node, &q_lower, params.latex_only) {
                continue;
            }
            let p = node.path.clone();
            let on_toggle = on_toggle_folder.clone();
            let icon_handler = params.on_row.clone();
            let icon_key = DocKey::Path(node.path.clone());
            let is_expanded = node.is_expanded;
            let value = params.folder_values.get(&node.path).copied().unwrap_or(if is_expanded { 1.0 } else { 0.0 });
            let folder_name = node.name.clone();
            let key = DocKey::Path(node.path.clone());
            let select_directory = params.on_select_directory.clone();
            let name_handler = params.on_row.clone();
            let select_path = node.path.clone();
            let toggle_selector = format!("drawer_dir_toggle:{}", node.path.display());
            let name_selector = format!("drawer_dir_name:{}", node.path.display());

            let folder_icon = if is_expanded {
                "icons/folder-open.svg"
            } else {
                "icons/folder.svg"
            };

            let left_part = div()
                .flex()
                .items_center()
                .gap_1()
                .min_w(px(0.)).flex_1()
                .child(
                    div().id(SharedString::from(toggle_selector.clone())).debug_selector(move || toggle_selector.clone())
                        .size(px(16.)).flex_shrink_0().flex().items_center().justify_center()
                        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                            cx.stop_propagation();
                            if let Some(handler) = &icon_handler { handler(&icon_key, event, false, window, cx); }
                            else { on_toggle(root_idx, &p, window, cx); }
                        })
                        .child(svg().path(folder_icon).size(px(14.)).flex_shrink_0().text_color(theme.text_muted)),
                )
                .child(
                    inline_rename(&key, params).unwrap_or_else(|| div()
                        .id(SharedString::from(name_selector.clone())).debug_selector(move || name_selector.clone())
                        .min_w(px(0.)).truncate()
                        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                            cx.stop_propagation();
                            if let Some(handler) = &name_handler { handler(&DocKey::Path(select_path.clone()), event, true, window, cx); }
                                                else if let Some(select) = &select_directory { select(&select_path, event.click_count == 2, window, cx); }
                        }).child(folder_name).into_any_element()),
                );

            let right_part = div()
                .child(path_actions(node.path.clone(), "drawer_dir_row", params, strings))
                .flex()
                .items_center()
                .gap_1()
                .child(folder_create_menu(node.path.clone(), "drawer_dir_row", params, theme, strings))
                .when(params.pinned_paths.contains(&node.path), |el| el.child(pin_badge(&node.path, params, theme, strings)));

            let row_handler = params.on_row.clone();
            let row_key = key.clone();
            out.push(
                path_context_menu(div().relative()
                    .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        if let Some(handler) = &row_handler { handler(&row_key, event, false, window, cx); }
                    })
                    .id(SharedString::from(format!("drawer_tree_dir_{}_{}_{}", root_idx, depth, node_idx)))
                    .group("drawer_dir_row")
                    .ml(px(depth_indent))
                    .h(px(TREE_DIR_ROW_H))
                    .pl_2()
                    .pr_2()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(13.))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(theme.text_primary)


                    .child(left_part)
                    .child(right_part), node.path.clone(), None, params, theme, strings)
                    .into_any_element(),
            );

            if is_expanded || value > 0.0 {
                let mut children = Vec::new();
                render_file_tree_nodes(
                    &node.children,
                    depth + 1,
                    root_idx,
                    open_docs,
                    active_key,
                    theme,
                    strings,
                    search_query,
                    params,
                    on_toggle_folder,
                    on_select_file,
                    on_rename_file,
                    on_close_doc,
                    &mut children,
                );
                out.push(revealing_children(div().flex().flex_col().gap_0p5().children(children), is_expanded, value, node.path.clone()));
            }
        } else {
            if is_outline_metadata(&node.path) || (params.latex_only && !zmark_core::file_ops::is_latex_source(&node.path)) { continue; }
            if !search_query.is_empty() && !node.name.to_lowercase().contains(&q_lower) {
                continue;
            }
            let p = node.path.clone();
            let target_key = DocKey::Path(p.clone());
            let is_active = active_key == Some(&target_key);

            let file_name = file_label(&node.name).to_owned();
            let on_select = on_select_file.clone();
            let on_rename = on_rename_file.clone();
            let on_close = on_close_doc.clone();
            let rename_path = p.clone();
            let selector = format!("drawer_file:{}", p.display());
            let close_key = target_key.clone();

            let row_handler = params.on_row.clone();
            let row_key = target_key.clone();
            let mut item = div().relative()
                .child(crate::views::sidebar_selection::row_anchor(params.selection.clone(), target_key.clone()))
                .id(SharedString::from(format!("drawer_tree_file:{}", p.display())))
                .debug_selector(move || selector.clone())
                .group("drawer_file_row")
                .ml(px(depth_indent))
                .h(px(TREE_FILE_ROW_H))
                .pl_2()
                .pr_1p5()
                .py(px(6.))
                .rounded(px(5.))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(13.))
                .font_weight(FontWeight::NORMAL)
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    if let Some(handler) = &row_handler {
                        handler(&row_key, event, true, window, cx);
                    } else if event.click_count == 2 {
                        cx.stop_propagation();
                        on_rename(&rename_path, window, cx);
                    } else {
                        on_select(&p, window, cx);
                    }
                });

            if is_active {
                item = item

                    .text_color(theme.selection_text())
                    .font_weight(FontWeight::NORMAL);
            } else {
                item = item
                    .text_color(theme.text_primary)
                    ;
            }

            let mut left_part = div()
                .flex()
                .flex_col()
                .justify_center()
                .min_w(px(0.)).w(px(0.)).flex_1()
                .child(inline_rename(&target_key, params).unwrap_or_else(|| div()
                    .w_full().min_w(px(0.)).h(px(20.)).line_height(px(20.)).truncate().text_size(px(13.)).child(file_name).into_any_element()));

            if let Some(ref mtime_str) = node.mtime {
                left_part = left_part.child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(11.)).line_height(px(16.))
                        .text_color(theme.text_muted)
                        .child(mtime_str.clone()),
                );
            }

            let mut right_part = div().flex().items_center().gap_1();

            {
                right_part = right_part.child(
                    div()
                        .id(SharedString::from(format!("btn_close_file:{}", node.path.display())))
                        .w(px(16.))
                        .h(px(16.))
                        .rounded(px(3.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .opacity(0.0)
                        .group_hover("drawer_file_row", |s| s.opacity(1.0))
                        .tooltip(move |_, cx| cx.new(|_| DrawerTooltipView { text: strings.trash_file.to_string() }).into())
                        .hover(|s| s.bg(rgba(0xffffff20)).text_color(theme.text_primary))
                        .on_mouse_down(MouseButton::Left, move |_e, window, cx| {
                            cx.stop_propagation();
                            on_close(&close_key, window, cx);
                        })
                        .child("×"),
                );
            }

            if params.on_trash_directory.is_some() {
                right_part = path_actions(node.path.clone(), "drawer_file_row", params, strings);
            }
            if params.pinned_paths.contains(&node.path) {
                right_part = right_part.child(pin_badge(&node.path, params, theme, strings));
            }
            let file_content = div().flex().flex_1().items_start().gap_1().min_w(px(0.)).overflow_hidden()
                .child(div().size(px(16.)).flex_shrink_0().mt(px(2.)).flex().items_center().justify_center()
                    .child(svg().path(note_icon(node.is_outline)).size(px(14.)).flex_shrink_0().text_color(theme.text_muted)))
                .child(left_part);
            out.push(path_context_menu(
                item.child(file_content).child(right_part), node.path.clone(), Some(on_rename_file.clone()), params, theme, strings,
            ).into_any_element());
        }
    }
}

#[derive(Default)]
struct FolderCreateMenuState {
    open: bool,
    menu: Option<Entity<PopupMenu>>,
}

#[derive(IntoElement)]
struct FolderCreateMenu {
    new_latex: Option<Arc<dyn Fn(Option<&PathBuf>, &mut Window, &mut App)>>,
    strings: &'static I18nStrings,
    path: PathBuf,
    group: &'static str,
    text: Hsla,
    new_file: Option<Arc<dyn Fn(&PathBuf, &mut Window, &mut App)>>,
    new_outline: Option<Arc<dyn Fn(Option<&PathBuf>, &mut Window, &mut App)>>,
}

fn folder_create_menu(path: PathBuf, group: &'static str, params: &DrawerSearchParams, theme: &ThemeColors, strings: &'static I18nStrings) -> FolderCreateMenu {
    FolderCreateMenu {
        path, group, strings, text: theme.text_muted,
        new_latex: params.on_new_latex.clone(),
        new_file: params.on_new_file.clone(),
        new_outline: params.on_new_outline.clone(),
    }
}

impl RenderOnce for FolderCreateMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let strings = self.strings;
        let id: SharedString = format!("folder_create:{}", self.path.display()).into();
        let state = window.use_keyed_state(id.clone(), cx, |_, _| FolderCreateMenuState::default());
        let open = state.read(cx).open;
        let owner = window.current_view();
        let hover_state = state.clone();
        let click_state = state.clone();
        let change_state = state.downgrade();
        let trigger = Button::new("folder_create_trigger")
            .icon(IconName::Plus).ghost().small().size(px(16.))
            .text_color(self.text)
            .opacity(if open { 1.0 } else { 0.0 })
            .group_hover(self.group, |s| s.opacity(1.0))
            .on_hover(move |hovered, _, cx| {
                if *hovered && !hover_state.read(cx).open {
                    hover_state.update(cx, |state, _| state.open = true);
                    cx.notify(owner);
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                // An already hovered menu stays open when the plus is clicked.
                // Consume the press so it cannot toggle the enclosing folder.
                cx.stop_propagation();
                click_state.update(cx, |state, _| state.open = true);
                cx.notify(owner);
            });

        Popover::new(SharedString::from(format!("popover:{id}"))).appearance(false).overlay_closable(false)
            .open(open).trigger(trigger)
            .on_open_change(move |open, _, cx| {
                _ = change_state.update(cx, |state, _| {
                    state.open = *open;
                    if !open { state.menu = None; }
                });
                cx.notify(owner);
            })
            .content(move |_, window, cx| {
                if let Some(menu) = state.read(cx).menu.clone() { return menu; }
                let new_file = self.new_file.clone();
                let new_outline = self.new_outline.clone();
                let new_latex = self.new_latex.clone();
                let path = self.path.clone();
                let menu = PopupMenu::build(window, cx, move |mut menu, _, _| {
                    if let Some(callback) = new_file {
                        let path = path.clone();
                        menu = menu.item(PopupMenuItem::new(strings.new_markdown_note)
                            .on_click(move |_, window, cx| callback(&path, window, cx)));
                    }
                    if let Some(callback) = new_latex {
                        let path = path.clone();
                        menu = menu.item(PopupMenuItem::new(strings.new_latex)
                            .on_click(move |_, window, cx| callback(Some(&path), window, cx)));
                    }
                    if let Some(callback) = new_outline {
                        menu = menu.item(PopupMenuItem::new(strings.new_outline_note)
                            .on_click(move |_, window, cx| callback(Some(&path), window, cx)));
                    }
                    menu
                });
                state.update(cx, |state, _| state.menu = Some(menu.clone()));
                menu.focus_handle(cx).focus(window, cx);
                let popover = cx.entity().downgrade();
                let menu_state = state.downgrade();
                window.subscribe(&menu, cx, move |_, _: &DismissEvent, window, cx| {
                    _ = popover.update(cx, |popover, cx| popover.dismiss(window, cx));
                    _ = menu_state.update(cx, |state, _| {
                        state.open = false;
                        state.menu = None;
                    });
                    cx.notify(owner);
                }).detach();
                menu
            })
    }
}

fn note_icon(is_outline: bool) -> &'static str {
    if is_outline { "icons/outline-note.svg" } else { "icons/file.svg" }
}

struct DrawerTooltipView {
    text: String,
}

impl Render for DrawerTooltipView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgba(0x18181bf2))
            .border_1()
            .border_color(rgba(0x3f3f4640))
            .text_size(px(11.))
            .text_color(rgb(0xf4f4f5))
            .font_family(crate::platform::ui_font())
            .shadow_md()
            .child(self.text.clone())
    }
}

fn render_icon_btn<F>(
    id: impl Into<ElementId>,
    tooltip_text: &str,
    icon_path: &'static str,
    active: bool,
    theme: &ThemeColors,
    button_size: f32,
    handler: F,
) -> impl IntoElement
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let text = tooltip_text.to_string();
    let base = div()
        .id(id)
        .tooltip(move |_window, cx| {
            let t = text.clone();
            cx.new(|_| DrawerTooltipView { text: t }).into()
        })
        .size(px(button_size))
        .flex_shrink_0()
        .rounded_md()
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, handler);

    let color = if active { theme.selection_text() } else { theme.text_muted };
    let icon_el = svg().path(icon_path).size(px(16.)).text_color(color);

    base.rounded(px(6.))
        .when(cfg!(target_os = "macos") && !active, |el| el.hover(|s| s.bg(sidebar_layout::hover_fill(theme))))
        .child(icon_el)
}

/// Sort key that puts pinned paths first, in the order they were pinned.
fn pin_rank(pinned: &[PathBuf], path: &std::path::Path) -> usize {
    pinned.iter().position(|p| p == path).unwrap_or(usize::MAX)
}

/// Pinned marker; clicking it unpins without opening the row.
fn pin_badge(path: &std::path::Path, params: &DrawerSearchParams, theme: &ThemeColors, strings: &'static I18nStrings) -> Stateful<Div> {
    let icon = svg().path("icons/pin.svg").size(px(12.)).flex_shrink_0().text_color(theme.text_muted);
    let mut badge = div().id(SharedString::from(format!("sidebar_unpin:{}", path.display())))
        .size(px(16.)).flex().flex_shrink_0().items_center().justify_center().rounded(px(3.))
        .child(icon);
    if let Some(callback) = params.on_toggle_pin.clone() {
        let target = path.to_path_buf();
        let hover = theme.hover_bg();
        badge = badge.cursor_pointer().hover(move |s| s.bg(hover))
            .tooltip(move |_, cx| cx.new(|_| DrawerTooltipView { text: strings.unpin.to_string() }).into())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| { cx.stop_propagation(); callback(&target, window, cx); });
    }
    badge
}

fn path_actions(path: PathBuf, group: &'static str, params: &DrawerSearchParams, strings: &'static I18nStrings) -> Div {
    let mut actions = div().flex().items_center().gap_1().flex_shrink_0();
    for (suffix, label, title, callback) in [
        ("remove", "−", strings.remove_from_sidebar, params.on_remove_path.clone()),
    ] {
        if let Some(callback) = callback {
            let target = path.clone();
            actions = actions.child(div().id(SharedString::from(format!("sidebar_{suffix}:{}", path.display())))
                .size(px(16.)).flex().items_center().justify_center().rounded(px(3.)).cursor_pointer().text_size(px(12.))
                .opacity(0.0).group_hover(group, |s| s.opacity(1.0))
                .tooltip(move |_,cx| cx.new(|_| DrawerTooltipView { text: title.to_string() }).into())
                .on_mouse_down(MouseButton::Left,move |_,window,cx| {cx.stop_propagation();callback(&target,window,cx);}).child(label));
        }
    }
    actions
}

fn path_context_menu<E: InteractiveElement + ParentElement + Styled + IntoElement + 'static>(
    element: E, path: PathBuf, rename_file: Option<Arc<dyn Fn(&PathBuf, &mut Window, &mut App)>>,
    params: &DrawerSearchParams, theme: &ThemeColors, strings: &'static I18nStrings,
) -> impl IntoElement {
    let pin = params.on_toggle_pin.clone();
    let is_pinned = params.pinned_paths.contains(&path);
    let remove = params.on_remove_path.clone();
    let trash = params.on_trash_directory.clone();
    let danger = theme.destructive_text();
    let is_dir = rename_file.is_none() && path.is_dir();
    let new_file = params.on_new_file.clone().filter(|_| is_dir);
    let new_latex = params.on_new_latex.clone().filter(|_| is_dir);
    let new_outline = params.on_new_outline.clone().filter(|_| is_dir);
    let new_folder = params.on_new_folder.clone().filter(|_| is_dir);
    element.when(cfg!(target_os = "macos"), |el| el.hover(|s| s.bg(sidebar_layout::hover_fill(theme))))
        .context_menu(move |mut menu, _, _| {
        if let Some(callback) = &new_file {
            let callback = callback.clone(); let path = path.clone();
            menu = menu.item(PopupMenuItem::new(strings.new_file)
                .on_click(move |_,window,cx| callback(&path,window,cx)));
        }
        if let Some(callback) = new_latex.clone() {
            let path = path.clone();
            menu = menu.item(PopupMenuItem::new(strings.new_latex)
                .on_click(move |_,window,cx| callback(Some(&path),window,cx)));
        }
        if let Some(callback) = &new_folder {
            let callback = callback.clone(); let path = path.clone();
            menu = menu.item(PopupMenuItem::new(strings.new_folder)
                .on_click(move |_,window,cx| callback(&path,window,cx)));
        }
        if let Some(callback) = &new_outline {
            let callback = callback.clone(); let path = path.clone();
            menu = menu.item(PopupMenuItem::new(strings.new_outline_note)
                .on_click(move |_,window,cx| callback(Some(&path),window,cx)));
        }
        if new_file.is_some() || new_outline.is_some() || new_folder.is_some() {
            menu = menu.separator();
        }
        if let Some(callback) = &rename_file {
            let callback = callback.clone();
            let path = path.clone();
            menu = menu.item(PopupMenuItem::new(strings.rename_file)
                .on_click(move |_, window, cx| callback(&path, window, cx)));
        }
        if let Some(callback) = &pin {
            let callback = callback.clone(); let path = path.clone();
            menu = menu.item(PopupMenuItem::new(if is_pinned { strings.unpin } else { strings.pin_to_top })
                .on_click(move |_,window,cx| callback(&path,window,cx)));
        }
        if let Some(callback) = &remove {
            let callback = callback.clone(); let path = path.clone();
            menu = menu.item(PopupMenuItem::new(strings.remove_from_sidebar)
                .on_click(move |_,window,cx| callback(&path,window,cx)));
        }
        {
            let path = path.clone();
            menu = menu.item(PopupMenuItem::new(strings.reveal_in_folder)
                .on_click(move |_, _, cx| crate::platform::reveal_in_folder(&path, cx)));
        }
        if let Some(callback) = &trash {
            let callback = callback.clone(); let path = path.clone();
            menu = menu.item(PopupMenuItem::element(move |_,_| div().text_color(danger).child(strings.trash_file))
                .on_click(move |_,window,cx| callback(&path,window,cx)));
        }
        menu
    })
}
