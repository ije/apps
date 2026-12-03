use std::{collections::BTreeMap, fmt::Write};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Behavior {
  Native,
  Throw,
  Reject,
  FailedEvent,
  Local,
  False,
  True,
  Absent,
  Ignore,
  MenuCheck,
  Opacity,
  One,
  ResizeOnly,
  EmptyImage,
  Defaults,
  EmptySession,
  NoInstance,
  NoEvent,
  HostLocale,
  Guarded,
}
use Behavior::*;

struct Group {
  owner: &'static str,
  members: &'static str,
  wire: &'static str,
  mac: Behavior,
  windows: Behavior,
  linux: Behavior,
}

macro_rules! operations {
  ($($owner:literal { $($members:literal => $wire:literal, $mac:ident, $win:ident, $linux:ident;)* })*) => {
    &[$($(Group { owner: $owner, members: $members, wire: $wire, mac: $mac, windows: $win, linux: $linux },)*)*]
  };
}

const OPERATIONS: &[Group] = operations! {
  "BrowserWindow" {
    "center unmaximize showInactive moveTop hide blur setMinimumSize setMaximumSize setResizable setMovable setMinimizable setMaximizable setClosable setAlwaysOnTop" => "", Native, Native, Throw;
    "setSkipTaskbar setIcon removeMenu" => "", Ignore, Throw, Throw;
    "setMenu" => "", MenuCheck, Throw, Throw;
    "setHasShadow setIgnoreMouseEvents setFocusable setAspectRatio flashFrame" => "", Native, Throw, Throw;
    "setProgressBar" => "app.progress", Native, Throw, Throw;
    "setVisibleOnAllWorkspaces" => "", Native, Ignore, Throw;
    "isVisibleOnAllWorkspaces" => "", Native, False, Native;
    "setVibrancy" => "", Native, Ignore, Ignore;
    "setOpacity" => "", Native, Throw, Opacity;
    "getOpacity" => "", Native, Native, One;
    "setContentProtection" => "", Native, Native, Ignore;
    "isContentProtected" => "", Native, Native, False;
    "setBounds setContentBounds setPosition" => "", Native, Native, ResizeOnly;
  }
  "app" {
    "requestSingleInstanceLock" => "app.singleInstance", Native, Local, Local;
    "releaseSingleInstanceLock" => "app.releaseInstance", Native, Local, Local;
    "hasSingleInstanceLock" => "", Native, Local, Local;
    "setAsDefaultProtocolClient isDefaultProtocolClient" => "app.protocolClient", Native, False, False;
    "showAboutPanel setAboutPanelOptions" => "app.about", Native, Throw, Throw;
    "getLoginItemSettings setLoginItemSettings" => "app.loginItem", Native, Throw, Throw;
    "dock getBadgeCount badgeCount isEmojiPanelSupported" => "", Native, Absent, Absent;
    "hide show" => "app.hidden", Native, Absent, Absent;
    "isHidden isActive" => "app.state", Native, Absent, Absent;
    "setActivationPolicy" => "app.activationPolicy", Native, Absent, Absent;
    "setBadgeCount" => "app.badge", Native, Absent, Absent;
    "showEmojiPanel" => "app.emojiPanel", Native, Absent, Absent;
    "addRecentDocument clearRecentDocuments" => "app.recentDocument", Native, Absent, Absent;
    "getLocale getSystemLocale getPreferredSystemLanguages getLocaleCountryCode" => "app.locale", Native, HostLocale, HostLocale;
    "getFileIcon" => "image.fileIcon", Native, EmptyImage, EmptyImage;
    "activate open-url open-file second-instance" => "", Native, NoEvent, NoEvent;
  }
  "app.dock" {
    "bounce" => "app.attention", Native, Absent, Absent;
    "cancelBounce" => "app.cancelAttention", Native, Absent, Absent;
    "downloadFinished" => "app.downloadFinished", Native, Absent, Absent;
    "setIcon" => "app.icon", Native, Absent, Absent;
  }
  "clipboard" {
    "readText" => "clipboard.readText", Native, Throw, Native;
    "readHTML" => "clipboard.readHTML", Native, Throw, Native;
    "readRTF readImage readBuffer" => "clipboard.read", Native, Throw, Native;
    "write writeText writeHTML writeRTF writeImage writeBuffer" => "clipboard.write", Native, Throw, Native;
    "availableFormats has" => "clipboard.formats", Native, Throw, Native;
    "clear" => "clipboard.clear", Native, Throw, Native;
  }
  "shell" {
    "openExternal" => "shell.openExternal", Native, Reject, Native;
    "openPath" => "shell.openPath", Native, Reject, Native;
    "showItemInFolder" => "shell.showItemInFolder", Native, Throw, Native;
  }
  "dialog" {
    "showOpenDialog" => "dialog.open", Native, Reject, Native;
    "showOpenDialogSync" => "dialog.open", Native, Throw, Native;
    "showSaveDialog" => "dialog.save", Native, Reject, Native;
    "showSaveDialogSync" => "dialog.save", Native, Throw, Native;
    "showMessageBox" => "dialog.message", Native, Reject, Reject;
    "showMessageBoxSync showErrorBox" => "dialog.message", Native, Throw, Throw;
  }
  "Notification" {
    "isSupported" => "", Native, False, False;
    "show" => "notification.show", Native, FailedEvent, FailedEvent;
    "close" => "notification.close", Native, Guarded, Guarded;
  }
  "nativeTheme" {
    "themeSource" => "theme.set", Native, Defaults, Native;
    "shouldUseDarkColors shouldUseHighContrastColors shouldUseDarkColorsForSystemIntegratedUI shouldUseInvertedColorScheme inForcedColorsMode prefersReducedTransparency shouldDifferentiateWithoutColor" => "theme.get", Native, Defaults, Native;
  }
  "Menu" {
    "setApplicationMenu" => "menu.set", Native, Local, Local;
    "popup" => "menu.popup", Native, Throw, Throw;
  }
  "Tray" {
    "constructor" => "tray.create", Native, Throw, Throw;
    "destroy" => "tray.destroy", Native, NoInstance, NoInstance;
    "setImage" => "tray.image", Native, NoInstance, NoInstance;
    "setPressedImage" => "tray.pressedImage", Native, NoInstance, NoInstance;
    "setToolTip" => "tray.toolTip", Native, NoInstance, NoInstance;
    "setTitle" => "tray.title", Native, NoInstance, NoInstance;
    "getTitle" => "tray.getTitle", Native, NoInstance, NoInstance;
    "getGUID" => "tray.guid", Native, NoInstance, NoInstance;
    "getBounds" => "tray.bounds", Native, NoInstance, NoInstance;
    "setIgnoreDoubleClickEvents" => "tray.ignoreDoubleClick", Native, NoInstance, NoInstance;
    "getIgnoreDoubleClickEvents" => "tray.getIgnoreDoubleClick", Native, NoInstance, NoInstance;
    "setContextMenu" => "tray.menu", Native, NoInstance, NoInstance;
    "popUpContextMenu" => "tray.popup", Native, NoInstance, NoInstance;
    "closeContextMenu" => "tray.close", Native, NoInstance, NoInstance;
  }
  "safeStorage" {
    "isEncryptionAvailable" => "safeStorage.available", Native, Throw, Throw;
    "encryptString" => "safeStorage.encrypt", Native, Throw, Throw;
    "decryptString" => "safeStorage.decrypt", Native, Throw, Throw;
  }
  "globalShortcut" {
    "register registerAll" => "shortcut.register", Native, Throw, Throw;
    "unregister unregisterAll" => "shortcut.unregister", Native, Guarded, Guarded;
  }
  "powerSaveBlocker" {
    "start" => "power.block", Native, Throw, Throw;
    "stop" => "power.unblock", Native, Guarded, Guarded;
  }
  "powerMonitor" {
    "on addListener prependListener" => "power.init", Native, Throw, Throw;
    "getSystemIdleTime getSystemIdleState" => "power.idle", Native, Throw, Throw;
    "getCurrentThermalState" => "power.thermal", Native, Throw, Throw;
    "isOnBatteryPower" => "power.battery", Native, Throw, Throw;
  }
  "systemPreferences" {
    "getAccentColor getColor getSystemColor" => "prefs.color", Native, Throw, Throw;
    "getEffectiveAppearance effectiveAppearance" => "prefs.appearance", Native, Throw, Throw;
    "getMediaAccessStatus" => "prefs.media", Native, Throw, Throw;
    "askForMediaAccess" => "prefs.askMedia", Native, Reject, Reject;
    "promptTouchID" => "prefs.promptTouchID", Native, Reject, Reject;
    "canPromptTouchID" => "prefs.touchID", Native, Throw, Throw;
    "isTrustedAccessibilityClient" => "prefs.trusted", Native, Throw, Throw;
    "getUserDefault" => "prefs.getDefault", Native, Throw, Throw;
    "setUserDefault" => "prefs.setDefault", Native, Throw, Throw;
    "removeUserDefault" => "prefs.removeDefault", Native, Throw, Throw;
    "registerDefaults" => "prefs.registerDefaults", Native, Throw, Throw;
    "isSwipeTrackingFromScrollEventsEnabled" => "prefs.swipe", Native, Throw, Throw;
    "getAnimationSettings" => "prefs.animation", Native, Throw, Throw;
  }
  "screen" {
    "getAllDisplays getPrimaryDisplay getDisplayNearestPoint getDisplayMatching on addListener prependListener" => "screen.displays", Native, Throw, Throw;
    "getCursorScreenPoint" => "screen.cursor", Native, Throw, Throw;
  }
  "net" {
    "isOnline online" => "", Native, True, Native;
  }
  "session" {
    "clearStorageData clearCache cookies.get cookies.remove" => "", Native, EmptySession, EmptySession;
  }
  "utilityProcess" {
    "fork" => "", Native, Throw, Native;
  }
};

