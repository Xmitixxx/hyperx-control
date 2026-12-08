use super::*;
use anyhow::{Context, Result, ensure};
use std::path::Path;

const APP_ICON: &[u8] = include_bytes!("../../packaging/icons/hyperx-control-dev.png");

const MODELS: &[&str] = &[
    "Cloud III",
    "Cloud III Wireless",
    "Cloud III S Wireless",
    "Cloud Alpha 2 Wireless",
    "Cloud Alpha Air",
    "Cloud Alpha Wireless",
    "Cloud Alpha S",
    "Cloud Flight 2 Wireless",
    "Cloud Flight S",
    "Cloud II Wireless",
    "Cloud II Wireless DTS",
    "Cloud II Core Wireless",
    "Cloud Stinger S",
    "Cloud Stinger 2 Wireless",
    "Cloud Stinger Core + 7.1",
    "Cloud Stinger Core Wireless + 7.1",
    "CloudX Stinger 3 Wireless",
    "Cloud MIX Buds",
];

pub fn run_preview(
    model: String,
    image: Option<PathBuf>,
    screenshot: Option<PathBuf>,
) -> eframe::Result {
    let title = "HyperX Control — Développement";
    let icon = eframe::icon_data::from_png_bytes(APP_ICON)
        .expect("the embedded development icon must be a valid PNG");
    eframe::run_native(
        title,
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_app_id("hyperx-control-dev")
                .with_icon(icon)
                .with_inner_size([1220., 709.])
                .with_min_inner_size([980., 680.]),
            ..Default::default()
        },
        Box::new(move |cc| {
            theme(&cc.egui_ctx);
            let mut app = App::blank(screenshot, 0);
            app.initialized = true;
            let mut preview = Preview {
                app,
                connected: true,
                model,
                image_path: String::new(),
                image: None,
                error: None,
            };
            if let Some(path) = image {
                preview.load_image(&cc.egui_ctx, &path);
            }
            Ok(Box::new(preview))
        }),
    )
}

struct Preview {
    app: App,
    connected: bool,
    model: String,
    image_path: String,
    image: Option<egui::TextureHandle>,
    error: Option<String>,
}

fn decode(path: &Path) -> Result<image::RgbaImage> {
    let file = std::fs::File::open(path)?;
    ensure!(
        file.metadata()?.len() <= 20 * 1024 * 1024,
        "Image limitée à 20 Mio."
    );
    let mut reader =
        image::ImageReader::new(std::io::BufReader::new(file)).with_guessed_format()?;
    ensure!(
        matches!(
            reader.format(),
            Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
        ),
        "Choisis une image PNG ou JPEG."
    );
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(80 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader
        .decode()
        .context("Impossible de lire l’image")?
        .into_rgba8())
}

impl Preview {
    fn load_image(&mut self, ctx: &egui::Context, path: &Path) {
        self.image_path = path.to_string_lossy().into_owned();
        match decode(path) {
            Ok(rgba) => {
                self.image = Some(ctx.load_texture(
                    "preview_custom_photo",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    ),
                    egui::TextureOptions::LINEAR,
                ));
                self.error = None;
            }
            Err(error) => self.error = Some(format!("{error:#}")),
        }
    }
}

impl eframe::App for Preview {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(path) = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .find_map(|file| file.path.clone())
        }) {
            self.load_image(ctx, &path);
        }
        egui::SidePanel::left("preview_settings")
            .exact_width(255.)
            .resizable(false)
            .frame(Frame::new().fill(PANEL).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                ui.label(RichText::new("DÉVELOPPEMENT").color(AMBER).strong());
                ui.checkbox(&mut self.connected, "Casque connecté");
                egui::ComboBox::from_id_salt("preview_model")
                    .selected_text("Choisir un modèle")
                    .show_ui(ui, |ui| {
                        for model in MODELS {
                            if ui
                                .selectable_label(self.model == format!("HyperX {model}"), *model)
                                .clicked()
                            {
                                self.model = format!("HyperX {model}");
                                self.image = None;
                                self.image_path.clear();
                                self.error = None;
                                self.connected = true;
                            }
                        }
                    });
                ui.label("Nom détecté");
                ui.add(egui::TextEdit::singleline(&mut self.model).char_limit(120));
                ui.separator();
                ui.label("Image personnalisée");
                ui.label(RichText::new("Dépose un fichier PNG ou JPEG dans la fenêtre.").small());
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.image_path).hint_text("Chemin de l’image"),
                );
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Charger l’image").clicked() || enter {
                    let path = PathBuf::from(self.image_path.trim());
                    self.load_image(ctx, &path);
                }
                if ui.button("Reprendre l’image du catalogue").clicked() {
                    self.image = None;
                    self.image_path.clear();
                    self.error = None;
                }
                if let Some(error) = &self.error {
                    ui.colored_label(AMBER, error);
                }
            });
        self.app.headsets.clear();
        let name = self.model.trim();
        if self.connected && !name.is_empty() {
            self.app.headsets.push(inventory::Headset {
                id: "preview".into(),
                name: name.into(),
                native_index: None,
                sink: None,
                source: None,
            });
        }
        egui::TopBottomPanel::top("preview_title")
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(12)))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(if self.app.headsets.is_empty() {
                        "Audio"
                    } else {
                        name
                    })
                    .size(20.),
                );
            });
        let custom = self.app.selected_headset().and(self.image.as_ref());
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG))
            .show(ctx, |ui| {
                self.app.overview(ui, custom);
            });
        self.app.capture(ctx);
        if self.app.screenshot.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}
