use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy)]
pub(crate) struct DefaultColors {
    bg: (u8, u8, u8),
}

#[derive(Default)]
struct Cache {
    attempted: bool,
    value: Option<DefaultColors>,
}

impl Cache {
    fn get_or_init_with(
        &mut self,
        init: impl FnOnce() -> Option<DefaultColors>,
    ) -> Option<DefaultColors> {
        if !self.attempted {
            self.value = init();
            self.attempted = true;
        }
        self.value
    }
}

fn default_colors_cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Cache::default()))
}

fn default_colors() -> Option<DefaultColors> {
    let cache = default_colors_cache();
    let mut cache = cache.lock().ok()?;
    cache.get_or_init_with(query_default_colors)
}

pub(crate) fn default_bg() -> Option<(u8, u8, u8)> {
    default_colors().map(|colors| colors.bg)
}

#[cfg(not(test))]
fn query_default_colors() -> Option<DefaultColors> {
    crate::terminal_probe::default_colors(crate::terminal_probe::DEFAULT_TIMEOUT)
        .ok()
        .flatten()
        .map(|colors| DefaultColors { bg: colors.bg })
}

#[cfg(test)]
const fn query_default_colors() -> Option<DefaultColors> {
    None
}
