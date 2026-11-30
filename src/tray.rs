use ksni::blocking::TrayMethods;
use crate::model;

#[derive(Debug, Clone, Copy)]
pub enum TrayEvent {
    Toggle,
    Show,
    Quit,
}

pub type TrayHandle = ksni::blocking::Handle<GlassveilTray>;

const ICON_24: &[u8] = include_bytes!("../assets/tray-24.argb");
const ICON_48: &[u8] = include_bytes!("../assets/tray-48.argb");
const ICON_96: &[u8] = include_bytes!("../assets/tray-96.argb");

pub struct GlassveilTray {
    tx: async_channel::Sender<TrayEvent>,
}

impl GlassveilTray {
    fn send(&self, event: TrayEvent) {
        let _ = self.tx.send_blocking(event);
    }
}

impl ksni::Tray for GlassveilTray {
    fn id(&self) -> String {
        env!("CARGO_PKG_NAME").into()
    }

    fn title(&self) -> String {
        model::APP_NAME.into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        [(24, ICON_24), (48, ICON_48), (96, ICON_96)]
            .into_iter()
            .map(|(size, data)| ksni::Icon {
                width: size,
                height: size,
                data: data.to_vec(),
            })
            .collect()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: model::APP_NAME.into(),
            description: "Click to show or hide the launcher".into(),
            icon_name: String::new(),
            icon_pixmap: Vec::new(),
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(TrayEvent::Toggle);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;

        vec![
            StandardItem {
                label: "Show Launcher".into(),
                activate: Box::new(|tray: &mut Self| tray.send(TrayEvent::Show)),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|tray: &mut Self| tray.send(TrayEvent::Quit)),
                ..Default::default()
            }
            .into(),
        ]
    }

    fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
        self.send(TrayEvent::Show);
        true
    }
}

pub fn spawn(tx: async_channel::Sender<TrayEvent>) -> Option<TrayHandle> {
    let tray = GlassveilTray { tx };
    match tray.spawn() {
        Ok(handle) => Some(handle),
        Err(err) => {
            eprintln!("System tray unavailable: {err}");
            None
        }
    }
}
