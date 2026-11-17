use eframe::egui::TextureHandle;
use std::{cell::Cell, collections::HashMap};

/// Evict only the least recently used texture, rather than clearing every visible thumbnail.
#[derive(Default)]
pub struct TextureCache {
    entries: HashMap<String, (TextureHandle, Cell<u64>)>,
    clock: Cell<u64>,
    bytes: usize,
}
impl TextureCache {
    fn tick(&self) -> u64 {
        let tick = self.clock.get().saturating_add(1);
        self.clock.set(tick);
        tick
    }
    pub fn get(&self, key: &str) -> Option<&TextureHandle> {
        let (texture, used) = self.entries.get(key)?;
        used.set(self.tick());
        Some(texture)
    }
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
    pub fn insert(&mut self, key: String, texture: TextureHandle) {
        if let Some((old, _)) = self.entries.remove(&key) {
            self.bytes -= old.byte_size();
        }
        let size = texture.byte_size();
        while !self.entries.is_empty()
            && (self.entries.len() >= 64 || self.bytes + size > 128 * 1024 * 1024)
        {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, (_, used))| used.get())
                .unwrap()
                .0
                .clone();
            let (old, _) = self.entries.remove(&oldest).unwrap();
            self.bytes -= old.byte_size();
        }
        self.bytes += size;
        self.entries.insert(key, (texture, Cell::new(self.tick())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;
    #[test]
    fn adding_thumbnail_does_not_drop_all_previews_or_recently_used_texture() {
        let ctx = egui::Context::default();
        let mut cache = TextureCache::default();
        for i in 0..64 {
            cache.insert(
                i.to_string(),
                ctx.load_texture(
                    i.to_string(),
                    egui::ColorImage::filled([2, 2], egui::Color32::WHITE),
                    Default::default(),
                ),
            );
        }
        assert!(cache.get("0").is_some());
        cache.insert(
            "new".into(),
            ctx.load_texture(
                "new",
                egui::ColorImage::filled([2, 2], egui::Color32::WHITE),
                Default::default(),
            ),
        );
        assert_eq!(cache.entries.len(), 64);
        assert!(cache.contains_key("0") && cache.contains_key("new"));
        assert!(!cache.contains_key("1"));
        cache.clear();
        assert_eq!(cache.bytes, 0);
    }
}
