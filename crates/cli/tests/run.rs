use std::process::Command;

#[test]
fn reports_defaults_and_rejects_invalid_arguments() {
  let directory = tempfile::tempdir().unwrap();
  for (args, expected) in [
    (
      vec!["--help"],
      "apps run [entry] [--watch|-W] [--devtools|-D]",
    ),
    (vec!["run", "--help"], "Watching is off by default"),
    (vec!["build", "--help"], "apps build [entry]"),
    (vec!["run"], "No entry found"),
    (vec!["build"], "No entry found"),
    (vec!["dev"], "Unknown command: dev"),
    (vec!["run", "--invalid"], "Unknown option: --invalid"),
    (
      vec!["run", "--out-dir", "output"],
      "Unknown option: --out-dir",
    ),
    (vec!["build", "--watch"], "Unknown option: --watch"),
    (vec!["build", "-D"], "Unknown option: -D"),
    (vec!["check"], "Unknown command: check"),
    (vec!["check", "--help"], "Unknown command: check"),
    (
      vec!["build", "one.js", "two.js"],
      "Unexpected argument: two.js",
    ),
  ] {
    let output = Command::new(env!("CARGO_BIN_EXE_apps"))
      .args(&args)
      .current_dir(directory.path())
      .output()
      .unwrap();
    let text = format!(
      "{}{}",
      String::from_utf8_lossy(&output.stdout),
      String::from_utf8_lossy(&output.stderr)
    );
    assert!(text.contains(expected), "{args:?}: {text}");
    assert!(!text.contains("apps check"));
    assert_eq!(
      output.status.success(),
      args.contains(&"--help") && args[0] != "check"
    );
  }
}

