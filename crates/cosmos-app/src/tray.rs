//! Notification-area (tray) icon so Cosmos can keep processing with its window closed.

use eframe::egui;

/// What the user picked in the tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    ToggleSound,
    ToggleBypass,
    Quit,
}

/// The app logo (a red cat), as PNG. The Windows build also embeds `icons/*.ico` as
/// resources 1 (on) and 2 (off) — see build.rs — and prefers those, so every size is crisp.
pub const LOGO_PNG: &[u8] = include_bytes!("../icons/cosmos-128.png");
#[allow(dead_code)]
const TRAY_ON_PNG: &[u8] = include_bytes!("../icons/cosmos-32.png");
#[allow(dead_code)]
const TRAY_OFF_PNG: &[u8] = include_bytes!("../icons/cosmos-off-32.png");

/// Icon for the viewport. Empty when the exe carries the icon resource: then
/// `system::set_window_icons` hands Windows the multi-size icon instead.
pub fn window_icon() -> egui::IconData {
    if cfg!(all(windows, cosmos_icon_res)) {
        egui::IconData::default()
    } else {
        eframe::icon_data::from_png_bytes(LOGO_PNG).unwrap_or_default()
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    /// The cat in colour when spatial sound is on, grey when it is off.
    fn tray_icon(active: bool) -> Option<Icon> {
        #[cfg(cosmos_icon_res)]
        if let Ok(i) = Icon::from_resource(if active { 1 } else { 2 }, None) {
            return Some(i);
        }
        let d = eframe::icon_data::from_png_bytes(if active { TRAY_ON_PNG } else { TRAY_OFF_PNG }).ok()?;
        Icon::from_rgba(d.rgba, d.width, d.height).ok()
    }

    pub struct Tray {
        icon: TrayIcon,
        sound: CheckMenuItem,
        bypass: CheckMenuItem,
        rx: Receiver<TrayAction>,
        shown_active: Option<bool>,
        shown_tip: String,
    }

    impl Tray {
        /// Create the icon. `wake` is called from the tray's event handler so the app runs.
        pub fn new(wake: impl Fn() + Send + Sync + Clone + 'static) -> Option<Self> {
            let open = MenuItem::new("Open Cosmos", true, None);
            let sound = CheckMenuItem::new("Spatial sound", true, false, None);
            let bypass = CheckMenuItem::new("Bypass (A/B compare)", true, false, None);
            let quit = MenuItem::new("Quit Cosmos", true, None);
            let menu = Menu::new();
            menu.append_items(&[&open, &PredefinedMenuItem::separator(), &sound, &bypass, &PredefinedMenuItem::separator(), &quit]).ok()?;
            let ids: Vec<(MenuId, TrayAction)> = vec![(open.id().clone(), TrayAction::Show), (sound.id().clone(), TrayAction::ToggleSound), (bypass.id().clone(), TrayAction::ToggleBypass), (quit.id().clone(), TrayAction::Quit)];

            let (tx, rx) = channel();
            let (tx2, wake2) = (tx.clone(), wake.clone());
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                if let Some((_, a)) = ids.iter().find(|(id, _)| *id == e.id) {
                    let _ = tx.send(*a);
                    wake();
                }
            })));
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    let _ = tx2.send(TrayAction::Show);
                    wake2();
                }
            }));
            let icon = TrayIconBuilder::new()
                .with_tooltip("Cosmos 7.1")
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .with_icon(tray_icon(false)?)
                .build()
                .ok()?;
            Some(Self { icon, sound, bypass, rx, shown_active: None, shown_tip: String::new() })
        }

        pub fn poll(&self) -> Vec<TrayAction> {
            self.rx.try_iter().collect()
        }

        /// Keep the icon, tooltip and check marks in step with the app.
        pub fn sync(&mut self, active: bool, bypass: bool, status: &str) {
            if self.shown_active != Some(active) {
                if let Some(i) = tray_icon(active) {
                    let _ = self.icon.set_icon(Some(i));
                }
                self.shown_active = Some(active);
            }
            if self.sound.is_checked() != active {
                self.sound.set_checked(active);
            }
            if self.bypass.is_checked() != bypass {
                self.bypass.set_checked(bypass);
            }
            let tip: String = format!("Cosmos 7.1 — {status}").chars().take(120).collect();
            if tip != self.shown_tip {
                let _ = self.icon.set_tooltip(Some(tip.clone()));
                self.shown_tip = tip;
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub struct Tray;
    impl Tray {
        pub fn new(_wake: impl Fn() + Send + Sync + Clone + 'static) -> Option<Self> {
            None
        }
        pub fn poll(&self) -> Vec<TrayAction> {
            Vec::new()
        }
        pub fn sync(&mut self, _active: bool, _bypass: bool, _status: &str) {}
    }
}

pub use imp::Tray;
