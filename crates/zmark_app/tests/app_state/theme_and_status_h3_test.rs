use zmark_app::state::{AppState, ViewMode};
use zmark_app::views::workspace::{calculate_title_header_padding, WorkspaceView};
use gpui::TestAppContext;

#[test]
fn test_h3_title_header_padding_matrix() {
    let viewport_w = 1200.0;
    let col_w = 680.0;

    // 1. Collapsed drawer on macOS preserves 76.0px traffic light safe area
    let pad_collapsed = calculate_title_header_padding(true, false, false, ViewMode::Source, viewport_w, col_w, 54.0, 250.0);
    assert_eq!(pad_collapsed, 76.0);

    // The title belongs to the header, so changing the reading column or
    // sidebar ratio must leave its distance from the divider unchanged.
    for mode in [ViewMode::Source, ViewMode::Split, ViewMode::Preview] {
        for viewport in [700.0, 1200.0, 2000.0] {
            for drawer in [180.0, 250.0, 480.0] {
                for text_start in [32.0, 54.0, 160.0] {
                    let padding = calculate_title_header_padding(
                        true, false, true, mode, viewport, col_w, text_start, drawer,
                    );
                    assert_eq!(padding + 8.0, 12.0);
                }
            }
        }
    }
}

#[gpui::test]
async fn test_workspace_search_and_selection_integration(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_window, cx| {
        let state = AppState::new_isolated(zmark_core::document::Document::new_scratch());
        WorkspaceView::new(state, cx)
    });
    cx.run_until_parked();

    cx.update(|_window, app| {
        view.update(app, |workspace, cx| {
            // Initial state: search is not focused, no preview selection, search input exists
            assert!(!workspace.search_focused);
            assert!(workspace.preview_selection.is_none());
            assert!(workspace.search_input.is_some());

            // Update search query via Workspace async trigger
            workspace.update_search_query("test", cx);
            assert_eq!(workspace.state.search_query, "test");
            assert!(workspace.state.search_in_progress);

            // Clear search
            workspace.state.clear_search();
            assert_eq!(workspace.state.search_query, "");
            assert!(!workspace.state.search_in_progress);
        });
    });
}
