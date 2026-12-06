//! `genkai app`: the usage panel.
//! The page (src/app/index.html) is embedded in the binary. In a desktop window (feature `app`)
//! it asks for data over IPC; in a `--html` snapshot the data is written into the page.

use std::path::Path;

use anyhow::{Context, Result};

use crate::config::Config;
use crate::dashboard;
use crate::model::Provider;

const PAGE: &str = include_str!("app/index.html");
const DATA_SLOT: &str = "/*GENKAI_DATA*/null";

/// JSON that can sit inside a <script> tag.
fn script_json(value: &impl serde::Serialize) -> Result<String> {
    Ok(serde_json::to_string(value)?.replace("</", "<\\/"))
}

pub fn write_snapshot(
    cfg: &Config,
    providers: &[Provider],
    offline: bool,
    days: i64,
    path: &Path,
) -> Result<()> {
    let data = dashboard::build(cfg, providers, offline, days)?;
    let html = PAGE.replacen(DATA_SLOT, &script_json(&data)?, 1);
    std::fs::write(path, html).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

#[cfg(feature = "app")]
pub fn open_window(cfg: Config, providers: Vec<Provider>, offline: bool, days: i64) -> Result<()> {
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::{Icon, Theme, WindowBuilder};
    use wry::WebViewBuilder;

    enum UserEvent {
        Script(String),
        /// Title-bar and theme commands from the page; they must run on the UI thread.
        Window(String),
    }

    // Frameless and transparent: the page draws its own frosted title bar, and the OS
    // blurs the desktop behind the window (acrylic on Windows, vibrancy on macOS).
    let glass_capable = cfg!(any(target_os = "windows", target_os = "macos"));
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let builder = WindowBuilder::new()
        .with_title("genkai · Usage")
        .with_inner_size(LogicalSize::new(1320.0, 900.0))
        .with_min_inner_size(LogicalSize::new(760.0, 540.0))
        .with_window_icon(
            Icon::from_rgba(include_bytes!("../assets/icon-64.rgba").to_vec(), 64, 64).ok(),
        )
        .with_decorations(false)
        // Dark mode makes Windows draw the acrylic backdrop dark rather than light.
        .with_theme(Some(Theme::Dark))
        .with_transparent(glass_capable);
    #[cfg(target_os = "windows")]
    let builder = {
        use tao::platform::windows::WindowBuilderExtWindows;
        // No GDI redirection bitmap, like Windows Terminal: the compositor draws the whole
        // window, so the transparent area and the backdrop always match the window's size.
        // (With a redirection bitmap, space gained by resizing is painted opaque black.)
        builder
            .with_undecorated_shadow(true)
            .with_no_redirection_bitmap(true)
    };
    let window = builder.build(&event_loop).context("opening the window")?;
    let settings = AppSettings::load();
    if glass_capable {
        apply_backdrop(&window, &settings);
    }

    let host = serde_json::json!({
        "frameless": true,
        "glass": glass_capable,
        "platform": std::env::consts::OS,
        "settings": settings,
    });
    let busy = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let window_proxy = proxy.clone();
    let builder = WebViewBuilder::new()
        .with_html(PAGE)
        .with_transparent(glass_capable)
        .with_background_color((13, 13, 12, 255))
        .with_initialization_script(format!("window.__GENKAI_HOST__ = {host};"))
        .with_ipc_handler(move |request| {
            let message = request.body().as_str();
            if matches!(message, "drag" | "minimize" | "maximize" | "close")
                || message.starts_with("settings:")
                || message.starts_with("export:")
            {
                let _ = window_proxy.send_event(UserEvent::Window(message.to_string()));
                return;
            }
            if message != "ready" && message != "refresh" {
                return;
            }
            if busy.swap(true, std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            // Scanning can take a few seconds; keep the window responsive.
            let (cfg, providers, proxy, busy) =
                (cfg.clone(), providers.clone(), proxy.clone(), busy.clone());
            std::thread::spawn(move || {
                let script = match dashboard::build(&cfg, &providers, offline, days)
                    .and_then(|data| script_json(&data))
                {
                    Ok(json) => format!("window.genkai.load({json})"),
                    Err(e) => format!(
                        "window.genkai.error({})",
                        serde_json::to_string(&e.to_string()).unwrap()
                    ),
                };
                busy.store(false, std::sync::atomic::Ordering::SeqCst);
                let _ = proxy.send_event(UserEvent::Script(script));
            });
        });

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let webview = builder.build(&window).context("creating the web view")?;
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window
            .default_vbox()
            .context("no GTK container for the web view")?;
        builder.build_gtk(vbox).context("creating the web view")?
    };

    let mut was_maximized = false;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::Script(script)) => {
                let _ = webview.evaluate_script(&script);
            }
            Event::UserEvent(UserEvent::Window(command)) => match command.as_str() {
                "drag" => {
                    let _ = window.drag_window();
                }
                "minimize" => window.set_minimized(true),
                "maximize" => window.set_maximized(!window.is_maximized()),
                "close" => *control_flow = ControlFlow::Exit,
                other => {
                    if let Some(json) = other.strip_prefix("settings:") {
                        if let Ok(next) = serde_json::from_str::<AppSettings>(json) {
                            if glass_capable {
                                apply_backdrop(&window, &next);
                            }
                            next.save();
                        }
                    } else if let Some(json) = other.strip_prefix("export:") {
                        let result = match save_export(json) {
                            Ok(path) => serde_json::json!({ "path": path.to_string_lossy() }),
                            Err(err) => serde_json::json!({ "error": format!("{err:#}") }),
                        };
                        let _ = webview.evaluate_script(&format!("window.genkai.exported({result})"));
                    }
                }
            },
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                let maximized = window.is_maximized();
                if maximized != was_maximized {
                    was_maximized = maximized;
                    let _ = webview.evaluate_script(&format!("window.genkai && window.genkai.frame && window.genkai.frame({{maximized:{maximized}}})"));
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    });
}

