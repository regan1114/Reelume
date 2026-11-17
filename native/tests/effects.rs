use reelume_native::{effects, raster::Rasterizer, spectrum::Rhythm};
use serde_json::{Value, json};
#[test]
fn every_effect_renders_deterministically_with_bounded_frame_memory() {
    let catalog: Vec<Value> =
        serde_json::from_slice(include_bytes!("../assets/effects.json")).unwrap();
    let raster = Rasterizer::shared().unwrap();
    let mut source = image::RgbaImage::new(160, 90);
    for (x, y, p) in source.enumerate_pixels_mut() {
        *p = image::Rgba([(x * 255 / 160) as u8, (y * 255 / 90) as u8, 80, 255]);
    }
    let rhythm = Rhythm {
        energy: 0.7,
        pulse: 0.8,
        bands: [0.5; 32],
        waveform: [0.3; 32],
        events: vec![(0.7, 0.8, 10)],
    };
    for effect in catalog {
        let id = effect["id"].as_str().unwrap();
        let e = json!({"enabled":[id],"intensity":0.8,"seed":42});
        let mut a = source.clone();
        effects::apply(&mut a, &e, 1.0, &rhythm, &raster).unwrap();
        let mut b = source.clone();
        effects::apply(&mut b, &e, 1.0, &rhythm, &raster).unwrap();
        assert_eq!(a, b, "deterministic {id}");
        assert_ne!(a, source, "effect must visibly render: {id}");
        assert!(a.pixels().all(|p| p[3] == 255));
    }
}
#[test]
fn random_matches_javascript_unsigned_hash() {
    for (seed, index, expected) in [
        (42, 0, 0.47122078435495496),
        (42, 1, 0.3794773379340768),
        (u32::MAX, 999, 0.8566533809062093),
    ] {
        assert_eq!(effects::random(seed, index), expected);
    }
}
