use crate::{
    audio::Endpoint,
    config::{self, EQ_LABELS, Profile},
    devices::AlphaSetting,
    i18n::{self, Language, t},
    integrations, inventory, notifications,
    worker::{AudioAction, Command, Event, Snapshot, Worker},
};
use eframe::egui::{self, Align, Color32, FontId, Frame, Layout, Margin, RichText, Stroke, Vec2};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, Instant},
};

const BG: Color32 = Color32::from_rgb(31, 31, 31);
const PANEL: Color32 = Color32::from_rgb(51, 51, 51);
const CARD: Color32 = Color32::from_rgb(34, 34, 34);
const BORDER: Color32 = Color32::from_rgb(60, 60, 60);
const TEXT: Color32 = Color32::from_rgb(230, 230, 230);
const MUTED: Color32 = Color32::from_rgb(154, 156, 157);
const ACCENT: Color32 = Color32::from_rgb(170, 172, 173);
const GREEN: Color32 = Color32::from_rgb(91, 214, 172);
const AMBER: Color32 = Color32::from_rgb(244, 189, 101);
const PAGES: [&str; 5] = ["Audio", "Égaliseur", "Casque", "Profils", "Paramètres"];

pub fn run(screenshot: Option<PathBuf>, page: usize, preview_eq_editor: bool) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(if std::env::var_os("HYPERX_CONTROL_APPIMAGE").is_some() {
                "hyperx-control-appimage"
            } else {
                "hyperx-control"
            })
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(
                    "../packaging/icons/hyperx-control.png"
                ))
                .expect("the embedded application icon must be a valid PNG"),
            )
            .with_inner_size([1220., 709.])
            .with_decorations(false)
            .with_min_inner_size([980., 680.]),
        ..Default::default()
    };
    eframe::run_native(
        "HyperX Control — Linux",
        options,
        Box::new(move |cc| {
            let mut app = App::new(cc, screenshot, page);
            if preview_eq_editor {
                app.page = 1;
                app.eq_editor = Some(EqEditor {
                    original_name: app.eq_selected.clone(),
                    name: app.eq_selected.clone().unwrap_or_default(),
                    gains: app.profile.eq,
                });
            }
            Ok(Box::new(app))
        }),
    )
}

