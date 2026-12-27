//! Servo preferences tuned for reading documentation.

use servo::{Opts, Preferences};

use crate::Options;

/// Port 9 is "discard": nothing listens, so connections fail at once.
const DEAD_PROXY: &str = "http://127.0.0.1:9";

pub fn preferences(options: &Options) -> Preferences {
    let mut prefs = Preferences::default();
    prefs.layout_threads = 1;
    prefs.thread_pool_workers_max = 2;
    prefs.thread_pool_fallback_workers = 1;
    prefs.thread_pool_async_runtime_workers_max = 2;
    prefs.thread_pool_canvas_workers = 1;
    prefs.thread_pool_webrender_workers_max = 1;

    prefs.network_http_cache_enabled = true;
    prefs.network_http_disk_cache_enabled = options.cache_dir.is_some();
    prefs.network_http_disk_cache_size = u64::from(options.http_cache_mb) * 1024 * 1024;

    prefs.js_wasm_enabled = options.wasm;
    if let Some(limit) = options.js_heap_limit_mb {
        prefs.js_mem_max = i64::from(limit) * 1024 * 1024;
    }

    // Documentation sites use these to decide what to render.
    prefs.dom_intersection_observer_enabled = true;
    prefs.dom_adoptedstylesheet_enabled = true;

    prefs.dom_serviceworker_enabled = false;
    prefs.dom_webgpu_enabled = false;
    prefs.dom_bluetooth_enabled = false;
    prefs.dom_notification_enabled = false;
    prefs.dom_speech_synthesis_enabled = false;
    prefs.dom_gamepad_enabled = false;
    prefs.accessibility_enabled = false;

    if options.offline {
        // `NetworkManager::set_online_state` only changes `navigator.onLine`. A dead proxy
        // stops real traffic while still letting the HTTP cache answer.
        prefs.network_http_proxy_uri = DEAD_PROXY.into();
        prefs.network_https_proxy_uri = DEAD_PROXY.into();
        prefs.network_http_no_proxy = "localhost,127.0.0.1,::1".into();
    }
    prefs
}

pub fn opts(options: &Options) -> Opts {
    Opts {
        cache_directory: options.cache_dir.clone(),
        storage_directory: options.storage_dir.clone(),
        multiprocess: false,
        ..Default::default()
    }
}
