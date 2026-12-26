//! Native control composition; process sampling and metric semantics stay in the model.
use super::*;
use appcore::viewkit::platform::Key;

pub(super) struct MonitorToolbar {
    category: Rc<SegmentedControl>,
    category_picker: Rc<Picker>,
    selected_category: Binding<usize>,
    category_labels: [&'static str; 5],
    search: Rc<TextField>,
}
impl MonitorToolbar {
    pub(super) fn new(
        category: Binding<usize>,
        search: Binding<String>,
        language: Language,
    ) -> Self {
        let category_labels = [
            "CPU",
            language.text("Memory", "メモリ"),
            language.text("Energy", "エネルギー"),
            language.text("Disk", "ディスク"),
            language.text("Network", "ネットワーク"),
        ];
        let field_name = language.text("Resource category", "測定項目");
        let mut segments = SegmentedControl::new(category.clone()).accessibility_label(field_name);
        let mut picker = Picker::new(category_labels[0]).accessibility_label(field_name);
        for (index, label) in category_labels.iter().copied().enumerate() {
            let selected = category.clone();
            picker = picker.option(label, move || selected.set(index));
            segments = segments.item(index, label);
        }
        Self {
            category: Rc::new(segments),
            category_picker: Rc::new(picker),
            selected_category: category,
            category_labels,
            search: Rc::new(
                TextField::new(search)
                    .placeholder(language.text("Name or PID", "プロセス名またはPID"))
                    .leading_symbol(SymbolName::Search)
                    .size(TextFieldSize::Small),
            ),
        }
    }
    fn content(&self, width: f32, context: &mut MeasureContext<'_>) -> Box<dyn View> {
        let category_width = self
            .category
            .measure(
                Constraints::loose(Size::new(f32::INFINITY, f32::INFINITY)),
                context,
            )
            .width;
        let search_width = context.theme.layout.navigation_sidebar_width;
        if width < category_width + search_width + context.theme.spacing.large {
            let content = VStack::new()
                .alignment(StackAlignment::Stretch)
                .gap(StackGap::Small);
            let content = if width < category_width {
                let selected = self.selected_category.get();
                let label = self.category_labels.get(selected).unwrap_or(&self.category_labels[0]);
                self.category_picker.set_label(label);
                content.child(self.category_picker.clone())
            } else {
                content.child(self.category.clone())
            };
            Box::new(content.child(self.search.clone()))
        } else {
            Box::new(
                HStack::new()
                    .alignment(StackAlignment::Center)
                    .gap(StackGap::Large)
                    .child(self.category.clone().width(category_width))
                    .child(Spacer::new())
                    .child(self.search.clone().width(search_width)),
            )
        }
    }
}
impl View for MonitorToolbar {
    fn measure(&self, c: Constraints, context: &mut MeasureContext<'_>) -> Size {
        self.content(c.maximum.width, context).measure(c, context)
    }
    fn paint(&self, bounds: Rect, context: &mut PaintContext<'_>) {
        self.content(
            bounds.size.width,
            &mut MeasureContext {
                theme: context.theme,
                typography: context.typography,
                text_measurer: context.text_measurer,
            },
        )
        .paint(bounds, context);
    }
    fn handle_event(
        &self,
        bounds: Rect,
        event: &ViewEvent,
        context: &mut EventContext<'_>,
    ) -> EventResult {
        if matches!(event, ViewEvent::ContextMenuResult { .. })
            && self.category_picker.handle_event(bounds, event, context).is_consumed()
        {
            return EventResult::Consumed;
        }
        self.content(bounds.size.width, &mut context.measure_context())
            .handle_event(bounds, event, context)
    }
}

pub(super) fn content(view: &MonitorView, width: f32, theme: &Theme) -> VStack {
    let filtered = Rc::new(view.filtered());
    let columns = process_columns(width, view, theme);
    let wide = width >= theme.layout.navigation_sidebar_width * 4.0;
    let metric_width = width / if wide { 4.0 } else { 2.0 };
    let metric = |(label, value, detail): (&str, String, String)| {
        Padding::all(theme.spacing.medium).content(
            VStack::new()
                .alignment(StackAlignment::Stretch)
                .gap(StackGap::ExtraSmall)
                .child(
                    Text::caption(label)
                        .single_line(true)
                        .tone(TextTone::Secondary),
                )
                .child(Text::styled(value, TextRole::TitleMedium).single_line(true))
                .child(Text::metadata(detail).single_line(true)),
        )
    };
    let mut metrics = view.metrics().into_iter();
    let pair = |a, b| {
        HStack::new()
            .gap(StackGap::None)
            .alignment(StackAlignment::Stretch)
            .child(metric(a).width(metric_width))
            .child(metric(b).width(metric_width))
    };
    let first = pair(metrics.next().unwrap(), metrics.next().unwrap());
    let second = pair(metrics.next().unwrap(), metrics.next().unwrap());
    let overview: Box<dyn View> = if wide {
        Box::new(
            HStack::new()
                .gap(StackGap::None)
                .alignment(StackAlignment::Stretch)
                .child(first.width(metric_width * 2.0))
                .child(second.width(metric_width * 2.0)),
        )
    } else {
        Box::new(
            VStack::new()
                .gap(StackGap::None)
                .alignment(StackAlignment::Stretch)
                .child(first)
                .child(second),
        )
    };
    let shown = filtered.len();
    let total = view.processes.borrow().len();
    let count = Text::caption(match view.language {
        Language::English => format!("{shown} of {total} processes · Updated every second"),
        Language::Japanese => format!("{total}件中{shown}件を表示 · 1秒ごとに更新"),
    })
    .single_line(true)
    .tone(TextTone::Secondary);
    let mut footer = VStack::new()
        .gap(StackGap::ExtraSmall)
        .alignment(StackAlignment::Stretch)
        .child(count);
    let selected = view.selected_pid.get().and_then(|pid| {
        view.processes
            .borrow()
            .iter()
            .find(|p| p.pid == pid)
            .cloned()
    });
    if let Some(process) = selected {
        footer = footer.child(Text::metadata(selection_description(&process, view.language)));
    }
    VStack::new()
        .alignment(StackAlignment::Stretch)
        .gap(StackGap::None)
        .child(overview.layout().flex_shrink(0.0))
        .child(
            Padding::symmetric(theme.spacing.medium, theme.spacing.small)
                .content(Text::metadata(view.notice()).single_line(true))
                .layout()
                .flex_shrink(0.0),
        )
        .child(
            DataTable::new(
                view.text("Processes", "プロセス一覧"),
                columns,
                ProcessScroll {
                    view: view.clone(),
                    filtered,
                },
            )
            .layout()
            .flex_grow(1.0),
        )
        .child(Toolbar::bottom(footer))
}

fn selection_description(process: &ProcessInfo, language: Language) -> String {
    let ProcessInfo { pid, state, cpu_percent, memory_bytes, thread_count, .. } = process;
    let status = state.label(language);
    let memory = format_bytes(*memory_bytes);
    match language {
        Language::English => format!("PID {pid} · {status} · {cpu_percent:.1}% CPU · {memory} memory · {thread_count} threads"),
        Language::Japanese => format!("PID {pid} · {status} · CPU {cpu_percent:.1}% · メモリ {memory} · {thread_count}スレッド"),
    }
}

fn process_column_titles(view: &MonitorView) -> [&'static str; 6] {
    match view.category.get() {
        1 => [view.text("Process Name", "プロセス名"), view.text("Memory", "メモリ"), "% CPU", view.text("Threads", "スレッド"), "PID", view.text("State", "状態")],
        2 => [view.text("Process Name", "プロセス名"), view.text("Impact", "影響"), "% CPU", view.text("Threads", "スレッド"), "PID", view.text("State", "状態")],
        3 => [
            view.text("Process Name", "プロセス名"),
            view.text("Data Read", "読み込み"),
            view.text("Data Written", "書き込み"),
            view.text("Threads", "スレッド"),
            "PID",
            view.text("State", "状態"),
        ],
        4 => [
            view.text("Process Name", "プロセス名"),
            view.text("Received", "受信"),
            view.text("Sent", "送信"),
            view.text("Threads", "スレッド"),
            "PID",
            view.text("State", "状態"),
        ],
        _ => [view.text("Process Name", "プロセス名"), "% CPU", view.text("Memory", "メモリ"), view.text("Threads", "スレッド"), "PID", view.text("State", "状態")],
    }
}

fn process_focus_label(view: &MonitorView, values: &[String; 6]) -> String {
    let [name, primary, secondary, threads, pid, status] = values.each_ref().map(String::as_str);
    let [_, primary_title, secondary_title, threads_title, _, status_title] = process_column_titles(view);
    let primary_title = primary_title.trim_start_matches("% ");
    let secondary_title = secondary_title.trim_start_matches("% ");
    let unavailable = view.text("Unavailable", "未計測");
    let primary = if primary == "—" { unavailable } else { primary };
    let secondary = if secondary == "—" { unavailable } else { secondary };
    let separator = view.text(", ", "、");
    format!(
        "{name}{separator}PID {pid}{separator}{primary_title} {primary}{separator}{secondary_title} {secondary}\
         {separator}{status_title} {status}{separator}{threads_title} {threads}"
    )
}

fn process_columns(width: f32, view: &MonitorView, theme: &Theme) -> DataTableColumns {
    let headings = process_column_titles(view);
    let entries = if width < theme.layout.navigation_sidebar_width * 3.0 {
        // Keep identity and the category's primary metric readable first.
        vec![(0, 0.55), (1, 0.25), (4, 0.20)]
    } else {
        vec![
            (0, 0.37),
            (1, 0.12),
            (2, 0.14),
            (3, 0.11),
            (4, 0.10),
            (5, 0.16),
        ]
    };
    DataTableColumns::new(entries.into_iter().map(|(index, weight)| {
        DataTableColumn::new(index, headings[index], weight).alignment(if (1..=4).contains(&index) {
            TextAlignment::End
        } else {
            TextAlignment::Start
        })
    }))
}

#[derive(Clone, Copy)]
pub(super) struct VisibleProcessFocus {
    pid: u64,
    index: usize,
    offset: f32,
}

struct ProcessScroll {
    view: MonitorView,
    filtered: Rc<Vec<ProcessInfo>>,
}
impl ProcessScroll {
    fn scroll(&self, height: f32) -> Scroll {
        Scroll::new(self.view.scroll.clone()).content(ProcessList {
            view: self.view.clone(),
            filtered: self.filtered.clone(),
            viewport_height: height,
        })
    }

