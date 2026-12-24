//! Configuration file (`config.toml`) and the pairing token.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("/etc"))
        .join("rustv")
}

pub fn default_path() -> PathBuf {
    config_dir().join("config.toml")
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub server: Server,
    #[serde(default)]
    pub browser: Browser,
    #[serde(default)]
    pub audio: Audio,
    #[serde(default)]
    pub shell: Shell,
    #[serde(default)]
    pub screensaver: Screensaver,
    #[serde(default)]
    pub sleep: Sleep,
    #[serde(default)]
    pub cast: Cast,
    #[serde(default)]
    pub lock: LockSettings,
    #[serde(default)]
    pub locale: Locale,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub gamepad: Gamepad,
    #[serde(default)]
    pub overlay: Overlay,
    #[serde(default)]
    pub cec: Cec,
    #[serde(default)]
    pub wallpaper: Wallpaper,
    #[serde(default)]
    pub display: Display,
    #[serde(default)]
    pub keyboard: Keyboard,
    #[serde(default)]
    pub night: Night,
    #[serde(default)]
    pub system: System,
    #[serde(default, rename = "app")]
    pub apps: Vec<App>,
}

/// What the on-screen shell shows. Sent to the shell, which has no config of its own.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Shell {
    pub greeting: bool,
    pub clock: bool,
    pub date: bool,
    /// Key hints at the bottom of the home screen.
    pub hints: bool,
    /// Volume bar shown when the volume changes.
    pub volume_overlay: bool,
    /// QR code for pairing a phone, shown until the first remote connects and on request.
    pub pairing_qr: bool,
    /// Short sounds when moving between apps and opening one.
    pub sounds: bool,
    /// Loudness of those sounds, 0..1, on top of the TV volume.
    pub sound_volume: f32,
    /// A Settings tile at the end of the app row, for whoever has only the TV remote.
    pub settings: bool,
    /// A Power tile after it: sleep, restart and shut down from the TV remote.
    pub power: bool,
    /// What a media player plays (MPRIS), on the home screen and the remote.
    pub now_playing: bool,
    /// Brief toast notifications sent through the API, shown over any app.
    pub notifications: bool,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            greeting: true,
            clock: true,
            date: true,
            hints: true,
            volume_overlay: true,
            pairing_qr: true,
            sounds: true,
            sound_volume: 0.5,
            settings: true,
            power: true,
            now_playing: true,
            notifications: true,
        }
    }
}

/// Screensaver on the home screen. Sent to the shell, which runs it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Screensaver {
    pub enabled: bool,
    /// Minutes on the home screen without input before it starts.
    pub idle_minutes: f32,
    pub style: ScreensaverStyle,
    pub clock: bool,
    pub date: bool,
}

impl Default for Screensaver {
    fn default() -> Self {
        Self { enabled: true, idle_minutes: 5.0, style: ScreensaverStyle::Random, clock: true, date: true }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreensaverStyle {
    /// A different style each time.
    Random,
    /// Soft colored lights drifting across each other.
    Aurora,
    /// A slowly turning galaxy of points.
    Orbits,
    /// Only a large clock on black.
    Clock,
    /// A slideshow of your own pictures (`[wallpaper] images`).
    Images,
}

/// The on-screen keyboard, for typing with the TV remote or a gamepad.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Keyboard {
    pub enabled: bool,
    /// Holding OK on the TV remote (over HDMI-CEC) opens it.
    pub hold_ok: bool,
    /// Holding a gamepad's Guide button opens it; a short press still closes the app.
    pub hold_guide: bool,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self { enabled: true, hold_ok: true, hold_guide: true }
    }
}

/// The TV output's resolution and refresh rate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Display {
    /// `auto` leaves it to sway's config; otherwise a mode such as `1920x1080@60`,
    /// written here only after someone kept it on screen.
    pub mode: String,
    /// 0.2..1: below 1 the picture is dimmed in software (sway's gamma); it
    /// cannot go brighter than the TV's own backlight.
    pub brightness: f32,
    /// 0..1: the night light all day, warmer colors with less blue; 0 is off.
    pub warmth: f32,
}