pub struct App {
    worker: Option<Worker>,
    choosing_language: bool,
    language_choice: Language,
    state: Snapshot,
    profile: Profile,
    page: usize,
    headsets: Vec<inventory::Headset>,
    headset_id: Option<String>,
    headset_values: BTreeMap<String, u16>,
    card_profiles: BTreeMap<String, String>,
    profile_path: String,
    notice: Option<(bool, String)>,
    logs: Vec<String>,
    busy: bool,
    initialized: bool,
    screenshot: Option<PathBuf>,
    screenshot_requested: bool,
    start: Instant,
    notification_settings: notifications::Settings,
    eq_library: Option<config::EqLibrary>,
    eq_selected: Option<String>,
    eq_editor: Option<EqEditor>,
    audio_devices_open: bool,
    headset_photo: Option<(&'static str, egui::TextureHandle)>,
}

struct EqEditor {
    original_name: Option<String>,
    name: String,
    gains: config::EqGains,
}

impl App {
    fn language_screen(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(40)))
            .show(ctx, |ui| {
                ui.add_space(110.);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("H Y P E R X").size(17.).color(MUTED));
                    ui.add_space(32.);
                    ui.label(
                        RichText::new("Choisissez votre langue / Choose your language").size(25.),
                    );
                    ui.add_space(30.);
                    ui.allocate_ui_with_layout(
                        [240., 30.].into(),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            language_options(ui, &mut self.language_choice);
                        },
                    );
                    ui.add_space(20.);
                    ui.label(
                        RichText::new(match self.language_choice {
                            Language::French => {
                                "La langue s’applique à l’interface et aux notifications."
                            }
                            Language::English => {
                                "This language applies to the interface and notifications."
                            }
                        })
                        .color(MUTED),
                    );
                    ui.add_space(24.);
                    let button = match self.language_choice {
                        Language::French => "Continuer",
                        Language::English => "Continue",
                    };
                    if ui.add(primary(button)).clicked() {
                        match i18n::save(self.language_choice) {
                            Ok(()) => {
                                i18n::set_language(self.language_choice);
                                if self.profile.name == "Mon profil"
                                    && !PathBuf::from(&self.profile_path).exists()
                                {
                                    self.profile.name = t("Mon profil").into();
                                }
                                self.choosing_language = false;
                                self.notice = None;
                                self.worker = Some(Worker::spawn());
                            }
                            Err(error) => self.notice = Some((false, error.to_string())),
                        }
                    }
                    if let Some((_, error)) = &self.notice {
                        ui.colored_label(AMBER, error);
                    }
                });
            });
    }

    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>, page: usize) -> Self {
        theme(&cc.egui_ctx);
        let language = i18n::load().ok().flatten();
        if let Some(language) = language {
            i18n::set_language(language);
        }
        let path = config::config_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("profiles/default.json");
        let mut notice = None;
        let mut profile = if path.exists() {
            Profile::load(&path).unwrap_or_else(|e| {
                notice = Some((
                    false,
                    format!("Profil conservé sur disque, mais non chargé : {e:#}"),
                ));
                Profile::default()
            })
        } else {
            Profile::default()
        };
        let eq_library = match config::EqLibrary::path()
            .and_then(|path| config::EqLibrary::load_at(&path))
        {
            Ok(library) => Some(library),
            Err(error) => {
                notice = Some((
                    false,
                    format!("Bibliothèque EQ conservée sur disque, mais non chargée : {error:#}"),
                ));
                None
            }
        };
        if let Some(gains) = eq_library.as_ref().and_then(|library| library.last_curve) {
            profile.eq = gains;
        }
        let eq_selected = eq_library
            .as_ref()
            .and_then(|library| library.matching_name(profile.eq));
        Self {
            worker: language.map(|_| Worker::spawn()),
            choosing_language: language.is_none(),
            language_choice: language.unwrap_or_default(),
            profile,
            profile_path: path.display().to_string(),
            notice,
            notification_settings: notifications::Settings::load().unwrap_or_default(),
            eq_library,
            eq_selected,
            ..Self::blank(screenshot, page)
        }
    }

    fn blank(screenshot: Option<PathBuf>, page: usize) -> Self {
        Self {
            worker: None,
            choosing_language: false,
            language_choice: Language::default(),
            state: Snapshot::default(),
            profile: Profile::default(),
            page: if page == 2 {
                0
            } else {
                page.min(PAGES.len() - 1)
            },
            headsets: Vec::new(),
            headset_id: None,
            headset_values: BTreeMap::new(),
            card_profiles: BTreeMap::new(),
            profile_path: String::new(),
            notice: None,
            logs: Vec::new(),
            busy: false,
            initialized: false,
            screenshot,
            screenshot_requested: false,
            start: Instant::now(),
            notification_settings: notifications::Settings::default(),
            eq_library: None,
            eq_selected: None,
            eq_editor: None,
            audio_devices_open: false,
            headset_photo: None,
        }
    }

    fn send(&mut self, command: Command) {
        match self
            .worker
            .as_ref()
            .expect("language selected before worker commands")
            .send(command)
        {
            Ok(()) => {
                self.busy = true;
                self.notice = None;
            }
            Err(e) => self.notice = Some((false, e.to_string())),
        }
    }

    fn local_result(&mut self, result: anyhow::Result<()>, success: &str) {
        self.notice = Some(match result {
            Ok(()) => (true, success.into()),
            Err(e) => (false, format!("{e:#}")),
        });
    }

    fn receive(&mut self) {
        while let Some(event) = self
            .worker
            .as_ref()
            .and_then(|worker| worker.events.try_recv().ok())
        {
            match event {
                Event::Snapshot(s) => {
                    let first_snapshot = !self.initialized;
                    if first_snapshot {
                        if let (Some(master), Some(gains)) = (&s.eq_master, s.eq_gains) {
                            self.profile.sink = Some(master.clone());
                            self.profile.eq = gains;
                            self.eq_selected = self
                                .eq_library
                                .as_ref()
                                .and_then(|library| library.matching_name(gains));
                            if let Some(output) = s.audio.sinks.iter().find(|e| &e.name == master) {
                                self.profile.volume = output.volume.min(100);
                            }
                        }
                        self.initialized = true;
                    }
                    let previous = self.selected_headset().cloned();
                    self.headsets = inventory::collect(&s);
                    self.state = *s;
                    if first_snapshot
                        && let Some(headset) = self
                            .headsets
                            .iter()
                            .find(|h| h.sink.is_some() && h.sink == self.profile.sink)
                    {
                        self.headset_id = Some(headset.id.clone());
                    }
                    if let Some(selected) = self.selected_headset().cloned() {
                        if previous.as_ref().is_none_or(|old| old.id != selected.id) {
                            self.select_headset(selected);
                        } else if let Some(old) = previous {
                            if old.sink != selected.sink
                                && (self.profile.sink == old.sink || self.profile.sink.is_none())
                            {
                                self.profile.sink = selected.sink;
                                self.sync_audio_levels();
                            }
                            if old.source != selected.source
                                && (self.profile.source == old.source
                                    || self.profile.source.is_none())
                            {
                                self.profile.source = selected.source;
                                self.sync_audio_levels();
                            }
                        }
                    } else if previous.is_some() {
                        self.headset_id = None;
                        self.profile.sink = None;
                        self.profile.source = None;
                    }
                }
                Event::Finished(result) => {
                    self.busy = false;
                    let (ok, text) = match result {
                        Ok(text) => (true, text),
                        Err(text) => (false, text),
                    };
                    // Quiet background polling should not erase a meaningful result/error.
                    if text != "Périphériques et états actualisés." {
                        self.logs.push(text.clone());
                        if self.logs.len() > 30 {
                            self.logs.remove(0);
                        }
                        self.notice = Some((ok, text));
                    }
                }
            }
        }
    }

    fn selected_headset(&self) -> Option<&inventory::Headset> {
        self.headsets
            .iter()
            .find(|h| Some(&h.id) == self.headset_id.as_ref())
            .or_else(|| self.headsets.first())
    }

    fn selected_native(&self) -> Option<&crate::worker::NativeState> {
        self.state
            .native
            .get(self.selected_headset()?.native_index?)
    }

    fn select_headset(&mut self, headset: inventory::Headset) {
        self.headset_id = Some(headset.id);
        self.profile.sink = headset.sink;
        self.profile.source = headset.source;
        self.sync_audio_levels();
        if let Some(status) = self.selected_native().and_then(|n| n.status.clone()) {
            self.profile.sidetone = if status.sidetone_enabled == Some(true) {
                status.sidetone_level.unwrap_or(0)
            } else {
                0
            };
            if let Some(minutes) = status
                .sleep_minutes
                .filter(|v| matches!(v, 0 | 10 | 20 | 30))
            {
                self.profile.sleep_minutes = minutes;
            }
            if let Some(enabled) = status.voice_prompts {
                self.profile.voice_prompts = enabled;
            }
        }
    }

    fn sync_audio_levels(&mut self) {
        if let Some(e) = self
            .state
            .audio
            .sinks
            .iter()
            .find(|e| Some(&e.name) == self.profile.sink.as_ref())
        {
            self.profile.volume = e.volume.min(100);
        }
        if let Some(e) = self
            .state
            .audio
            .sources
            .iter()
            .find(|e| Some(&e.name) == self.profile.source.as_ref())
        {
            self.profile.mic_volume = e.volume.min(100);
        }
    }

    fn eq_active(&self) -> bool {
        self.state.eq_sink.is_some() && self.state.eq_master == self.profile.sink
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("navigation")
            .exact_width(215.)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(11, 0)),
            )
            .show(ctx, |ui| {
                ui.add_space(24.);
                ui.label(RichText::new("H Y P E R X").size(17.).strong());
                ui.add_space(15.);
                ui.label(RichText::new(t("Casques connectés")).size(13.).strong());
                ui.add_space(5.);
                if nav_row(ui, Icon::Headset, t("Casque"), self.page <= 1).clicked() {
                    self.page = 0;
                    self.eq_editor = None;
                }
                if self.headsets.len() > 1 {
                    let before = self.selected_headset().map(|h| h.id.clone());
                    let mut selected = before.clone();
                    egui::ComboBox::from_id_salt("headset_selector")
                        .width(ui.available_width())
                        .selected_text(
                            self.selected_headset()
                                .map_or(t("Choisir le casque"), |h| &h.name),
                        )
                        .show_ui(ui, |ui| {
                            for h in &self.headsets {
                                ui.selectable_value(&mut selected, Some(h.id.clone()), &h.name);
                            }
                        });
                    if selected != before
                        && let Some(h) = self
                            .headsets
                            .iter()
                            .find(|h| Some(&h.id) == selected.as_ref())
                            .cloned()
                    {
                        self.select_headset(h);
                        self.page = 0;
                        self.eq_editor = None;
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.add_space(12.);
                    if nav_row(ui, Icon::Settings, t("Paramètres"), self.page == 4).clicked() {
                        self.page = 4;
                    }
                });
            });
    }

    fn title_bar(&mut self, ctx: &egui::Context) {
        let title = self
            .selected_headset()
            .map(|h| h.name.clone())
            .unwrap_or_else(|| "HyperX Control".into());
        egui::TopBottomPanel::top("title_bar")
            .exact_height(34.)
            .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(12, 0)))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.horizontal(|ui| {
                    let title_width = (ui.available_width() - 3. * 44.).max(40.);
                    let (title_rect, response) = ui.allocate_exact_size(
                        [title_width, 32.].into(),
                        egui::Sense::click_and_drag(),
                    );
                    ui.painter().text(
                        title_rect.left_center(),
                        egui::Align2::LEFT_CENTER,
                        &title,
                        FontId::proportional(14.),
                        MUTED,
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &title)
                    });
                    if response.drag_started() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    if response.double_clicked() {
                        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                    }
                    if icon_button(ui, Icon::Minimize, t("Réduire"), [44., 30.]).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    if icon_button(ui, Icon::Maximize, t("Agrandir / restaurer"), [44., 30.])
                        .clicked()
                    {
                        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                    }
                    if icon_button(ui, Icon::Close, t("Fermer"), [44., 30.]).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
    }

    fn toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("headset_toolbar")
            .exact_height(60.)
            .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(17, 0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let title = if self.page <= 1 {
                        "Audio"
                    } else {
                        t(PAGES[self.page])
                    };
                    let response = ui.add(
                        egui::Button::new(RichText::new(title).size(23.))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE),
                    );
                    if response.clicked() {
                        self.page = 0;
                        self.eq_editor = None;
                    }
                    ui.painter().line_segment(
                        [response.rect.left_bottom(), response.rect.right_bottom()],
                        Stroke::new(2_f32, Color32::from_gray(88)),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if toolbar_button(ui, Icon::Presets, t("Préréglages")).clicked() {
                            self.page = 3;
                        }
                        if toolbar_button(ui, Icon::Headset, t("Options")).clicked() {
                            self.page = 4;
                        }
                        let status = self.selected_native().and_then(|n| n.status.as_ref());
                        let remaining = self
                            .selected_native()
                            .and_then(|n| self.state.battery_remaining_minutes.get(&n.device.path))
                            .copied();
                        battery_indicator(
                            ui,
                            status.and_then(|s| s.battery),
                            status.and_then(|s| s.charging) == Some(true),
                            remaining,
                        );
                        if self.busy {
                            ui.spinner();
                        }
                    });
                });
            });
    }

    fn overview(&mut self, ui: &mut egui::Ui, custom_photo: Option<&egui::TextureHandle>) {
        let native = self.selected_native().cloned();
        let status = native.as_ref().and_then(|n| n.status.as_ref());
        let connected = status.is_some_and(|s| s.connected == Some(true));
        let controls_height = 289.;
        let hero_height = (ui.available_height() - controls_height).max(170.);
        let (hero, _) = ui.allocate_exact_size(
            [ui.available_width(), hero_height].into(),
            egui::Sense::hover(),
        );
        ui.painter().rect_filled(hero, 0, Color32::BLACK);
        let asset = self
            .selected_headset()
            .and_then(crate::headset_photo::for_headset);
        if custom_photo.is_none()
            && let Some((key, bytes)) = asset
            && self
                .headset_photo
                .as_ref()
                .is_none_or(|(loaded, _)| *loaded != key)
        {
            let rgba = image::load_from_memory(bytes)
                .expect("valid embedded headset PNG")
                .into_rgba8();
            let texture = ui.ctx().load_texture(
                key,
                egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            );
            self.headset_photo = Some((key, texture));
        }
        let photo = custom_photo.map(|texture| ("custom", texture)).or_else(|| {
            asset.and_then(|_| {
                self.headset_photo
                    .as_ref()
                    .map(|(key, texture)| (*key, texture))
            })
        });
        if let Some((key, photo)) = photo {
            let show_status = native.is_some() && !connected;
            let (size, uv) = if key == "cloud-alpha-wireless" {
                // Exclude the separate USB receiver in the vendor photo.
                (
                    egui::vec2(545., 526.),
                    egui::Rect::from_min_max(
                        egui::pos2(14. / 700., 0.),
                        egui::pos2(559. / 700., 1.),
                    ),
                )
            } else {
                (
                    photo.size_vec2(),
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                )
            };
            let height = hero.height() - if show_status { 60. } else { 44. };
            let scale = (height / size.y)
                .min((hero.width() - 48.) / size.x)
                .min(1.8);
            let center = hero.center() - egui::vec2(0., if show_status { 12. } else { 0. });
            ui.painter().image(
                photo.id(),
                egui::Rect::from_center_size(center, size * scale),
                uv,
                Color32::WHITE,
            );
        } else if let Some(headset) = self.selected_headset() {
            ui.painter().text(
                hero.center(),
                egui::Align2::CENTER_CENTER,
                &headset.name,
                FontId::proportional(23.),
                TEXT,
            );
        }
        if !connected && (native.is_some() || self.selected_headset().is_none()) {
            let text = if native.as_ref().is_some_and(|n| n.error.is_some()) {
                t("Accès au casque à autoriser")
            } else {
                t("Casque non connecté")
            };
            ui.painter().text(
                hero.center_bottom() - egui::vec2(0., 11.),
                egui::Align2::CENTER_BOTTOM,
                text,
                FontId::proportional(14.),
                MUTED,
            );
        }
        let bottom =
            egui::Rect::from_min_size(hero.left_bottom(), [hero.width(), controls_height].into());
        ui.painter().rect_filled(bottom, 0, BG);
        let column_width = (bottom.width() - 42.) / 3.;
        for i in [1, 2] {
            let x = bottom.left() + column_width * i as f32;
            ui.painter().line_segment(
                [egui::pos2(x, bottom.top()), egui::pos2(x, bottom.bottom())],
                Stroke::new(1_f32, BORDER),
            );
        }
        for column in 0..3 {
            let rect = egui::Rect::from_min_size(
                bottom.min + egui::vec2(column_width * column as f32, 0.),
                [column_width, controls_height].into(),
            )
            .shrink2([16., 10.].into());
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.set_clip_rect(rect);
                ui.add_enabled_ui(self.worker.is_some(), |ui| match column {
                    0 => self.volume_controls(ui),
                    1 => self.headset_controls(ui),
                    _ => self.preset_panel(ui),
                });
            });
        }
        ui.advance_cursor_after_rect(bottom);
    }

    fn volume_controls(&mut self, ui: &mut egui::Ui) {
        let native = self.selected_native().cloned();
        let status = native.as_ref().and_then(|n| n.status.as_ref());
        let connected = status.is_some_and(|s| s.connected == Some(true));
        let out = self
            .state
            .audio
            .sinks
            .iter()
            .find(|e| Some(&e.name) == self.profile.sink.as_ref())
            .cloned();
        let input = self
            .state
            .audio
            .sources
            .iter()
            .find(|e| Some(&e.name) == self.profile.source.as_ref())
            .cloned();
        let mut active = out.as_ref().is_some_and(|e| !e.muted);
        if control_header(ui, "VOLUME", &mut active, out.is_some())
            && let Some(e) = &out
        {
            self.send(Command::Audio(AudioAction::Mute {
                name: e.name.clone(),
                source: false,
                muted: !active,
            }));
        }
        ui.add_enabled_ui(out.is_some(), |ui| {
            if level_slider(ui, &mut self.profile.volume, 100, "%")
                && let Some(e) = &out
            {
                self.send(Command::Audio(AudioAction::Volume {
                    name: e.name.clone(),
                    source: false,
                    value: self.profile.volume,
                }));
            }
        });
        ui.add_space(24.);
        let mut active = input.as_ref().is_some_and(|e| !e.muted);
        if control_header(ui, "MICROPHONE", &mut active, input.is_some())
            && let Some(e) = &input
        {
            self.send(Command::Audio(AudioAction::Mute {
                name: e.name.clone(),
                source: true,
                muted: !active,
            }));
        }
        ui.add_enabled_ui(input.is_some(), |ui| {
            if level_slider(ui, &mut self.profile.mic_volume, 100, "%")
                && let Some(e) = &input
            {
                self.send(Command::Audio(AudioAction::Volume {
                    name: e.name.clone(),
                    source: true,
                    value: self.profile.mic_volume,
                }));
            }
        });
        ui.add_space(24.);
        let mut active = status.and_then(|s| s.sidetone_enabled).unwrap_or(false);
        if control_header(ui, t("RETOUR MICRO"), &mut active, connected)
            && let Some(n) = &native
        {
            let value = if active {
                self.profile.sidetone.max(1)
            } else {
                0
            };
            self.profile.sidetone = value;
            self.send(Command::Native {
                path: n.device.path.clone(),
                setting: AlphaSetting::Sidetone(value),
            });
        }
        ui.add_enabled_ui(connected, |ui| {
            if level_slider(ui, &mut self.profile.sidetone, 128, "")
                && let Some(n) = &native
            {
                self.send(Command::Native {
                    path: n.device.path.clone(),
                    setting: AlphaSetting::Sidetone(self.profile.sidetone),
                });
            }
        });
    }

    fn headset_controls(&mut self, ui: &mut egui::Ui) {
        let native = self.selected_native().cloned();
        let status = native.as_ref().and_then(|n| n.status.as_ref());
        let connected = status.is_some_and(|s| s.connected == Some(true));
        if native.is_none() {
            self.additional_headset_controls(ui);
            return;
        }
        control_label(ui, t("MISE EN VEILLE"));
        ui.add_space(10.);
        ui.add_enabled_ui(connected, |ui| {
            let before = self.profile.sleep_minutes;
            egui::ComboBox::from_id_salt("sleep")
                .selected_text(sleep_label(before))
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for v in [0, 10, 20, 30] {
                        ui.selectable_value(&mut self.profile.sleep_minutes, v, sleep_label(v));
                    }
                });
            if before != self.profile.sleep_minutes
                && let Some(n) = &native
            {
                self.send(Command::Native {
                    path: n.device.path.clone(),
                    setting: AlphaSetting::Sleep(self.profile.sleep_minutes),
                });
            }
        });
        ui.add_space(22.);
        let mut voice = status
            .and_then(|s| s.voice_prompts)
            .unwrap_or(self.profile.voice_prompts);
        if control_header(ui, t("ANNONCES VOCALES"), &mut voice, connected)
            && let Some(n) = &native
        {
            self.profile.voice_prompts = voice;
            self.send(Command::Native {
                path: n.device.path.clone(),
                setting: AlphaSetting::VoicePrompts(voice),
            });
        }
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            if ui
                .add_sized(
                    [ui.available_width(), 33.],
                    egui::Button::new(t("Périphériques audio")),
                )
                .clicked()
            {
                self.audio_devices_open = true;
            }
            ui.add_space(10.);
            control_label(ui, t("CONFIGURATION"));
        });
    }

    fn preset_panel(&mut self, ui: &mut egui::Ui) {
        let mut active = self.eq_active();
        let available =
            active || (self.state.equalizer_backend.is_some() && self.profile.sink.is_some());
        if control_header(ui, t("ÉGALISEUR"), &mut active, available) {
            if active {
                self.apply_eq();
            } else {
                self.send(Command::EqDisable);
            }
        }
        let width = ui.available_width();
        let create = line_button(ui, Icon::Plus, t("Nouveau préréglage"), false, [width, 30.]);
        if create.clicked() && self.eq_library.is_some() {
            self.eq_editor = Some(EqEditor {
                original_name: None,
                name: String::new(),
                gains: self.profile.eq,
            });
            self.page = 1;
        }
        let presets = self
            .eq_library
            .as_ref()
            .map(config::EqLibrary::entries)
            .unwrap_or_else(|| config::EqLibrary::default().entries());
        egui::ScrollArea::vertical()
            .id_salt("dashboard_presets")
            .max_height(ui.available_height())
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = [0., 0.].into();
                for (name, gains) in presets {
                    self.preset_row(ui, &name, gains);
                }
                let selected = self.profile.eq == [0.; config::EQ_BANDS];
                let response = nav_row(ui, Icon::Speaker, t("Neutre"), selected);
                if response.clicked() {
                    self.select_eq(None, [0.; config::EQ_BANDS]);
                }
            });
    }

    fn preset_row(&mut self, ui: &mut egui::Ui, name: &str, gains: config::EqGains) {
        let selected = self.eq_selected.as_deref() == Some(name) && self.profile.eq == gains;
        let (rect, _) =
            ui.allocate_exact_size([ui.available_width(), 36.].into(), egui::Sense::hover());
        if selected {
            ui.painter().rect_filled(rect, 0, Color32::from_gray(24));
            ui.painter().rect_filled(
                egui::Rect::from_min_size(rect.min, [4., rect.height()].into()),
                0,
                MUTED,
            );
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.horizontal(|ui| {
                let choose_width = (rect.width() - 78.).max(80.);
                let label = line_button(ui, Icon::Speaker, name, false, [choose_width, 35.]);
                if label.clicked() {
                    self.select_eq(Some(name.into()), gains);
                }
                if icon_button(ui, Icon::Edit, t("Modifier"), [26., 35.]).clicked()
                    && self.eq_library.is_some()
                {
                    self.eq_editor = Some(EqEditor {
                        original_name: Some(name.into()),
                        name: name.into(),
                        gains,
                    });
                    self.page = 1;
                }
                if icon_button(ui, Icon::Copy, t("Dupliquer"), [26., 35.]).clicked()
                    && let Some(library) = &self.eq_library
                {
                    let base: String = name.chars().take(60).collect();
                    let mut copy = format!("{} — {}", base, t("Copie"));
                    let mut count = 2;
                    while library.get(&copy).is_some() {
                        copy = format!("{} — {} {count}", base, t("Copie"));
                        count += 1;
                    }
                    self.eq_editor = Some(EqEditor {
                        original_name: None,
                        name: copy,
                        gains,
                    });
                    self.page = 1;
                }
                let factory = config::EqLibrary::is_factory(name);
                let removable = self
                    .eq_library
                    .as_ref()
                    .is_some_and(|l| l.presets.contains_key(name));
                ui.add_enabled_ui(removable, |ui| {
                    if icon_button(
                        ui,
                        if factory { Icon::Restore } else { Icon::Delete },
                        if factory {
                            t("Restaurer l'original")
                        } else {
                            t("Supprimer")
                        },
                        [26., 35.],
                    )
                    .clicked()
                    {
                        self.remove_eq_preset(name);
                    }
                });
            });
        });
    }

    fn remove_eq_preset(&mut self, name: &str) {
        let Some(mut library) = self.eq_library.clone() else {
            return;
        };
        library.presets.remove(name);
        let selected = self.eq_selected.as_deref() == Some(name);
        let restore = if selected { library.get(name) } else { None };
        if let Some(gains) = restore {
            library.last_curve = Some(gains);
        }
        match config::EqLibrary::path().and_then(|path| library.save_at(&path)) {
            Ok(()) => {
                self.eq_library = Some(library);
                if selected {
                    if let Some(gains) = restore {
                        self.profile.eq = gains;
                    } else {
                        self.eq_selected = None;
                    }
                    if restore.is_some() && self.eq_active() {
                        self.apply_eq();
                    }
                }
            }
            Err(e) => self.notice = Some((false, format!("{e:#}"))),
        }
    }

    fn audio_devices(&mut self, ui: &mut egui::Ui) {
        ui.label(t("Sortie casque"));
        endpoint_combo(ui, "sink", &mut self.profile.sink, &self.state.audio.sinks);
        if let Some(name) = self.profile.sink.clone()
            && self.state.audio.default_sink != name
            && ui.button(t("Utiliser cette sortie par défaut")).clicked()
        {
            self.send(Command::Audio(AudioAction::Default {
                name,
                source: false,
            }));
        }
        ui.add_space(10.);
        ui.label(t("Entrée microphone"));
        endpoint_combo(
            ui,
            "source",
            &mut self.profile.source,
            &self.state.audio.sources,
        );
        if let Some(name) = self.profile.source.clone()
            && self.state.audio.default_source != name
            && ui.button(t("Utiliser cette entrée par défaut")).clicked()
        {
            self.send(Command::Audio(AudioAction::Default { name, source: true }));
        }
        ui.add_space(14.);
        egui::CollapsingHeader::new(t("Profils audio disponibles")).show(ui, |ui| {
            ui.label(
                RichText::new(t(
                    "Pour activer le micro, choisissez un profil avec sortie + entrée.",
                ))
                .small()
                .color(MUTED),
            );
            for card in self.state.audio.cards.clone() {
                let selected = self
                    .card_profiles
                    .entry(card.name.clone())
                    .or_insert_with(|| card.active_profile.clone());
                egui::ComboBox::from_id_salt(("card_profile", &card.name))
                    .selected_text(selected.clone())
                    .width(540.)
                    .show_ui(ui, |ui| {
                        for p in &card.profiles {
                            ui.add_enabled_ui(p.available, |ui| {
                                ui.selectable_value(selected, p.name.clone(), &p.description);
                            });
                        }
                    });
                let profile = selected.clone();
                if ui.button(t("Appliquer le profil audio")).clicked() {
                    self.send(Command::Audio(AudioAction::CardProfile {
                        name: card.name,
                        profile,
                    }));
                }
            }
        });
    }

    fn apply_eq(&mut self) {
        if let Some(sink) = self
            .profile
            .sink
            .clone()
            .filter(|s| !s.starts_with("hyperx_control_eq_"))
        {
            self.send(Command::EqEnable {
                sink,
                gains: self.profile.eq,
            });
        }
    }

    fn save_eq_editor(&mut self) -> anyhow::Result<()> {
        let editor = self.eq_editor.as_ref().expect("equalizer editor open");
        let name = editor.name.trim().to_owned();
        let mut library = self
            .eq_library
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Bibliothèque EQ indisponible."))?;
        anyhow::ensure!(
            editor.original_name.as_ref() == Some(&name) || library.get(&name).is_none(),
            "Un préréglage porte déjà ce nom."
        );
        if let Some(original) = &editor.original_name {
            library.presets.remove(original);
        }
        library.presets.insert(name.clone(), editor.gains);
        library.last_curve = Some(editor.gains);
        library.save_at(&config::EqLibrary::path()?)?;
        self.profile.eq = editor.gains;
        self.eq_library = Some(library);
        self.eq_selected = Some(name);
        self.eq_editor = None;
        if self.eq_active() {
            self.apply_eq();
        }
        Ok(())
    }

    fn select_eq(&mut self, name: Option<String>, gains: config::EqGains) {
        if let Some(mut library) = self.eq_library.clone() {
            library.last_curve = Some(gains);
            if let Err(e) = config::EqLibrary::path().and_then(|p| library.save_at(&p)) {
                self.notice = Some((false, format!("{e:#}")));
                return;
            }
            self.eq_library = Some(library);
        }
        self.profile.eq = gains;
        self.eq_selected = name;
        if self.eq_active() {
            self.apply_eq();
        }
    }

    fn audio(&mut self, ui: &mut egui::Ui) {
        let curve_applied = self.state.eq_gains == Some(self.profile.eq)
            && self.state.eq_master == self.profile.sink;
        ui.add_space(22.);
        intro(ui, t("Égaliseur"), "");
        full_card(ui, |ui| {
            control_label(ui, t("SORTIE AUDIO"));
            let outputs: Vec<_> = self
                .state
                .audio
                .sinks
                .iter()
                .filter(|s| !s.name.starts_with("hyperx_control_eq_"))
                .cloned()
                .collect();
            endpoint_combo(ui, "eq_output", &mut self.profile.sink, &outputs);
            ui.add_space(16.);
            let mut active = self.eq_active();
            let available =
                active || (self.state.equalizer_backend.is_some() && self.profile.sink.is_some());
            if control_header(
                ui,
                t("ÉGALISEUR"),
                &mut active,
                available && self.eq_editor.is_none(),
            ) {
                if active {
                    self.apply_eq();
                } else {
                    self.send(Command::EqDisable);
                }
            }
            if self.eq_editor.is_none() {
                control_label(ui, t("PRÉRÉGLAGES"));
                ui.add_space(10.);
                let presets = self
                    .eq_library
                    .as_ref()
                    .map(config::EqLibrary::entries)
                    .unwrap_or_else(|| config::EqLibrary::default().entries());
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(self.profile.eq == [0.; config::EQ_BANDS], t("Neutre"))
                        .clicked()
                    {
                        self.select_eq(None, [0.; config::EQ_BANDS]);
                    }
                    for (name, gains) in presets {
                        let from_capture = config::EqLibrary::is_factory(&name)
                            && !self.eq_library.as_ref().is_some_and(|l| l.presets.contains_key(&name));
                        if ui
                            .selectable_label(
                                self.eq_selected.as_ref() == Some(&name)
                                    && self.profile.eq == gains,
                                &name,
                            )
                            .on_hover_text(if from_capture {
                                t("Courbe relevée des captures NGENUITY · précision visuelle d'environ 0,2 dB.")
                            } else { t("Préréglage personnalisé") })
                            .clicked()
                        {
                            self.select_eq(Some(name), gains);
                        }
                    }
                });
                ui.add_space(14.);
                eq_plot(ui, &self.profile.eq, 200.);
                ui.add_space(12.);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(self.eq_library.is_some(), primary(t("Nouveau préréglage")))
                        .clicked()
                    {
                        self.eq_editor = Some(EqEditor {
                            original_name: None,
                            name: String::new(),
                            gains: self.profile.eq,
                        });
                    }
                    if ui
                        .add_enabled(self.eq_library.is_some(), egui::Button::new(t("Modifier")))
                        .clicked()
                    {
                        self.eq_editor = Some(EqEditor {
                            original_name: self.eq_selected.clone(),
                            name: self.eq_selected.clone().unwrap_or_default(),
                            gains: self.profile.eq,
                        });
                    }
                    let selected_factory = self
                        .eq_selected
                        .as_deref()
                        .is_some_and(config::EqLibrary::is_factory);
                    let removable = self.eq_selected.as_ref().is_some_and(|name| {
                        self.eq_library
                            .as_ref()
                            .is_some_and(|l| l.presets.contains_key(name))
                    });
                    if ui
                        .add_enabled(
                            removable,
                            egui::Button::new(if selected_factory {
                                t("Restaurer l'original")
                            } else {
                                t("Supprimer")
                            }),
                        )
                        .clicked()
                        && let Some(name) = self.eq_selected.clone()
                    {
                        self.remove_eq_preset(&name);
                    }
                    if active && !curve_applied && ui.button(t("Actualiser l'EQ")).clicked() {
                        self.apply_eq();
                    }
                });
            } else {
                let editor = self.eq_editor.as_mut().unwrap();
                ui.horizontal(|ui| {
                    ui.label(t("Nom"));
                    ui.add(
                        egui::TextEdit::singleline(&mut editor.name)
                            .hint_text(t("Nom du préréglage"))
                            .char_limit(80)
                            .desired_width(300.),
                    );
                    if ui.button(t("Réinitialiser")).clicked() {
                        editor.gains = [0.; config::EQ_BANDS];
                    }
                });
                ui.add_space(12.);
                eq_editor_plot(ui, &mut editor.gains, 210.);
                let width = ui.available_width() / config::EQ_BANDS as f32;
                let limit = editor.gains.iter().map(|g| g.abs()).fold(10_f32, f32::max);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    for (i, label) in EQ_LABELS.iter().enumerate() {
                        ui.allocate_ui_with_layout(
                            [width, 52.].into(),
                            Layout::top_down(Align::Center),
                            |ui| {
                                ui.label(RichText::new(t(label)).size(11.).color(MUTED));
                                ui.add(
                                    egui::DragValue::new(&mut editor.gains[i])
                                        .range(-limit..=limit)
                                        .speed(0.1)
                                        .max_decimals(1)
                                        .suffix(" dB"),
                                );
                            },
                        );
                    }
                });
                ui.add_space(18.);
                let (mut done, mut cancel) = (false, false);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel = ui.button(t("Annuler")).clicked();
                    done = ui.add(primary(t("Terminé"))).clicked();
                });
                if done {
                    match self.save_eq_editor() {
                        Ok(()) => self.page = 0,
                        Err(e) => self.notice = Some((false, format!("{e:#}"))),
                    }
                }
                if cancel {
                    self.eq_editor = None;
                    self.page = 0;
                }
            }
            if self.state.equalizer_backend.is_none() {
                ui.label(
                    RichText::new(t("Égaliseur indisponible : consultez les paramètres."))
                        .small()
                        .color(AMBER),
                );
            }
        });
    }

    fn additional_headset_controls(&mut self, ui: &mut egui::Ui) {
        let headset = self.selected_headset().and_then(|selected| {
            self.state
                .headsets
                .iter()
                .find(|h| h.id == selected.id)
                .cloned()
        });
        let height = (ui.available_height() - 48.).max(60.);
        egui::ScrollArea::vertical()
            .id_salt("selected_headset_controls")
            .max_height(height)
            .show(ui, |ui| {
                if let Some(headset) = headset {
                    for option in integrations::HEADSET_OPTIONS {
                        if !headset.capabilities.iter().any(|c| c == option.capability) {
                            continue;
                        }
                        ui.label(t(option.label));
                        ui.horizontal(|ui| {
                            let key = format!("{}:{}", headset.id, option.flag);
                            let value = self.headset_values.entry(key).or_default();
                            ui.add(egui::DragValue::new(value).range(option.min..=option.max));
                            let value = *value;
                            if ui.button(t("Appliquer")).clicked() {
                                self.send(Command::Headset {
                                    device: headset.clone(),
                                    flag: option.flag.into(),
                                    value,
                                });
                            }
                        });
                    }
                }
            });
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            if ui
                .add_sized(
                    [ui.available_width(), 33.],
                    egui::Button::new(t("Périphériques audio")),
                )
                .clicked()
            {
                self.audio_devices_open = true;
            }
        });
    }

    fn profiles(&mut self, ui: &mut egui::Ui) {
        intro(ui, t("Profils"), "");
        full_card(ui, |ui| {
            section(
                ui,
                t("Profil en cours"),
                t(
                    "Charger un profil remplit les réglages à appliquer ; aucun appareil n'est modifié automatiquement.",
                ),
            );
            ui.horizontal(|ui| {
                ui.label(t("Nom"));
                ui.add(egui::TextEdit::singleline(&mut self.profile.name).desired_width(300.));
            });
            ui.add_space(10.);
            ui.label(t("Fichier d'import / export"));
            ui.add(egui::TextEdit::singleline(&mut self.profile_path).desired_width(f32::INFINITY));
            ui.add_space(12.);
            ui.horizontal_wrapped(|ui| {
                if action(ui, t("Enregistrer / exporter")).clicked() { self.local_result(self.profile.save(&PathBuf::from(&self.profile_path)), t("Profil enregistré.")); }
                if ui.button(t("Charger / importer")).clicked() {
                    match Profile::load(&PathBuf::from(&self.profile_path)) {
                        Ok(p) => { self.profile = p; self.eq_selected = None; self.eq_editor = None; self.notice = Some((true, t("Profil chargé dans l'éditeur. Appliquez les réglages souhaités dans chaque onglet.").into())); }
                        Err(e) => self.notice = Some((false, format!("{e:#}"))),
                    }
                }
                if ui.button(t("Nouveau profil")).clicked() { self.profile = Profile::default(); self.eq_selected = None; self.eq_editor = None; }
            });
            ui.add_space(20.);
            section(
                ui,
                t("Appliquer les volumes du profil"),
                t(
                    "Affecte uniquement les volumes de la sortie et du micro enregistrés dans ce profil.",
                ),
            );
            if action(ui, t("Appliquer les volumes audio")).clicked() {
                self.send(Command::Audio(AudioAction::Profile(self.profile.clone())));
            }
            ui.add_space(12.);
            ui.label(RichText::new(t("Appliquez les réglages du casque et l’égaliseur dans leurs onglets respectifs.")).small().color(MUTED));
        });
        ui.add_space(14.);
        full_card(ui, |ui| {
            section(
                ui,
                t("Profils enregistrés"),
                t("Dossier de configuration de votre session Linux."),
            );
            if let Ok(dir) = config::config_dir() {
                ui.label(
                    RichText::new(dir.display().to_string())
                        .small()
                        .color(MUTED),
                );
                let mut paths: Vec<_> = std::fs::read_dir(dir.join("profiles"))
                    .into_iter()
                    .flatten()
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|s| s == "json"))
                    .collect();
                paths.sort();
                if paths.is_empty() {
                    ui.label(t("Aucun profil enregistré pour le moment."));
                }
                for path in paths {
                    if ui
                        .button(path.file_name().unwrap_or_default().to_string_lossy())
                        .clicked()
                    {
                        self.profile_path = path.display().to_string();
                    }
                }
            }
        });
    }

    fn compatibility(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button(t("Actualiser")).clicked() {
                self.send(Command::Refresh);
            }
        });
        ui.add_space(15.);
        full_card(ui, |ui| {
            section(ui, t("Langue"), "");
            language_options(ui, &mut self.language_choice);
            if action(ui, t("Enregistrer")).clicked() {
                match i18n::save(self.language_choice) {
                    Ok(()) => {
                        i18n::set_language(self.language_choice);
                        self.logs.clear();
                        self.notice = Some((true, t("Langue enregistrée.").into()));
                    }
                    Err(error) => self.notice = Some((false, error.to_string())),
                }
            }
        });
        ui.add_space(20.);
        full_card(ui, |ui| {
            section(
                ui,
                t("Batterie faible"),
                t("Notifications pendant que l’application est ouverte, même réduite."),
            );
            ui.checkbox(
                &mut self.notification_settings.enabled,
                t("Activer les notifications"),
            );
            ui.add(
                egui::Slider::new(&mut self.notification_settings.threshold, 6..=30)
                    .text(t("Premier seuil (%)")),
            );
            ui.label(RichText::new(t("Rappels à 5 % et 2 %. Aucune alerte en charge. Le temps restant est estimé après au moins 3 % de décharge observée sur 30 minutes.")).small().color(MUTED));
            ui.horizontal(|ui| {
                if action(ui, t("Enregistrer")).clicked() {
                    self.send(Command::Notifications(self.notification_settings.clone()));
                }
                if ui.button(t("Tester la notification")).clicked() {
                    self.send(Command::TestNotification);
                }
            });
            if let Some(error) = &self.state.notification_error {
                message(ui, error, AMBER);
            }
        });
        ui.add_space(20.);
        intro(
            ui,
            t("Compatibilité des casques"),
            t("Le support dépend du modèle, du firmware et des services installés."),
        );
        if action(ui, t("Rechercher les casques")).clicked() {
            self.send(Command::Extras);
        }
        ui.add_space(14.);
        full_card(ui, |ui| {
            section(
                ui,
                t("Services de cette machine"),
                t("L'application fonctionne sans service obligatoire pour les réglages natifs."),
            );
            for (name, ready, desc) in [
                (
                    t("Réglages du casque"),
                    self.state.native.iter().any(|n| n.status.is_some()),
                    t("Cloud Alpha Wireless HP · batterie, retour micro, veille, annonces"),
                ),
                (
                    "PipeWire / PulseAudio",
                    self.state.has_pactl && self.state.audio_error.is_none(),
                    t("Volumes, sourdine et périphériques par défaut via pactl"),
                ),
                (
                    t("Égaliseur"),
                    self.state.equalizer_backend.is_some(),
                    t("Égaliseur logiciel 10 bandes · PipeWire ou LADSPA"),
                ),
                (
                    "HeadsetControl",
                    self.state.has_headsetcontrol,
                    t("Fonctions selon les capacités du casque"),
                ),
            ] {
                ui.horizontal_wrapped(|ui| {
                    badge(
                        ui,
                        if ready {
                            t("DISPONIBLE")
                        } else {
                            t("À VÉRIFIER")
                        },
                        if ready { GREEN } else { AMBER },
                    );
                    ui.strong(name);
                });
                ui.label(RichText::new(desc).small().color(MUTED));
                ui.add_space(12.);
            }
        });
        ui.add_space(14.);
        full_card(ui, |ui| {
            section(
                ui,
                t("Fonctions actuellement indisponibles"),
                t("Cette version ne remplace pas toutes les fonctions propriétaires de NGENUITY."),
            );
            for text in [
                t("DTS Headphone:X et DSP propriétaires HyperX."),
                t("Mise à jour des firmwares et appairage forcé des dongles."),
                t("Fonctions des modèles non reconnus par les pilotes installés."),
                t("Bluetooth : commandes uniquement si le pilote du modèle les expose."),
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(MUTED, "•");
                    ui.label(text);
                });
            }
        });
        ui.add_space(14.);
        egui::CollapsingHeader::new(t("Détails techniques")).default_open(false).show(ui, |ui| {
            if let Some(e) = &self.state.hid_error { message(ui, e, AMBER); }
            for d in &self.state.devices {
                ui.monospace(format!("{:04x}:{:04x}  {}  interface {}  usage {:04x}:{:04x}", d.vendor_id, d.product_id, d.path, d.interface, d.usage_page, d.usage));
                ui.label(RichText::new(&d.name).small().color(MUTED));
            }
            ui.add_space(12.); ui.small(t("Accès refusé ? Installez la règle udev fournie, rechargez les règles puis rebranchez le dongle. L'interface graphique se lance avec votre utilisateur habituel."));
                ui.hyperlink_to(t("Casques pris en charge par HeadsetControl"), "https://github.com/Sapd/HeadsetControl#supported-devices");
        });
        egui::CollapsingHeader::new(t("Journal de cette session")).show(ui, |ui| {
            for line in self.logs.iter().rev() {
                ui.label(i18n::message(line));
            }
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.choosing_language {
            self.title_bar(ctx);
            self.language_screen(ctx);
            window_resize(ctx);
            self.capture(ctx);
            ctx.request_repaint_after(Duration::from_millis(200));
            return;
        }
        self.receive();
        self.sidebar(ctx);
        self.title_bar(ctx);
        self.toolbar(ctx);
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG))
            .show(ctx, |ui| {
                if let Some((ok, notice)) = &self.notice.clone()
                    && (!ok || self.page != 0)
                {
                    Frame::new()
                        .fill(CARD)
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(i18n::message(notice)).color(if *ok {
                                    MUTED
                                } else {
                                    AMBER
                                }));
                                if icon_button(ui, Icon::Close, t("Fermer"), [22., 22.]).clicked() {
                                    self.notice = None;
                                }
                            });
                        });
                }
                if self.page == 0 {
                    ui.add_enabled_ui(!self.busy, |ui| self.overview(ui, None));
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt(("page", self.page))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            Frame::new().inner_margin(Margin::same(18)).show(ui, |ui| {
                                ui.add_enabled_ui(!self.busy, |ui| match self.page {
                                    1 => self.audio(ui),
                                    3 => self.profiles(ui),
                                    _ => self.compatibility(ui),
                                });
                            });
                        });
                }
            });
        if self.audio_devices_open {
            let mut open = true;
            egui::Window::new(t("Périphériques audio"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(590.)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(ctx.content_rect().height() - 150.)
                        .show(ui, |ui| {
                            ui.add_enabled_ui(!self.busy, |ui| self.audio_devices(ui));
                        });
                });
            self.audio_devices_open = open;
        }
        window_resize(ctx);
        self.capture(ctx);
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

