use eframe::egui::{self, Color32, FontFamily, FontId, TextStyle};
use std::collections::HashMap;
pub const ACCENT: Color32 = Color32::from_rgb(128, 210, 191);
pub const SELECTED: Color32 = Color32::from_rgb(39, 62, 58);
pub const BG: Color32 = Color32::from_rgb(16, 16, 16);
pub const PANEL: Color32 = Color32::from_rgb(27, 27, 27);
pub const LOW: Color32 = Color32::from_rgb(20, 20, 20);
pub const BORDER: Color32 = Color32::from_rgb(51, 51, 51);
pub const TEXT: Color32 = Color32::from_rgb(232, 232, 232);
pub const MUTED: Color32 = Color32::from_rgb(156, 156, 156);
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        (
            "inter",
            include_bytes!("../../resources/fonts/inter/Inter[opsz,wght].ttf").as_slice(),
        ),
        (
            "noto",
            include_bytes!("../../resources/fonts/notosanstc/NotoSansTC[wght].ttf").as_slice(),
        ),
    ] {
        for (suffix, weight) in [("", 400.0), ("-bold", 650.0)] {
            let data = egui::FontData::from_static(bytes).tweak(egui::epaint::text::FontTweak {
                coords: egui::epaint::text::VariationCoords::new([(b"wght", weight)]),
                ..Default::default()
            });
            fonts
                .font_data
                .insert(format!("{name}{suffix}"), data.into());
        }
    }
    fonts.families.insert(
        FontFamily::Proportional,
        vec!["inter".into(), "noto".into()],
    );
    fonts.families.insert(
        FontFamily::Name("bold".into()),
        vec!["inter-bold".into(), "noto-bold".into()],
    );
    ctx.set_fonts(fonts);
    let mut style = (*ctx.global_style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.panel_fill = PANEL;
    style.visuals.window_fill = PANEL;
    style.visuals.extreme_bg_color = BG;
    style.visuals.faint_bg_color = LOW;
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.selection.bg_fill = SELECTED;
    style.visuals.selection.stroke = egui::Stroke::new(1.0, ACCENT);
    style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, BORDER);
    style.visuals.widgets.inactive.bg_fill = Color32::from_gray(37);
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_gray(37);
    style.visuals.widgets.hovered.bg_fill = Color32::from_gray(48);
    style.visuals.widgets.active.bg_fill = Color32::from_gray(65);
    style.spacing.item_spacing = egui::vec2(8.0, 10.0);
    style.spacing.button_padding = egui::vec2(10.0, 7.0);
    style.spacing.interact_size.y = 28.0;
    style.text_styles = std::collections::BTreeMap::from([
        (TextStyle::Body, FontId::proportional(12.0)),
        (TextStyle::Button, FontId::proportional(12.0)),
        (TextStyle::Small, FontId::proportional(10.0)),
        (TextStyle::Heading, bold(23.0)),
        (TextStyle::Monospace, FontId::monospace(11.0)),
    ]);
    ctx.set_global_style(style);
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn panel() -> egui::Frame {
    egui::Frame::new().fill(PANEL).inner_margin(0)
}
pub fn text(ui: &mut egui::Ui, s: impl Into<String>, size: f32, color: Color32) {
    ui.label(egui::RichText::new(s).size(size).color(color));
}
pub fn primary(ui: &mut egui::Ui, s: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(s).color(BG).font(bold(12.0)))
            .fill(Color32::from_gray(245))
            .min_size(egui::vec2(100.0, 36.0)),
    )
}
pub fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(egui::RichText::new(title).font(bold(11.0)));
    ui.add_space(3.0);
}
pub fn header(ui: &mut egui::Ui, title: &str) {
    ui.allocate_ui(egui::vec2(ui.available_width(), 40.0), |ui| {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(17.0);
            text(ui, title, 11.0, Color32::from_gray(184));
        });
    });
}
pub struct Icons(HashMap<&'static str, egui::TextureHandle>);
impl Icons {
    pub fn new(ctx: &egui::Context) -> Self {
        let mut map = HashMap::new();
        macro_rules! icon {
            ($name:literal) => {{
                let data = image::load_from_memory(include_bytes!(concat!(
                    "../assets/icons/",
                    $name,
                    ".png"
                )))
                .unwrap()
                .to_rgba8();
                let texture = ctx.load_texture(
                    $name,
                    egui::ColorImage::from_rgba_unmultiplied(
                        [data.width() as usize, data.height() as usize],
                        data.as_raw(),
                    ),
                    Default::default(),
                );
                map.insert($name, texture);
            }};
        }
        icon!("Scissors");
        icon!("Film");
        icon!("Stamp");
        icon!("Type");
        icon!("Captions");
        icon!("Sparkles");
        icon!("SlidersHorizontal");
        icon!("Blend");
        icon!("Shapes");
        icon!("Home");
        icon!("FolderOpen");
        icon!("FolderPlus");
        icon!("Plus");
        icon!("Upload");
        icon!("Undo2");
        icon!("Redo2");
        icon!("Keyboard");
        icon!("ArrowUpRight");
        icon!("Search");
        icon!("Trash2");
        icon!("Copy");
        icon!("Pencil");
        icon!("History");
        icon!("RotateCcw");
        icon!("Mic");
        icon!("Play");
        icon!("Pause");
        icon!("SkipBack");
        icon!("SkipForward");
        icon!("Volume2");
        icon!("Maximize");
        icon!("Magnet");
        icon!("Flag");
        icon!("Layers");
        icon!("ZoomIn");
        icon!("ZoomOut");
        icon!("Focus");
        icon!("ScanLine");
        icon!("Eye");
        icon!("EyeOff");
        icon!("LockKeyhole");
        icon!("UnlockKeyhole");
        icon!("Music2");
        icon!("Image");
        icon!("Info");
        icon!("X");
        icon!("ChevronRight");
        icon!("Settings2");
        icon!("Check");
        icon!("filters-original");
        icon!("filters-cinema");
        icon!("filters-everyday");
        icon!("filters-monochrome");
        icon!("filters-soft");
        icon!("filters-vivid");
        icon!("filters-night");
        icon!("filters-dream");
        icon!("transitions-fade");
        icon!("transitions-dissolve");
        icon!("transitions-in");
        icon!("transitions-out");
        icon!("transitions-none");
        icon!("effect-nostalgic");
        icon!("effect-sakura");
        icon!("effect-rain");
        icon!("effect-elven");
        icon!("effect-fireflies");
        icon!("effect-snow");
        icon!("effect-bokeh");
        icon!("effect-vignette");
        icon!("effect-lightLeak");
        icon!("effect-fog");
        icon!("effect-aurora");
        icon!("effect-ambilight");
        icon!("effect-strobe");
        icon!("effect-glitch");
        icon!("effect-fireworks");
        icon!("effect-punch");
        icon!("effect-spectrum");
        icon!("effect-bloom");
        icon!("effect-lightSweep");
        icon!("effect-leaves");
        icon!("effect-dandelion");
        icon!("effect-embers");
        icon!("effect-stars");
        icon!("effect-vhs");
        icon!("effect-ripple");
        icon!("effect-kaleidoscope");
        icon!("effect-mirror");
        icon!("effect-raindrops");
        icon!("effect-bubbles");
        icon!("effect-hearts");
        icon!("effect-butterflies");
        icon!("effect-confetti");
        icon!("effect-ribbons");
        icon!("effect-sunRays");
        icon!("effect-starbursts");
        icon!("effect-filmGrain");
        icon!("effect-pixelate");
        icon!("effect-halftone");
        icon!("effect-letterbox");
        icon!("effect-beatRays");
        Self(map)
    }
    pub fn navigation(
        &self,
        ui: &mut egui::Ui,
        icon: &str,
        label: &str,
        active: bool,
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().min(46.0), 44.0),
            egui::Sense::click(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), active, label)
        });
        let p = ui.painter();
        if active || response.hovered() || response.has_focus() {
            p.rect_filled(rect, 8.0, if active { SELECTED } else { BORDER });
        }
        if response.has_focus() {
            p.rect_stroke(
                rect,
                8.0,
                egui::Stroke::new(1.0, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        if active {
            p.rect_filled(
                egui::Rect::from_min_size(rect.min + egui::vec2(0.0, 14.0), egui::vec2(3.0, 28.0)),
                2.0,
                ACCENT,
            );
        }
        let image_rect = egui::Rect::from_center_size(rect.center(), egui::vec2(21.0, 21.0));
        p.image(
            self.0[icon].id(),
            image_rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            if active { ACCENT } else { MUTED },
        );
        response.on_hover_text(label)
    }
    pub fn artwork_button(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        label: &str,
        enabled: bool,
        selected: bool,
        width: f32,
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(width, width * 0.6 + 28.0),
            if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            6.0,
            if selected {
                egui::Color32::from_gray(55)
            } else {
                LOW
            },
        );
        let image = egui::Rect::from_min_size(rect.min, egui::vec2(width, width * 0.6));
        painter.image(
            self.0[name].id(),
            image,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            if enabled {
                egui::Color32::WHITE
            } else {
                egui::Color32::from_gray(85)
            },
        );
        painter.text(
            egui::pos2(rect.center().x, rect.bottom() - 14.0),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(11.0),
            if enabled { TEXT } else { MUTED },
        );
        response
    }
    pub fn image(&self, name: &str, size: f32, color: Color32) -> egui::Image<'static> {
        egui::Image::new((self.0[name].id(), egui::vec2(size, size))).tint(color)
    }
    pub fn button(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        label: &str,
        enabled: bool,
    ) -> egui::Response {
        self.toggle_button(ui, name, label, enabled, false)
    }
    pub fn toggle_button(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        label: &str,
        enabled: bool,
        selected: bool,
    ) -> egui::Response {
        let response = ui.add_enabled(
            enabled,
            egui::Button::image(self.image(name, 18.0, if selected { ACCENT } else { MUTED }))
                .selected(selected)
                .frame(selected)
                .min_size(egui::vec2(32.0, 32.0)),
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, label)
        });
        response.on_hover_text(label).on_disabled_hover_text(label)
    }
    pub fn menu_button<R>(
        ui: &mut egui::Ui,
        image: egui::Image<'static>,
        label: &str,
        contents: impl FnOnce(&mut egui::Ui) -> R,
    ) {
        let response = egui::menu::MenuButton::from_button(
            egui::Button::image(image)
                .frame(false)
                .min_size(egui::vec2(32.0, 32.0)),
        )
        .ui(ui, contents)
        .0;
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        response.on_hover_text(label).on_disabled_hover_text(label);
    }
    pub fn paint(&self, p: &egui::Painter, name: &str, rect: egui::Rect, color: Color32) {
        p.image(
            self.0[name].id(),
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            color,
        );
    }
}
