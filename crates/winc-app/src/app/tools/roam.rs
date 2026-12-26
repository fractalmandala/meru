//! Roam tool: the Pi Roam page in the panel, replacing the pi RPC chat.
#![allow(
    clippy::disallowed_methods,
    reason = "finding and running the local pi-roam binary on this machine"
)]
//!
//! On first show it finds or starts the local `pi-roam` server and loads its
//! page into the panel web view. Named Pis come from `pi-roam list --json`;
//! picking one starts it when stopped and loads its page. The server is never
//! stopped by Meru: it outlives the panel, like `pi-roam` itself.

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;


use super::{ToolFocus, ToolHit};
use crate::app::{App, Focus};
use crate::app::tools::browser::BrowserState;

/// One Pi as `pi-roam list --json` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiInfo {
    pub name: String,
    pub state: String,
    pub port: Option<u16>,
}

impl PiInfo {
    pub fn running(&self) -> bool {
        self.state == "running"
    }

    /// The page address for this Pi, when it has a port.
    pub fn url(&self) -> Option<String> {
        self.port.map(|port| format!("http://127.0.0.1:{port}"))
    }
}

/// What a discovery round found.
struct Discovery {
    pis: Vec<PiInfo>,
    url: Option<String>,
    name: Option<String>,
    error: Option<String>,
}

/// Roam panel state.
#[derive(Default)]
pub struct RoamState {
    /// The embedded page, shared shape with the Browser tool.
    pub page: BrowserState,
    /// Pis as last listed by `pi-roam list --json`.
    pub pis: Vec<PiInfo>,
    /// The Pi whose page is loaded.
    pub selected: Option<String>,
    /// Whether the Pi switcher list is open.
    pub picker_open: bool,
    /// One-line status for the empty page area.
    pub status: String,
    receiver: Option<mpsc::Receiver<Discovery>>,
    started: bool,
}

/// Parse `pi-roam list --json` output: `{v:1, pis:[{name,state,port?,dataDir}]}`.
pub fn parse_pis(json: &str) -> Vec<PiInfo> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(pis) = value.get("pis").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    pis.iter()
        .filter_map(|pi| {
            Some(PiInfo {
                name: pi.get("name")?.as_str()?.to_owned(),
                state: pi.get("state")?.as_str()?.to_owned(),
                port: pi.get("port").and_then(|p| p.as_u64()).and_then(|p| u16::try_from(p).ok()),
            })
        })
        .collect()
}

/// How to run `pi-roam`: an argv prefix plus the working directory.
struct RoamBin {
    argv: Vec<String>,
    cwd: Option<PathBuf>,
}

impl RoamBin {
    fn run(&self, args: &[&str]) -> Option<String> {
        let mut cmd = Command::new(&self.argv[0]);
        cmd.args(&self.argv[1..]).args(args);
        if let Some(cwd) = &self.cwd {
            cmd.current_dir(cwd);
        }
        let out = cmd.output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        (!text.trim().is_empty()).then_some(text)
    }
}

fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// Find how to run `pi-roam`: an explicit binary, one on PATH, npx, or a
/// `pi-main` checkout run from source with the first Node found.
fn find_roam_bin() -> Option<RoamBin> {
    if let Some(bin) = std::env::var_os("MERU_PI_ROAM_BIN").filter(|v| !v.is_empty()) {
        return Some(RoamBin {
            argv: vec![bin.to_string_lossy().into_owned()],
            cwd: None,
        });
    }
    if let Some(bin) = on_path("pi-roam") {
        return Some(RoamBin {
            argv: vec![bin.to_string_lossy().into_owned()],
            cwd: None,
        });
    }
    for cand in [
        PathBuf::from("/opt/homebrew/bin/pi-roam"),
        home_dir().join(".local/bin/pi-roam"),
    ] {
        if cand.is_file() {
            return Some(RoamBin {
                argv: vec![cand.to_string_lossy().into_owned()],
                cwd: None,
            });
        }
    }
    // A checkout run from source, as the roam-mac dev app does it.
    if let Some(dir) = find_roam_checkout()
        && let Some(node) = find_node()
    {
        return Some(RoamBin {
            argv: vec![
                node.to_string_lossy().into_owned(),
                "--conditions=source".into(),
                "--disable-warning=ExperimentalWarning".into(),
                dir.join("src/bin.ts").to_string_lossy().into_owned(),
            ],
            cwd: Some(dir),
        });
    }
    // Last resort: npx fetches the published package.
    on_path("npx").map(|npx| RoamBin {
        argv: vec![
            npx.to_string_lossy().into_owned(),
            "--yes".into(),
            "@earendil-works/pi-roam".into(),
        ],
        cwd: None,
    })
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn find_node() -> Option<PathBuf> {
    on_path("node").or_else(|| {
        let cand = PathBuf::from("/opt/homebrew/opt/node@26/bin/node");
        cand.is_file().then_some(cand)
    })
}

/// The `apps/roam` folder of a pi-main checkout under the home folder.
fn find_roam_checkout() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("MERU_ROAM_CHECKOUT").filter(|v| !v.is_empty()) {
        let dir = PathBuf::from(dir);
        if dir.join("src/bin.ts").is_file() {
            return Some(dir);
        }
    }
    let home = home_dir();
    let direct = home.join("pi-main/apps/roam");
    if direct.join("src/bin.ts").is_file() {
        return Some(direct);
    }
    // Owner checkouts nest under ~/projectguppy/<folder>/pi-main.
    if let Ok(rd) = std::fs::read_dir(home.join("projectguppy")) {
        for entry in rd.flatten() {
            let cand = entry.path().join("pi-main/apps/roam");
            if cand.join("src/bin.ts").is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// List the Pis (blocking). `None` when the command cannot run at all.
fn list_pis(bin: &RoamBin) -> Option<Vec<PiInfo>> {
    bin.run(&["list", "--json"]).map(|text| parse_pis(&text))
}

/// The running Pi to show: the wanted one when given, else `default` when
/// running, else the first running one.
fn pick_running(pis: &[PiInfo], want: Option<&str>) -> Option<PiInfo> {
    if let Some(want) = want {
        return pis.iter().find(|p| p.name == want && p.running()).cloned();
    }
    pis.iter()
        .find(|p| p.name == "default" && p.running())
        .cloned()
        .or_else(|| pis.iter().find(|p| p.running()).cloned())
}

/// One discovery round (blocking, on a background thread): list, start the
/// wanted Pi when it is not running, then poll until it answers.
fn discover(want: Option<String>) -> Discovery {
    let Some(bin) = find_roam_bin() else {
        return Discovery {
            pis: Vec::new(),
            url: None,
            name: None,
            error: Some("pi-roam not found".into()),
        };
    };
    let mut pis = list_pis(&bin).unwrap_or_default();
    if pick_running(&pis, want.as_deref()).is_none() {
        match &want {
            Some(name) => {
                let _ = bin.run(&["--pi", name, "start"]);
            }
            None => {
                let _ = bin.run(&["start"]);
            }
        }
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(500));
            pis = list_pis(&bin).unwrap_or_default();
            if pick_running(&pis, want.as_deref()).is_some() {
                break;
            }
        }
    }
    let pick = pick_running(&pis, want.as_deref());
    Discovery {
        url: pick.as_ref().and_then(PiInfo::url),
        name: pick.map(|p| p.name),
        pis,
        error: None,
    }
}

impl App {
    /// Start server discovery once, when the panel first shows.
    pub(crate) fn ensure_roam_discovery(&mut self) {
        if self.tools.roam.started || self.tools.roam.receiver.is_some() {
            return;
        }
        self.tools.roam.started = true;
        self.tools.roam.status = "Starting Pi…".into();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(discover(None));
        });
        self.tools.roam.receiver = Some(rx);
    }

    /// Ask for a specific Pi (starting it when stopped) and load its page.
    fn select_roam_pi(&mut self, name: String) {
        self.tools.roam.selected = Some(name.clone());
        self.tools.roam.picker_open = false;
        self.tools.roam.status = format!("Starting {name}…");
        if self.tools.roam.receiver.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(discover(Some(name)));
        });
        self.tools.roam.receiver = Some(rx);
        self.request_redraw();
    }

    /// Poll discovery. Called every frame while the Roam panel is drawn.
    pub(crate) fn poll_roam(&mut self) {
        let done = match self.tools.roam.receiver.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(found) => Some(found),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Discovery {
                    pis: Vec::new(),
                    url: None,
                    name: None,
                    error: Some("discovery stopped".into()),
                }),
            },
            None => None,
        };
        if let Some(found) = done {
            self.tools.roam.receiver = None;
            self.tools.roam.pis = found.pis;
            if let Some(error) = found.error {
                self.tools.roam.status = error;
            } else if let Some(url) = found.url {
                self.tools.roam.selected = found.name;
                self.tools.roam.page.current_url = url;
                self.tools.roam.page.loaded_url.clear();
                self.tools.roam.status.clear();
                self.sync_roam_webview();
            } else {
                self.tools.roam.status = "No Pi is running".into();
            }
            self.request_redraw();
        }
    }

    /// Sync the Roam page web view with the panel (see `sync_browser_webview`).
    #[cfg(target_os = "macos")]
    pub(crate) fn sync_roam_webview(&mut self) {
        let Some(window) = self.window.handle.clone() else {
            return;
        };
        let shown = self.tool_tab_shown(super::ToolKind::Roam)
            && !self.window.hidden
            && !self.settings.open
            && !self.overlays.picker.open
            && self.overlays.form_dialog.is_none()
            && !self.tools.roam.page.current_url.is_empty();
        let (window_h, zoom) = (self.layout.window.h, self.zoom());
        super::browser::sync_page(
            &window,
            window_h,
            zoom,
            shown,
            &mut self.tools.roam.page,
        );
    }

    /// Non-macOS stub for [`Self::sync_roam_webview`].
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn sync_roam_webview(&mut self) {}

    /// Handle pointer press inside the Roam panel.
    pub(super) fn press_roam_hit(&mut self, hit: ToolHit, _x: f32, _y: f32, _clicks: u8) {
        match hit {
            ToolHit::RoamPanel => {
                self.set_focus(Focus::Tool(ToolFocus::RoamPanel));
            }
            ToolHit::RoamSwitcher => {
                self.tools.roam.picker_open = !self.tools.roam.picker_open;
            }
            ToolHit::RoamPi(index) => {
                if let Some(pi) = self.tools.roam.pis.get(index) {
                    let name = pi.name.clone();
                    self.select_roam_pi(name);
                }
            }
            ToolHit::RoamReload => {
                self.tools.roam.page.loaded_url.clear();
                self.sync_roam_webview();
            }
            ToolHit::RoamPopOut => {
                let url = self.tools.roam.page.current_url.clone();
                if url.is_empty() {
                    self.flash("Roam: no Pi page loaded");
                } else if let Err(error) = crate::system::open_url(&url) {
                    self.flash(format!("Roam: {error}"));
                }
            }
            _ => {}
        }
        self.reset_blink();
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_list_json() {
        let pis = parse_pis(
            r#"{"v":1,"pis":[{"name":"default","state":"running","port":8799,"dataDir":"/x"},{"name":"dev","state":"stopped","dataDir":"/y"}]}"#,
        );
        assert_eq!(pis.len(), 2);
        assert_eq!(pis[0].name, "default");
        assert_eq!(pis[0].port, Some(8799));
        assert!(pis[0].running());
        assert_eq!(pis[1].port, None);
        assert_eq!(pis[0].url().as_deref(), Some("http://127.0.0.1:8799"));
        assert_eq!(pis[1].url(), None);
    }
}