impl App {
    fn capture(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.screenshot.clone() {
            if !self.screenshot_requested
                && (self.initialized || self.choosing_language)
                && self.start.elapsed() > Duration::from_millis(800)
            {
                self.screenshot_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            let captured = ctx.input(|i| {
                i.events.iter().find_map(|event| {
                    if let egui::Event::Screenshot { image, .. } = event {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            });
            if let Some(image) = captured {
                let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                if let Err(e) = image::save_buffer(
                    &path,
                    &pixels,
                    image.size[0] as u32,
                    image.size[1] as u32,
                    image::ColorType::Rgba8,
                ) {
                    eprintln!("Capture impossible : {e}");
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

fn theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.panel_fill = PANEL;
    style.visuals.window_fill = CARD;
    style.visuals.extreme_bg_color = BG;
    style.visuals.faint_bg_color = PANEL;
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.selection.bg_fill = ACCENT;
    style.visuals.selection.stroke = Stroke::new(1_f32, TEXT);
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, BORDER);
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(46, 46, 46);
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1_f32, BORDER);
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1_f32, ACCENT);
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(66, 66, 66);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, MUTED);
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1_f32, ACCENT);
    style.visuals.widgets.active.bg_fill = Color32::from_gray(80);
    style.visuals.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.25 };
    style.spacing.item_spacing = Vec2::new(10., 8.);
    style.spacing.button_padding = Vec2::new(12., 7.);
    style.visuals.slider_trailing_fill = true;
    style.spacing.slider_rail_height = 2.;
    style.spacing.slider_width = 180.;
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.));
    ctx.set_style(style);
}
fn language_options(ui: &mut egui::Ui, language: &mut Language) {
    ui.horizontal(|ui| {
        ui.radio_value(language, Language::French, "Français");
        ui.add_space(16.);
        ui.radio_value(language, Language::English, "English");
    });
}