impl Default for Display {
    fn default() -> Self {
        Self { mode: "auto".into(), brightness: 1.0, warmth: 0.0 }
    }
}

/// What the remote's System settings may show about the box.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct System {
    /// A screenshot of the TV, never while it is locked.
    pub screenshot: bool,
    /// Temperatures, memory, disk and tvd's log.
    pub info: bool,
    /// What the power menus offer; an action left out is refused.
    pub power: Vec<crate::power::Action>,
}

impl Default for System {
    fn default() -> Self {
        Self { screenshot: true, info: true, power: crate::power::Action::ALL.to_vec() }
    }
}

/// Night mode: dimmer and warmer between two times of day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Night {
    pub enabled: bool,
    /// `HH:MM`, local time; it eases in over half an hour from here.
    pub from: String,
    /// `HH:MM`; it eases out over half an hour from here.
    pub to: String,
    /// 0.2..1, never above `display.brightness`.
    pub brightness: f32,
    /// 0..1, never below `display.warmth`.
    pub warmth: f32,
    /// Night audio during these hours too (see `audio.night`).
    pub audio: bool,
}

impl Default for Night {
    fn default() -> Self {
        Self { enabled: false, from: "22:00".into(), to: "07:00".into(), brightness: 0.7, warmth: 0.5, audio: false }
    }
}

/// Your own pictures, behind the home screen and in the `images` screensaver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Wallpaper {
    /// JPEG or PNG files, or folders of them. `~` is your home folder.
    pub images: Vec<PathBuf>,
    /// Show them behind the home screen, instead of the theme's gradient.
    pub home: bool,
    /// How often the home screen picture changes.
    pub change_minutes: f32,
    /// How long each picture stays in the `images` screensaver.
    pub slide_seconds: f32,
    /// A random order instead of the listed one.
    pub shuffle: bool,
}

impl Default for Wallpaper {
    fn default() -> Self {
        Self { images: Vec::new(), home: true, change_minutes: 30.0, slide_seconds: 30.0, shuffle: true }
    }
}

/// Sleep after a long time without use: the screen goes dark and the app closes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Sleep {
    pub enabled: bool,
    /// Minutes without remote input and without sound.
    pub after_minutes: f32,
    /// Close the open app when going to sleep, freeing its memory and CPU.
    pub close_apps: bool,
}

impl Default for Sleep {
    fn default() -> Self {
        Self { enabled: true, after_minutes: 60.0, close_apps: true }
    }
}

/// HDMI-CEC: the TV and rustv turn on and off together. Needs a CEC adapter (`/dev/cec*`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Cec {
    pub enabled: bool,
    /// The adapter, such as `/dev/cec0`. Unset: the first one found.
    pub device: Option<PathBuf>,
    /// Name the TV shows for this input.
    pub name: String,
    /// Waking turns the TV on and switches it to rustv; sleeping puts it in standby.
    pub power_tv: bool,
    /// Turning the TV off puts rustv to sleep; switching the TV to rustv wakes it.
    pub follow_tv: bool,
    /// The TV remote's arrows, OK, Back, play and volume buttons control rustv.
    pub remote_keys: bool,
}

impl Default for Cec {
    fn default() -> Self {
        Self { enabled: false, device: None, name: "rustv".into(), power_tv: true, follow_tv: true, remote_keys: true }
    }
}

/// Gamepads as remotes on the home screen.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Gamepad {
    /// D-pad or stick to move, A to open, B back, shoulders for volume.
    pub enabled: bool,
    /// The Guide (Xbox / PS) button closes the open app.
    pub guide_closes_app: bool,
}

impl Default for Gamepad {
    fn default() -> Self {
        Self { enabled: true, guide_closes_app: true }
    }
}

