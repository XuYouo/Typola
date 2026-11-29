use super::*;
use gpui_component::slider::{Slider, SliderEvent, SliderState};
use zmark_core::config::WallpaperPreferences;

#[derive(Default)]
pub(super) struct WallpaperSettings {
    dark: Option<bool>,
    sliders: Option<(bool, Entity<SliderState>, Entity<SliderState>)>,
    subscriptions: Vec<Subscription>,
    preview: Option<Entity<crate::wallpaper::WallpaperView>>,
    loading: bool,
    notice: Option<String>,
}

impl SettingsWindowView {
    fn apply_wallpaper_preferences(
        &mut self,
        mut preferences: WallpaperPreferences,
        cx: &mut Context<Self>,
    ) {
        preferences.sanitize();
        let Some(ws) = self.workspace.upgrade() else {
            return;
        };
        let result = ws.update(cx, |ws, cx| {
            let mut next = ws.state.preferences.clone();
            next.wallpaper = preferences.clone();
            next.save_to_path(&ws.state.preferences_path)
                .map_err(|e| e.to_string())?;
            ws.state.preferences.wallpaper = preferences.clone();
            cx.notify();
            Ok::<_, String>(())
        });
        match result {
            Ok(()) => {
                self.preferences.wallpaper = preferences;
                self.wallpaper_ui.notice = None;
            }
            Err(error) => self.wallpaper_ui.notice = Some(format!("壁纸设置保存失败：{error}")),
        }
        cx.notify();
    }

