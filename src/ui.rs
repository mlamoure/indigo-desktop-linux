//! Desktop presentation. All server commands pass through the session service.
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, FocusHandle, KeyDownEvent, ScrollStrategy,
    Subscription, TaskExt, UniformListScrollHandle, Window, WindowBounds, WindowDecorations,
    WindowOptions, div, prelude::*, px, rgb, size, uniform_list,
};
use gpui_component::{
    Root, Theme, ThemeMode, TitleBar,
    color_picker::{ColorPicker, ColorPickerState},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    slider::{Slider, SliderEvent, SliderState},
};
use indigo_desktop::{
    Client, Command, Item, Snapshot,
    event_log::{self, SourceFilter},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::Arc,
    time::Duration,
};

const BG: u32 = 0x14181f;
const PANEL: u32 = 0x1b2029;
const LINE: u32 = 0x303844;
const TEXT: u32 = 0xe4e8f0;
const MUTED: u32 = 0xa3afc1;
const BLUE: u32 = 0xa3caff;
const ACTIVE: u32 = 0x29466e;
const AMBER: u32 = 0xffce81;
const MINT: u32 = 0x8cdecf;
const LIBRARY: [(&str, &str); 6] = [
    ("Device", "Devices"),
    ("ActionGroup", "Action Groups"),
    ("Trigger", "Triggers"),
    ("Schedule", "Schedules"),
    ("Variable", "Variables"),
    ("Log", "Event Log"),
];