/// Colors of the shell and the remote: a metal finish, and optionally your own colors on top.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Theme {
    /// silver, titanium, champagne or gunmetal (older color preset names load as one of these).
    pub preset: String,
    /// Your own colors (`#rrggbb`), each replacing the preset's.
    pub accent: Option<String>,
    pub accent_2: Option<String>,
    pub background: Option<String>,
}

impl Default for Theme {
    fn default() -> Self {
        Self { preset: "silver".into(), accent: None, accent_2: None, background: None }
    }
}

/// Language and formats, for the shell, the remote and the overlay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Locale {
    pub language: Language,
    pub clock: Clock,
    pub temperature: Temperature,
}

impl Default for Locale {
    fn default() -> Self {
        Self { language: Language::En, clock: Clock::H24, temperature: Temperature::Celsius }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    En,
    Tr,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Clock {
    #[serde(rename = "24h")]
    H24,
    #[serde(rename = "12h")]
    H12,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Temperature {
    Celsius,
    Fahrenheit,
}

/// The household lock (the PIN itself is kept in the state directory, not here).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LockSettings {
    /// Lock the TV when it goes to sleep, if a PIN is set.
    pub on_sleep: bool,
}

/// Screen casting receivers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Cast {
    /// AirPlay receiver (UxPlay) for iPhone, iPad and Mac. Needs `uxplay` and `avahi-daemon`.
    pub airplay: bool,
    /// Name shown in the sender's AirPlay / Screen Mirroring list.
    pub name: String,
    /// Extra UxPlay options, for example `["-vd", "avdec_h264"]` to force software decoding.
    pub extra_args: Vec<String>,
}

impl Default for Cast {
    fn default() -> Self {
        Self { airplay: false, name: "rustv".into(), extra_args: Vec::new() }
    }
}

/// Debug overlay: a line of live stats drawn over everything on the TV.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Overlay {
    /// Shown at start. The remote and the API can switch it at any time.
    pub enabled: bool,
    pub position: OverlayPosition,
    /// Pango font description, such as "DejaVu Sans Mono 14".
    pub font: String,
    /// How often the numbers refresh, in milliseconds.
    pub interval_ms: u64,
    /// What to show, in this order.
    pub items: Vec<OverlayItem>,
}