#[cfg(feature = "app")]
fn save_export(json: &str) -> Result<std::path::PathBuf> {
    let directory = dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join("Downloads")))
        .context("finding the Downloads folder")?;
    std::fs::create_dir_all(&directory).context("creating the Downloads folder")?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let path = directory.join(format!("genkai-{stamp}.json"));
    crate::export::write_new(&path, json.as_bytes())?;
    Ok(path)
}

/// Panel settings, saved next to the config so they survive restarts.
#[cfg(feature = "app")]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct AppSettings {
    /// "glass" or "solid".
    theme: String,
    /// Opacity of the dark tint over the blurred desktop, 0–100.
    opacity: u8,
    /// Kept so older app.json files still load; glass is always blurred now.
    #[serde(skip_serializing)]
    acrylic: bool,
    /// Film grain over the glass.
    grain: bool,
}

#[cfg(feature = "app")]
impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            theme: "glass".into(),
            opacity: 78,
            acrylic: true,
            grain: true,
        }
    }
}

#[cfg(feature = "app")]
impl AppSettings {
    fn path() -> Option<std::path::PathBuf> {
        crate::config::config_path().and_then(|p| p.parent().map(|d| d.join("app.json")))
    }

    fn load() -> AppSettings {
        Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }
}

/// Glass puts the system acrylic backdrop (a real blur of what is behind) under the page.
/// Solid turns it off; the page then paints an opaque background, so nothing shows through.
#[cfg(feature = "app")]
fn apply_backdrop(window: &tao::window::Window, settings: &AppSettings) {
    let on = settings.theme == "glass";
    #[cfg(target_os = "windows")]
    {
        let result = if on {
            window_vibrancy::apply_acrylic(window, Some((10, 10, 9, 120)))
        } else {
            window_vibrancy::clear_acrylic(window)
        };
        if let Err(err) = result {
            eprintln!(
                "genkai: could not {} the glass blur: {err}",
                if on { "apply" } else { "clear" }
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        use window_vibrancy::NSVisualEffectMaterial;
        if on {
            let _ = window_vibrancy::apply_vibrancy(
                window,
                NSVisualEffectMaterial::HudWindow,
                None,
                None,
            );
        } else {
            let _ = window_vibrancy::clear_vibrancy(window);
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = (window, on);
}

#[cfg(not(feature = "app"))]
pub fn open_window(
    _cfg: Config,
    _providers: Vec<Provider>,
    _offline: bool,
    _days: i64,
) -> Result<()> {
    anyhow::bail!(
        "this genkai was built without the desktop panel.\n\
         Reinstall with:  cargo install --path . --features app\n\
         Or write the panel to a file and open it in a browser:  genkai app --html usage.html"
    )
}
