#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui::*;
use std::env;
use std::path::PathBuf;

use zmark_app::assets::AppAssets;
use zmark_app::state::AppState;
use zmark_app::views::workspace::WorkspaceView;
use zmark_core::config::Preferences;

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut initial_path = if args.len() > 1 {
        Some(PathBuf::from(&args[1]))
    } else {
        None
    };

    let initial_pdf = initial_path.take_if(|p| zmark_app::is_pdf(p));
    let preferences = Preferences::load_or_default();
    let pdf_browser_label =
        zmark_core::i18n::get_strings(preferences.locale.resolve()).pdf_open_browser;
    let probe = zmark_app::frame_probe::requested();
    // Probe scenarios open a generated document with isolated preferences so a
    // measurement run never rewrites the user's session or config.
    let probe_doc = probe.and_then(|scenario| scenario.document());
    let isolated = probe_doc.is_some();
    let restore_session = initial_path.is_none() && !isolated;
    let show_welcome = restore_session && !preferences.welcome_dismissed;
    let doc = if let Some(text) = probe_doc {
        zmark_core::document::Document::new_named_scratch_with_text("frame-probe", text)
    } else if restore_session && !show_welcome {
        zmark_core::document::Document::new_scratch()
    } else {
        zmark_app::welcome::initial_document(initial_path, preferences.locale)
    };

    let platform = gpui_platform::current_platform(false);
    let glyphs = zmark_app::platform::emphasis::EmphasisGlyphs::new(platform.text_system());
    let app = Application::with_platform(platform).with_assets(AppAssets);
    // Finder "Open With" and double-clicks arrive as open-URL events, not argv.
    // Buffer them until the window exists; cold-launch events can come first.
    let (open_tx, mut open_rx) = futures::channel::mpsc::unbounded::<Vec<String>>();
    app.on_open_urls(move |urls| {
        let _ = open_tx.unbounded_send(urls);
    });
    app.run(move |cx: &mut App| {
        // GPUI creates its own NSApplication subclass during run(). Touching the
        // shared application before this point makes GPUI write its `platform`
        // ivar to the plain NSApplication and panic at startup.
        cx.set_global(glyphs);
        zmark_app::theme::init_components(cx);
        zmark_app::platform::register_application_icon();
        zmark_app::actions::sync_key_bindings(&preferences, cx);

        let window_options = WindowOptions {
            titlebar: zmark_app::platform::titlebar_options("ZMark", 12.0),
            #[cfg(target_os = "macos")]
            window_background: WindowBackgroundAppearance::Blurred,
            window_decorations: zmark_app::platform::window_decorations(),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1200.), px(800.)),
                cx,
            ))),
            ..Default::default()
        };

        cx.open_window(window_options, |window, cx| {
            let mut state = if isolated {
                AppState::new_isolated(doc)
            } else {
                AppState::new_with_preferences(doc, preferences)
            };
            // Launch with the file sidebar open. Tests build AppState directly and
            // keep the closed default so their layout assumptions stay stable.
            state.drawer_open = !isolated;
            if show_welcome {
                state.mark_initial_welcome();
            }
            // A plain launch reopens last session's files and returns to the one
            // that was active. The welcome guide stays until the user closes it.
            if restore_session {
                state.restore_session();
            }
            let update_config = if isolated {
                zmark_app::updater::UpdateConfig::disabled()
            } else {
                zmark_app::updater::UpdateConfig::production()
            };
            let view = cx.new(|cx| {
                WorkspaceView::new_with_update_config(state, update_config, cx)
            });
            let focus_handle = view.read(cx).focus_handle.clone();
            window.focus(&focus_handle, cx);
            // A standalone PDF window also uses the workspace's native file picker.
            let main_window = window.window_handle();
            let file_workspace = view.downgrade();
            cx.on_action(move |_: &zmark_app::actions::OpenFileDialog, cx| {
                let file_workspace = file_workspace.clone();
                cx.defer(move |cx| {
                    let _ = main_window.update(cx, |_, window, cx| {
                        window.activate_window();
                        let _ = file_workspace
                            .update(cx, |workspace, cx| workspace.open_file_dialog(cx));
                    });
                });
            });
            #[cfg(target_os = "macos")]
            zmark_app::native_menu::init(&view, window, cx);

            let view_close = view.clone();
            window.on_window_should_close(cx, move |window, cx| {
                let should_close = view_close.update(cx, |this, cx| {
                    this.on_window_should_close(Some(window), cx)
                });
                if should_close {
                    // Platform::quit is asynchronous on macOS, Windows and
                    // Linux; it does not re-enter terminate inside this
                    // windowShouldClose callback.
                    cx.quit();
                }
                should_close
            });

            view.update(cx, |this, cx| {
                this.install_window_activation_observer(window, cx);
                // A move between displays changes the candidate's screen
                // coordinates even if the caret stays put within the window.
                cx.observe_window_bounds(window, |_, window, _| {
                    if window.is_window_active() {
                        window.invalidate_character_coordinates();
                    }
                })
                .detach();
                this.on_document_swapped(Some(window), cx);
                cx.on_app_quit(|this, _cx| {
                    let _ = this.state.remember_session();
                    async {}
                })
                .detach();
            });

            let open_view = view.clone();
            window
                .spawn(cx, async move |cx| {
                    use futures::StreamExt;
                    while let Some(urls) = open_rx.next().await {
                        let paths = zmark_app::platform::paths_from_open_urls(&urls);
                        if paths.is_empty() {
                            continue;
                        }
                        let _ = cx.update(|window, cx| {
                            open_view.update(cx, |this, cx| {
                                this.open_external_paths(&paths, window, cx);
                            });
                            cx.activate(true);
                        });
                    }
                })
                .detach();

            if let Some(scenario) = probe {
                zmark_app::frame_probe::run(scenario, view.clone(), window, cx);
            }

            let hosted = WorkspaceView::cached_with_caret(view, cx);
            cx.new(|cx| {
                let root = gpui_component::Root::new(hosted, window, cx);
                #[cfg(target_os = "macos")]
                let root = root.bg(transparent_black());
                root
            })
        })
        .unwrap();
        if let Some(pdf) = initial_pdf {
            if let Err(err) = zmark_app::open_pdf_file(pdf, pdf_browser_label, cx) {
                eprintln!("PDF: {err}");
            }
        }
    });
}
