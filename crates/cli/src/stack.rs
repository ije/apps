use bbtree::unsync::BBTreeMap;
use oxc_sourcemap::SourceMap;
use std::{
  collections::HashMap,
  io::{BufRead, BufReader, Read, Write},
  sync::{Arc, Mutex},
};

// Maps the places that a dev app prints to stderr, like `file:///app/main.ts:3:24` in a stack, to their source lines
// with the source maps of the dev bundle. A map is read only when a line names its module.
#[derive(Clone, Default)]
pub struct Stacks(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
  scripts: Vec<String>,
  maps: HashMap<String, Option<SourceMap<'static>>>,
}

impl Stacks {
  pub fn update(&self, files: &BBTreeMap<String, String>) {
    let mut state = self.0.lock().unwrap();
    state.scripts = files
      .iter()
      .filter(|(name, _)| name.ends_with(".js"))
      .map(|(_, source)| source.clone())
      .collect();
    state.maps.clear();
  }

  pub fn forward(&self, from: impl Read + Send + 'static) {
    let stacks = self.clone();
    let _ = std::thread::Builder::new()
      .name("apps-stderr".into())
      .spawn(move || {
        let mut from = BufReader::new(from);
        let mut line = Vec::new();
        while from.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
          let mut out = std::io::stderr().lock();
          let _ = match std::str::from_utf8(&line) {
            Ok(text) if text.contains("file://") => out.write_all(stacks.map(text).as_bytes()),
            _ => out.write_all(&line),
          };
          line.clear();
        }
      });
  }

  pub fn map(&self, text: &str) -> String {
    let mut state = self.0.lock().unwrap();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("file://") {
      out.push_str(&rest[..at]);
      let tail = &rest[at..];
      let end = tail
        .find(|c: char| c.is_whitespace() || c == ')')
        .unwrap_or(tail.len());
      let place = &tail[..end];
      out.push_str(state.place(place).as_deref().unwrap_or(place));
      rest = &tail[end..];
    }
    out.push_str(rest);
    out
  }
}

impl State {
  fn place(&mut self, place: &str) -> Option<String> {
    let (place, column) = place.rsplit_once(':')?;
    let (url, line) = place.rsplit_once(':')?;
    let (line, column) = (line.parse::<u32>().ok()?, column.parse::<u32>().ok()?);
    if !self.maps.contains_key(url) {
      let key = format!(",\"url\":{}}}", serde_json::to_string(url).ok()?);
      let map = self.scripts.iter().find_map(|script| {
        let end = script.find(&key)?;
        let start = script[..end].rfind("$appsDefine(")? + "$appsDefine(".len();
        let definition: serde_json::Value =
          serde_json::from_str(&script[start..end + key.len()]).ok()?;
        let map = definition["map"].to_string();
        Some(SourceMap::from_json_string(&map).ok()?.into_owned())
      });
      self.maps.insert(url.to_owned(), map);
    }
    let map = self.maps[url].as_ref()?;
    let token = map.lookup_token(
      &map.generate_lookup_table(),
      line.checked_sub(1)?,
      column.checked_sub(1)?,
    )?;
    let source = token
      .get_source_id()
      .and_then(|id| map.get_source(id))
      .filter(|source| std::path::Path::new(source).is_absolute())
      .and_then(|source| url::Url::from_file_path(source).ok());
    Some(format!(
      "{}:{}:{}",
      source.as_ref().map_or(url, url::Url::as_str),
      token.get_src_line() + 1,
      token.get_src_col() + 1
    ))
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::{fs, rc::Rc};

  #[test]
  fn dev_stacks_show_source_lines() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
      dir.path().join("lib.ts"),
      "type T = string;\nexport function fail(n: number): T {\n  // comment\n  throw new Error('boom ' + n);\n}\n",
    )
    .unwrap();
    let entry = dir.path().join("app.ts");
    fs::write(&entry, "interface A { x: number }\nimport { fail } from './lib';\nconst a: A = { x: 1 };\n\nglobalThis.stack = (() => { try { fail(a.x); } catch (error) { return error.stack; } })();\n").unwrap();
    let files = crate::bundler::compile(
      &entry,
      crate::bundler::Realm::Main,
      None,
      Rc::default(),
      false,
      None,
    )
    .unwrap();
    let engine = apps_runtime::host::context::JsContext::new(
      apps_runtime::jsc::JavaScriptCore::load().unwrap(),
      Rc::default(),
      apps_runtime::jsc::Role::Main,
    )
    .unwrap();
    engine.load_bundle(&files, "app.js").unwrap();
    let stack = engine.eval("globalThis.stack", "test").unwrap();
    let stacks = Stacks::default();
    stacks.update(&files);
    let mapped = stacks.map(&stack);
    let lines: Vec<_> = mapped.lines().collect();
    assert!(
      lines[0].ends_with("/lib.ts:4:13") && lines[1].ends_with("/app.ts:5:39"),
      "{stack}\n{mapped}"
    );
    assert_eq!(
      stacks.map("no place: file:///x.ts:1:1\n"),
      "no place: file:///x.ts:1:1\n"
    );
  }
}
