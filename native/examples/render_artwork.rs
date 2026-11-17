use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for group in ["effects", "filters", "transitions"] {
        for file in std::fs::read_dir(root.parent().unwrap().join("resources/artwork").join(group))?
        {
            let path = file?.path();
            if path.extension().is_none_or(|s| s != "svg") {
                continue;
            }
            let data = std::fs::read_to_string(&path)?;
            let tree = usvg::Tree::from_str(&data, &usvg::Options::default())?;
            let size = tree.size();
            let scale = 240.0 / size.width();
            let mut pixmap =
                Pixmap::new(240, (size.height() * scale).round().max(1.0) as u32).unwrap();
            resvg::render(
                &tree,
                Transform::from_scale(scale, scale),
                &mut pixmap.as_mut(),
            );
            let prefix = if group == "effects" { "effect" } else { group };
            let dest = root.join("assets/icons").join(format!(
                "{prefix}-{}.png",
                path.file_stem().unwrap().to_string_lossy()
            ));
            pixmap.save_png(dest)?;
        }
    }
    Ok(())
}