    fn choose_wallpaper(&mut self, dark: bool, cx: &mut Context<Self>) {
        if self.wallpaper_ui.loading {
            return;
        }
        let directory = self.workspace.upgrade().and_then(|ws| {
            ws.read(cx)
                .state
                .preferences_path
                .parent()
                .map(|p| p.join("wallpapers"))
        });
        let Some(directory) = directory else {
            return;
        };
        self.wallpaper_ui.loading = true;
        self.wallpaper_ui.notice = None;
        cx.notify();
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择本地壁纸图片".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = match paths.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => {
                    let path = paths[0].clone();
                    Some(
                        cx.background_executor()
                            .spawn(async move { crate::wallpaper::import(&path, &directory) })
                            .await,
                    )
                }
                Ok(Ok(_)) => None,
                _ => Some(Err("无法打开图片选择窗口".into())),
            };
            _ = this.update(cx, |this, cx| {
                this.wallpaper_ui.loading = false;
                match result {
                    Some(Ok(entry)) => {
                        let mut preferences = this.preferences.wallpaper.clone();
                        preferences.style_mut(dark).path = Some(entry.path.clone());
                        preferences.history.retain(|old| old.path != entry.path);
                        preferences.history.insert(0, entry);
                        this.apply_wallpaper_preferences(preferences, cx);
                    }
                    Some(Err(error)) => {
                        this.wallpaper_ui.notice = Some(format!("导入壁纸失败：{error}"))
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_wallpaper_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.wallpaper_ui.dark.unwrap_or(self.theme.is_dark);
        let style = self.preferences.wallpaper.style(dark).clone();
        if self
            .wallpaper_ui
            .sliders
            .as_ref()
            .is_none_or(|(mode, _, _)| *mode != dark)
        {
            self.wallpaper_ui.subscriptions.clear();
            let transparency = cx.new(|_| {
                SliderState::new()
                    .min(0.0)
                    .max(100.0)
                    .step(1.0)
                    .default_value(style.transparency)
            });
            let blur = cx.new(|_| {
                SliderState::new()
                    .min(0.0)
                    .max(40.0)
                    .step(1.0)
                    .default_value(style.blur)
            });
            for (slider, is_blur) in [(&transparency, false), (&blur, true)] {
                self.wallpaper_ui.subscriptions.push(cx.subscribe(
                    slider,
                    move |this, _, event: &SliderEvent, cx| {
                        let SliderEvent::Change(value) = event else {
                            return;
                        };
                        let mut preferences = this.preferences.wallpaper.clone();
                        if is_blur {
                            preferences.style_mut(dark).blur = value.start();
                        } else {
                            preferences.style_mut(dark).transparency = value.start();
                        }
                        this.apply_wallpaper_preferences(preferences, cx);
                    },
                ));
            }
            self.wallpaper_ui.sliders = Some((dark, transparency, blur));
        }
        let (_, transparency, blur) = self.wallpaper_ui.sliders.as_ref().unwrap().clone();
        // Sync external preference changes without emitting another Change event.
        for (slider, value) in [(&transparency, style.transparency), (&blur, style.blur)] {
            if slider.read(cx).value().start() != value {
                slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
            }
        }
        if self.wallpaper_ui.preview.is_none() {
            let preview = cx.new(crate::wallpaper::WallpaperView::new);
            cx.observe(&preview, |_, _, cx| cx.notify()).detach();
            self.wallpaper_ui.preview = Some(preview);
        }
        let preview = self.wallpaper_ui.preview.clone().unwrap();
        let preview_theme = ThemeColors::resolve_preferences(&self.preferences, dark);
        preview.update(cx, |preview, cx| {
            preview.configure(style.clone(), preview_theme.surface, cx)
        });
        let theme = self.theme.clone();
        let mode_buttons = div().w(px(160.)).child(
            render_segmented("wallpaper_mode", Some(usize::from(dark)), 2, &theme).children(
                [(false, "白天"), (true, "黑夜")]
                    .into_iter()
                    .map(|(mode, label)| {
                        render_segment(
                            if mode {
                                "wallpaper_dark".into()
                            } else {
                                "wallpaper_light".into()
                            },
                            label,
                            mode == dark,
                            &theme,
                            cx.listener(move |this, _, _, cx| {
                                this.wallpaper_ui.dark = Some(mode);
                                cx.notify();
                            }),
                        )
                    }),
            ),
        );
        let actions = div()
            .flex()
            .gap_2()
            .child(render_secondary_button(
                "wallpaper_choose",
                if self.wallpaper_ui.loading {
                    "正在导入…"
                } else {
                    "选择图片…"
                },
                &theme,
                cx.listener(move |this, _, _, cx| this.choose_wallpaper(dark, cx)),
            ))
            .when(style.path.is_some(), |el| {
                el.child(render_text_button(
                    "wallpaper_clear".into(),
                    "移除壁纸",
                    &theme,
                    cx.listener(move |this, _, _, cx| {
                        let mut preferences = this.preferences.wallpaper.clone();
                        preferences.style_mut(dark).path = None;
                        this.apply_wallpaper_preferences(preferences, cx);
                    }),
                ))
            });
        let name = style
            .path
            .as_ref()
            .and_then(|path| {
                self.preferences
                    .wallpaper
                    .history
                    .iter()
                    .find(|e| &e.path == path)
            })
            .map(|e| e.name.clone())
            .unwrap_or_else(|| {
                if style.path.is_some() {
                    "已设置壁纸".into()
                } else {
                    "未设置壁纸".into()
                }
            });
        let rows = vec![
            render_setting_row(
                if dark {
                    "正在设置黑夜壁纸"
                } else {
                    "正在设置白天壁纸"
                },
                Some("白天与黑夜独立设置，跟随应用主题切换。".into()),
                mode_buttons,
                &theme,
            )
            .into_any_element(),
            render_setting_row(
                name,
                Some("支持 PNG、JPEG、WebP、GIF（静态首帧）".into()),
                actions,
                &theme,
            )
            .into_any_element(),
            render_setting_row(
                "透明度",
                Some("数值越高，壁纸越淡。".into()),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(180.)).child(Slider::new(&transparency)))
                    .child(
                        div()
                            .w(px(40.))
                            .child(format!("{:.0}%", style.transparency)),
                    ),
                &theme,
            )
            .into_any_element(),
            render_setting_row(
                "磨砂程度",
                Some("模糊壁纸，文字保持清晰。".into()),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(180.)).child(Slider::new(&blur)))
                    .child(div().w(px(40.)).child(format!("{:.0}", style.blur))),
                &theme,
            )
            .into_any_element(),
        ];
        let error = self
            .wallpaper_ui
            .notice
            .clone()
            .or_else(|| preview.read(cx).error.clone());
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(render_setting_group(Some("壁纸".into()), rows, &theme))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(140.))
                    .rounded(px(tk::RADIUS_CARD))
                    .overflow_hidden()
                    .child(div().absolute().inset_0().child(preview))
                    .child(
                        div()
                            .relative()
                            .p_4()
                            .text_color(preview_theme.text_primary)
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(if dark {
                                "黑夜壁纸预览"
                            } else {
                                "白天壁纸预览"
                            })
                            .child(div().text_sm().child("正文示例：记录今天的想法。")),
                    ),
            )
            .when_some(error, |el, error| {
                el.child(
                    div()
                        .text_sm()
                        .text_color(theme.destructive_text())
                        .child(error),
                )
            })
            .when(!self.preferences.wallpaper.history.is_empty(), |el| {
                el.child(render_section_title("最近使用", &theme)).child(
                    div().flex().flex_wrap().gap_2().children(
                        self.preferences.wallpaper.history.iter().map(|entry| {
                            let path = entry.path.clone();
                            let selected = style.path.as_ref() == Some(&path);
                            let thumb = path.with_extension("thumb.png");
                            div()
                                .id(SharedString::from(format!("wallpaper:{}", path.display())))
                                .w(px(106.))
                                .rounded(px(tk::RADIUS))
                                .overflow_hidden()
                                .border_2()
                                .border_color(if selected { theme.accent } else { theme.border })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !path.is_file() {
                                        this.wallpaper_ui.notice =
                                            Some("这张壁纸已丢失，请重新导入。".into());
                                        cx.notify();
                                        return;
                                    }
                                    let mut preferences = this.preferences.wallpaper.clone();
                                    preferences.style_mut(dark).path = Some(path.clone());
                                    if let Some(index) =
                                        preferences.history.iter().position(|e| e.path == path)
                                    {
                                        let entry = preferences.history.remove(index);
                                        preferences.history.insert(0, entry);
                                    }
                                    this.apply_wallpaper_preferences(preferences, cx);
                                }))
                                .child(
                                    img(Arc::<std::path::Path>::from(thumb))
                                        .w_full()
                                        .h(px(64.))
                                        .object_fit(ObjectFit::Cover),
                                )
                                .child(
                                    div()
                                        .p_1()
                                        .text_xs()
                                        .truncate()
                                        .text_color(theme.text_primary)
                                        .child(entry.name.clone()),
                                )
                        }),
                    ),
                )
            })
            .into_any_element()
    }
}