fn card() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1_f32, BORDER))
        .corner_radius(0)
        .inner_margin(Margin::same(18))
}
fn full_card<R>(
    ui: &mut egui::Ui,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        body(ui)
    })
}
fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
        .fill(Color32::from_gray(74))
        .corner_radius(0)
}
fn action(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(primary(text))
}
fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    Frame::new()
        .fill(color.gamma_multiply(0.12))
        .corner_radius(5)
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.).strong().color(color));
        });
}
fn intro(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(29.).strong());
    if !subtitle.is_empty() {
        ui.add_space(4.);
        ui.label(RichText::new(subtitle).size(13.).color(MUTED));
    }
    ui.add_space(22.);
}
fn section(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(17.).strong());
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).small().color(MUTED));
    }
    ui.add_space(12.);
}
fn message(ui: &mut egui::Ui, text: &str, color: Color32) {
    Frame::new()
        .fill(color.gamma_multiply(0.08))
        .stroke(Stroke::new(1_f32, color.gamma_multiply(0.35)))
        .corner_radius(8)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 1.).max(0.));
            ui.label(RichText::new(i18n::message(text)).size(12.).color(color));
        });
}
fn sleep_label(minutes: u8) -> String {
    if minutes == 0 {
        t("Désactivée").into()
    } else {
        format!("{minutes} minutes")
    }
}
fn endpoint_combo(
    ui: &mut egui::Ui,
    id: &str,
    selected: &mut Option<String>,
    endpoints: &[Endpoint],
) {
    let label = endpoints
        .iter()
        .find(|e| Some(&e.name) == selected.as_ref())
        .map(|e| e.description.as_str())
        .unwrap_or(if selected.is_some() {
            t("Périphérique enregistré indisponible")
        } else {
            t("Sélectionner un périphérique")
        });
    egui::ComboBox::from_id_salt(id)
        .selected_text(label)
        .width(540.)
        .show_ui(ui, |ui| {
            for e in endpoints {
                ui.selectable_value(selected, Some(e.name.clone()), &e.description);
            }
        });
}