    fn focused_row(&self) -> Option<(usize, u64)> {
        let interactions = self.view.row_interactions.borrow();
        self.filtered.iter().enumerate().find_map(|(index, process)| {
            interactions.get(&process.pid).is_some_and(ButtonInteractionState::is_focused)
                .then_some((index, process.pid))
        })
    }

    fn offset_to_reveal(&self, index: usize, row_height: f32, viewport: f32) -> f32 {
        let top = index as f32 * row_height;
        let visible_row_height = row_height.min(viewport);
        self.view.scroll.offset_y().min(top)
            .max(top + visible_row_height - viewport)
            .clamp(0.0, (self.filtered.len() as f32 * row_height - viewport).max(0.0))
    }

    fn navigate(&self, bounds: Rect, key: Key, context: &mut EventContext<'_>) -> bool {
        let processes = &self.filtered;
        let row_height = ProcessList::row_height(&context.measure_context());
        let scroll = &self.view.scroll;
        let Some((current, _)) = self.focused_row() else { return false; };
        let last = processes.len() - 1;
        let page = (bounds.size.height / row_height).floor().max(1.0) as usize;
        let target = match key {
            Key::ArrowUp => current.saturating_sub(1),
            Key::ArrowDown => current.saturating_add(1).min(last),
            Key::PageUp => current.saturating_sub(page),
            Key::PageDown => current.saturating_add(page).min(last),
            Key::Home => 0,
            Key::End => last,
            _ => return false,
        };
        let row_top = target as f32 * row_height;
        let next_offset = self.offset_to_reveal(target, row_height, bounds.size.height);
        let pid = processes[target].pid;
        let identity = self.view.row_interactions.borrow_mut().entry(pid).or_default().identity();
        self.view.selected_pid.set(Some(pid));
        scroll.set_offset(0.0, next_offset);
        let target_bounds = Rect::new(bounds.origin.x, bounds.origin.y + row_top - next_offset,
                                      bounds.size.width, row_height);
        self.scroll(bounds.size.height).handle_event(
            bounds, &ViewEvent::KeyboardFocusRequested { bounds: Some(target_bounds) }, context,
        );
        context.request_keyboard_focus_after_layout(identity);
        true
    }
}

impl View for ProcessScroll {
    fn measure(&self, c: Constraints, context: &mut MeasureContext<'_>) -> Size {
        self.scroll(c.maximum.height).measure(c, context)
    }
    fn paint(&self, bounds: Rect, context: &mut PaintContext<'_>) {
        let height = bounds.size.height;
        let row_height = ProcessList::row_height(&MeasureContext {
            theme: context.theme,
            typography: context.typography,
            text_measurer: &mut *context.text_measurer,
        });
        let scroll = &self.view.scroll;
        let focus = self.focused_row();
        // Keep following the focused process when a refresh reorders it.
        // A scroll gesture changes the offset before paint and takes priority.
        if let (Some((index, pid)), Some(previous)) = (focus, self.view.visible_process_focus.get())
            && pid == previous.pid && index != previous.index && scroll.offset_y() == previous.offset
        {
            scroll.set_offset(0.0, self.offset_to_reveal(index, row_height, height));
        }
        self.scroll(height).paint(bounds, context);

        let offset = scroll.offset_y();
        let visible_focus = focus.and_then(|(index, pid)| {
            let top = index as f32 * row_height;
            (height > 0.0 && top < offset + height && top + row_height > offset)
                .then_some(VisibleProcessFocus { pid, index, offset })
        });
        self.view.visible_process_focus.set(visible_focus);
    }
    fn handle_event(
        &self,
        bounds: Rect,
        event: &ViewEvent,
        context: &mut EventContext<'_>,
    ) -> EventResult {
        if let ViewEvent::KeyPressed { key, modifiers } = event
            && modifiers.bits() == 0 && self.navigate(bounds, *key, context)
        {
            return EventResult::Consumed;
        }
        self.scroll(bounds.size.height).handle_event(bounds, event, context)
    }
}
struct ProcessList {
    view: MonitorView,
    filtered: Rc<Vec<ProcessInfo>>,
    viewport_height: f32,
}
impl ProcessList {
    fn row_height(context: &MeasureContext<'_>) -> f32 {
        DataTable::uniform_row_height(
            context.theme, context.typography, context.text_measurer.font_scale(),
        )
    }
    fn visible(&self, row_height: f32) -> std::ops::Range<usize> {
        let start = (self.view.scroll.offset_y() / row_height).floor() as usize;
        let end = start
            .saturating_add((self.viewport_height.max(0.0) / row_height).ceil() as usize + 2)
            .min(self.filtered.len());
        start.min(end)..end
    }
    fn row(&self, index: usize, width: f32, theme: &Theme, columns: &DataTableColumns) -> ListRow {
        let process = &self.filtered[index];
        let presentation = self.view.applications.borrow().get(&process.name).cloned();
        let name = presentation
            .as_ref()
            .map(|app| app.name.clone())
            .unwrap_or_else(|| fallback_process_name(&process.name));
        let icon = presentation
            .as_ref()
            .and_then(|app| app.icon.as_deref())
            .and_then(|path| self.view.application_icon(path))
            .or_else(|| {
                self.view
                    .application_icon(Path::new(FALLBACK_APPLICATION_ICON))
            });
        let cpu = format!("{:.1}%", process.cpu_percent);
        let memory = format_bytes(process.memory_bytes);
        let (primary, secondary) = match self.view.category.get() {
            1 => (memory, cpu),
            2 => (energy_impact(process.cpu_percent, self.view.language).into(), cpu),
            3 | 4 => ("—".into(), "—".into()),
            _ => (cpu, memory),
        };
        let status = process.state.label(self.view.language);
        let pid = process.pid;
        let branch = process.has_children;
        let marker = if !branch { "" } else if self.view.expanded.borrow().contains(&pid) { "▾ " } else { "▸ " };
        let name = format!("{}{marker}{name}", "  ".repeat(process.depth.min(6)));
        let values = [
            name,
            primary,
            secondary,
            process.thread_count.to_string(),
            process.pid.to_string(),
            status.into(),
        ];
        let label = process_focus_label(&self.view, &values);
        let icon_size = theme.layout.compact_icon_size;
        let content = columns.row(width, theme, |index, alignment| {
            let text = Text::label(values[index].clone())
                .single_line(true)
                .alignment(alignment);
            let cell: Box<dyn View> = if index == 0 {
                let leading: Box<dyn View> = if let Some(icon) = &icon {
                    Box::new(
                        Image::new(icon.clone())
                            .content_mode(ImageContentMode::Fit)
                            .sampling(ImageSampling::Bicubic)
                            .radius(CornerRadius::Small),
                    )
                } else {
                    Box::new(Icon::new(SymbolName::Grid).size(icon_size))
                };
                Box::new(
                    HStack::new()
                        .gap(StackGap::Small)
                        .alignment(StackAlignment::Center)
                        .child(leading.frame(icon_size, icon_size))
                        .child(text.layout().flex_grow(1.0)),
                )
            } else {
                Box::new(text)
            };
            cell
        });
        let interaction = self
            .view
            .row_interactions
            .borrow_mut()
            .entry(process.pid)
            .or_default()
            .clone();
        let model = self.view.model.clone();
        ListRow::with_interaction(interaction, label)
            .content(content)
            .adjacent_rows(index > 0, index + 1 < self.filtered.len())
            .selected(self.view.selected_pid.get() == Some(pid))
            .on_select(move || {
                model.selected_pid.set(Some(pid));
                if branch {
                    let mut expanded = model.expanded.borrow_mut();
                    if !expanded.remove(&pid) { expanded.insert(pid); }
                }
            })
    }
    fn frame(bounds: Rect, index: usize, height: f32) -> Rect {
        Rect::new(
            bounds.origin.x,
            bounds.origin.y + index as f32 * height,
            bounds.size.width,
            height,
        )
    }
}
impl View for ProcessList {
    fn measure(&self, c: Constraints, context: &mut MeasureContext<'_>) -> Size {
        c.constrain(Size::new(
            c.maximum.width,
            self.filtered.len() as f32 * Self::row_height(context),
        ))
    }
    fn paint(&self, bounds: Rect, context: &mut PaintContext<'_>) {
        use appcore::viewkit::accessibility::{AccessibilityNode, AccessibilityRole};
        context.record_accessibility(AccessibilityNode::new(AccessibilityRole::List, bounds));
        if self.filtered.is_empty() {
            Padding::all(context.theme.spacing.extra_large)
                .content(
                    Text::body(
                        self.view
                            .error
                            .borrow()
                            .clone()
                            .unwrap_or_else(|| self.view.text("No matching processes", "一致するプロセスがありません").into()),
                    )
                    .tone(TextTone::Secondary),
                )
                .paint(bounds, context);
        }
        let height = Self::row_height(&MeasureContext {
            theme: context.theme,
            typography: context.typography,
            text_measurer: &mut *context.text_measurer,
        });
        let visible = self.visible(height);
        for (pid, interaction) in self.view.row_interactions.borrow().iter() {
            if !self.filtered[visible.clone()]
                .iter()
                .any(|process| process.pid == *pid)
            {
                // Virtualization must not keep a press/focus armed offscreen.
                interaction.reset();
            }
        }
        let columns = process_columns(bounds.size.width, &self.view, context.theme);
        for index in visible {
            self.row(index, bounds.size.width, context.theme, &columns)
                .paint(Self::frame(bounds, index, height), context);
        }
    }
    fn handle_event(
        &self,
        bounds: Rect,
        event: &ViewEvent,
        context: &mut EventContext<'_>,
    ) -> EventResult {
        let mut result = EventResult::Ignored;
        let height = Self::row_height(&context.measure_context());
        let columns = process_columns(bounds.size.width, &self.view, context.theme());
        for index in self.visible(height) {
            result = result.merge(
                self.row(index, bounds.size.width, context.theme(), &columns)
                    .handle_event(Self::frame(bounds, index, height), event, context),
            );
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use appcore::viewkit::platform::PointerButton;
    use appcore::viewkit::{
        accessibility::AccessibilityRole,
        draw_command::{DisplayList, DrawCommand},
        typography::TextMeasurer,
    };

    fn view() -> MonitorView {
        MonitorView::new(
            State::new(0),
            State::new(String::new()),
            super::super::ui_tests::model(),
        )
    }

    #[test]
    fn standard_rows_select_on_release_and_inherit_theme_selection_colors() {
        for theme in [Theme::LIGHT, Theme::DARK, Theme::MATERIAL_LIGHT, Theme::MATERIAL_DARK] {
            let view = view();
            let rows = ProcessList {
                filtered: Rc::new(view.filtered()),
                view: view.clone(),
                viewport_height: 160.0,
            };
            let columns = process_columns(1000.0, &view, &theme);
            let row = rows.row(0, 1000.0, &theme, &columns);
            let frame = Rect::new(0.0, 0.0, 1000.0, DataTable::uniform_row_height(&theme, &theme.typography, 1.0));
            let mut measurer = TextMeasurer::new();
            let mut context = EventContext::new(&theme, &theme.typography, &mut measurer);
            let point = Point::new(100.0, 20.0);
            row.handle_event(
                frame,
                &ViewEvent::PointerPressed {
                    position: point,
                    button: PointerButton::Primary,
                },
                &mut context,
            );
            assert_eq!(view.selected_pid.get(), None);
            row.handle_event(
                frame,
                &ViewEvent::PointerReleased {
                    position: point,
                    button: PointerButton::Primary,
                },
                &mut context,
            );
            assert_eq!(view.selected_pid.get(), Some(100));
            let mut list = DisplayList::new();
            rows.row(0, 1000.0, &theme, &columns).paint(
                frame,
                &mut PaintContext::new(&mut list, &theme, &theme.typography, &mut measurer),
            );
            assert!(list.commands().iter().any(|command| matches!(command,
                DrawCommand::DrawText { command } if command.text == "worker-100" && command.color == theme.list.selected_foreground)));
        }
    }

    #[test]
    fn focused_process_rows_name_the_selected_category_metrics_in_both_languages() {
        use super::super::ui_tests::model_in_language;

        for (language, theme, category, labels) in [
            (Language::English, Theme::MATERIAL_LIGHT, 0, ["CPU 100.0%", "Memory ", "State Sleeping", "Threads 1"]),
            (Language::Japanese, Theme::MATERIAL_DARK, 1, ["メモリ ", "CPU 100.0%", "状態 待機中", "スレッド 1"]),
            (Language::English, Theme::MATERIAL_DARK, 2, ["Impact ", "CPU 100.0%", "State Sleeping", "Threads 1"]),
            (Language::Japanese, Theme::MATERIAL_LIGHT, 3, ["読み込み 未計測", "書き込み 未計測", "状態 待機中", "スレッド 1"]),
            (Language::English, Theme::MATERIAL_DARK, 4, ["Received Unavailable", "Sent Unavailable", "State Sleeping", "Threads 1"]),
        ] {
            let view = MonitorView::new(State::new(category), State::new("worker-100".into()), model_in_language(language));
            view.selected_pid.set(Some(100));
            let rows = ProcessList { filtered: Rc::new(view.filtered()), view: view.clone(), viewport_height: 160.0 };
            for (width, font_scale) in [(1000.0, 1.0), (480.0, 24.0 / 13.0)] {
                let columns = process_columns(width, &view, &theme);
                let row = rows.row(0, width, &theme, &columns);
                let mut text = TextMeasurer::new();
                let mut typography = theme.typography;
                typography.label.size *= font_scale;
                typography.label.line_height *= font_scale;
                let height = DataTable::uniform_row_height(&theme, &typography, 1.0);
                let bounds = Rect::new(0.0, 0.0, width, height);
                row.handle_event(bounds, &ViewEvent::KeyboardFocusRequested { bounds: Some(bounds) },
                    &mut EventContext::new(&theme, &typography, &mut text));
                let mut nodes = Vec::new();
                row.paint(bounds, &mut PaintContext::new(&mut DisplayList::new(), &theme, &typography, &mut text)
                    .with_accessibility_nodes(&mut nodes));
                let focused = nodes.iter().find(|node| node.role == AccessibilityRole::ListItem && node.focused)
                    .expect("keyboard focus must identify the process row");
                assert!(focused.selected);
                let label = focused.label.as_deref().unwrap();
                assert!(label.contains("worker-100") && label.contains("PID 100"), "{label}");
                for expected in labels {
                    assert!(label.contains(expected), "unnamed process metric {expected:?} in {label:?}");
                }
                assert!(!label.contains('—'));
            }
        }
    }

    #[test]
    fn focused_process_list_navigates_across_virtual_pages() {
        use appcore::viewkit::platform::KeyModifiers;
        for theme in [Theme::MATERIAL_LIGHT, Theme::MATERIAL_DARK] {
            let view = view();
            let table = ProcessScroll { filtered: Rc::new(view.filtered()), view: view.clone() };
            let bounds = Rect::new(0.0, 50.0, 810.0, 120.0);
            let mut text = TextMeasurer::new();
            let mut context = EventContext::new(&theme, &theme.typography, &mut text);
            let key = |key| ViewEvent::KeyPressed { key, modifiers: KeyModifiers::default() };
            table.handle_event(bounds, &key(Key::ArrowDown), &mut context);
            assert_eq!(view.selected_pid.get(), None);
            view.scroll.reset();
            let first = Rect::new(0.0, 50.0, 810.0, DataTable::uniform_row_height(&theme, &theme.typography, 1.0));
            table.handle_event(bounds, &ViewEvent::KeyboardFocusRequested { bounds: Some(first) }, &mut context);
            for (key_code, pid) in [(Key::End, 1), (Key::Home, 100), (Key::ArrowDown, 99), (Key::ArrowUp, 100)] {
                assert_eq!(table.handle_event(bounds, &key(key_code), &mut context), EventResult::Consumed);
                assert_eq!(view.selected_pid.get(), Some(pid));
                assert!(view.row_interactions.borrow()[&pid].is_focused());
                assert_eq!(view.scroll.offset_y() > 0.0, key_code == Key::End);
            }
        }
    }

    #[test]
    fn keyboard_focus_follows_a_process_that_reorders_during_refresh() {
        for (theme, language) in [
            (Theme::MATERIAL_LIGHT, Language::Japanese),
            (Theme::MATERIAL_DARK, Language::English),
        ] {
            let view = MonitorView::new(
                State::new(0),
                State::new(String::new()),
                super::super::ui_tests::model_in_language(language),
            );
            let mut typography = theme.typography;
            typography.label.size *= 24.0 / 13.0;
            typography.label.line_height *= 24.0 / 13.0;
            let height = DataTable::uniform_row_height(&theme, &typography, 1.0);
            let bounds = Rect::new(0.0, 20.0, 620.0, height * 3.5);
            let table = |view: &MonitorView| ProcessScroll {
                filtered: Rc::new(view.filtered()),
                view: view.clone(),
            };
            let paint = |table: ProcessScroll| {
                let mut text = TextMeasurer::new();
                let mut nodes = Vec::new();
                table.paint(
                    bounds,
                    &mut PaintContext::new(&mut DisplayList::new(), &theme, &typography, &mut text)
                        .with_accessibility_nodes(&mut nodes),
                );
                nodes
            };
            let mut text = TextMeasurer::new();
            let mut context = EventContext::new(&theme, &typography, &mut text);
            let first = Rect::new(0.0, 20.0, bounds.size.width, height);
            table(&view).handle_event(
                bounds, &ViewEvent::KeyboardFocusRequested { bounds: Some(first) }, &mut context,
            );
            let before = paint(table(&view));
            let original = before.iter()
                .find(|node| node.role == AccessibilityRole::ListItem && node.focused)
                .expect("initial process row must have focus");
            assert!(original.label.as_deref().unwrap().contains("worker-100"));
            let index = |processes: &[ProcessInfo]| {
                processes.iter().position(|process| process.pid == 100).unwrap()
            };
            view.processes.borrow_mut().iter_mut().find(|item| item.pid == 100).unwrap()
                .cpu_percent = 0.0;
            let refreshed = table(&view);
            assert_eq!(index(&refreshed.filtered), 99);
            let after = paint(refreshed);
            let focused = after.iter()
                .find(|node| node.role == AccessibilityRole::ListItem && node.focused)
                .expect("refresh lost keyboard focus when the process moved");
            assert_eq!(focused.identity, original.identity);
            assert!(focused.label.as_deref().unwrap().contains("worker-100"));
            assert!(focused.bounds.origin.y >= bounds.origin.y);
            assert!(focused.bounds.origin.y + focused.bounds.size.height
                    <= bounds.origin.y + bounds.size.height + 0.01);
            assert_eq!(view.scroll.offset_y(), height * 100.0 - bounds.size.height);

            // A user scrolling to the top while the process moves must be
            // able to keep the resulting viewport, even if focus was on it.
            view.processes.borrow_mut().iter_mut().find(|item| item.pid == 100).unwrap()
                .cpu_percent = 33.5;
            view.scroll.set_offset(0.0, 0.0);
            paint(table(&view));
            assert_eq!(view.scroll.offset_y(), 0.0);
        }
    }

    #[test]
    fn tall_process_rows_reveal_keyboard_targets_and_preserve_pointer_selection() {
        use appcore::viewkit::platform::KeyModifiers;
        let theme = Theme::MATERIAL_DARK;
        let mut typography = theme.typography;
        typography.label.size *= 24.0 / 13.0;
        typography.label.line_height *= 24.0 / 13.0;
        let height = DataTable::uniform_row_height(&theme, &typography, 1.0);
        let standard = DataTable::uniform_row_height(&theme, &theme.typography, 1.0);
        assert!(height > standard);
        let view = view();
        let table = ProcessScroll { filtered: Rc::new(view.filtered()), view: view.clone() };
        let bounds = Rect::new(0.0, 0.0, 810.0, height * 2.5);
        let mut measurer = TextMeasurer::new();
        let mut context = EventContext::new(&theme, &typography, &mut measurer);
        let first = Rect::new(0.0, 0.0, bounds.size.width, height);
        table.handle_event(bounds, &ViewEvent::KeyboardFocusRequested { bounds: Some(first) }, &mut context);
        assert_eq!(table.handle_event(bounds, &ViewEvent::KeyPressed {
            key: Key::PageDown,
            modifiers: KeyModifiers::default(),
        }, &mut context), EventResult::Consumed);
        assert_eq!(view.selected_pid.get(), Some(98));
        assert_eq!(view.scroll.offset_y(), height * 3.0 - bounds.size.height);
        assert!(view.row_interactions.borrow()[&98].is_focused());

        view.selected_pid.set(None);
        let click = Point::new(100.0, height * 2.5 - view.scroll.offset_y());
        for event in [
            ViewEvent::PointerPressed { position: click, button: PointerButton::Primary },
            ViewEvent::PointerReleased { position: click, button: PointerButton::Primary },
        ] {
            table.handle_event(bounds, &event, &mut context);
        }
        assert_eq!(view.selected_pid.get(), Some(98));
    }

    #[test]
    fn native_scroll_clamps_last_page_and_filtered_results_and_bounds_row_creation() {
        let view = view();
        let theme = Theme::LIGHT;
        let frame = Rect::new(0.0, 0.0, 1000.0, 160.0);
        let mut measurer = TextMeasurer::new();
        let mut list = DisplayList::new();
        let rows = ProcessList {
            view: view.clone(),
            filtered: Rc::new(view.filtered()),
            viewport_height: frame.size.height,
        };
        let columns = process_columns(frame.size.width, &view, &theme);
        let first = rows.row(0, frame.size.width, &theme, &columns);
        let tracked = first.interaction().clone();
        first.handle_event(
            Rect::new(0.0, 0.0, frame.size.width, DataTable::uniform_row_height(&theme, &theme.typography, 1.0)),
            &ViewEvent::PointerPressed {
                position: Point::new(100.0, 20.0),
                button: PointerButton::Primary,
            },
            &mut EventContext::new(&theme, &theme.typography, &mut measurer),
        );
        assert!(tracked.is_pressed());
        view.scroll.set_offset(0.0, 1_000_000.0);
        let scroll = ProcessScroll {
            view: view.clone(),
            filtered: Rc::new(view.filtered()),
        };
        scroll.paint(
            frame,
            &mut PaintContext::new(&mut list, &theme, &theme.typography, &mut measurer),
        );
        assert_eq!(
            view.scroll.offset_y(),
            100.0 * DataTable::uniform_row_height(&theme, &theme.typography, 1.0) - frame.size.height
        );
        assert!(list.commands().iter().any(|command| matches!(command, DrawCommand::DrawText { command } if command.text == "worker-1")));
        assert!(view.row_interactions.borrow().len() <= 6);
        assert!(
            !tracked.is_pressed(),
            "scrolling must cancel an offscreen press"
        );
        view.search.set("worker-99".into());
        let scroll = ProcessScroll {
            view: view.clone(),
            filtered: Rc::new(view.filtered()),
        };
        list.clear();
        scroll.paint(
            frame,
            &mut PaintContext::new(&mut list, &theme, &theme.typography, &mut measurer),
        );
        assert_eq!(view.scroll.offset_y(), 0.0);
        assert!(list.commands().iter().any(|command| matches!(command, DrawCommand::DrawText { command } if command.text == "worker-99")));
    }

    #[test]
    fn native_toolbar_wraps_without_overlapping_or_losing_search() {
        let category = State::new(0);
        let search = State::new(String::new());
        let toolbar = Toolbar::new(MonitorToolbar::new(category.binding(), search.binding(), Language::English));
        let theme = Theme::LIGHT;
        let mut measurer = TextMeasurer::new();
        for width in [360.0, 480.0, 720.0, 1120.0] {
            let size = toolbar.measure(
                Constraints::loose(Size::new(width, 300.0)),
                &mut MeasureContext {
                    theme: &theme,
                    typography: &theme.typography,
                    text_measurer: &mut measurer,
                },
            );
            let bounds = Rect::new(0.0, 0.0, width, size.height);
            let mut list = DisplayList::new();
            let mut nodes = Vec::new();
            toolbar.paint(
                bounds,
                &mut PaintContext::new(&mut list, &theme, &theme.typography, &mut measurer)
                    .with_accessibility_nodes(&mut nodes),
            );
            let group = nodes
                .iter()
                .find(|node| matches!(node.role, AccessibilityRole::RadioGroup | AccessibilityRole::ComboBox))
                .unwrap();
            let search = nodes
                .iter()
                .find(|node| node.role == AccessibilityRole::TextField)
                .unwrap();
            assert!(group.bounds.intersection(search.bounds).is_none());
            for frame in [group.bounds, search.bounds] {
                assert!(frame.origin.x >= 0.0 && frame.origin.y >= 0.0);
                assert!(frame.origin.x + frame.size.width <= width + 0.01);
                assert!(frame.origin.y + frame.size.height <= size.height + 0.01);
            }
        }
    }

    #[test]
    fn toolbar_shows_and_changes_the_full_category_at_large_text_sizes() {
        use appcore::viewkit::platform::KeyModifiers;

        for (theme, language, field, energy, network) in [
            (Theme::MATERIAL_LIGHT, Language::Japanese, "測定項目", "エネルギー", "ネットワーク"),
            (Theme::MATERIAL_DARK, Language::English, "Resource category", "Energy", "Network"),
        ] {
            let category = State::new(2);
            let search = State::new("worker".into());
            let toolbar = MonitorToolbar::new(category.binding(), search.binding(), language);
            let mut typography = theme.typography;
            for style in [&mut typography.label, &mut typography.caption] {
                style.size *= 24.0 / 13.0;
                style.line_height *= 24.0 / 13.0;
            }
            let paint = |width: f32| {
                let mut text = TextMeasurer::new();
                let size = toolbar.measure(
                    Constraints::loose(Size::new(width, 260.0)),
                    &mut MeasureContext { theme: &theme, typography: &typography,
                                          text_measurer: &mut text },
                );
                let bounds = Rect::new(0.0, 0.0, width, size.height);
                let mut list = DisplayList::new();
                let mut nodes = Vec::new();
                toolbar.paint(bounds, &mut PaintContext::new(
                    &mut list, &theme, &typography, &mut text,
                ).with_accessibility_nodes(&mut nodes));
                (bounds, list, nodes)
            };
            let (bounds, list, nodes) = paint(410.0);
            let picker = nodes.iter().find(|node| node.role == AccessibilityRole::ComboBox)
                .expect("the constrained toolbar should expose a category picker");
            assert_eq!(picker.label.as_deref(), Some(field));
            assert_eq!(picker.value.as_deref(), Some(energy));
            assert!(list.commands().iter().any(|command| matches!(command,
                DrawCommand::DrawText { command } if command.text == energy)));
            let mut input_text = TextMeasurer::new();
            let mut context = EventContext::new(&theme, &typography, &mut input_text);
            toolbar.handle_event(bounds, &ViewEvent::KeyboardFocusRequested {
                bounds: Some(picker.bounds),
            }, &mut context);
            toolbar.handle_event(bounds, &ViewEvent::KeyPressed {
                key: Key::Enter, modifiers: KeyModifiers::default(),
            }, &mut context);
            let menu = context.take_context_menu_request().expect("keyboard opens the category menu");
            assert_eq!(menu.items.len(), 5);
            assert_eq!(menu.items[2].label, energy);
            assert!(menu.items[2].checked);
            assert_eq!(menu.items[4].label, network);
            toolbar.handle_event(bounds, &ViewEvent::ContextMenuResult {
                request_id: menu.request_id, command_id: Some(menu.items[4].command_id),
            }, &mut context);
            assert_eq!(category.get(), 4);
            assert_eq!(search.get(), "worker");
            let (_, list, nodes) = paint(410.0);
            assert!(nodes.iter().any(|node| node.identity == picker.identity
                && node.focused && node.value.as_deref() == Some(network)));
            assert!(list.commands().iter().any(|command| matches!(command,
                DrawCommand::DrawText { command } if command.text == network)));
            let (_, _, wide_nodes) = paint(1500.0);
            assert!(wide_nodes.iter().any(|node| node.role == AccessibilityRole::RadioGroup));
            assert!(wide_nodes.iter().any(|node| node.selected && node.label.as_deref() == Some(network)));
        }
    }

    #[test]
    fn retained_search_accepts_multiple_edits_across_root_rebuilds() {
        let app = SystemMonitorApp::new();
        app.toolbar.search.interaction().set_focused(true);
        let theme = Theme::LIGHT;
        let mut measurer = TextMeasurer::new();
        for text in ["work", "er"] {
            let toolbar = app.toolbar.clone();
            toolbar.handle_event(
                Rect::new(0.0, 0.0, 1000.0, 60.0),
                &ViewEvent::TextInput { text: text.into() },
                &mut EventContext::new(&theme, &theme.typography, &mut measurer),
            );
        }
        assert_eq!(app.search.get(), "worker");
        assert!(app.toolbar.search.interaction().is_focused());
    }

    #[test]
    fn both_language_profiles_keep_the_process_name_and_numeric_evidence() {
        for (language, heading, state_label, search_label) in [
            (Language::English, "Process Name", "Sleeping", "Name or PID"),
            (Language::Japanese, "プロセス名", "待機中", "プロセス名またはPID"),
        ] {
            let model = crate::ui_tests::model_in_language(language);
            let category = State::new(0);
            let search = State::new("worker-100".into());
            let view = MonitorView::new(category.clone(), search.clone(), model);
            let process = &view.filtered()[0];
            assert_eq!(process.pid, 100);
            assert_eq!(process.name, "worker-100");
            assert_eq!(process.state.label(language), state_label);
            assert!(selection_description(process, language).contains("100.0%"));
            assert!(selection_description(process, language).contains(state_label));
            search.set(String::new());
            let toolbar = Toolbar::new(MonitorToolbar::new(category.binding(), search.binding(), language));

            for theme in [&Theme::LIGHT, &Theme::DARK] {
                for width in [480.0, 1120.0] {
                    let mut list = DisplayList::new();
                    let mut text = TextMeasurer::new();
                    let size = toolbar.measure(
                        Constraints::loose(Size::new(width, 300.0)),
                        &mut MeasureContext { theme, typography: &theme.typography, text_measurer: &mut text },
                    );
                    toolbar.paint(Rect::new(0.0, 0.0, width, size.height), &mut PaintContext::new(
                        &mut list, theme, &theme.typography, &mut text,
                    ));
                    let toolbar_labels: Vec<_> = list.commands().iter().filter_map(|draw| match draw {
                        DrawCommand::DrawText { command } => Some(command.text.as_str()),
                        _ => None,
                    }).collect();
                    assert!(toolbar_labels.contains(&search_label), "{language:?} at {width}: {toolbar_labels:?}");
                    view.last_refresh.set(Some(Instant::now()));
                    list.clear();
                    view.paint(Rect::new(0.0, 0.0, width, 606.0), &mut PaintContext::new(
                        &mut list, theme, &theme.typography, &mut text,
                    ));
                    for label in [heading, "worker-100", "100.0%"] {
                        assert!(list.commands().iter().any(|cmd| matches!(cmd,
                            DrawCommand::DrawText { command } if command.text == label)),
                            "{language:?} at {width}: {label}");
                    }
                }
            }
        }
    }

    #[test]
    fn overview_values_are_measured_above_the_header_at_both_window_widths() {
        for theme in [Theme::LIGHT, Theme::DARK] {
            for width in [480.0, 1120.0] {
                let view = view();
                view.selected_pid.set(Some(100));
                let mut list = DisplayList::new();
                let mut measurer = TextMeasurer::new();
                view.paint(
                    Rect::new(0.0, 0.0, width, 606.0),
                    &mut PaintContext::new(&mut list, &theme, &theme.typography, &mut measurer),
                );
                let text_bounds = |text| {
                    list.commands()
                        .iter()
                        .find_map(|cmd| match cmd {
                            DrawCommand::DrawText { command } if command.text == text => {
                                Some(command.bounds)
                            }
                            _ => None,
                        })
                        .expect("expected visible UI text")
                };
                let value = text_bounds("100.0%");
                let header = text_bounds("Process Name");
                assert!(value.size.width > 0.0 && value.size.height > 0.0);
                assert!(
                    value.origin.y >= 0.0 && value.origin.y + value.size.height <= header.origin.y
                );
                assert!(list.commands().iter().any(|cmd| matches!(cmd,
                    DrawCommand::DrawText { command } if command.text.contains("PID 100 · Sleeping"))));
            }
        }
    }

    #[test]
    fn narrow_large_text_keeps_the_selected_process_details_readable() {
        for (theme, language) in [
            (Theme::MATERIAL_LIGHT, Language::English),
            (Theme::MATERIAL_DARK, Language::Japanese),
            (Theme::MATERIAL_DARK, Language::English),
            (Theme::MATERIAL_LIGHT, Language::Japanese),
        ] {
            let view = MonitorView::new(
                State::new(0), State::new(String::new()), super::super::ui_tests::model_in_language(language),
            );
            view.selected_pid.set(Some(100));
            let process = view.processes.borrow()[99].clone();
            let expected = selection_description(&process, language);
            let width = 400.0;
            let height = 628.0;
            let mut typography = theme.typography;
            typography.caption.size *= 24.0 / 13.0;
            typography.caption.line_height *= 24.0 / 13.0;
            let mut text = TextMeasurer::new();
            let mut display = DisplayList::new();
            view.paint(
                Rect::new(0.0, 0.0, width, height),
                &mut PaintContext::new(&mut display, &theme, &typography, &mut text),
            );
            let detail = display.commands().iter().find_map(|item| match item {
                DrawCommand::DrawText { command } if command.text == expected => Some(command),
                _ => None,
            }).expect("the complete selected process details must be rendered at narrow width");
            assert!(detail.bounds.size.height >= detail.line_height * 2.0);
            assert!(detail.bounds.origin.y + detail.bounds.size.height <= height + 0.01);
            assert!(detail.bounds.origin.x + detail.bounds.size.width <= width + 0.01);
        }
    }

    #[test]
    fn compact_pid_cells_leave_the_native_scrollbar_gutter_clear() {
        let view = view();
        let theme = Theme::LIGHT;
        let rows = ProcessList {
            view: view.clone(),
            filtered: Rc::new(view.filtered()),
            viewport_height: 160.0,
        };
        let mut list = DisplayList::new();
        let mut measurer = TextMeasurer::new();
        rows.paint(
            Rect::new(0.0, 0.0, 480.0, 4000.0),
            &mut PaintContext::new(&mut list, &theme, &theme.typography, &mut measurer),
        );
        let pid = list
            .commands()
            .iter()
            .find_map(|cmd| match cmd {
                DrawCommand::DrawText { command } if command.text == "100" => Some(command.bounds),
                _ => None,
            })
            .unwrap();
        assert!(
            pid.origin.x + pid.size.width
                <= 480.0 - theme.scrollbar.thickness - theme.scrollbar.inset
        );
    }
}