impl Group {
  fn behavior(&self, target: &str) -> Behavior {
    match target {
      "macos" => self.mac,
      "windows" => self.windows,
      "linux" => self.linux,
      _ => panic!("Unknown desktop target {target}"),
    }
  }
}

pub struct Platform {
  suffix: String,
  members: BTreeMap<String, (Behavior, String)>,
  unavailable: BTreeMap<String, (&'static str, String)>,
  window_overrides: String,
}

impl Platform {
  pub fn new(target: &str) -> Self {
    let os = match target {
      "macos" => "darwin",
      "windows" => "win32",
      "linux" => "linux",
      _ => panic!("Unknown desktop target {target}"),
    };
    let suffix = format!("() is not supported on {os}");
    let mut members = BTreeMap::new();
    let mut unavailable = BTreeMap::new();
    let mut stubs = Vec::new();
    let mut methods = Vec::new();
    for group in OPERATIONS {
      let behavior = group.behavior(target);
      for member in group.members.split_whitespace() {
        let public = format!("{}.{member}", group.owner);
        let mut wire = group.wire.to_owned();
        if !wire.is_empty() && behavior != Native {
          let (_, first) = unavailable
            .entry(wire.clone())
            .or_insert_with(|| (group.wire, public.clone()));
          if *first != public && matches!(behavior, Throw | Reject) {
            wire.clone_from(&public);
            assert!(
              unavailable
                .insert(wire.clone(), (group.wire, public.clone()))
                .is_none()
            );
          }
        }
        assert!(members.insert(public, (behavior, wire)).is_none());
        if group.owner == "BrowserWindow" && behavior != group.mac {
          let body = match behavior {
            Throw => {
              stubs.push(format!("'{member}'"));
              continue;
            }
            Ignore => "() { state(this); }",
            Opacity => "(value) { state(this); num(value, 'opacity'); }",
            One => "() { state(this); return 1; }",
            False => "() { state(this); return false; }",
            _ => continue,
          };
          methods.push(format!("{member}{body}"));
        }
      }
    }
    let mut window_overrides = String::new();
    if !stubs.is_empty() {
      writeln!(window_overrides, "for (const method of [{}]) BrowserWindow.prototype[method] = () => {{ throw Error('BrowserWindow.' + method + {suffix:?}); }};", stubs.join(",")).unwrap();
    }
    if !methods.is_empty() {
      writeln!(
        window_overrides,
        "Object.assign(BrowserWindow.prototype, {{ {} }});",
        methods.join(",")
      )
      .unwrap();
    }
    Self {
      suffix,
      members,
      unavailable,
      window_overrides,
    }
  }