fn control_label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(13.).color(TEXT));
}

fn toggle(ui: &mut egui::Ui, value: &mut bool) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size([44., 20.].into(), egui::Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    let color = if ui.is_enabled() {
        TEXT
    } else {
        MUTED.gamma_multiply(0.4)
    };
    ui.painter().rect_filled(
        rect.shrink(1.),
        10,
        if *value {
            Color32::from_gray(76)
        } else {
            Color32::TRANSPARENT
        },
    );
    if !*value {
        ui.painter().rect_stroke(
            rect.shrink(1.),
            10,
            Stroke::new(1.5_f32, color),
            egui::StrokeKind::Inside,
        );
    }
    let x = if *value {
        rect.right() - 10.
    } else {
        rect.left() + 10.
    };
    ui.painter()
        .circle_filled(egui::pos2(x, rect.center().y), 5., color);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *value, "")
    });
    response
}

fn control_header(ui: &mut egui::Ui, title: &str, value: &mut bool, enabled: bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        control_label(ui, title);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = ui
                .add_enabled_ui(enabled, |ui| toggle(ui, value).changed())
                .inner;
        });
    });
    ui.add_space(12.);
    changed
}

fn level_slider(ui: &mut egui::Ui, value: &mut u8, maximum: u8, suffix: &str) -> bool {
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = ui.available_width();
        ui.spacing_mut().interact_size.y = 25.;
        ui.visuals_mut().handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.32 };
        ui.visuals_mut().widgets.inactive.bg_fill = Color32::from_gray(83);
        ui.visuals_mut().widgets.hovered.bg_fill = Color32::from_gray(136);
        ui.visuals_mut().widgets.active.bg_fill = Color32::from_gray(183);
        let response = ui.add(egui::Slider::new(value, 0..=maximum).show_value(false));
        let apply = response.drag_stopped() || (response.changed() && !response.dragged());
        response.on_hover_text(format!(
            "{value}{suffix} · {}",
            t("Relâchez le curseur pour appliquer.")
        ));
        apply
    })
    .inner
}

