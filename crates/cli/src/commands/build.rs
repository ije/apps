use crate::{build_target::BuildTarget, bundler, packaging};
use anyhow::{Context, Result, ensure};
use std::{
  path::{Path, PathBuf},
  rc::Rc,
  time::Instant,
};

#[allow(clippy::too_many_arguments)]
pub fn run(
  entry: &Path,
  out: &Path,
  runtime: &Path,
  rust: Option<&Path>,
  target: BuildTarget,
  bytecode: Option<bool>,
  aot: bool,
  sourcemap: bool,
) -> Result<()> {
  let started = Instant::now();
  if rust.is_none() {
    target.validate_binary(runtime).context(
      "Invalid runtime. Build the workspace or set APPS_RUNTIME to a matching executable",
    )?;
  }
  let mut files = bundler::compile_with_maps(
    entry,
    bundler::Realm::Main,
    None,
    Rc::default(),
    true,
    None,
    sourcemap,
  )?;
  let maps: Vec<_> = files
    .iter()
    .filter(|(name, _)| name.ends_with(".js.map"))
    .map(|(name, map)| (name.clone(), map.clone()))
    .collect();
  for (name, _) in &maps {
    files.remove(name);
  }
  if let Some(source) = files.get("native.json") {
    let addons: std::collections::BTreeMap<String, PathBuf> = serde_json::from_str(source)?;
    for path in addons.values() {
      target
        .validate_binary(path)
        .context("Native addon does not match the build target")?;
    }
  }
  let root = rust
    .or_else(|| entry.parent())
    .context("Missing project directory")?;
  let binary = rust
    .map(|root| crate::rust::build(root, entry, true, target))
    .transpose()?;
  if let Some(path) = &binary {
    target.validate_binary(path)?;
  }
  let features =
    apps_runtime::bundle::Features::parse(files.get("package.json").map(String::as_str))?;
  let dynamic = [
    apps_runtime::bundle::Feature::JsExecute,
    apps_runtime::bundle::Feature::HttpImport,
  ]
  .into_iter()
  .find(|&feature| features.has(feature))
  .map(apps_runtime::bundle::Feature::name);
  if aot && let Some(feature) = dynamic {
    eprintln!(
      "apps: warning: --aot is ignored, because the {feature} feature runs code that is not compiled"
    );
  }
  let compiled = (aot && dynamic.is_none())
    .then(|| crate::aot::compile(&mut files, runtime))
    .transpose()?;
  // Without --bytecode or --no-bytecode, a build packs bytecode when this machine can make it for the target.
  let bytecode = match bytecode {
    Some(false) => false,
    Some(true) => {
      ensure!(
        packaging::makes_bytecode(runtime, target)?,
        "--bytecode needs the runtime and JavaScriptCore next to apps, built for this machine"
      );
      true
    }
    None => compiled.is_none() && rust.is_none() && packaging::makes_bytecode(runtime, target)?,
  };
  let bytes = packaging::package_app(
    out,
    &files,
    runtime,
    root,
    target,
    binary.as_deref(),
    bytecode,
    compiled
      .as_ref()
      .map(|directory| {
        directory
          .path()
          .join(apps_runtime::jsc::aot::image_name(target.platform))
      })
      .as_deref(),
  )?;
  for (name, map) in maps {
    std::fs::write(out.join(&name), map).with_context(|| format!("Cannot write {name}"))?;
  }
  println!(
    "apps: built {} bytes in {} ms → {}",
    bytes,
    started.elapsed().as_millis(),
    out.display()
  );
  Ok(())
}
