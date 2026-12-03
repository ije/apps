#[allow(dead_code)]
#[path = "src/dom/html/entities.rs"]
mod entities;
#[path = "../../scripts/napi_exports.rs"]
mod napi_exports;
#[path = "src/style/tailwind/text.rs"]
mod tailwind;

mod electron_platform;

use std::{env, fs, path::PathBuf};

const DOM_PARTS: &[&str] = &[
  "host.js",
  "geometry.js",
  "tree.js",
  "event-dispatch.js",
  "activation.js",
  "mutation.js",
  "collections.js",
  "node.js",
  "style.js",
  "element.js",
  "forms.js",
  "top-layer.js",
  "media.js",
  "events.js",
  "stylesheets.js",
  "shadow-root.js",
  "traversal.js",
  "document.js",
  "xml.js",
  "range.js",
  "selection.js",
  "observers.js",
  "matrix.js",
  "canvas-2d.js",
  "audio.js",
  "canvas.js",
  "window.js",
  "fonts-and-viewport.js",
  "animation-timeline.js",
  "animation.js",
  "view-transition.js",
  "media-query.js",
  "embedded-views.js",
  "observer-delivery.js",
  "editing.js",
  "text-input.js",
  "clipboard.js",
  "input.js",
];

fn main() {
  let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
  napi_exports::export_symbols(&root.join("src/node/napi"));
  println!("cargo:rustc-check-cfg=cfg(ffmpeg)");
  let target = env::var("CARGO_CFG_TARGET_OS").unwrap();
  // Debug layout uses about 500 KB of stack per DOM level. The default 8 MB main stack is too small.
  match (target.as_str(), env::var("CARGO_CFG_TARGET_ENV").as_deref()) {
    ("macos", _) => {
      println!("cargo:rustc-link-arg-bin=apps-runtime=-Wl,-stack_size,0x4000000");
      // The code of libffi and its trampoline page are 16 KB aligned. First in the section, they need no padding.
      println!(
        "cargo:rustc-link-arg-bin=apps-runtime=-Wl,-order_file,{}",
        root.join("ffi.order").display()
      );
    }
    ("windows", Ok("msvc")) => {
      println!("cargo:rustc-link-arg-bin=apps-runtime=/STACK:67108864")
    }
    ("windows", _) => {
      println!("cargo:rustc-link-arg-bin=apps-runtime=-Wl,--stack,67108864")
    }
    // Packed relative relocations (glibc 2.36) save about 850 KB.
    ("linux", Ok("gnu")) => {
      println!("cargo:rustc-link-arg-bin=apps-runtime=-Wl,-z,pack-relative-relocs")
    }
    _ => {}
  }
  let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
  // Zopfli is slow without optimization, so debug builds use miniz.
  let release = env::var("PROFILE").as_deref() == Ok("release");
  let pack = |path: PathBuf, text: &str| {
    let data = if release {
      let mut data = Vec::new();
      zopfli::compress(
        zopfli::Options::default(),
        zopfli::Format::Deflate,
        text.as_bytes(),
        &mut data,
      )
      .unwrap();
      data
    } else {
      miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 10)
    };
    fs::write(path, data).unwrap();
  };
  for file in [
    "js",
    "electron_platform.rs",
    "src/dom/html/entities.rs",
    "src/style/tailwind/text.rs",
    "src/style/tailwind/theme.css",
    "src/style/tailwind/preflight.css",
    "src/style/ua.css",
  ] {
    println!("cargo:rerun-if-changed={}", root.join(file).display());
  }
  let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();
  pack(out.join("entities"), entities::ENTITIES);
  pack(out.join("ua.css"), &read("src/style/ua.css"));
  pack(
    out.join("tailwind"),
    &[
      tailwind::PROPERTIES,
      tailwind::ORDER,
      tailwind::STATIC,
      tailwind::SPECS,
      &read("src/style/tailwind/theme.css"),
      &read("src/style/tailwind/preflight.css"),
    ]
    .join("\0"),
  );
  let platform = electron_platform::Platform::new(&target);
  fs::write(out.join("electron_platform.rs"), platform.native_dispatch()).unwrap();
  let mut scripts = 0u64;
  let mut hash = |path: &std::path::Path, text: &str| {
    let bytes = path.to_string_lossy().into_owned() + text;
    scripts = scripts.wrapping_add(bytes.bytes().fold(0xcbf29ce484222325, |hash, byte| {
      (hash ^ byte as u64).wrapping_mul(0x100000001b3)
    }));
  };
  for dir in ["js", "js/node", "js/web"] {
    fs::create_dir_all(out.join(dir)).unwrap();
    let files = fs::read_dir(root.join(dir))
      .unwrap()
      .map(|entry| entry.unwrap().path())
      .filter(|path| path.extension().is_some_and(|ext| ext == "js"));
    let dom = root.join("js/dom.js");
    for path in files.chain((dir == "js").then(|| dom.clone())) {
      let mut source = if path == dom {
        assert!(!dom.exists(), "js/dom.js is assembled from js/dom/");
        let parts = root.join("js/dom");
        let mut files: std::collections::HashSet<_> = fs::read_dir(&parts)
          .unwrap()
          .map(|entry| entry.unwrap().file_name())
          .filter(|name| {
            std::path::Path::new(name)
              .extension()
              .is_some_and(|ext| ext == "js")
          })
          .collect();
        let mut body = String::from("'use strict';\n(() => {\n");
        for &name in DOM_PARTS {
          assert!(
            files.remove(std::ffi::OsStr::new(name)),
            "Missing or duplicate DOM part: {name}"
          );
          body.push_str(&fs::read_to_string(parts.join(name)).unwrap());
          body.push('\n');
        }
        assert!(files.is_empty(), "Unlisted DOM parts: {files:?}");
        body.push_str("})();\n");
        body
      } else {
        fs::read_to_string(&path).unwrap()
      };
      // Strip whitespace and comments and shorten local names, but don't compress:
      // compression loses script completion values.
      if source.contains("__platform") {
        source = platform.javascript(&source);
      }
      let allocator = oxc_allocator::Allocator::default();
      let parsed = oxc_parser::Parser::new(&allocator, &source, oxc_span::SourceType::script())
        .with_options(oxc_parser::ParseOptions {
          allow_return_outside_function: true,
          ..Default::default()
        })
        .parse();
      assert!(
        !parsed.diagnostics.has_errors(),
        "Cannot parse {}",
        path.display()
      );
      // Top-level names and the `name` of functions and classes stay.
      let mangled = oxc_mangler::Mangler::new()
        .with_options(oxc_mangler::MangleOptions {
          top_level: Some(false),
          keep_names: oxc_mangler::MangleOptionsKeepNames::all_true(),
          ..Default::default()
        })
        .build(&parsed.program);
      let text = oxc_codegen::Codegen::new()
        .with_options(oxc_codegen::CodegenOptions {
          ascii_only: true,
          comments: oxc_codegen::CommentOptions::disabled(),
          ..oxc_codegen::CodegenOptions::minify()
        })
        .with_scoping(Some(mangled.scoping))
        .build(&parsed.program)
        .code;
      assert!(text.is_ascii(), "{} must stay ASCII", path.display());
      hash(path.strip_prefix(&root).unwrap(), &text);
      pack(out.join(dir).join(path.file_name().unwrap()), &text);
    }
  }
  println!("cargo:rustc-env=APPS_RUNTIME_SCRIPTS={scripts:016x}");
  let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
  let directory = root.join(format!("../../target/bun-jsc/{target}-{arch}"));
  println!("cargo:rustc-env=APPS_JSC_BUILD_DIR={}", directory.display());
  if target == "macos" {
    cc::Build::new()
      .file(root.join("native/desktop.m"))
      .flag("-fobjc-arc")
      .flag("-Wno-incompatible-pointer-types")
      .compile("apps_native");
    println!("cargo:rerun-if-changed=native/desktop.m");
    for framework in [
      "AppKit",
      "Foundation",
      "Security",
      "UserNotifications",
      "Carbon",
      "IOKit",
      "CoreGraphics",
      "CoreText",
      "ImageIO",
      "ServiceManagement",
      "UniformTypeIdentifiers",
    ] {
      println!("cargo:rustc-link-lib=framework={framework}");
    }
  }
}