impl Default for Overlay {
    fn default() -> Self {
        use OverlayItem::*;
        Self {
            enabled: false,
            position: OverlayPosition::Top,
            font: "DejaVu Sans Mono 14".into(),
            interval_ms: 1000,
            items: vec![App, Cpu, Gpu, Ram, Net, Wifi, Display, Volume, Remotes, Uptime],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlayPosition {
    Top,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlayItem {
    /// The app on screen.
    App,
    /// Load and temperature.
    Cpu,
    Gpu,
    Ram,
    /// Download and upload speed on the default route.
    Net,
    /// Wi-Fi signal strength.
    Wifi,
    /// Output resolution and refresh rate.
    Display,
    Volume,
    /// Connected remotes and other API clients.
    Remotes,
    Uptime,
    Clock,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Server {
    /// Address the API and web remote listen on.
    pub bind: String,
    /// Where the pairing token is stored. Created on first start.
    pub token_file: Option<PathBuf>,
    /// What the pairing link points at: `auto` uses `<hostname>.local` when Avahi
    /// runs (it keeps working if the IP changes), `ip` the LAN address, `hostname`
    /// always the .local name.
    pub pairing_address: PairingAddress,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PairingAddress {
    #[default]
    Auto,
    Ip,
    Hostname,
}

impl Default for Server {
    fn default() -> Self {
        Self { bind: "0.0.0.0:8765".into(), token_file: None, pairing_address: PairingAddress::Auto }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Browser {
    /// Command used to open `web` apps. `{url}` is replaced with the app URL.
    pub command: Vec<String>,
}

impl Default for Browser {
    fn default() -> Self {
        Self { command: ["flatpak", "run", "org.mozilla.firefox", "--kiosk", "{url}"].map(String::from).to_vec() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Audio {
    /// Volume change per step, 0.05 = 5%.
    pub step: f32,
    /// Upper limit for volume, 1.0 = 100%.
    pub max_volume: f32,
    /// Remember the volume for each app and the home screen, and restore it on switching.
    pub per_app_volume: bool,
    /// Night audio all the time: a compressor evens out loud and quiet (needs swh-plugins).
    pub night: bool,
}

impl Default for Audio {
    fn default() -> Self {
        Self { step: 0.05, max_volume: 1.0, per_app_volume: true, night: false }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct App {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Icon file (SVG, PNG or JPEG). Flatpak apps fall back to their own icon.
    #[serde(default)]
    pub icon: Option<PathBuf>,
    /// Extra environment variables for this app.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Optional MAC address to wake via Wake-on-LAN before launching this app.
    #[serde(default)]
    pub wake: Option<String>,
    /// Optional TCP/HTTP URL (e.g. `http://makine.lan:8096`) to wait for after Wake-on-LAN.
    #[serde(default)]
    pub wake_url: Option<String>,
    /// Seconds to wait for `wake_url` to respond (default 45, range 1..300).
    #[serde(default)]
    pub wake_timeout: Option<u64>,
    #[serde(flatten)]
    pub kind: AppKind,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AppKind {
    Flatpak {
        app_id: String,
        #[serde(default)]
        args: Vec<String>,
    },
    Command {
        command: Vec<String>,
    },
    Web {
        url: String,
    },
}

/// `scheme://host[:port]` of a URL, without credentials; other URLs (`about:home`) up to any `?` or `#`.
fn origin(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.split(['?', '#']).next().unwrap_or_default().to_string();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    format!("{scheme}://{host}")
}

impl App {
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            AppKind::Flatpak { .. } => "flatpak",
            AppKind::Command { .. } => "command",
            AppKind::Web { .. } => "web",
        }
    }

    /// Where the app comes from, for the remote's app info: the Flatpak ID, the
    /// web page's origin, or the program's name. Never a URL's path, query or
    /// credentials, nor a command's arguments, which may hold secrets.
    pub fn source(&self) -> String {
        match &self.kind {
            AppKind::Flatpak { app_id, .. } => app_id.clone(),
            AppKind::Command { command } => command
                .first()
                .map(|program| program.rsplit('/').next().unwrap_or(program).to_string())
                .unwrap_or_default(),
            AppKind::Web { url } => origin(url),
        }
    }

    /// Full command line used to start the app.
    pub fn argv(&self, browser: &Browser) -> Vec<String> {
        match &self.kind {
            AppKind::Flatpak { app_id, args } => {
                ["flatpak", "run", app_id.as_str()].into_iter().map(String::from).chain(args.iter().cloned()).collect()
            }
            AppKind::Command { command } => command.clone(),
            AppKind::Web { url } => browser.command.iter().map(|part| part.replace("{url}", url)).collect(),
        }
    }

    /// The configured icon, or the icon a Flatpak app exports.
    pub fn icon_path(&self) -> Option<PathBuf> {
        if let Some(icon) = &self.icon {
            return expand_home(icon).filter(|path| path.is_file());
        }
        let AppKind::Flatpak { app_id, .. } = &self.kind else { return None };
        let mut roots = vec![PathBuf::from("/var/lib/flatpak/exports/share/icons/hicolor")];
        if let Some(home) = std::env::var_os("HOME") {
            roots.insert(0, PathBuf::from(home).join(".local/share/flatpak/exports/share/icons/hicolor"));
        }
        let candidates = [
            format!("scalable/apps/{app_id}.svg"),
            format!("512x512/apps/{app_id}.png"),
            format!("256x256/apps/{app_id}.png"),
            format!("128x128/apps/{app_id}.png"),
        ];
        roots.iter().flat_map(|root| candidates.iter().map(move |rel| root.join(rel))).find(|path| path.is_file())
    }
}

pub fn expand_home(path: &Path) -> Option<PathBuf> {
    match path.strip_prefix("~") {
        Ok(rest) => Some(PathBuf::from(std::env::var_os("HOME")?).join(rest)),
        Err(_) => Some(path.to_path_buf()),
    }
}

/// Flatpak application ID in a `flatpak run [options] <id>` command line.
pub fn flatpak_id(argv: &[String]) -> Option<String> {
    let program = Path::new(argv.first()?).file_name()?.to_str()?;
    if program != "flatpak" {
        return None;
    }
    let mut rest = argv.iter().skip(1).skip_while(|arg| arg.as_str() != "run").skip(1);
    rest.find(|arg| !arg.starts_with('-')).cloned()
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path).with_context(|| {
            format!("reading {} (copy config/config.example.toml there to get started)", path.display())
        })?;
        Self::parse(&text).with_context(|| format!("in {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let cfg: Config = toml::from_str(text)?;
        cfg.validate()?;
        Ok(cfg)
    }

    fn validate(&self) -> Result<()> {
        let mut seen = HashSet::new();
        for app in &self.apps {
            let valid_id = !app.id.is_empty()
                && app.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
            if !valid_id {
                bail!("app id {:?}: use lowercase letters, digits, '-' or '_'", app.id);
            }
            if !seen.insert(app.id.as_str()) {
                bail!("duplicate app id {:?}", app.id);
            }
            if app.argv(&self.browser).is_empty() {
                bail!("app {:?} has an empty command", app.id);
            }
            if let Some(mac) = &app.wake {
                crate::wake::parse_mac(mac).with_context(|| format!("app {:?} wake", app.id))?;
            }
            if let Some(url) = &app.wake_url {
                if app.wake.is_none() {
                    bail!("app {:?}: wake_url requires wake (MAC address)", app.id);
                }
                crate::wake::parse_target(url).with_context(|| format!("app {:?} wake_url", app.id))?;
            }
            if let Some(secs) = app.wake_timeout {
                if !(1..=300).contains(&secs) {
                    bail!("app {:?}: wake_timeout must be between 1 and 300 seconds", app.id);
                }
            }
        }
        if !self.browser.command.iter().any(|part| part.contains("{url}")) {
            bail!("browser.command must contain {{url}}");
        }
        if !(0.0..=1.0).contains(&self.audio.step) || self.audio.max_volume <= 0.0 {
            bail!("audio.step must be within 0..1 and audio.max_volume above 0");
        }
        // The font ends up in a sway command, where these characters have meaning.
        if self.overlay.font.trim().is_empty() || self.overlay.font.contains([';', ',', '"', '\'', '\n']) {
            bail!("overlay.font must be a plain Pango font description, such as \"DejaVu Sans Mono 14\"");
        }
        if !(0.1..=1440.0).contains(&self.screensaver.idle_minutes) {
            bail!("screensaver.idle_minutes must be between 0.1 and 1440");
        }
        crate::theme::validate(&self.theme)?;
        if !(0.0..=1.0).contains(&self.shell.sound_volume) {
            bail!("shell.sound_volume must be within 0..1");
        }
        if self.cast.name.trim().is_empty() {
            bail!("cast.name must not be empty");
        }
        if !(1.0..=1440.0).contains(&self.sleep.after_minutes) {
            bail!("sleep.after_minutes must be between 1 and 1440");
        }
        if !(0.2..=1.0).contains(&self.display.brightness) {
            bail!("display.brightness must be between 0.2 and 1");
        }
        if !(0.0..=1.0).contains(&self.display.warmth) {
            bail!("display.warmth must be between 0 and 1");
        }
        if crate::night::parse(&self.night.from).is_none() || crate::night::parse(&self.night.to).is_none() {
            bail!("night.from and night.to must be times like 22:00");
        }
        if !(0.2..=1.0).contains(&self.night.brightness) {
            bail!("night.brightness must be between 0.2 and 1");
        }
        if !(0.0..=1.0).contains(&self.night.warmth) {
            bail!("night.warmth must be between 0 and 1");
        }
        if self.display.mode != "auto" {
            crate::display::Mode::parse(&self.display.mode)
                .context("display.mode must be auto or like 1920x1080@60")?;
        }
        if !(1.0..=1440.0).contains(&self.wallpaper.change_minutes) {
            bail!("wallpaper.change_minutes must be between 1 and 1440");
        }
        if !(5.0..=3600.0).contains(&self.wallpaper.slide_seconds) {
            bail!("wallpaper.slide_seconds must be between 5 and 3600");
        }
        // The CEC OSD name: at most 14 printable ASCII characters.
        let name = &self.cec.name;
        if name.is_empty() || name.len() > 14 || !name.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
            bail!("cec.name must be 1 to 14 plain ASCII characters");
        }
        if self.overlay.interval_ms < 250 {
            bail!("overlay.interval_ms must be at least 250");
        }
        Ok(())
    }
}

pub fn load_or_create_token(cfg: &Config) -> Result<String> {
    let path = cfg.server.token_file.clone().unwrap_or_else(|| config_dir().join("token"));
    if path.exists() {
        let token = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let token = token.trim().to_string();
        if token.len() < 16 || !token.chars().all(|c| c.is_ascii_alphanumeric()) {
            bail!("{}: token must be at least 16 letters or digits", path.display());
        }
        return Ok(token);
    }

    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).context("generating token")?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .with_context(|| format!("creating {}", path.display()))?;
    writeln!(file, "{token}")?;
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_example_config() {
        let cfg: Config = toml::from_str(include_str!("../../../config/config.example.toml")).unwrap();
        cfg.validate().unwrap();
        assert!(!cfg.apps.is_empty());
    }

    #[test]
    fn web_app_uses_browser_command() {
        let cfg: Config =
            toml::from_str("[[app]]\nid = \"q\"\nname = \"Q\"\nkind = \"web\"\nurl = \"http://x:8080\"\n").unwrap();
        let argv = cfg.apps[0].argv(&cfg.browser);
        assert_eq!(argv.last().unwrap(), "http://x:8080");
        assert_eq!(flatpak_id(&argv).as_deref(), Some("org.mozilla.firefox"));
    }

    #[test]
    fn source_never_shows_secrets() {
        assert_eq!(origin("https://user:pw@tv.lan:8443/path?token=x#y"), "https://tv.lan:8443");
        assert_eq!(origin("http://localhost:8080"), "http://localhost:8080");
        assert_eq!(origin("about:home"), "about:home");
        assert_eq!(origin("about:blank?x=1"), "about:blank");
        let cfg: Config = toml::from_str(
            "[[app]]\nid = \"m\"\nname = \"M\"\nkind = \"command\"\ncommand = [\"/usr/bin/mpv\", \"--pw=x\"]\n",
        )
        .unwrap();
        assert_eq!(cfg.apps[0].source(), "mpv");
    }

    #[test]
    fn finds_flatpak_id() {
        assert_eq!(flatpak_id(&argv(&["flatpak", "run", "--branch=stable", "a.b.C", "--x"])).as_deref(), Some("a.b.C"));
        assert_eq!(flatpak_id(&argv(&["/usr/bin/flatpak", "run", "a.b.C"])).as_deref(), Some("a.b.C"));
        assert_eq!(flatpak_id(&argv(&["mpv", "run", "x"])), None);
    }

    #[test]
    fn rejects_duplicate_ids() {
        let text = "[[app]]\nid = \"a\"\nname = \"A\"\nkind = \"command\"\ncommand = [\"true\"]\n".repeat(2);
        let cfg: Config = toml::from_str(&text).unwrap();
        assert!(cfg.validate().is_err());
    }
}