fn battery_indicator(ui: &mut egui::Ui, level: Option<u8>, charging: bool, remaining: Option<u64>) {
    let (rect, response) = ui.allocate_exact_size([58., 51.].into(), egui::Sense::hover());
    let body =
        egui::Rect::from_center_size(rect.center_top() + egui::vec2(0., 17.), [28., 12.].into());
    ui.painter()
        .rect_stroke(body, 0, Stroke::new(1_f32, MUTED), egui::StrokeKind::Inside);
    ui.painter().rect_filled(
        egui::Rect::from_center_size(
            egui::pos2(body.right() + 1., body.center().y),
            [2., 6.].into(),
        ),
        0,
        MUTED,
    );
    if let Some(level) = level {
        let mut fill = body.shrink(2.);
        fill.max.x = fill.min.x + fill.width() * f32::from(level) / 100.;
        ui.painter().rect_filled(fill, 0, MUTED);
    }
    ui.painter().text(
        rect.center_bottom() - egui::vec2(0., 3.),
        egui::Align2::CENTER_BOTTOM,
        level.map(|v| format!("{v}%")).unwrap_or("—".into()),
        FontId::proportional(11.),
        MUTED,
    );
    let mut detail = level
        .map(|v| format!("{v} %{}", if charging { t(" · en charge") } else { "" }))
        .unwrap_or("—".into());
    if !charging && let Some(minutes) = remaining {
        detail.push_str(&format!(" · {}", notifications::duration_label(minutes)));
    }
    response.on_hover_text(detail);
}

