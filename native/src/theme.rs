use eframe::egui::{self, Color32, FontFamily, FontId, TextStyle};
use std::collections::HashMap;
pub const ACCENT: Color32 = Color32::from_rgb(139, 219, 195);
pub const SELECTED: Color32 = Color32::from_rgb(35, 65, 60);
pub const BG: Color32 = Color32::from_rgb(14, 18, 23);
pub const PANEL: Color32 = Color32::from_rgb(24, 29, 36);
pub const LOW: Color32 = Color32::from_rgb(18, 23, 29);
pub const BORDER: Color32 = Color32::from_rgb(43, 52, 62);
pub const TEXT: Color32 = Color32::from_rgb(233, 239, 243);
pub const MUTED: Color32 = Color32::from_rgb(158, 172, 185);
pub const DANGER: Color32 = Color32::from_rgb(245, 164, 161);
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
    style.visuals.window_corner_radius = egui::CornerRadius::same(12);
    style.visuals.menu_corner_radius = egui::CornerRadius::same(10);
    style.visuals.window_stroke = egui::Stroke::new(1.0, BORDER);
    style.visuals.slider_trailing_fill = true;
    for widget in [
        &mut style.visuals.widgets.noninteractive,
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
        &mut style.visuals.widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(7);
        widget.bg_stroke = egui::Stroke::new(1.0, BORDER);
        widget.expansion = 0.0;
    }
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(32, 40, 49);
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(29, 36, 44);
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(42, 55, 64);
    style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(37, 49, 57);
    style.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.6));
    style.visuals.widgets.active.bg_fill = SELECTED;
    style.visuals.widgets.active.weak_bg_fill = SELECTED;
    style.visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, ACCENT);
    style.visuals.widgets.open.bg_fill = SELECTED;
    style.visuals.widgets.open.weak_bg_fill = SELECTED;
    style.interaction.tooltip_delay = 0.35;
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
    ui.add(primary_button(s).min_size(egui::vec2(100.0, 38.0)))
}
pub fn primary_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(label).color(BG).font(bold(12.0)))
        .fill(ACCENT)
        .stroke(egui::Stroke::NONE)
        .corner_radius(8)
}
pub fn dialog(id: &str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(id))
        .backdrop_color(Color32::from_black_alpha(150))
        .frame(
            egui::Frame::new()
                .fill(PANEL)
                .stroke(egui::Stroke::new(1.0, BORDER))
                .corner_radius(16)
                .inner_margin(24)
                .shadow(egui::epaint::Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 0,
                    color: Color32::from_black_alpha(125),
                }),
        )
}
pub fn dialog_actions(ui: &mut egui::Ui, action: egui::Button<'_>, enabled: bool) -> bool {
    ui.add_space(8.0);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 38.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            let submit = ui
                .add_enabled(enabled, action.min_size(egui::vec2(116.0, 38.0)))
                .clicked();
            if ui
                .add(
                    egui::Button::new("取消")
                        .frame_when_inactive(false)
                        .min_size(egui::vec2(76.0, 38.0)),
                )
                .clicked()
            {
                ui.close_kind(egui::UiKind::Modal);
            }
            submit
        },
    )
    .inner
}
pub fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(egui::RichText::new(title).font(bold(11.0)));
    ui.add_space(3.0);
}
pub fn header(ui: &mut egui::Ui, title: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 40.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add_space(17.0);
            ui.label(egui::RichText::new(title).font(bold(12.0)).color(TEXT));
        },
    );
}
pub fn clip_color(kind: &str) -> Color32 {
    match kind {
        "text" => Color32::from_rgb(167, 187, 237),
        "audio" => Color32::from_rgb(219, 185, 128),
        "effect" => Color32::from_rgb(196, 161, 220),
        _ => ACCENT,
    }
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
            egui::vec2(
                ui.available_width().min(46.0),
                ui.spacing().interact_size.y.clamp(28.0, 44.0),
            ),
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
                egui::Rect::from_center_size(
                    egui::pos2(rect.left() + 1.5, rect.center().y),
                    egui::vec2(3.0, 18.0),
                ),
                2.0,
                ACCENT,
            );
        }
        let show_label = rect.height() >= 38.0;
        let center = if show_label {
            rect.center() - egui::vec2(0.0, 7.0)
        } else {
            rect.center()
        };
        if show_label {
            p.text(
                rect.center_bottom() - egui::vec2(0.0, 2.0),
                egui::Align2::CENTER_BOTTOM,
                label,
                FontId::proportional(11.0),
                if active { TEXT } else { MUTED },
            );
        }
        let image_rect = egui::Rect::from_center_size(center, egui::vec2(20.0, 20.0));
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
    pub fn dialog_title(&self, ui: &mut egui::Ui, icon: &str, title: &str, color: Color32) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, 11.0, color.gamma_multiply(0.16));
            self.paint(ui.painter(), icon, rect.shrink(10.0), color);
            ui.label(egui::RichText::new(title).font(bold(20.0)));
        });
    }
    pub fn search_field(
        &self,
        ui: &mut egui::Ui,
        query: &mut String,
        hint: &'static str,
        width: f32,
    ) -> egui::Response {
        ui.add(
            egui::TextEdit::singleline(query)
                .prefix(self.image("Search", 14.0, MUTED))
                .hint_text(hint)
                .align(egui::Align2::LEFT_CENTER)
                .desired_width(width)
                .min_size(egui::vec2(0.0, 32.0)),
        )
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
                .frame(true)
                .frame_when_inactive(selected)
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
                .frame(true)
                .frame_when_inactive(false)
                .min_size(egui::vec2(32.0, 32.0)),
        )
        .ui(ui, contents)
        .0;
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        response.on_hover_text(label).on_disabled_hover_text(label);
    }
    pub fn more_button(
        ui: &mut egui::Ui,
        label: &str,
        contents: impl FnOnce(&mut egui::Ui),
    ) -> egui::Response {
        let button = egui::Button::new(egui::RichText::new("⋯").size(18.0).color(MUTED))
            .frame_when_inactive(false)
            .min_size(egui::vec2(32.0, 32.0));
        let response = egui::menu::MenuButton::from_button(button)
            .ui(ui, contents)
            .0;
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        response.on_hover_text(label)
    }
    pub fn menu_item(
        &self,
        ui: &mut egui::Ui,
        icon: &str,
        label: &str,
        enabled: bool,
        color: Color32,
    ) -> egui::Response {
        ui.add_enabled(
            enabled,
            egui::Button::image_and_text(
                self.image(icon, 15.0, color),
                egui::RichText::new(label).color(color),
            )
            .right_text(())
            .frame_when_inactive(false)
            .min_size(egui::vec2(ui.available_width(), 32.0)),
        )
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