#[cfg(unix)]
mod process {
  use super::*;
  use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, ExitStatus, Stdio},
    time::{Duration, Instant},
  };

  struct App {
    directory: tempfile::TempDir,
    root: PathBuf,
    child: Option<Child>,
  }

  impl App {
    fn new() -> Self {
      let directory = tempfile::tempdir().unwrap();
      let root = directory.path().canonicalize().unwrap().join("project");
      fs::create_dir(&root).unwrap();
      let runtime = directory.path().join("runtime");
      fs::write(&runtime, "#!/bin/sh\nfd=${1#--bundle-fd=}; shift\nhead -n 1 <&$fd > \"$APPS_RUN_BUNDLE\"\nprintf '%s\\n' \"$*\" >> \"$APPS_RUN_LOG\"\nexit \"${APPS_RUN_EXIT:-0}\"\n").unwrap();
      fs::set_permissions(runtime, fs::Permissions::from_mode(0o755)).unwrap();
      Self {
        directory,
        root,
        child: None,
      }
    }

    fn command(&self) -> Command {
      let mut command = Command::new(env!("CARGO_BIN_EXE_apps"));
      command
        .arg("run")
        .current_dir(&self.root)
        .env("APPS_RUNTIME", self.directory.path().join("runtime"))
        .env("APPS_RUN_BUNDLE", self.directory.path().join("bundle.json"))
        .env("APPS_RUN_LOG", self.directory.path().join("launches"));
      command
    }

    fn launches(&self) -> String {
      fs::read_to_string(self.directory.path().join("launches")).unwrap_or_default()
    }

    fn wait(&mut self, count: usize) {
      let deadline = Instant::now() + Duration::from_secs(60);
      loop {
        let launches = self.launches().lines().count();
        if launches == count {
          break;
        }
        assert!(launches < count, "Unexpected launch: {}", self.launches());
        assert!(
          self.child.as_mut().unwrap().try_wait().unwrap().is_none(),
          "Watcher exited"
        );
        assert!(
          Instant::now() < deadline,
          "Expected {count} launches, got {launches}"
        );
        std::thread::sleep(Duration::from_millis(25));
      }
    }

    fn stop(&mut self) -> Option<ExitStatus> {
      let child = self.child.as_mut()?;
      if let Some(status) = child.try_wait().unwrap() {
        return Some(status);
      }
      let _ = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .output();
      let deadline = Instant::now() + Duration::from_secs(3);
      while Instant::now() < deadline {
        if let Some(status) = child.try_wait().unwrap() {
          return Some(status);
        }
        std::thread::sleep(Duration::from_millis(25));
      }
      let _ = child.kill();
      child.wait().ok()
    }
  }

  impl Drop for App {
    fn drop(&mut self) {
      self.stop();
    }
  }

  #[test]
  fn resolves_default_entries_and_forwards_devtools_and_exit_status() {
    let app = App::new();
    fs::write(
      app.root.join("index.ts"),
      "const n: number = 42; console.log(n);",
    )
    .unwrap();
    fs::write(app.root.join("index.js"), "invalid javascript !!!").unwrap();
    let output = app.command().output().unwrap();
    assert!(
      output.status.success(),
      "{}",
      String::from_utf8_lossy(&output.stderr)
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("watching"));
    let bundle: apps_runtime::bundle::Bundle =
      serde_json::from_slice(&fs::read(app.directory.path().join("bundle.json")).unwrap()).unwrap();
    assert!(bundle.files["app.js"].contains("42"));
    assert!(bundle.files["app.js"].contains("\"map\":"));
    assert!(!bundle.packaged);
    assert!(!app.root.join(".apps").exists());
    assert!(!app.root.join("dist").exists());
    fs::remove_file(app.root.join("index.ts")).unwrap();
    fs::write(app.root.join("index.js"), "console.log(42);").unwrap();
    for args in [
      vec!["-D"],
      vec!["--devtools", "index.js"],
      vec!["index.js", "-D"],
      vec!["index.js", "a", "--flag", "--", "-W"],
    ] {
      let output = app
        .command()
        .args(args)
        .env("APPS_RUN_EXIT", "7")
        .output()
        .unwrap();
      assert_eq!(
        output.status.code(),
        Some(7),
        "{}",
        String::from_utf8_lossy(&output.stderr)
      );
    }
    let (ts, js) = (app.root.join("index.ts"), app.root.join("index.js"));
    let (ts, js) = (ts.display(), js.display());
    assert_eq!(
      app.launches(),
      format!(
        "-- {ts}\n--devtools -- {js}\n--devtools -- {js}\n--devtools -- {js}\n-- {js} a --flag -W\n"
      )
    );
  }

  #[test]
  fn devtools_server_keeps_its_port_file_across_restarts() {
    let mut app = App::new();
    // Like the devtools library: reuse the saved port and token, or save new ones.
    fs::write(
      app.directory.path().join("runtime"),
      "#!/bin/sh\nfd=${1#--bundle-fd=}; shift\nhead -n 1 <&$fd > /dev/null\nprintf '%s %s\\n' \"$*\" \"$(cat \"$APPS_DEVTOOLS_MCP_FILE\" 2>/dev/null)\" >> \"$APPS_RUN_LOG\"\nprintf '4242 token' > \"$APPS_DEVTOOLS_MCP_FILE\"\n",
    )
    .unwrap();
    let entry = app.root.join("index.js");
    fs::write(&entry, "console.log(1);").unwrap();
    app.child = Some(
      app
        .command()
        .args(["-W", "--enable-devtools-mcp", "--devtools-mcp-port", "0"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap(),
    );
    app.wait(1);
    fs::write(&entry, "console.log(2);").unwrap();
    app.wait(2);
    let entry = entry.display();
    assert_eq!(
      app.launches(),
      format!("--devtools-mcp=0 -- {entry} \n--devtools-mcp=0 -- {entry} 4242 token\n")
    );
    // The folder of the token is private, also where the temp folder is shared, like /tmp on Linux.
    let folder = fs::read_dir(std::env::temp_dir())
      .unwrap()
      .flatten()
      .map(|entry| entry.path())
      .find(|path| fs::read_to_string(path.join("devtools")).is_ok_and(|text| text == "4242 token"))
      .unwrap();
    assert_eq!(
      fs::metadata(folder).unwrap().permissions().mode() & 0o777,
      0o700
    );
  }

  #[test]
  fn starts_the_app_with_the_variables_of_env_files() {
    let app = App::new();
    fs::write(
      app.directory.path().join("runtime"),
      "#!/bin/sh\nhead -n 1 > \"$APPS_RUN_BUNDLE\"\nprintf '%s %s %s\\n' \"$SECRET\" \"$KEEP\" \"$LOCAL\" >> \"$APPS_RUN_LOG\"\n",
    )
    .unwrap();
    fs::write(app.root.join("package.json"), "{}").unwrap();
    fs::write(app.root.join(".env"), "SECRET=hidden\nKEEP=file\nLOCAL=a\n").unwrap();
    fs::write(app.root.join(".env.development.local"), "LOCAL=b\n").unwrap();
    fs::write(
      app.root.join("index.js"),
      "console.log(process.env.SECRET);",
    )
    .unwrap();
    let output = app.command().env("KEEP", "real").output().unwrap();
    assert!(
      output.status.success(),
      "{}",
      String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(app.launches(), "hidden real b\n");
    let bundle = fs::read_to_string(app.directory.path().join("bundle.json")).unwrap();
    assert!(!bundle.contains("hidden"));
  }

  #[test]
  fn streams_large_bundles_from_read_only_projects() {
    let app = App::new();
    let value = "large bundle 🫖".repeat(16384);
    fs::write(
      app.root.join("index.js"),
      format!("console.log({value:?});"),
    )
    .unwrap();
    fs::set_permissions(&app.root, fs::Permissions::from_mode(0o555)).unwrap();
    let output = app.command().env("APPS_RUNTIME", "../runtime").output();
    fs::set_permissions(&app.root, fs::Permissions::from_mode(0o755)).unwrap();
    let output = output.unwrap();
    assert!(
      output.status.success(),
      "{}",
      String::from_utf8_lossy(&output.stderr)
    );
    let bundle: apps_runtime::bundle::Bundle =
      serde_json::from_slice(&fs::read(app.directory.path().join("bundle.json")).unwrap()).unwrap();
    let app_js = &bundle.files["app.js"];
    assert!(app_js.is_ascii());
    let module: serde_json::Value = serde_json::from_str(
      app_js
        .trim_end()
        .strip_prefix("$appsDefine(")
        .and_then(|source| source.strip_suffix(");"))
        .unwrap(),
    )
    .unwrap();
    assert!(
      module["map"]["sourcesContent"][0]
        .as_str()
        .unwrap()
        .contains(&value)
    );
    assert_eq!(fs::read_dir(&app.root).unwrap().count(), 1);
  }

  #[test]
  fn watches_imports_atomic_saves_and_dependency_changes() {
    let mut app = App::new();
    let shared = app.directory.path().join("shared.ts");
    fs::write(&shared, "export const value = 1;").unwrap();
    let package = app.root.join("node_modules/dep");
    fs::create_dir_all(&package).unwrap();
    fs::write(
      package.join("package.json"),
      r#"{"main":"index.js","type":"module"}"#,
    )
    .unwrap();
    fs::write(package.join("index.js"), "export const other = 2;").unwrap();
    let entry = app.root.join("index.ts");
    let source =
      "import {value} from '../shared.ts'; import {other} from 'dep'; console.log(value, other);";
    fs::write(&entry, source).unwrap();
    app.child = Some(
      app
        .command()
        .args(["-W", "--devtools"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap(),
    );
    app.wait(1);
    fs::write(app.root.join("unused.ts"), "console.log('unused');").unwrap();
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(app.launches().lines().count(), 1);
    let saved = shared.with_extension("tmp");
    fs::write(&saved, "export const value = 3;").unwrap();
    fs::rename(saved, &shared).unwrap();
    app.wait(2);
    fs::write(package.join("index.js"), "export const other = 4;").unwrap();
    app.wait(3);
    fs::write(app.root.join("next.ts"), "export const next = 5;").unwrap();
    fs::write(&entry, "import {next} from './next.ts'; console.log(next);").unwrap();
    app.wait(4);
    fs::write(&shared, "export const value = 6;").unwrap();
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(app.launches().lines().count(), 4);
    fs::write(app.root.join("next.ts"), "export const next = 7;").unwrap();
    app.wait(5);
    fs::remove_file(app.root.join("next.ts")).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(app.launches().lines().count(), 5);
    fs::write(app.root.join("next.ts"), "export const next = 8;").unwrap();
    app.wait(6);
    assert!(
      app
        .launches()
        .lines()
        .all(|line| line.starts_with("--devtools -- "))
    );
    assert!(!app.root.join(".apps").exists());
  }

  #[test]
  fn watch_updates_only_changed_pages_and_restarts_for_main_changes() {
    let mut app = App::new();
    let reloads = app.directory.path().join("reloads");
    fs::write(
            app.directory.path().join("runtime"),
            "#!/bin/sh\nfd=${1#--bundle-fd=}; shift\nhead -n 1 <&$fd > \"$APPS_RUN_BUNDLE\"\nprintf '%s\\n' \"$*\" >> \"$APPS_RUN_LOG\"\nexec cat <&$fd > \"$APPS_RUN_RELOADS\"\n",
        )
        .unwrap();
    let entry = app.root.join("index.js");
    let main = "import {BrowserWindow} from 'electron'; new BrowserWindow().loadFile('index.html'); new BrowserWindow().loadFile('other.html');";
    fs::write(&entry, main).unwrap();
    fs::write(
      app.root.join("index.html"),
      "<style>h1{color:red}</style><link rel=stylesheet href=./a.css><script type=module src=./page.js></script>",
    )
    .unwrap();
    fs::write(
      app.root.join("other.html"),
      "<script type=module src=./other.js></script>",
    )
    .unwrap();
    fs::write(app.root.join("a.css"), "p{color:red}").unwrap();
    fs::write(app.root.join("b.css"), "b{color:red}").unwrap();
    fs::write(
      app.root.join("page.js"),
      "import './b.css'; console.log('page 1');",
    )
    .unwrap();
    fs::write(app.root.join("other.js"), "console.log('other 1');").unwrap();
    app.child = Some(
      app
        .command()
        .arg("--watch")
        .env("APPS_RUN_RELOADS", &reloads)
        .stdout(Stdio::null())
        .spawn()
        .unwrap(),
    );
    app.wait(1);
    let mut count = 0;
    let mut next = |change: &dyn Fn()| {
      change();
      count += 1;
      let deadline = Instant::now() + Duration::from_secs(60);
      loop {
        let text = fs::read_to_string(&reloads).unwrap_or_default();
        if text.ends_with('\n')
          && let Some(line) = text.lines().nth(count - 1)
        {
          break serde_json::from_str::<serde_json::Value>(line).unwrap();
        }
        assert!(Instant::now() < deadline, "Expected update {count}");
        std::thread::sleep(Duration::from_millis(25));
      }
    };
    let update = next(&|| {
      fs::write(
        app.root.join("page.js"),
        "import './b.css'; console.log('page 2');",
      )
      .unwrap()
    });
    assert_eq!(update["pages"], serde_json::json!({"index.html": "reload"}));
    let patch = update["files"].as_object().unwrap();
    assert_eq!(patch.len(), 1);
    let [_, _, middle, _] = patch
      .values()
      .next()
      .unwrap()
      .as_array()
      .unwrap()
      .as_slice()
    else {
      panic!("Expected a patch");
    };
    assert!(middle.as_str().unwrap().contains("page 2"));
    assert!(middle.as_str().unwrap().len() < 1000);
    let update = next(&|| fs::write(app.root.join("other.js"), "console.log('other 2');").unwrap());
    assert_eq!(update["pages"], serde_json::json!({"other.html": "reload"}));
    let update = next(&|| fs::write(app.root.join("a.css"), "p{color:blue}").unwrap());
    let sheets = &update["pages"]["index.html"];
    assert_eq!(sheets[0][1], "p{color:blue}");
    assert!(sheets[0][0].is_u64() && update["pages"].as_object().unwrap().len() == 1);
    let update = next(&|| fs::write(app.root.join("b.css"), "b{color:blue}").unwrap());
    assert_eq!(
      update["pages"]["index.html"],
      serde_json::json!([[app.root.join("b.css"), "b{color:blue}"]])
    );
    let html = "<style>h1{color:blue}</style><link rel=stylesheet href=./a.css><script type=module src=./page.js></script>";
    let update = next(&|| fs::write(app.root.join("index.html"), html).unwrap());
    assert_eq!(update["pages"]["index.html"][0][1], "h1{color:blue}");
    let update = next(&|| fs::write(app.root.join("index.html"), format!("<p>{html}")).unwrap());
    assert_eq!(update["pages"], serde_json::json!({"index.html": "reload"}));
    assert_eq!(app.launches().lines().count(), 1);
    fs::write(&entry, format!("{main} console.log('main 2');")).unwrap();
    app.wait(2);
  }

  #[test]
  fn watch_swaps_a_sheet_that_a_page_script_names_without_a_restart() {
    let mut app = App::new();
    let reloads = app.directory.path().join("reloads");
    fs::write(
            app.directory.path().join("runtime"),
            "#!/bin/sh\nfd=${1#--bundle-fd=}; shift\nhead -n 1 <&$fd > \"$APPS_RUN_BUNDLE\"\nprintf '%s\\n' \"$*\" >> \"$APPS_RUN_LOG\"\nexec cat <&$fd > \"$APPS_RUN_RELOADS\"\n",
        )
        .unwrap();
    fs::write(
      app.root.join("index.js"),
      "import {BrowserWindow} from 'electron'; new BrowserWindow().loadFile('index.html'); new BrowserWindow().loadFile('other.html');",
    )
    .unwrap();
    fs::create_dir(app.root.join("themes")).unwrap();
    fs::write(app.root.join("themes/dark.css"), "p{color:red}").unwrap();
    fs::write(app.root.join("themes/light.css"), "p{color:black}").unwrap();
    fs::write(
      app.root.join("index.html"),
      "<link id=theme rel=stylesheet href=themes/light.css><script type=module src=./page.js></script>",
    )
    .unwrap();
    fs::write(app.root.join("other.html"), "<p>other</p>").unwrap();
    fs::write(
      app.root.join("page.js"),
      "document.getElementById('theme').href = '/themes/dark.css';",
    )
    .unwrap();
    app.child = Some(
      app
        .command()
        .arg("--watch")
        .env("APPS_RUN_RELOADS", &reloads)
        .stdout(Stdio::null())
        .spawn()
        .unwrap(),
    );
    app.wait(1);
    let bundle = fs::read_to_string(app.directory.path().join("bundle.json")).unwrap();
    assert!(bundle.contains("sheet-themes/dark.css"), "{bundle}");
    fs::write(app.root.join("themes/dark.css"), "p{color:blue}").unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let update = loop {
      let text = fs::read_to_string(&reloads).unwrap_or_default();
      if let Some(line) = text.lines().next().filter(|_| text.ends_with('\n')) {
        break serde_json::from_str::<serde_json::Value>(line).unwrap();
      }
      assert!(Instant::now() < deadline, "Expected an update");
      std::thread::sleep(Duration::from_millis(25));
    };
    assert!(
      update["files"]["sheet-themes/dark.css"].is_array(),
      "{update}"
    );
    for page in ["index.html", "other.html"] {
      let sheets = &update["pages"][page];
      assert_eq!(sheets[0][0], "sheet-themes/dark.css", "{update}");
      assert!(sheets[0][1].as_str().unwrap().contains("blue"), "{update}");
    }
    assert_eq!(app.launches().lines().count(), 1);
  }

  #[test]
  fn the_bundle_pipe_keeps_descriptors_that_the_cli_inherited() {
    let app = App::new();
    fs::write(
      app.directory.path().join("runtime"),
      "#!/bin/sh\nfd=${1#--bundle-fd=}; shift\nhead -n 1 <&$fd > \"$APPS_RUN_BUNDLE\"\ncat <&3 >> \"$APPS_RUN_LOG\"\n",
    )
    .unwrap();
    fs::write(app.root.join("index.js"), "console.log(1);").unwrap();
    let inherited = app.directory.path().join("inherited");
    fs::write(&inherited, "inherited\n").unwrap();
    let command = app.command();
    let status = Command::new("sh")
      .args(["-c", "exec 3<\"$0\"; exec \"$@\""])
      .arg(&inherited)
      .arg(command.get_program())
      .args(command.get_args())
      .envs(
        command
          .get_envs()
          .filter_map(|(key, value)| Some((key, value?))),
      )
      .current_dir(&app.root)
      .status()
      .unwrap();
    assert!(status.success());
    assert_eq!(app.launches(), "inherited\n");
    let bundle: apps_runtime::bundle::Bundle =
      serde_json::from_slice(&fs::read(app.directory.path().join("bundle.json")).unwrap()).unwrap();
    assert!(bundle.files["app.js"].contains("console.log(1)"));
  }

  #[test]
  fn forked_children_of_preloads_find_their_code_after_changes() {
    let mut app = App::new();
    let reloads = app.directory.path().join("reloads");
    fs::write(
      app.directory.path().join("runtime"),
      "#!/bin/sh\nfd=${1#--bundle-fd=}; shift\nhead -n 1 <&$fd > \"$APPS_RUN_BUNDLE\"\nprintf '%s\\n' \"$APPS_DEV_BUNDLE\" >> \"$APPS_RUN_LOG\"\nexec cat <&$fd > \"$APPS_RUN_RELOADS\"\n",
    )
    .unwrap();
    fs::write(
      app.root.join("package.json"),
      r#"{"main":"index.js","preload":"preload.js"}"#,
    )
    .unwrap();
    fs::write(
      app.root.join("index.js"),
      "import {BrowserWindow} from 'electron'; new BrowserWindow().loadFile('index.html');",
    )
    .unwrap();
    fs::write(app.root.join("index.html"), "<p>page</p>").unwrap();
    fs::write(
      app.root.join("preload.js"),
      "import {fork} from 'node:child_process'; fork(import.meta.resolve('./child.js'));",
    )
    .unwrap();
    fs::write(app.root.join("child.js"), "console.log('child 1');").unwrap();
    app.child = Some(
      app
        .command()
        .arg("--watch")
        .env("APPS_RUN_RELOADS", &reloads)
        .stdout(Stdio::null())
        .spawn()
        .unwrap(),
    );
    app.wait(1);
    let path = PathBuf::from(app.launches().trim());
    let has = |text: &str| {
      let deadline = Instant::now() + Duration::from_secs(60);
      loop {
        let found = fs::read(&path)
          .ok()
          .and_then(|bytes| serde_json::from_slice::<apps_runtime::bundle::Bundle>(&bytes).ok())
          .is_some_and(|bundle| bundle.files.values().any(|code| code.contains(text)));
        if found {
          return;
        }
        assert!(
          Instant::now() < deadline,
          "Expected {text} in the dev bundle"
        );
        std::thread::sleep(Duration::from_millis(25));
      }
    };
    has("child 1");
    fs::write(app.root.join("child.js"), "console.log('child 2');").unwrap();
    has("child 2");
    assert_eq!(app.launches().lines().count(), 1);
  }

  #[test]
  fn watch_restarts_an_app_whose_update_does_not_fit() {
    let mut app = App::new();
    fs::write(
      app.directory.path().join("runtime"),
      "#!/bin/sh\nfd=${1#--bundle-fd=}; shift\nhead -n 1 <&$fd > \"$APPS_RUN_BUNDLE\"\nprintf '%s\\n' \"$*\" >> \"$APPS_RUN_LOG\"\n[ -f \"$APPS_RUN_BUNDLE.once\" ] && exec cat <&$fd > /dev/null\ntouch \"$APPS_RUN_BUNDLE.once\"\nhead -n 1 <&$fd > /dev/null\nexit 75\n",
    )
    .unwrap();
    let main =
      "import {BrowserWindow} from 'electron'; new BrowserWindow().loadFile('index.html');";
    fs::write(app.root.join("index.js"), main).unwrap();
    fs::write(
      app.root.join("index.html"),
      "<script type=module src=./page.js></script>",
    )
    .unwrap();
    fs::write(app.root.join("page.js"), "console.log('page 1');").unwrap();
    app.child = Some(
      app
        .command()
        .arg("--watch")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap(),
    );
    app.wait(1);
    fs::write(app.root.join("page.js"), "console.log('page 2');").unwrap();
    app.wait(2);
    let bundle: apps_runtime::bundle::Bundle =
      serde_json::from_slice(&fs::read(app.directory.path().join("bundle.json")).unwrap()).unwrap();
    assert!(bundle.files.values().any(|code| code.contains("page 2")));
  }

  #[test]
  fn watch_reloads_pages_that_read_the_text_of_a_changed_css_module() {
    let mut app = App::new();
    let reloads = app.directory.path().join("reloads");
    fs::write(
      app.directory.path().join("runtime"),
      "#!/bin/sh\nfd=${1#--bundle-fd=}; shift\nhead -n 1 <&$fd > \"$APPS_RUN_BUNDLE\"\nprintf '%s\\n' \"$*\" >> \"$APPS_RUN_LOG\"\nexec cat <&$fd > \"$APPS_RUN_RELOADS\"\n",
    )
    .unwrap();
    fs::write(
      app.root.join("index.js"),
      "import {BrowserWindow} from 'electron'; new BrowserWindow().loadFile('index.html');",
    )
    .unwrap();
    fs::write(
      app.root.join("index.html"),
      "<script type=module src=./page.js></script>",
    )
    .unwrap();
    fs::write(app.root.join("a.css"), "p{color:red}").unwrap();
    fs::write(app.root.join("b.css"), "b{color:red}").unwrap();
    fs::write(
      app.root.join("page.js"),
      "import './a.css'; import text from './b.css'; new CSSStyleSheet().replaceSync(text);",
    )
    .unwrap();
    app.child = Some(
      app
        .command()
        .arg("--watch")
        .env("APPS_RUN_RELOADS", &reloads)
        .stdout(Stdio::null())
        .spawn()
        .unwrap(),
    );
    app.wait(1);
    let mut count = 0;
    let mut next = |file: &str, text: &str| {
      fs::write(app.root.join(file), text).unwrap();
      count += 1;
      let deadline = Instant::now() + Duration::from_secs(60);
      loop {
        let text = fs::read_to_string(&reloads).unwrap_or_default();
        if text.ends_with('\n')
          && let Some(line) = text.lines().nth(count - 1)
        {
          break serde_json::from_str::<serde_json::Value>(line).unwrap()["pages"]["index.html"]
            .clone();
        }
        assert!(Instant::now() < deadline, "Expected update {count}");
        std::thread::sleep(Duration::from_millis(25));
      }
    };
    assert!(next("a.css", "p{color:blue}").is_array());
    assert_eq!(next("b.css", "b{color:blue}"), "reload");
  }

  #[test]
  fn watch_does_not_restart_an_app_that_exits_with_75_by_itself() {
    let mut app = App::new();
    fs::write(
      app.directory.path().join("runtime"),
      "#!/bin/sh\nfd=${1#--bundle-fd=}; shift\nhead -n 1 <&$fd > \"$APPS_RUN_BUNDLE\"\nprintf '%s\\n' \"$*\" >> \"$APPS_RUN_LOG\"\nexit 75\n",
    )
    .unwrap();
    fs::write(app.root.join("index.js"), "console.log(1);").unwrap();
    app.child = Some(
      app
        .command()
        .arg("--watch")
        .stdout(Stdio::null())
        .spawn()
        .unwrap(),
    );
    app.wait(1);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(app.launches().lines().count(), 1);
  }

  #[test]
  fn dev_apps_read_the_terminal_on_stdin() {
    let app = App::new();
    fs::write(
      app.directory.path().join("runtime"),
      "#!/bin/sh\nfd=${1#--bundle-fd=}; shift\nhead -n 1 <&$fd > \"$APPS_RUN_BUNDLE\"\nread line\nprintf '%s\\n' \"$line\" >> \"$APPS_RUN_LOG\"\n",
    )
    .unwrap();
    fs::write(app.root.join("index.js"), "console.log(1);").unwrap();
    let mut child = app.command().stdin(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"hello\n").unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(app.launches(), "hello\n");
    let bundle: apps_runtime::bundle::Bundle =
      serde_json::from_slice(&fs::read(app.directory.path().join("bundle.json")).unwrap()).unwrap();
    assert!(bundle.files["app.js"].contains("console.log(1)"));
  }

  #[test]
  fn watch_waits_for_a_fix_when_the_first_build_fails() {
    let mut app = App::new();
    let entry = app.root.join("index.js");
    fs::write(&entry, "invalid javascript !!!").unwrap();
    app.child = Some(
      app
        .command()
        .arg("--watch")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap(),
    );
    std::thread::sleep(Duration::from_millis(600));
    assert!(app.child.as_mut().unwrap().try_wait().unwrap().is_none());
    assert_eq!(app.launches(), "");
    fs::write(&entry, "console.log(1);").unwrap();
    app.wait(1);
  }

  #[test]
  fn long_watch_flag_restarts_after_successful_exit() {
    let mut app = App::new();
    let entry = app.root.join("custom.js");
    fs::write(&entry, "console.log(1);").unwrap();
    app.child = Some(
      app
        .command()
        .args(["custom.js", "--watch"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap(),
    );
    app.wait(1);
    fs::write(&entry, "console.log(2);").unwrap();
    app.wait(2);
    let line = format!("-- {}\n", entry.display());
    assert_eq!(app.launches(), line.repeat(2));
  }

  #[test]
  fn interrupt_stops_a_runtime_that_does_not_read_the_bundle() {
    let mut app = App::new();
    fs::write(
      app.directory.path().join("runtime"),
      "#!/bin/sh\nprintf '%s\\n' \"$$\" >> \"$APPS_RUN_LOG\"\nexec sleep 30\n",
    )
    .unwrap();
    fs::write(
      app.root.join("index.js"),
      format!("console.log({:?});", "large bundle".repeat(16384)),
    )
    .unwrap();
    app.child = Some(app.command().stdout(Stdio::null()).spawn().unwrap());
    app.wait(1);
    assert_eq!(app.stop().unwrap().code(), Some(130));
  }

  #[test]
  fn only_watch_restarts_running_apps_and_interrupt_stops_children() {
    for watch in [false, true] {
      let mut app = App::new();
      fs::write(
                app.directory.path().join("runtime"),
                "#!/bin/sh\nfd=${1#--bundle-fd=}; shift\nhead -n 1 <&$fd > \"$APPS_RUN_BUNDLE\"\nprintf '%s\\n' \"$$\" >> \"$APPS_RUN_LOG\"\nexec sleep 30\n",
            )
            .unwrap();
      let entry = app.root.join("index.js");
      fs::write(&entry, "console.log(1);").unwrap();
      app.child = Some(
        app
          .command()
          .args(watch.then_some("--watch"))
          .stdout(Stdio::null())
          .spawn()
          .unwrap(),
      );
      app.wait(1);
      fs::write(&entry, "console.log(2);").unwrap();
      if watch {
        app.wait(2);
      } else {
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(app.launches().lines().count(), 1);
      }
      assert_eq!(app.stop().unwrap().code(), Some(130));
      for pid in app.launches().lines() {
        assert!(
          !Command::new("kill")
            .args(["-0", pid])
            .output()
            .unwrap()
            .status
            .success(),
          "App process {pid} is still running"
        );
      }
    }
  }

  #[test]
  fn restarts_and_stops_end_the_processes_that_the_app_started() {
    let mut app = App::new();
    fs::write(
      app.directory.path().join("runtime"),
      "#!/bin/sh\nfd=${1#--bundle-fd=}; shift\nhead -n 1 <&$fd > \"$APPS_RUN_BUNDLE\"\nsleep 30 &\nprintf '%s\\n' \"$!\" >> \"$APPS_RUN_LOG\"\nexec sleep 30\n",
    )
    .unwrap();
    let entry = app.root.join("index.js");
    fs::write(&entry, "console.log(1);").unwrap();
    app.child = Some(
      app
        .command()
        .arg("--watch")
        .stdout(Stdio::null())
        .spawn()
        .unwrap(),
    );
    app.wait(1);
    let alive = |pid: &str| {
      Command::new("kill")
        .args(["-0", pid])
        .output()
        .unwrap()
        .status
        .success()
    };
    let first = app.launches().trim().to_owned();
    assert!(alive(&first));
    fs::write(&entry, "console.log(2);").unwrap();
    app.wait(2);
    assert!(
      !alive(&first),
      "Process {first} of the first app is still running"
    );
    assert_eq!(app.stop().unwrap().code(), Some(130));
    for pid in app.launches().lines() {
      assert!(!alive(pid), "Process {pid} is still running");
    }
  }
}