fn eq_plot(ui: &mut egui::Ui, gains: &config::EqGains, height: f32) {
    let mut preview = *gains;
    eq_graph(ui, &mut preview, height, false);
}

fn eq_editor_plot(ui: &mut egui::Ui, gains: &mut config::EqGains, height: f32) {
    eq_graph(ui, gains, height, true);
}

fn eq_graph(ui: &mut egui::Ui, gains: &mut config::EqGains, height: f32, editing: bool) {
    let (rect, _) =
        ui.allocate_exact_size([ui.available_width(), height].into(), egui::Sense::hover());
    let area = rect.shrink2([28., 24.].into());
    let painter = ui.painter_at(rect);
    // The supplied NGENUITY editor uses +/-10 dB. Keep a wider scale only when
    // displaying an older imported curve so its values are never silently lost.
    let limit = gains.iter().map(|g| g.abs()).fold(10_f32, f32::max);
    for i in 0..=4 {
        let y = area.top() + area.height() * i as f32 / 4.;
        painter.line_segment(
            [egui::pos2(area.left(), y), egui::pos2(area.right(), y)],
            Stroke::new(
                1_f32,
                if i == 2 {
                    BORDER
                } else {
                    Color32::from_rgb(44, 46, 47)
                },
            ),
        );
    }
    let mut points = Vec::new();
    for (i, gain) in gains.iter_mut().enumerate() {
        let x = area.left() + area.width() * i as f32 / (config::EQ_BANDS - 1) as f32;
        if editing {
            let response = ui.interact(
                egui::Rect::from_center_size(
                    egui::pos2(x, area.center().y),
                    [26., area.height()].into(),
                ),
                ui.id().with(("eq_band", i)),
                egui::Sense::click_and_drag(),
            );
            if (response.dragged() || response.clicked())
                && let Some(pointer) = response.interact_pointer_pos()
            {
                *gain = ((area.center().y - pointer.y) * (2. * limit) / area.height() * 10.)
                    .round()
                    .clamp(-10. * limit, 10. * limit)
                    / 10.;
            }
            if response.double_clicked() {
                *gain = 0.;
            }
            if response.has_focus() {
                let delta = ui.input(|input| {
                    let step = if input.modifiers.shift { 1. } else { 0.1 };
                    if input.key_pressed(egui::Key::ArrowUp) {
                        step
                    } else if input.key_pressed(egui::Key::ArrowDown) {
                        -step
                    } else {
                        0.
                    }
                });
                *gain = (*gain + delta).clamp(-limit, limit);
            }
            response.on_hover_text(format!("{} · {:+.1} dB", t(EQ_LABELS[i]), gain));
        }
        painter.line_segment(
            [egui::pos2(x, area.top()), egui::pos2(x, area.bottom())],
            Stroke::new(0.5_f32, Color32::from_rgb(40, 42, 43)),
        );
        points.push(egui::pos2(
            x,
            area.center().y - *gain / limit * area.height() / 2.,
        ));
        if area.width() > 500. && !editing {
            painter.text(
                egui::pos2(x, rect.bottom()),
                egui::Align2::CENTER_BOTTOM,
                t(EQ_LABELS[i]),
                FontId::proportional(10.),
                MUTED,
            );
        }
    }
    // Monotone cubic interpolation gives the rounded NGENUITY curve without
    // introducing peaks beyond the neighbouring band values.
    let slopes: Vec<_> = gains.windows(2).map(|p| p[1] - p[0]).collect();
    let mut tangent = [0.; config::EQ_BANDS];
    for i in 1..config::EQ_BANDS - 1 {
        if slopes[i - 1] * slopes[i] > 0. {
            tangent[i] = 2. * slopes[i - 1] * slopes[i] / (slopes[i - 1] + slopes[i]);
        }
    }
    let mut curve = Vec::new();
    for i in 0..config::EQ_BANDS - 1 {
        for step in 0..24 {
            let t = step as f32 / 24.;
            let t2 = t * t;
            let t3 = t2 * t;
            let gain = (2. * t3 - 3. * t2 + 1.) * gains[i]
                + (t3 - 2. * t2 + t) * tangent[i]
                + (-2. * t3 + 3. * t2) * gains[i + 1]
                + (t3 - t2) * tangent[i + 1];
            curve.push(egui::pos2(
                points[i].x + t * (points[i + 1].x - points[i].x),
                area.center().y - gain / limit * area.height() / 2.,
            ));
        }
    }
    curve.push(*points.last().unwrap());
    painter.add(egui::Shape::line(curve, Stroke::new(1.5_f32, ACCENT)));
    if editing || area.width() > 500. {
        for point in points {
            painter.circle_filled(point, 5., TEXT);
            painter.circle_stroke(point, 5., Stroke::new(1.5_f32, ACCENT));
        }
    }
    for (label, y) in [
        (format!("+{limit:.0} dB"), area.top()),
        ("0".into(), area.center().y),
        (format!("−{limit:.0} dB"), area.bottom()),
    ] {
        painter.text(
            egui::pos2(rect.left(), y),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(9.),
            MUTED,
        );
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Headset,
    Settings,
    Presets,
    Speaker,
    Plus,
    Edit,
    Copy,
    Delete,
    Restore,
    Minimize,
    Maximize,
    Close,
}

fn draw_icon(painter: &egui::Painter, center: egui::Pos2, icon: Icon, color: Color32) {
    let stroke = Stroke::new(1.2_f32, color);
    let p = |x: f32, y: f32| center + egui::vec2(x, y);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([p(a.0, a.1), p(b.0, b.1)], stroke);
    };
    match icon {
        Icon::Headset => {
            let arc: Vec<_> = (0..=16)
                .map(|i| {
                    let a = std::f32::consts::PI + i as f32 * std::f32::consts::PI / 16.;
                    p(a.cos() * 7., a.sin() * 8.)
                })
                .collect();
            painter.add(egui::Shape::line(arc, stroke));
            for x in [-7., 7.] {
                painter.rect_stroke(
                    egui::Rect::from_center_size(p(x, 3.), [4., 7.].into()),
                    2,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
            line((7., 6.), (4., 9.));
            line((4., 9.), (1., 9.));
        }
        Icon::Settings => {
            painter.circle_stroke(center, 6., stroke);
            painter.circle_stroke(center, 2., stroke);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.;
                line((a.cos() * 6., a.sin() * 6.), (a.cos() * 9., a.sin() * 9.));
            }
        }
        Icon::Presets => {
            for (y, x) in [(-6., -3.), (0., 4.), (6., -1.)] {
                line((-9., y), (9., y));
                painter.circle_filled(p(x, y), 2.5, color);
            }
        }
        Icon::Speaker => {
            painter.add(egui::Shape::closed_line(
                vec![
                    p(-7., -3.),
                    p(-3., -3.),
                    p(2., -7.),
                    p(2., 7.),
                    p(-3., 3.),
                    p(-7., 3.),
                ],
                stroke,
            ));
            for r in [5_f32, 8.] {
                let arc: Vec<_> = (0..=8)
                    .map(|i| {
                        let a = -0.8 + i as f32 * 0.2;
                        p(2. + a.cos() * r, a.sin() * r)
                    })
                    .collect();
                painter.add(egui::Shape::line(arc, stroke));
            }
        }
        Icon::Plus => {
            line((-8., 0.), (8., 0.));
            line((0., -8.), (0., 8.));
        }
        Icon::Edit => {
            painter.add(egui::Shape::closed_line(
                vec![p(-7., 7.), p(-5., 1.), p(4., -8.), p(8., -4.), p(-1., 5.)],
                stroke,
            ));
            line((2., -6.), (6., -2.));
        }
        Icon::Copy => {
            for (x, y) in [(-3., -3.), (1., 1.)] {
                painter.rect_stroke(
                    egui::Rect::from_center_size(p(x, y), [10., 13.].into()),
                    0,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        Icon::Delete => {
            line((-7., -5.), (7., -5.));
            line((-3., -8.), (3., -8.));
            painter.rect_stroke(
                egui::Rect::from_min_max(p(-5., -4.), p(5., 8.)),
                0,
                stroke,
                egui::StrokeKind::Inside,
            );
            line((-2., -1.), (-2., 5.));
            line((2., -1.), (2., 5.));
        }
        Icon::Restore => {
            let arc: Vec<_> = (0..=20)
                .map(|i| {
                    let a = -2.8 + i as f32 * 0.25;
                    p(a.cos() * 7., a.sin() * 7.)
                })
                .collect();
            painter.add(egui::Shape::line(arc, stroke));
            line((-7., -7.), (-7., -1.));
            line((-7., -1.), (-1., -1.));
        }
        Icon::Minimize => line((-5., 0.), (5., 0.)),
        Icon::Maximize => {
            painter.rect_stroke(
                egui::Rect::from_center_size(center, [9., 9.].into()),
                0,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        Icon::Close => {
            line((-5., -5.), (5., 5.));
            line((-5., 5.), (5., -5.));
        }
    }
}

fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str, size: [f32; 2]) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size.into(), egui::Sense::click());
    if response.hovered() && ui.is_enabled() {
        ui.painter()
            .rect_filled(rect.shrink(2.), 0, Color32::from_gray(65));
    }
    draw_icon(
        ui.painter(),
        rect.center(),
        icon,
        if ui.is_enabled() {
            TEXT
        } else {
            MUTED.gamma_multiply(0.35)
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    response.on_hover_text(label)
}

fn nav_row(ui: &mut egui::Ui, icon: Icon, label: &str, selected: bool) -> egui::Response {
    line_button(ui, icon, label, selected, [ui.available_width(), 35.])
}

fn line_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    selected: bool,
    size: [f32; 2],
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size.into(), egui::Sense::click());
    let painter = ui.painter_at(rect);
    if selected || response.hovered() {
        painter.rect_filled(rect, 0, Color32::from_gray(if selected { 56 } else { 43 }));
    }
    draw_icon(
        &painter,
        rect.left_center() + egui::vec2(16., 0.),
        icon,
        TEXT,
    );
    painter.text(
        rect.left_center() + egui::vec2(38., 0.),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        TEXT,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    response
}

fn toolbar_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size([64., 51.].into(), egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 0, Color32::from_gray(43));
    }
    draw_icon(
        ui.painter(),
        rect.center_top() + egui::vec2(0., 17.),
        icon,
        MUTED,
    );
    ui.painter().text(
        rect.center_bottom() - egui::vec2(0., 3.),
        egui::Align2::CENTER_BOTTOM,
        label,
        FontId::proportional(11.),
        MUTED,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    response.on_hover_text(label)
}

fn window_resize(ctx: &egui::Context) {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let r = ctx.content_rect();
    let edge = 4.;
    let corner = 10.;
    use egui::{CursorIcon as C, ResizeDirection as D};
    let handles = [
        (
            egui::Rect::from_min_size(r.min, [corner, corner].into()),
            D::NorthWest,
            C::ResizeNwSe,
        ),
        (
            egui::Rect::from_min_size(
                r.right_top() - egui::vec2(corner, 0.),
                [corner, corner].into(),
            ),
            D::NorthEast,
            C::ResizeNeSw,
        ),
        (
            egui::Rect::from_min_size(
                r.left_bottom() - egui::vec2(0., corner),
                [corner, corner].into(),
            ),
            D::SouthWest,
            C::ResizeNeSw,
        ),
        (
            egui::Rect::from_min_size(r.max - egui::vec2(corner, corner), [corner, corner].into()),
            D::SouthEast,
            C::ResizeNwSe,
        ),
        (
            egui::Rect::from_min_size(
                r.min + egui::vec2(corner, 0.),
                [r.width() - 2. * corner, edge].into(),
            ),
            D::North,
            C::ResizeVertical,
        ),
        (
            egui::Rect::from_min_size(
                r.left_bottom() + egui::vec2(corner, -edge),
                [r.width() - 2. * corner, edge].into(),
            ),
            D::South,
            C::ResizeVertical,
        ),
        (
            egui::Rect::from_min_size(
                r.min + egui::vec2(0., corner),
                [edge, r.height() - 2. * corner].into(),
            ),
            D::West,
            C::ResizeHorizontal,
        ),
        (
            egui::Rect::from_min_size(
                r.right_top() + egui::vec2(-edge, corner),
                [edge, r.height() - 2. * corner].into(),
            ),
            D::East,
            C::ResizeHorizontal,
        ),
    ];
    for (i, (rect, direction, cursor)) in handles.into_iter().enumerate() {
        egui::Area::new(egui::Id::new(("resize", i)))
            .order(egui::Order::Foreground)
            .movable(false)
            .constrain(false)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                let (_, response) = ui.allocate_exact_size(rect.size(), egui::Sense::drag());
                if response.on_hover_cursor(cursor).drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
                }
            });
    }
}

#[cfg(feature = "dev-preview")]
mod preview;
#[cfg(feature = "dev-preview")]
pub use preview::run_preview;