  pub fn javascript(&self, mut source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    while let Some((before, marker)) = source.split_once("__platform") {
      output.push_str(before);
      if let Some(rest) = marker.strip_prefix("WindowOverrides();") {
        output.push_str(&self.window_overrides);
        source = rest;
      } else if let Some(rest) = marker.strip_prefix("ErrorSuffix") {
        write!(output, "{:?}", self.suffix).unwrap();
        source = rest;
      } else {
        let (kind, args) = marker
          .split_once("('")
          .expect("Invalid Electron platform expression");
        let (public, rest) = args
          .split_once("')")
          .expect("Expected an Electron member name");
        let (behavior, wire) = self
          .members
          .get(public)
          .unwrap_or_else(|| panic!("Unknown Electron member {public}"));
        match kind {
          "Available" => output.push_str(if *behavior == Native { "true" } else { "false" }),
          "Operation" if !wire.is_empty() => write!(output, "'{wire}'").unwrap(),
          _ => panic!("Invalid Electron platform expression {kind} for {public}"),
        }
        source = rest;
      }
    }
    output.push_str(source);
    output
  }

  pub fn native_dispatch(&self) -> String {
    let mut code = format!(
      "const UNSUPPORTED: &str = {:?};\nfn native_operation(op: &str) -> (&str, Option<&'static str>) {{\n",
      self.suffix
    );
    if self.unavailable.is_empty() {
      code.push_str("(op, None)\n");
    } else {
      code.push_str("match op {\n");
      for (key, (wire, public)) in &self.unavailable {
        writeln!(code, "{key:?} => ({wire:?}, Some({public:?})),").unwrap();
      }
      code.push_str("_ => (op, None),\n}\n");
    }
    code.push_str("}\n");
    code
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::{collections::BTreeSet, fs, path::Path};

  #[test]
  fn compatibility_matrix() {
    let mut sections = BTreeMap::<_, Vec<String>>::new();
    let mut names = BTreeSet::new();
    for group in OPERATIONS {
      let label = |behavior| match behavior {
        Native => "Supported",
        Throw => "Throws",
        Reject => "Rejects promise",
        FailedEvent => "Emits `failed`",
        Local => "Process-local",
        False => "Returns false",
        True => "Returns true",
        Absent => "Absent",
        Ignore => "No effect",
        MenuCheck => "Validates menu only",
        Opacity => "Validates opacity only",
        One => "Returns 1",
        ResizeOnly => "Same position only",
        EmptyImage => "Empty image",
        Defaults => "Local theme defaults",
        EmptySession => "Empty until first view¹",
        NoInstance => "No tray instance",
        NoEvent => "Event does not fire",
        HostLocale => "Host locale",
        Guarded => "No active registration",
      };
      let common = (
        group.owner,
        label(group.mac),
        label(group.windows),
        label(group.linux),
      );
      for member in group.members.split_whitespace() {
        assert!(names.insert((group.owner, member)), "Duplicate {member}");
        sections
          .entry(common)
          .or_default()
          .push(format!("`{member}`"));
      }
    }
    let mut matrix =
      String::from("| API | Members | macOS | Windows | Linux |\n|---|---|---|---|---|\n");
    for ((owner, mac, windows, linux), members) in sections {
      writeln!(
        matrix,
        "| `{owner}` | {} | {mac} | {windows} | {linux} |",
        members.join(", ")
      )
      .unwrap();
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/COMPATIBILITY_ELECTRON.md");
    let doc = fs::read_to_string(&path).unwrap();
    let (before, rest) = doc.split_once("<!-- electron-platform -->\n").unwrap();
    let (old, after) = rest.split_once("<!-- /electron-platform -->").unwrap();
    if std::env::var_os("APPS_UPDATE_ELECTRON_DOCS").is_some() {
      fs::write(
        path,
        format!("{before}<!-- electron-platform -->\n{matrix}<!-- /electron-platform -->{after}"),
      )
      .unwrap();
    } else {
      assert_eq!(
        old, matrix,
        "Run APPS_UPDATE_ELECTRON_DOCS=1 cargo test -p apps-runtime --test desktop compatibility_matrix"
      );
    }
  }
}