pub fn launch(demo: bool) -> anyhow::Result<()> {
    let client = Client::connect(demo)?;
    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1170.), px(750.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_decorations: Some(WindowDecorations::Server),
            app_id: Some("io.github.mlamoure.IndigoDesktop".into()),
            ..TitleBar::window_options()
        };
        cx.open_window(options, move |window, cx| {
            window.set_window_title("Indigo Desktop for Linux");
            let view = cx.new(|cx| Desktop::new(Arc::new(client), demo, false, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
    Ok(())
}

#[derive(Clone, PartialEq, Eq)]
enum View {
    Library(&'static str),
    Level(String),
    Room(String, String),
    Folder(String),
    Pins,
}
impl View {
    fn kind(&self) -> &'static str {
        if let Self::Library(k) = self {
            k
        } else {
            "Device"
        }
    }
    fn title(&self) -> String {
        match self {
            Self::Library(kind) => LIBRARY
                .iter()
                .find(|(k, _)| k == kind)
                .map_or("Library", |(_, s)| s)
                .to_string(),
            Self::Level(l) | Self::Folder(l) | Self::Room(_, l) => l.clone(),
            Self::Pins => "Pinned".into(),
        }
    }
    fn matches(&self, d: &Item) -> bool {
        d.kind == self.kind()
            && match self {
                Self::Library(_) => true,
                Self::Level(l) => &d.level == l,
                Self::Room(l, r) => &d.level == l && &d.room == r,
                Self::Folder(f) => &d.folder == f,
                Self::Pins => d.pinned,
            }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Overview,
    States,
    Edit,
}

struct Desktop {
    client: Arc<Client>,
    mini: bool,
    mini_window: Option<gpui::WindowHandle<Root>>,
    opening_mini: bool,
    hide_sidebar: bool,
    show_sources: bool,
    sources: SourceFilter,
    demo: bool,
    state: Snapshot,
    view: View,
    filter: &'static str,
    power_filter: Option<bool>,
    sort: usize,
    reverse: bool,
    results: Vec<usize>,
    selected: Option<u64>,
    confirm: Option<u64>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    input: Entity<InputState>,
    query: String,
    log: Entity<TextareaState>,
    log_font: &'static str,
    log_text: String,
    log_count: usize,
    jump_to_latest: bool,
    reading_history: bool,
    tab: Tab,
    picker: Entity<ColorPickerState>,
    picker_at: Option<(u64, [u8; 3])>,
    tag_search: Entity<InputState>,
    state_search: Entity<InputState>,
    warnings: bool,
    paused: bool,
    slider: Entity<SliderState>,
    slider_at: Option<(u64, u8)>,
    collapsed: BTreeSet<String>,
    folders: bool,
    message: String,
    _subscriptions: Vec<Subscription>,
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn column() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}
fn caption(s: &'static str) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(MUTED))
        .child(s)
}
fn cell(s: String, col: usize) -> Div {
    let d = div().min_w_0().truncate().px_2();
    if col == 0 {
        d.flex_1()
    } else {
        d.w(px([0., 110., 114., 136., 130.][col])).flex_shrink_0()
    }
    .child(s)
}
fn field(d: &Item, col: usize) -> &str {
    match col {
        0 => &d.name,
        1 => &d.value,
        2 => &d.category,
        3 => &d.room,
        4 => &d.level,
        _ => "",
    }
}
fn chip(
    label: impl Into<String>,
    selected: bool,
    cx: &Context<Desktop>,
    click: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
) -> AnyElement {
    let text = label.into();
    div()
        .id(gpui::SharedString::from(text.clone()))
        .cursor_pointer()
        .rounded_md()
        .px_3()
        .py_1()
        .text_size(px(13.))
        .text_color(rgb(if selected { TEXT } else { BLUE }))
        .bg(rgb(if selected { ACTIVE } else { 0x252e3b }))
        .hover(|d| d.bg(rgb(0x39577a)))
        .child(text)
        .on_click(cx.listener(move |s, _, w, cx| {
            click(s, w, cx);
            cx.notify()
        }))
        .into_any_element()
}

impl Desktop {
    fn new(
        client: Arc<Client>,
        demo: bool,
        mini: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let fonts = w.text_system().all_font_names();
        let log_font = [
            "JetBrains Mono",
            "JetBrainsMono Nerd Font Mono",
            "JetBrainsMono Nerd Font",
            "Adwaita Mono",
            "DejaVu Sans Mono",
            "Liberation Mono",
        ]
        .into_iter()
        .find(|name| fonts.iter().any(|family| family.as_str() == *name))
        .unwrap_or("monospace");
        let state = client.snapshot();
        let input = cx.new(|cx| {
            InputState::new(w, cx).placeholder(if mini {
                "Search"
            } else {
                "Search this view    Ctrl F"
            })
        });
        let log = cx.new(|cx| TextareaState::new(w, cx));
        let slider = cx.new(|_| SliderState::new().min(1.).max(100.).step(1.));
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let tag_search = cx.new(|cx| InputState::new(w, cx).placeholder("Find a tag"));
        let state_search = cx.new(|cx| InputState::new(w, cx).placeholder("Filter states"));
        let mut subs = vec![
            cx.observe(&log, |s, log, cx| {
                if s.view.kind() == "Log" && !s.paused {
                    let log = log.read(cx);
                    let reading = !indigo_desktop::event_log::follows_tail(
                        log.content_height_f64(),
                        f64::from(f32::from(log.input_bounds().size.height)),
                        log.scroll_y_f64(),
                        !log.selected_range().is_empty(),
                    );
                    if reading != s.reading_history {
                        s.reading_history = reading;
                        cx.notify();
                    }
                }
            }),
            cx.subscribe_in(&input, w, |s, input, event: &InputEvent, w, cx| {
                if matches!(event, InputEvent::Change) {
                    s.query = input.read(cx).value().to_lowercase();
                    s.jump_to_latest = true;
                    s.rebuild(true);
                    cx.notify();
                } else if matches!(event, InputEvent::PressEnter { .. }) {
                    w.focus(&s.focus, cx)
                }
            }),
            cx.subscribe(&slider, |s, _, ev: &SliderEvent, cx| {
                if let SliderEvent::Release(level) = ev
                    && let Some((id, _)) = s.slider_at
                    && s.selected == Some(id)
                    && s.state.online
                {
                    s.send(Command::Brightness {
                        id,
                        value: level.end().round().clamp(1., 100.) as u8,
                    });
                    s.slider_at = None;
                    cx.notify();
                }
            }),
        ];
        for input in [&state_search, &tag_search] {
            subs.push(cx.subscribe(input, |_, _, _: &InputEvent, cx| cx.notify()));
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
                if this
                    .update(cx, |s, cx| {
                        let next = s.client.snapshot();
                        if next != s.state {
                            if !next.online {
                                s.confirm = None;
                            }
                            s.state = next;
                            s.rebuild(false);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let mut sources = SourceFilter::default();
        let mut message = String::new();
        if mini && !demo {
            match event_log::load_hidden() {
                Ok(hidden) => sources.hidden = hidden,
                Err(_) => message = "Could not load hidden sources".into(),
            }
        }
        let mut s = Self {
            mini,
            mini_window: None,
            opening_mini: false,
            hide_sidebar: mini,
            show_sources: false,
            sources,
            client,
            demo,
            state,
            view: View::Library(
                if mini || std::env::args().any(|arg| arg == "--event-log") {
                    "Log"
                } else {
                    "Device"
                },
            ),
            filter: "All",
            power_filter: None,
            sort: 0,
            reverse: false,
            results: vec![],
            selected: None,
            confirm: None,
            scroll: UniformListScrollHandle::new(),
            focus,
            input,
            query: String::new(),
            log,
            log_font,
            log_text: String::new(),
            log_count: 0,
            jump_to_latest: true,
            reading_history: false,
            tab: if std::env::args().any(|a| a == "--states") {
                Tab::States
            } else {
                Tab::Overview
            },
            picker: cx.new(|cx| ColorPickerState::new(w, cx)),
            picker_at: None,
            tag_search,
            state_search,
            warnings: false,
            paused: false,
            slider,
            slider_at: None,
            collapsed: BTreeSet::new(),
            folders: false,
            message,
            _subscriptions: subs,
        };
        s.rebuild(true);
        s
    }
    fn send(&mut self, cmd: Command) {
        self.message = self
            .client
            .send(cmd)
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
    }
    fn rebuild(&mut self, reset: bool) {
        let items = &self.state.items;
        self.results = items
            .iter()
            .enumerate()
            .filter(|(_, d)| {
                if !self.view.matches(d) {
                    return false;
                }
                if self.filter != "All" && d.category != self.filter {
                    return false;
                }
                if let Some(on) = self.power_filter
                    && (!matches!(d.category.as_str(), "Light" | "Switch")
                        || d.enabled == Some(false)
                        || d.power != Some(on))
                {
                    return false;
                }
                if self.query.is_empty() {
                    return true;
                }
                let hay = format!(
                    "{} {} {} {} {} {} {} {}",
                    d.id,
                    d.name,
                    d.value,
                    d.category,
                    d.room,
                    d.level,
                    d.folder,
                    d.tags.join(" ")
                )
                .to_lowercase();
                self.query.split_whitespace().all(|q| hay.contains(q))
            })
            .map(|(i, _)| i)
            .collect();
        self.results.sort_by(|&a, &b| {
            let order = field(&items[a], self.sort)
                .cmp(field(&items[b], self.sort))
                .then(items[a].name.cmp(&items[b].name));
            if self.reverse { order.reverse() } else { order }
        });
        if reset
            || !self
                .results
                .iter()
                .any(|&i| Some(items[i].id) == self.selected)
        {
            self.selected = self.results.first().map(|&i| items[i].id);
            self.confirm = None;
            self.picker_at = None;
            if !self.results.is_empty() {
                self.scroll.scroll_to_item(0, ScrollStrategy::Top)
            }
        }
    }
    fn navigate(&mut self, v: View, w: &mut Window, cx: &mut Context<Self>) {
        self.view = v;
        self.show_sources = false;
        self.jump_to_latest = true;
        self.filter = "All";
        self.power_filter = None;
        self.tab = Tab::Overview;
        self.sort = 0;
        self.reverse = false;
        self.query.clear();
        self.paused = false;
        self.input.update(cx, |i, cx| i.set_value("", w, cx));
        self.rebuild(true);
        w.focus(&self.focus, cx);
        cx.notify();
    }
    fn link(&self, v: View, n: usize, indent: bool, cx: &Context<Self>) -> AnyElement {
        let active = v == self.view;
        let title = v.title();
        let id = match &v {
            View::Room(l, r) => format!("room-{l}-{r}"),
            View::Level(l) => format!("level-{l}"),
            View::Folder(f) => format!("folder-{f}"),
            _ => format!("view-{title}"),
        };
        row()
            .id(gpui::SharedString::from(id))
            .w_full()
            .h(px(31.))
            .flex_shrink_0()
            .rounded_md()
            .cursor_pointer()
            .px_2()
            .when(indent, |d| d.pl_5())
            .when(active, |d| d.bg(rgb(ACTIVE)))
            .hover(|d| d.bg(rgb(0x33455c)))
            .child(div().flex_1().truncate().child(title))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(n.to_string()),
            )
            .on_click(cx.listener(move |s, _, w, cx| s.navigate(v.clone(), w, cx)))
            .into_any_element()
    }
    fn sidebar(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let mut rail = column()
            .id("outline")
            .overflow_y_scroll()
            .w(px(215.))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(LINE))
            .p_2()
            .gap_1();
        let mut levels: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
        let mut folders = BTreeMap::new();
        for d in self.state.items.iter().filter(|d| d.kind == "Device") {
            if !d.folder.is_empty() {
                *folders.entry(d.folder.clone()).or_insert(0) += 1;
            }
            *levels
                .entry(d.level.clone())
                .or_default()
                .entry(d.room.clone())
                .or_default() += 1;
        }
        rail = rail.child(caption("INDIGO SERVER").mx_2().mt_2());
        for (k, _) in LIBRARY {
            let n = if k == "Log" {
                self.state.logs.len()
            } else {
                self.state.items.iter().filter(|d| d.kind == k).count()
            };
            rail = rail.child(self.link(View::Library(k), n, false, cx));
        }
        if !folders.is_empty() {
            rail = rail.child(chip(
                if self.folders {
                    "−  Device folders"
                } else {
                    "+  Device folders"
                },
                false,
                cx,
                |s, _, _| s.folders = !s.folders,
            ));
            if self.folders {
                for (f, n) in folders {
                    rail = rail.child(self.link(View::Folder(f), n, true, cx))
                }
            }
        }
        rail = rail
            .child(caption("ON THIS COMPUTER").mx_2().mt_3())
            .child(self.link(
                View::Pins,
                self.state.items.iter().filter(|d| d.pinned).count(),
                false,
                cx,
            ))
            .child(caption("LEVELS & ROOMS").mx_2().mt_3());
        for (l, rooms) in levels {
            let closed = self.collapsed.contains(&l);
            let key = l.clone();
            rail = rail.child(
                row()
                    .gap_1()
                    .flex_shrink_0()
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!("expand-{l}")))
                            .cursor_pointer()
                            .px_1()
                            .text_color(rgb(BLUE))
                            .child(if closed { "+" } else { "−" })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if !s.collapsed.remove(&key) {
                                    s.collapsed.insert(key.clone());
                                }
                                cx.notify()
                            })),
                    )
                    .child(div().flex_1().min_w_0().child(self.link(
                        View::Level(l.clone()),
                        rooms.values().sum(),
                        false,
                        cx,
                    ))),
            );
            if !closed {
                for (r, n) in rooms {
                    rail = rail.child(self.link(View::Room(l.clone(), r), n, true, cx));
                }
            }
        }
        rail
    }
    fn record(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let item = &self.state.items[self.results[index]];
        let id = item.id;
        let mut line = row()
            .id(("record", index))
            .h(px(37.))
            .w_full()
            .cursor_pointer()
            .border_b_1()
            .border_color(rgb(LINE))
            .when(self.selected == Some(id), |r| r.bg(rgb(ACTIVE)))
            .hover(|r| r.bg(rgb(0x33455c)))
            .on_click(cx.listener(move |s, _, w, cx| {
                s.picker_at = None;
                s.selected = Some(id);
                s.confirm = None;
                w.focus(&s.focus, cx);
                cx.notify()
            }));
        let device = item.kind == "Device";
        if device {
            line = line.child(
                div()
                    .id(("pin", index))
                    .w(px(34.))
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .items_center()
                    .h_full()
                    .child(crate::pin::pin(item.pinned))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.send(Command::Pin { id });
                        cx.notify()
                    })),
            );
        }
        for col in 0..if device { 5 } else { 2 } {
            let tint = match col {
                1 if item.category == "Sensor" => MINT,
                1 if item.power == Some(true) => AMBER,
                3 => BLUE,
                2 | 4 => MUTED,
                _ => TEXT,
            };
            line = line.child(cell(field(item, col).to_string(), col).text_color(rgb(tint)));
        }
        line.into_any_element()
    }
    fn inventory(&self, cx: &mut Context<Self>) -> Div {
        let device = self.view.kind() == "Device";
        let mut heads = row()
            .w_full()
            .h(px(32.))
            .flex_shrink_0()
            .bg(rgb(0x222a36))
            .text_color(rgb(MUTED))
            .when(device, |r| r.pl(px(34.)));
        for (i, title) in ["Name", "Status", "Type", "Room", "Level"]
            .iter()
            .enumerate()
            .take(if device { 5 } else { 2 })
        {
            let arrow = if self.sort != i {
                ""
            } else if self.reverse {
                " ↓"
            } else {
                " ↑"
            };
            heads = heads.child(
                cell(format!("{title}{arrow}"), i)
                    .id(("sort", i))
                    .cursor_pointer()
                    .hover(|d| d.text_color(rgb(TEXT)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.reverse = s.sort == i && !s.reverse;
                        s.sort = i;
                        s.rebuild(true);
                        cx.notify();
                    })),
            );
        }
        let body = column().flex_1().child(heads);
        if self.results.is_empty() {
            return body.child(div().p_5().text_color(rgb(MUTED)).child(
                if self.view == View::Pins {
                    "Pin a device with the pushpin beside its name."
                } else if !self.state.online {
                    "Waiting for a connection."
                } else {
                    "No matching items."
                },
            ));
        }
        body.child(
            uniform_list(
                "inventory",
                self.results.len(),
                cx.processor(|s, range: Range<usize>, _, cx| {
                    range.map(|ix| s.record(ix, cx)).collect()
                }),
            )
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0(),
        )
    }
    fn details(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.slider_at = self.slider_at.filter(|(id, _)| Some(*id) == self.selected);
        let Some(d) = self
            .results
            .iter()
            .map(|&i| &self.state.items[i])
            .find(|d| Some(d.id) == self.selected)
        else {
            return div().into_any_element();
        };
        let id = d.id;
        let device = d.kind == "Device";
        let editable = device && self.state.online && (d.can_enable || d.can_tag);
        let mut header = row()
            .gap_2()
            .flex_shrink_0()
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_size(px(16.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(d.name.clone()),
            )
            .child(
                div()
                    .mr_3()
                    .text_color(rgb(MUTED))
                    .child(format!("ID {id}")),
            );
        if device {
            for (tab, title) in [
                (Tab::Overview, "Overview".to_owned()),
                (Tab::States, format!("States ({})", d.states.len())),
                (Tab::Edit, "Edit".to_owned()),
            ] {
                if tab == Tab::Edit && !editable {
                    continue;
                }
                let active = if self.tab == Tab::Edit && !editable {
                    Tab::Overview
                } else {
                    self.tab
                };
                header = header.child(chip(title, active == tab, cx, move |s, _, _| {
                    s.tab = tab;
                    s.confirm = None;
                }));
            }
        }
        let panel = column()
            .w_full()
            .h(px(if device { 230. } else { 176. }))
            .when(device && self.tab == Tab::States, |panel| {
                panel.h(gpui::relative(0.44))
            })
            .flex_shrink_0()
            .border_t_1()
            .border_color(rgb(LINE))
            .bg(rgb(PANEL))
            .px_4()
            .py_3()
            .gap_3()
            .child(header);
        if device && self.tab == Tab::States {
            let query = self.state_search.read(cx).value().to_lowercase();
            let mut rows = column().flex_1().id(("state-list", id)).overflow_y_scroll();
            let mut count = 0;
            for (key, value) in &d.states {
                let text = value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| value.to_string());
                if !query.is_empty()
                    && !key.to_lowercase().contains(&query)
                    && !text.to_lowercase().contains(&query)
                {
                    continue;
                }
                rows = rows.child(
                    row()
                        .flex_shrink_0()
                        .items_start()
                        .py_1()
                        .px_2()
                        .gap_3()
                        .when(count % 2 == 0, |r| r.bg(rgb(0x212936)))
                        .child(
                            div()
                                .w(gpui::relative(0.4))
                                .text_color(rgb(BLUE))
                                .child(key.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(self.log_font)
                                .text_size(px(13.))
                                .text_color(rgb(if value.is_boolean() { MINT } else { TEXT }))
                                .child(if text.is_empty() {
                                    "(empty)".into()
                                } else {
                                    text
                                }),
                        ),
                );
                count += 1;
            }
            if count == 0 {
                rows = rows.child(if d.states.is_empty() {
                    "Indigo reports no states for this device."
                } else {
                    "No matching states."
                });
            }
            let copy = d.states.clone();
            return panel
                .gap_1()
                .child(
                    row()
                        .px_2()
                        .gap_3()
                        .child(div().w(gpui::relative(0.4)).child(caption("STATE NAME")))
                        .child(div().flex_1().child(caption("VALUE")))
                        .child(
                            div()
                                .w(px(180.))
                                .child(Input::new(&self.state_search).aria_label("Filter states")),
                        )
                        .child(chip("Copy all", false, cx, move |s, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                serde_json::to_string_pretty(&copy).unwrap_or_default(),
                            ));
                            s.message = "States copied".into();
                        })),
                )
                .child(rows)
                .into_any_element();
        }
        if editable && self.tab == Tab::Edit {
            let mut edits = column()
                .flex_1()
                .gap_2()
                .id(("edit-list", id))
                .overflow_y_scroll();
            if d.can_enable
                && let Some(enabled) = d.enabled
            {
                edits = edits.child(
                    row()
                        .gap_3()
                        .child("Device in Indigo")
                        .child(self.enable_button(id, enabled, false, cx)),
                );
            }
            if d.can_tag {
                let query = self.tag_search.read(cx).value().to_lowercase();
                edits = edits.child(
                    row()
                        .gap_3()
                        .child(caption("INDIGO TAGS"))
                        .child(
                            div()
                                .w(px(190.))
                                .child(Input::new(&self.tag_search).aria_label("Find a tag")),
                        )
                        .child(
                            div()
                                .text_color(rgb(MUTED))
                                .child("Changes apply to Indigo immediately."),
                        ),
                );
                let mut tags = row().flex_wrap().gap_2();
                let mut available = self
                    .state
                    .tags
                    .iter()
                    .filter(|tag| {
                        !indigo_desktop::model::protected_tag(tag)
                            && tag.to_lowercase().contains(&query)
                    })
                    .collect::<Vec<_>>();
                available.sort_by_key(|tag| !d.tags.contains(tag));
                if available.is_empty() {
                    tags = tags.child("No matching tags in the Indigo library.");
                }
                for tag in available {
                    let add = !d.tags.contains(tag);
                    let name = tag.clone();
                    tags = tags.child(chip(
                        format!("{} {name}", if add { "+" } else { "−" }),
                        !add,
                        cx,
                        move |s, _, _| {
                            s.send(Command::Tag {
                                id,
                                tag: name.clone(),
                                add,
                            })
                        },
                    ));
                }
                edits = edits.child(tags);
            }
            return panel.child(edits).into_any_element();
        }
        let mut info = column()
            .id(("details", id))
            .overflow_y_scroll()
            .flex_1()
            .h_full()
            .pr_4()
            .gap_1()
            .child(caption("DETAILS"));
        for (label, text) in [
            ("Folder", d.folder.clone()),
            ("Tags", d.tags.join("  ·  ")),
            ("Info", d.detail.clone()),
        ] {
            if !text.is_empty() {
                info = info.child(
                    row()
                        .items_start()
                        .flex_shrink_0()
                        .child(div().w(px(62.)).text_color(rgb(MUTED)).child(label))
                        .child(div().flex_1().min_w_0().child(text)),
                );
            }
        }
        let mut controls = column()
            .flex_1()
            .h_full()
            .gap_2()
            .pl_5()
            .border_l_1()
            .border_color(rgb(LINE))
            .id(("controls", id))
            .overflow_y_scroll()
            .child(caption(if d.controllable {
                "CONTROLS"
            } else if d.category == "Sensor" {
                "CURRENT READING"
            } else {
                "STATUS"
            }))
            .child(
                div()
                    .text_size(px(17.))
                    .text_color(rgb(MINT))
                    .truncate()
                    .child(d.value.clone()),
            );
        if self.state.online && d.controllable && d.kind == "Device" && d.category != "Sensor" {
            if let Some(power) = d.power {
                controls = controls.child(
                    row()
                        .gap_2()
                        .child(chip("Off", !power, cx, move |s, _, _| {
                            s.send(Command::Power { id, on: false })
                        }))
                        .child(chip("On", power, cx, move |s, _, _| {
                            s.send(Command::Power { id, on: true })
                        })),
                );
            }
            if let Some(value) = d.brightness {
                if self.slider_at != Some((id, value)) {
                    self.slider
                        .update(cx, |s, cx| s.set_value(f32::from(value.max(1)), w, cx));
                    self.slider_at = Some((id, value));
                }
                controls = controls.child(
                    row().gap_3().child(format!("Brightness  {value}%")).child(
                        div().flex_1().child(
                            Slider::new(&self.slider)
                                .horizontal()
                                .accessibility_label("Brightness"),
                        ),
                    ),
                );
            } else {
                self.slider_at = None
            }
            if let Some(channels) = d.rgb {
                if self.picker_at != Some((id, channels)) {
                    let [r, g, b] = channels.map(|v| (u32::from(v) * 255 + 50) / 100);
                    self.picker.update(cx, |p, cx| {
                        p.set_value(rgb((r << 16) | (g << 8) | b), w, cx)
                    });
                    self.picker_at = Some((id, channels));
                }
                controls = controls.child(
                    row()
                        .gap_3()
                        .child("RGB")
                        .child(
                            ColorPicker::new(&self.picker)
                                .anchor(gpui::Anchor::BottomRight)
                                .accessibility_label("RGB color"),
                        )
                        .child(chip("Apply color", false, cx, move |s, _, cx| {
                            if let Some(color) = s.picker.read(cx).value() {
                                let color = gpui::Rgba::from(color);
                                let [red, green, blue] =
                                    [color.r, color.g, color.b].map(|v| (v * 100.).round() as u8);
                                s.send(Command::Color {
                                    id,
                                    red,
                                    green,
                                    blue,
                                });
                            }
                        })),
                );
            }
        } else if self.state.online
            && d.kind == "Schedule"
            && d.controllable
            && let Some(enabled) = d.enabled
        {
            controls = controls.child(self.enable_button(id, enabled, true, cx));
        } else if self.state.online && d.kind == "ActionGroup" && d.controllable {
            if self.confirm == Some(id) {
                controls = controls.child("Run this action group now?").child(
                    row()
                        .gap_2()
                        .child(chip("Cancel", false, cx, |s, _, _| s.confirm = None))
                        .child(chip("Confirm run", true, cx, move |s, _, _| {
                            s.confirm = None;
                            s.send(Command::Execute { id })
                        })),
                );
            } else {
                controls = controls.child(chip("Run…", false, cx, move |s, _, _| {
                    s.confirm = Some(id)
                }));
            }
        } else {
            self.slider_at = None;
            controls = controls.child(div().text_color(rgb(MUTED)).child("Read only"));
        }
        panel
            .child(row().min_h_0().flex_1().child(info).child(controls))
            .into_any_element()
    }

    fn enable_button(
        &self,
        id: u64,
        enabled: bool,
        schedule: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let action = if enabled { "Disable" } else { "Enable" };
        if self.confirm == Some(id) {
            row()
                .gap_2()
                .child(chip("Cancel", false, cx, |s, _, _| s.confirm = None))
                .child(chip(
                    format!("Confirm {}", action.to_lowercase()),
                    true,
                    cx,
                    move |s, _, _| {
                        s.confirm = None;
                        s.send(if schedule {
                            Command::Schedule {
                                id,
                                enabled: !enabled,
                            }
                        } else {
                            Command::DeviceEnabled {
                                id,
                                enabled: !enabled,
                            }
                        });
                    },
                ))
                .into_any_element()
        } else {
            chip(format!("{action}…"), false, cx, move |s, _, _| {
                s.confirm = Some(id)
            })
        }
    }
    fn open_settings(&mut self) {
        match std::env::current_exe().and_then(|path| {
            std::process::Command::new(path.with_file_name("indigo-setup")).spawn()
        }) {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(error) => self.message = format!("Could not open Settings • {error}"),
        }
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        if matches!(key, "," | "comma") && e.keystroke.modifiers.control {
            self.open_settings();
        } else if key == "f" && e.keystroke.modifiers.control {
            self.input.update(cx, |i, cx| i.focus(w, cx));
        } else if key == "escape" && self.show_sources {
            self.show_sources = false;
        } else if key == "escape" {
            self.confirm = None;
            self.query.clear();
            self.rebuild(true);
            self.input.update(cx, |i, cx| i.set_value("", w, cx));
            w.focus(&self.focus, cx);
        } else if self.focus.is_focused(w)
            && !self.results.is_empty()
            && matches!(key, "up" | "down")
        {
            let index = self
                .results
                .iter()
                .position(|&i| Some(self.state.items[i].id) == self.selected)
                .unwrap_or_default();
            let next = if key == "up" {
                index.saturating_sub(1)
            } else {
                (index + 1).min(self.results.len() - 1)
            };
            self.picker_at = None;
            self.selected = Some(self.state.items[self.results[next]].id);
            self.confirm = None;
            self.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
        } else {
            return;
        }
        cx.stop_propagation();
        cx.notify();
    }
    fn open_mini(&mut self, cx: &mut Context<Self>) {
        if self.opening_mini {
            return;
        }
        if let Some(handle) = self.mini_window
            && handle.update(cx, |_, w, _| w.activate_window()).is_ok()
        {
            return;
        }
        let bounds = Bounds::centered(None, size(px(640.), px(360.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            kind: gpui::WindowKind::Floating,
            window_min_size: Some(size(px(490.), px(226.))),
            app_id: Some("io.github.mlamoure.IndigoDesktop.MiniLog".into()),
            window_decorations: Some(WindowDecorations::Server),
            ..TitleBar::window_options()
        };
        let client = self.client.clone();
        let demo = self.demo;
        self.opening_mini = true;
        let opening = cx.open_window(options, move |w, cx| {
            w.set_window_title("Indigo Mini Log");
            let view = cx.new(|cx| Desktop::new(client, demo, true, w, cx));
            cx.new(|cx| Root::new(view, w, cx))
        });
        cx.spawn(async move |this, cx| {
            let result = opening.await;
            let _ = this.update(cx, |s, cx| {
                s.opening_mini = false;
                match result {
                    Ok(handle) => s.mini_window = Some(handle),
                    Err(e) => s.message = format!("Could not open Mini Log • {e}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn update_sources(&mut self, filter: SourceFilter) {
        if self.mini && !self.demo && self.sources.hidden != filter.hidden {
            if event_log::save_hidden(&filter.hidden).is_err() {
                self.message = "Could not save hidden sources".into();
                return;
            }
            self.message.clear();
        }
        self.sources = filter;
        self.paused = false;
        self.jump_to_latest = true;
    }

    fn source_panel(&self, cx: &Context<Self>) -> Div {
        let sources = self
            .state
            .logs
            .iter()
            .map(|line| event_log::source(line).to_owned())
            .chain(self.sources.hidden.iter().cloned())
            .chain(self.sources.only.iter().cloned())
            .collect::<BTreeSet<_>>();
        let mut list = column()
            .id("source-list")
            .flex_1()
            .overflow_y_scroll()
            .gap_1();
        for (index, name) in sources.into_iter().enumerate() {
            let hidden = self.sources.hidden.contains(&name);
            let only = self.sources.only.as_ref() == Some(&name);
            let focus = name.clone();
            list = list.child(
                row()
                    .id(("source", index))
                    .flex_shrink_0()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(rgb(if hidden { MUTED } else { TEXT }))
                            .child(name.clone()),
                    )
                    .when(!hidden, |r| {
                        r.child(chip(
                            if only { "Clear only" } else { "Only" },
                            only,
                            cx,
                            move |s, _, _| {
                                let mut filter = s.sources.clone();
                                filter.only = (!only).then(|| focus.clone());
                                s.update_sources(filter);
                                s.show_sources = false;
                            },
                        ))
                    })
                    .child(chip(
                        if hidden { "Unhide" } else { "Hide" },
                        hidden,
                        cx,
                        move |s, _, _| {
                            let mut filter = s.sources.clone();
                            filter.only = None;
                            if !filter.hidden.remove(&name) {
                                filter.hidden.insert(name.clone());
                            }
                            s.update_sources(filter);
                        },
                    )),
            );
        }
        column()
            .flex_1()
            .p_3()
            .gap_2()
            .child(
                row()
                    .gap_2()
                    .child(div().flex_1().child("Plugins & sources"))
                    .child(chip("Reset", false, cx, |s, _, _| {
                        s.update_sources(SourceFilter::default())
                    }))
                    .child(chip("Done", true, cx, |s, _, _| s.show_sources = false)),
            )
            .child(div().text_size(px(12.)).text_color(rgb(MUTED)).child(
                if self.mini && !self.demo {
                    "Hidden sources are remembered for Mini Log on this computer."
                } else {
                    "Filters apply only to this window."
                },
            ))
            .child(list)
    }

    fn log_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        // Keep the rendered snapshot untouched while reading history. The
        // broker can evict older lines or change column widths independently.
        if !self.paused && (self.jump_to_latest || !self.reading_history) {
            let (text, count) = indigo_desktop::event_log::render_log(
                self.state
                    .logs
                    .iter()
                    .map(String::as_str)
                    .filter(|line| self.sources.allows(line)),
                &self.query,
                self.warnings,
            );
            self.log_count = count;
            if self.jump_to_latest || self.log_text != text {
                self.jump_to_latest = false;
                self.reading_history = false;
                self.log.update(cx, |log, cx| {
                    log.set_value(text.clone(), w, cx);
                    // The next layout clamps this to the new wrapped text height.
                    log.set_scroll_y_f64(-f64::from(f32::MAX), cx);
                });
                self.log_text = text;
            }
        }
        column().flex_1().p_3().child(
            Textarea::new(&self.log)
                .font_family(self.log_font)
                .text_size(px(if self.mini { 12. } else { 14. }))
                .line_height(px(if self.mini { 17. } else { 21. }))
                .readonly(true)
                .appearance(false)
                .aria_label("Event log")
                .h(gpui::relative(1.)),
        )
    }
}

impl Render for Desktop {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let logging = self.view.kind() == "Log";
        let mut tools = row()
            .p_3()
            .gap_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_size(px(18.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .when(self.mini, |d| {
                        d.text_size(px(14.))
                            .cursor_pointer()
                            .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.start_window_move())
                    })
                    .child(if self.mini {
                        "Mini Log".to_string()
                    } else {
                        self.view.title()
                    }),
            );
        if logging {
            let filtered = self.sources.only.is_some() || !self.sources.hidden.is_empty();
            let label = if let Some(source) = &self.sources.only {
                format!(
                    "Only {}",
                    source
                        .chars()
                        .take(if self.mini { 10 } else { 18 })
                        .collect::<String>()
                )
            } else if filtered {
                format!("{} hidden", self.sources.hidden.len())
            } else {
                "Sources".into()
            };
            tools = tools
                .flex_wrap()
                .when(self.mini, |t| t.p_2().gap_1())
                .child(chip(label, self.show_sources || filtered, cx, |s, _, _| {
                    s.show_sources = !s.show_sources
                }));
            if !self.mini {
                tools = tools.child(chip("Mini log", false, cx, |s, _, cx| s.open_mini(cx)));
            }
            if self.reading_history && !self.paused {
                tools = tools.child(chip("Latest ↓", true, cx, |s, _, _| {
                    s.jump_to_latest = true
                }));
            }
            tools = tools
                .child(chip(
                    if self.paused { "Resume" } else { "Pause" },
                    self.paused,
                    cx,
                    |s, _, _| {
                        s.paused = !s.paused;
                        s.jump_to_latest = !s.paused;
                    },
                ))
                .child(chip(
                    if self.mini {
                        "Alerts"
                    } else {
                        "Warnings & errors"
                    },
                    self.warnings,
                    cx,
                    |s, _, _| {
                        s.warnings = !s.warnings;
                        s.jump_to_latest = true;
                        s.paused = false
                    },
                ));
        }
        tools = tools.child(
            div()
                .w(px(if self.mini { 130. } else { 204. }))
                .child(Input::new(&self.input).aria_label("Search this view")),
        );
        if self.mini {
            tools = tools.child(chip("×", false, cx, |_, w, _| w.remove_window()));
        }
        let mut content = column().flex_1().h_full().child(tools);
        if self.view.kind() == "Device" {
            let mut filters = row()
                .flex_shrink_0()
                .px_3()
                .py_2()
                .gap_2()
                .flex_wrap()
                .child(caption("TYPE"));
            for f in ["All", "Light", "Switch", "Relay", "Sensor", "Other"] {
                filters = filters.child(chip(f, self.filter == f, cx, move |s, _, _| {
                    s.filter = f;
                    if !matches!(f, "Light" | "Switch" | "All") {
                        s.power_filter = None;
                    }
                    s.rebuild(true);
                }));
            }
            if matches!(self.filter, "All" | "Light" | "Switch") {
                filters = filters.child(
                    div()
                        .ml_2()
                        .pl_3()
                        .border_l_1()
                        .border_color(rgb(LINE))
                        .child(caption("LIGHTS & SWITCHES")),
                );
                for (label, value) in [("Any", None), ("On", Some(true)), ("Off", Some(false))] {
                    filters = filters.child(chip(
                        label,
                        self.power_filter == value,
                        cx,
                        move |s, _, _| {
                            s.power_filter = value;
                            s.rebuild(true);
                        },
                    ));
                }
            }
            content = content.child(filters);
        }
        if logging && self.show_sources {
            content = content.child(self.source_panel(cx));
        } else if logging {
            content = content.child(self.log_view(w, cx));
        } else {
            content = content.child(self.inventory(cx)).child(self.details(w, cx));
        }
        let header = row()
            .h(px(45.))
            .flex_shrink_0()
            .px_4()
            .gap_3()
            .bg(rgb(0x20252e))
            .child(chip(
                if self.hide_sidebar {
                    "Show sidebar"
                } else {
                    "Hide sidebar"
                },
                false,
                cx,
                |s, _, _| s.hide_sidebar = !s.hide_sidebar,
            ))
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Indigo Desktop for Linux"),
            )
            .child(div().flex_1())
            .when(self.demo, |h| {
                h.child(
                    div()
                        .text_color(rgb(AMBER))
                        .child("Demo · Simulated controls"),
                )
            })
            .child(chip("⚙  Settings", true, cx, |s, _, _| s.open_settings()));
        let foot = row()
            .h(px(32.))
            .flex_shrink_0()
            .px_4()
            .gap_2()
            .bg(rgb(PANEL))
            .border_t_1()
            .border_color(rgb(LINE))
            .text_size(px(12.))
            .text_color(rgb(MUTED))
            .child(
                div()
                    .text_color(rgb(if self.state.online { MINT } else { AMBER }))
                    .child("●"),
            )
            .child(div().flex_1().truncate().child(if self.message.is_empty() {
                self.state.status.clone()
            } else {
                self.message.clone()
            }))
            .child(if logging {
                format!("{} events", self.log_count)
            } else {
                format!("{} items", self.results.len())
            });
        column()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .text_size(px(14.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .when(!self.mini, |view| view.child(header))
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(!self.hide_sidebar, |r| r.child(self.sidebar(cx)))
                    .child(content),
            )
            .child(foot)
    }
}
