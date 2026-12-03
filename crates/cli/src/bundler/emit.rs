use super::{
  Builder, Entry, Realm, Shared, ascii_json,
  module::{Export, Import, Module, namespace_id, namespace_read, unbound},
  report,
};
use anyhow::{Context, Result, bail, ensure};
use bbtree::unsync::BBTreeMap;
use oxc_allocator::{Allocator, ArenaVec};
use oxc_ast::{ast::*, builder::AstBuilder};
use oxc_ast_visit::{Visit, VisitMut, walk, walk_mut};
use oxc_codegen::{Codegen, CodegenOptions, CommentOptions};
use oxc_minifier::{
  CompressOptions, Minifier, MinifierOptions, MinifierReturn, PropertyReadSideEffects,
  TreeShakeOptions,
};
use oxc_parser::Parser;
use oxc_sourcemap::{SourceMap, SourceMapBuilder};
use oxc_span::{GetSpan, SourceType, Span};
use serde_json::{Value, json};
use std::{
  collections::{BTreeSet, HashMap, VecDeque},
  fmt::Write,
  path::{Path, PathBuf},
  rc::Rc,
};

// The code of a bundle, and with source maps on, its source map.
pub(super) fn bundle(
  entries: Vec<Entry>,
  realm: Realm,
  shared: Rc<Shared>,
  mut preloads: Option<&mut Vec<(usize, Vec<usize>)>>,
) -> Result<(String, Option<String>)> {
  let production = shared.production;
  let key = (
    realm,
    entries.first().map_or_else(
      || PathBuf::from("apps:preload-graph"),
      |(path, _)| path.clone(),
    ),
  );
  let graph = shared.take_graph(&key);
  let mut builder = Builder {
    realm,
    modules: Vec::new(),
    lines: Vec::new(),
    ids: BBTreeMap::new(),
    graph,
    requests: Vec::new(),
    preload_modules: (preloads.is_some() && !production).then(Vec::new),
    inlined: 0,
    package_roots: BTreeSet::new(),
    dynamic: BTreeSet::new(),
    browsing: false,
    shared: shared.clone(),
  };
  let mut chunks = Vec::new();
  let mut classic = false;
  let mut visit = |entries: Vec<Entry>| {
    let ids = entries
      .into_iter()
      .map(|(path, inline)| {
        let Some(name) = path.to_str().and_then(|path| path.strip_prefix("apps:///")) else {
          return builder.visit(path, inline);
        };
        let (name, element) = name.split_once('#').context("Missing script element")?;
        let code = format!("$appsClassic({},{element})", json!(name));
        classic = true;
        let id = builder.id(path);
        if production {
          builder.modules[id] = Module {
            code,
            linked: true,
            ..Module::default()
          };
        } else {
          builder.lines[id] =
            Some(format!("$appsDefine({{id:{id},factory:function*(){{yield;{code}}}}});\n").into());
        }
        Ok(id)
      })
      .collect::<Result<Vec<_>>>()?;
    if let Some(members) = &mut builder.preload_modules {
      chunks.push(std::mem::take(members));
    }
    Ok::<_, anyhow::Error>(ids)
  };
  let result = if let Some(groups) = &mut preloads {
    let mut all = Vec::new();
    loop {
      let group = shared.preload_entries.borrow_mut().pop_front();
      let Some((index, entries)) = group else { break };
      let ids = visit(entries)?;
      all.extend_from_slice(&ids);
      groups.push((index, ids));
    }
    Ok(all)
  } else {
    visit(entries)
  };
  builder
    .shared
    .store_graph(key, std::mem::take(&mut builder.graph));
  let entries = result?;
  let groups = preloads.as_deref().filter(|groups| groups.len() > 1);
  let mut chunked = serde_json::Map::new();
  // The source map of each module factory, and its column in the module line.
  let mut pieces: Vec<Option<(SourceMap<'static>, u32)>> =
    (0..builder.lines.len()).map(|_| None).collect();
  if production {
    let modules = &builder.modules;
    let mut available: Vec<BTreeSet<String>> = modules
      .iter()
      .map(|module| {
        module
          .exports
          .iter()
          .map(|(name, _)| name.clone())
          .collect()
      })
      .collect();
    let mut dynamic_stars: Vec<_> = modules
      .iter()
      .map(|module| module.commonjs || module.preload)
      .collect();
    loop {
      let mut changed = false;
      for (id, module) in modules.iter().enumerate() {
        for &target in &module.stars {
          if dynamic_stars[target] && !dynamic_stars[id] {
            dynamic_stars[id] = true;
            changed = true;
          }
          let missing: Vec<_> = available[target]
            .iter()
            .filter(|name| *name != "default" && !available[id].contains(*name))
            .cloned()
            .collect();
          changed |= !missing.is_empty();
          available[id].extend(missing);
        }
      }
      if !changed {
        break;
      }
    }
    for module in modules.iter() {
      for import in &module.imports {
        ensure!(
          import.local.is_none()
            || import.name == "*"
            || dynamic_stars[import.dep]
            || available[import.dep].contains(&import.name),
          "Missing export {} from {}",
          import.name,
          builder
            .ids
            .iter()
            .find(|(_, id)| **id == import.dep)
            .map_or_else(
              || import.dep.to_string(),
              |(path, _)| path.display().to_string()
            )
        );
      }
    }

    let cyclic = in_cycles(modules);
    let flat: Vec<bool> = (0..modules.len())
      .map(|id| {
        let module = &modules[id];
        module.linked
          && !module.commonjs
          && !module.preload
          && module.asynchronous == 0
          && !dynamic_stars[id]
          && !cyclic[id]
      })
      .collect();
    let export_values: Vec<HashMap<&str, &Export>> = modules
      .iter()
      .map(|module| {
        module
          .exports
          .iter()
          .map(|(name, export)| (name.as_str(), export))
          .collect()
      })
      .collect();
    let walk = |dep: usize, name: &str, through: &mut Vec<usize>| -> (usize, String) {
      let (mut dep, mut name) = (dep, name.to_owned());
      for _ in 0..256 {
        let module = &modules[dep];
        through.push(dep);
        if !module.linked || module.commonjs || module.preload {
          break;
        }
        if let Some(export) = export_values[dep].get(name.as_str()) {
          match export {
            Export::Reexport(target, field) if field != "*" => {
              (dep, name) = (*target, field.clone())
            }
            _ => break,
          }
        } else if name != "default"
          && !dynamic_stars[dep]
          && let Some(&star) = module
            .stars
            .iter()
            .find(|&&star| available[star].contains(&name))
        {
          dep = star;
        } else {
          break;
        }
      }
      (dep, name)
    };
    let origin = |dep: usize, name: &str| walk(dep, name, &mut Vec::new());
    let mut uses_of: Vec<Vec<(usize, Option<String>)>> = vec![Vec::new(); modules.len()];
    // Drop unused built-in exports: their getters initialize runtime modules.
    let minifier = |module: &Module| MinifierOptions {
      compress: Some(CompressOptions {
        treeshake: TreeShakeOptions {
          property_read_side_effects: if module.builtin {
            PropertyReadSideEffects::None
          } else {
            PropertyReadSideEffects::All
          },
          ..TreeShakeOptions::default()
        },
        ..CompressOptions::default()
      }),
      ..MinifierOptions::default()
    };
    let mut needed = vec![BTreeSet::new(); modules.len()];
    for &id in entries.iter().chain(&builder.dynamic) {
      needed[id] = available[id].clone();
    }
    let mut used_imports = vec![BTreeSet::new(); modules.len()];
    let mut factories = vec![String::new(); modules.len()];
    let mut whole = vec![false; modules.len()];
    let mut pending = vec![true; modules.len()];
    let mut queue = VecDeque::with_capacity(modules.len());
    let mut seen = vec![false; modules.len()];
    for root in 0..modules.len() {
      if seen[root] {
        continue;
      }
      seen[root] = true;
      let mut stack = vec![(root, 0)];
      while let Some((id, next)) = stack.last_mut() {
        let module = &modules[*id];
        let target = module
          .imports
          .get(*next)
          .map(|import| import.dep)
          .or_else(|| module.stars.get(*next - module.imports.len()).copied());
        if let Some(target) = target {
          *next += 1;
          if !seen[target] {
            seen[target] = true;
            stack.push((target, 0));
          }
        } else {
          queue.push_front(*id);
          stack.pop();
        }
      }
    }
    while let Some(id) = queue.pop_front() {
      pending[id] = false;
      let module = &modules[id];
      let mut source = if module.commonjs {
        format!(
          "$appsFactory=function(exports,require,module,__filename,__dirname,$appsRequire,$appsImport){{\n{}\n}};",
          module.code
        )
      } else {
        let getters = module
          .exports
          .iter()
          .filter(|(name, _)| needed[id].contains(name))
          .map(|(name, export)| {
            format!(
              "[{}]:{{enumerable:true,get:()=>({})}}",
              json!(name),
              export.code()
            )
          })
          .collect::<Vec<_>>()
          .join(",");
        let params = if module.linked {
          module
            .deps
            .iter()
            .fold(String::from(",$appsImport,$appsRequire"), |params, dep| {
              params + ",$appsN" + &dep.to_string()
            })
        } else {
          String::new()
        };
        format!(
          "$appsFactory=function*($out,$appsBind{params}){{'use strict';$appsBind($out,{{{getters}}});yield;\n{}\n}};",
          module.code
        )
      };
      if module.asynchronous == 2 {
        source = source.replacen("=function*(", "=async function*(", 1);
      }
      let allocator = Allocator::default();
      let mut parsed = Parser::new(&allocator, &source, SourceType::cjs()).parse();
      if !parsed.diagnostics.is_empty() {
        return Err(report(
          parsed.diagnostics,
          Path::new(&format!("module {id}")),
          &source,
        ));
      }
      let result = Minifier::new(minifier(module)).minify(&allocator, &mut parsed.program);
      let scoping = result.scoping.as_ref().unwrap();
      let references = scoping.root_unresolved_references();
      let eval = references.contains_key("eval");
      used_imports[id].clear();
      let mut requests = Vec::new();
      let mut uses = Uses(Vec::new());
      if module.linked {
        uses.visit_program(&parsed.program);
        for (target, name) in &uses.0 {
          match name {
            Some(name) if flat[id] => requests.push(origin(*target, name)),
            Some(name) => requests.push((*target, name.clone())),
            None => {
              whole[*target] = true;
              requests.extend(
                available[*target]
                  .iter()
                  .map(|name| (*target, name.clone())),
              );
            }
          }
        }
      }
      for import in &module.imports {
        let Some(local) = &import.local else {
          continue;
        };
        if module.linked {
          if uses.0.iter().any(|(dep, used)| {
            *dep == import.dep
              && (import.name == "*" || used.as_deref().is_none_or(|used| used == import.name))
          }) {
            used_imports[id].insert(local.clone());
          }
        } else if eval || references.contains_key(local.as_str()) {
          used_imports[id].insert(local.clone());
          if import.name == "*" {
            whole[import.dep] = true;
            requests.extend(
              available[import.dep]
                .iter()
                .map(|name| (import.dep, name.clone())),
            );
          } else {
            requests.push((import.dep, import.name.clone()));
          }
        }
      }
      for &target in &module.stars {
        for name in &needed[id] {
          if name != "default"
            && available[target].contains(name)
            && !export_values[id].contains_key(name.as_str())
          {
            requests.push((target, name.clone()));
          }
        }
      }
      for (target, name) in requests {
        if needed[target].insert(name) && !pending[target] {
          pending[target] = true;
          queue.push_back(target);
        }
      }
      uses_of[id] = uses.0;
      if flat[id] {
        continue;
      }
      (factories[id], pieces[id]) = factory(&parsed.program, result, module, false)?;
    }
    // Barrel imports still need to run for their side effects.
    let mut through = BTreeSet::new();
    for id in (0..modules.len()).filter(|&id| flat[id]) {
      for (target, name) in &uses_of[id] {
        let mut path = Vec::new();
        if let Some(name) = name {
          walk(*target, name, &mut path);
        }
        path.pop();
        through.extend(path);
      }
    }
    let runs_imports =
      |id: usize| through.contains(&id) && modules[id].deps.iter().any(|&dep| !modules[dep].pure);
    let pruned: Vec<_> = (0..modules.len())
      .map(|id| {
        modules[id].pure
          && needed[id].is_empty()
          && !runs_imports(id)
          && !whole[id]
          && !dynamic_stars[id]
          && !entries.contains(&id)
          && !builder.dynamic.contains(&id)
      })
      .collect();
    let flat: Vec<bool> = (0..modules.len())
      .map(|id| flat[id] && !pruned[id])
      .collect();
    let mut namespaced = whole.clone();
    for &id in entries.iter().chain(&builder.dynamic) {
      namespaced[id] = true;
    }
    for (id, module) in modules.iter().enumerate() {
      if !pruned[id] && !flat[id] {
        for &dep in module.deps.iter().chain(&module.stars) {
          namespaced[dep] = true;
        }
      }
    }
    let mut slots: HashMap<(usize, String), (usize, bool)> = HashMap::new();
    let mut tails = vec![String::new(); modules.len()];
    for id in (0..modules.len()).filter(|&id| flat[id]) {
      for name in &needed[id] {
        if origin(id, name) != (id, name.clone()) {
          continue;
        }
        let Some(export) = export_values[id].get(name.as_str()) else {
          continue;
        };
        let slot = slots.len();
        let live = matches!(export, Export::Local(local) if modules[id].live.contains(local));
        slots.insert((id, name.clone()), (slot, live));
        let _ = write!(
          tails[id],
          "$appsS[{slot}]={}{};",
          if live { "()=>" } else { "" },
          export.code()
        );
      }
    }
    let mut arguments: Vec<Vec<Option<usize>>> = vec![Vec::new(); modules.len()];
    for id in (0..modules.len()).filter(|&id| flat[id]) {
      let module = &modules[id];
      let source = format!("{}\n;{}", module.code, tails[id]);
      let allocator = Allocator::default();
      let mut parsed = Parser::new(&allocator, &source, SourceType::cjs()).parse();
      if !parsed.diagnostics.is_empty() {
        return Err(report(
          parsed.diagnostics,
          Path::new(&format!("module {id}")),
          &source,
        ));
      }
      let mut linker = Slots {
        ast: AstBuilder::new(&allocator),
        allocator: &allocator,
        origin: &origin,
        flat: &flat,
        slots: &slots,
        namespaces: BTreeSet::new(),
      };
      linker.visit_program(&mut parsed.program);
      let params = linker.namespaces.iter().fold(String::new(), |params, dep| {
        params + ",$appsN" + &dep.to_string()
      });
      let declared = linker.namespaces.into_iter().collect::<Vec<_>>();
      let wrapper = allocator.alloc_str(&format!(
        "$appsFactory=function($appsS,$appsImport,$appsRequire{params}){{'use strict';}};"
      ));
      let mut program = Parser::new(&allocator, wrapper, SourceType::cjs())
        .parse()
        .program;
      // The body comes from `source`, so the wrapper must have no places in its own text.
      Unplaced.visit_program(&mut program);
      let Some(Statement::ExpressionStatement(statement)) = program.body.first_mut() else {
        bail!("Missing module factory: {id}");
      };
      let Expression::AssignmentExpression(assignment) = &mut statement.expression else {
        bail!("Invalid module factory: {id}");
      };
      let Expression::FunctionExpression(function) = &mut assignment.right else {
        bail!("Invalid module factory: {id}");
      };
      function
        .body
        .as_mut()
        .context("Missing module factory body")?
        .statements = parsed.program.body;
      program.source_text = &source;
      let result = Minifier::new(minifier(module)).minify(&allocator, &mut program);
      // Pruned imports need no argument. Preserve parameter positions for imports that survive
      // minification.
      let mut kept = Uses(Vec::new());
      kept.visit_program(&program);
      let kept: BTreeSet<usize> = kept.0.into_iter().map(|(dep, _)| dep).collect();
      for &dep in &kept {
        namespaced[dep] = true;
      }
      arguments[id] = declared
        .iter()
        .map(|dep| kept.contains(dep).then_some(*dep))
        .collect::<Vec<_>>();
      while arguments[id].last() == Some(&None) {
        arguments[id].pop();
      }
      (factories[id], pieces[id]) = factory(&program, result, module, true)?;
    }
    // An import that skips a pruned barrel still needs its origin to run, in the barrel's place.
    let linked_deps: Vec<Vec<usize>> = (0..modules.len())
      .map(|id| {
        if !flat[id] {
          return Vec::new();
        }
        let mut deps = Vec::new();
        for &dep in &modules[id].deps {
          if pruned[dep] {
            deps.extend(uses_of[id].iter().filter_map(|(target, name)| {
              if *target != dep {
                return None;
              }
              Some(origin(dep, name.as_deref()?).0)
            }));
          } else {
            deps.push(dep);
          }
        }
        deps.extend(uses_of[id].iter().filter_map(|(target, name)| {
          Some(origin(*target, name.as_deref()?).0).filter(|&dep| !pruned[dep])
        }));
        let mut seen = BTreeSet::new();
        deps.retain(|&dep| dep != id && !pruned[dep] && seen.insert(dep));
        deps
      })
      .collect();
    let mut compiled = vec![false; modules.len()];
    for (id, module) in modules.iter().enumerate().filter(|&(id, _)| !pruned[id]) {
      let mut line = format!("$appsDefine({{id:{id}");
      let deps: Vec<_> = if flat[id] {
        linked_deps[id].iter().copied().map(Some).collect()
      } else {
        module
          .deps
          .iter()
          .map(|&dep| (!pruned[dep]).then_some(dep))
          .collect()
      };
      let stars: Vec<_> = module
        .stars
        .iter()
        .copied()
        .filter(|&star| !pruned[star] && !flat[id])
        .collect();
      if !deps.is_empty() {
        let _ = write!(line, ",deps:{}", json!(deps));
      }
      if flat[id] {
        line.push_str(",flat:1");
        if !arguments[id].is_empty() {
          let _ = write!(line, ",args:{}", json!(arguments[id]));
        }
        if namespaced[id] {
          let table: serde_json::Map<String, Value> = needed[id]
            .iter()
            .map(|name| {
              let (target, field) = origin(id, name);
              let value = match slots.get(&(target, field.clone())) {
                Some(&(slot, false)) => json!(slot),
                Some(&(slot, true)) => json!(-(slot as i64) - 1),
                None => json!([target, field]),
              };
              (name.clone(), value)
            })
            .collect();
          let _ = write!(line, ",slots:{}", ascii_json(&Value::Object(table)));
        }
      }
      if !stars.is_empty() {
        let _ = write!(line, ",stars:{}", json!(stars));
      }
      if module.preload {
        line.push_str(",preload:1");
      }
      if !module.defers.is_empty() {
        let _ = write!(line, ",defers:{}", json!(module.defers));
      }
      if module.commonjs {
        line.push_str(",commonjs:1");
        if let Some(file) = &module.file {
          let _ = write!(line, ",file:{}", ascii_json(&json!(file)));
        }
        if !module.resolved.is_empty() {
          let _ = write!(
            line,
            ",resolved:{}",
            ascii_json(&Value::Object(module.resolved.clone()))
          );
        }
      }
      if module.asynchronous != 0 {
        let _ = write!(line, ",async:{}", module.asynchronous);
      }
      let mut factory = std::mem::take(&mut factories[id]);
      if !module.linked && !module.commonjs {
        let imports: Vec<_> = module
          .imports
          .iter()
          .filter(|import| {
            import
              .local
              .as_ref()
              .is_some_and(|local| used_imports[id].contains(local))
              && !pruned[import.dep]
          })
          .map(Import::json)
          .collect();
        let _ = write!(
          line,
          ",linked:false,imports:{}",
          ascii_json(&json!(imports))
        );
        factory = format!("function($scope){{with($scope)return {factory}}}");
        if let Some((_, column)) = &mut pieces[id] {
          *column += "function($scope){with($scope)return ".len() as u32;
        }
      } else if realm == Realm::Renderer && builder.shared.preload.is_some() && module.linked {
        let imports: Vec<_> = module
          .imports
          .iter()
          .filter(|import| {
            dynamic_stars[import.dep]
              && !pruned[import.dep]
              && import
                .local
                .as_ref()
                .is_some_and(|local| used_imports[id].contains(local))
          })
          .map(Import::json)
          .collect();
        if !imports.is_empty() {
          let _ = write!(line, ",imports:{}", ascii_json(&json!(imports)));
        }
      }
      // Compile raw non-ASCII templates from strings to keep the bundle ASCII.
      if factory.is_ascii() {
        if let Some((_, column)) = &mut pieces[id] {
          *column += (line.len() + ",factory:".len()) as u32;
        }
        let _ = writeln!(line, ",factory:{factory}}});");
      } else {
        pieces[id] = None;
        compiled[id] = true;
        let _ = writeln!(line, ",source:{}}});", ascii_json(&Value::String(factory)));
      }
      builder.lines[id] = Some(line.into());
    }
    // Keep string-compiled modules in the bundle. Pages cannot compile them from later import() chunks.
    let mut owner = vec![usize::MAX; modules.len()];
    let mut groups = if let Some(preloads) = groups {
      std::iter::once(Vec::new())
        .chain(preloads.iter().map(|(_, ids)| ids.clone()))
        .collect()
    } else {
      VecDeque::from([entries
        .iter()
        .copied()
        .chain((0..modules.len()).filter(|&id| compiled[id]))
        .collect::<Vec<_>>()])
    };
    while let Some(mut stack) = groups.pop_front() {
      let mut members = Vec::new();
      while let Some(id) = stack.pop() {
        if pruned[id] || owner[id] != usize::MAX {
          continue;
        }
        owner[id] = chunks.len();
        members.push(id);
        stack.extend(&linked_deps[id]);
        stack.extend(modules[id].deps.iter().chain(&modules[id].required));
        groups.extend(modules[id].imported.iter().map(|&target| vec![target]));
      }
      if chunks.is_empty() || !members.is_empty() {
        members.sort_unstable();
        chunks.push(members);
      }
    }
    for (id, line) in builder.lines.iter_mut().enumerate() {
      if owner[id] == usize::MAX {
        *line = None;
      }
    }
  }
  let skip = usize::from(production || groups.is_none());
  for members in chunks
    .iter()
    .skip(skip)
    .filter(|members| !members.is_empty())
  {
    let mut source = String::from("(($appsDefine)=>{\n");
    for &id in members {
      source.push_str(builder.lines[id].as_deref().unwrap_or(""));
    }
    source.push_str("})");
    let map = builder.shared.source_maps.then(|| {
      joined(
        &pieces,
        members.iter().scan(1, |row, &id| {
          let at = *row;
          *row += builder.lines[id]
            .as_deref()
            .map_or(0, |line| line.matches('\n').count());
          Some((id, at))
        }),
      )
    });
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    source.hash(&mut hash);
    map.hash(&mut hash);
    let mut known = shared.module_chunks.borrow_mut();
    let index = match known.get(&hash.finish()).copied() {
      Some(index)
        if shared.scripts.borrow()[index] == source
          && shared.maps.borrow().get(&format!("script-{index}.js")) == map.as_ref() =>
      {
        index
      }
      _ => {
        let index = shared.script(source);
        known.insert(hash.finish(), index);
        if let Some(map) = map {
          shared
            .maps
            .borrow_mut()
            .insert(format!("script-{index}.js"), map);
        }
        index
      }
    };
    for &id in members {
      builder.lines[id] = None;
    }
    chunked.insert(format!("script-{index}.js"), json!(members));
  }
  let mut app = String::with_capacity(
    builder
      .lines
      .iter()
      .flatten()
      .map(|line| line.len())
      .sum::<usize>()
      + 64,
  );
  if classic {
    app.push_str("const $appsChunk=this.__appsChunk,$appsScript=this.__appsInternal.__appsScript,$appsScripts=document.getElementsByTagName('script'),$appsClassic=(name,element)=>{$appsScript($appsScripts[element]);$appsChunk(name)};\n");
  }
  let mut rows = Vec::new();
  let mut row = app.matches('\n').count();
  for (id, line) in builder.lines.iter().enumerate() {
    if let Some(line) = line {
      rows.push((id, row));
      row += line.matches('\n').count();
      app.push_str(line);
    }
  }
  let map = (production && builder.shared.source_maps).then(|| joined(&pieces, rows.into_iter()));
  if groups.is_some() {
    let _ = write!(app, "return[null,{}];", Value::Object(chunked));
  } else if !chunked.is_empty() {
    let _ = write!(
      app,
      "return[{},{}];",
      json!(entries),
      Value::Object(chunked)
    );
  } else if entries != [0] {
    let _ = write!(app, "return[{}];", json!(entries));
  }
  Ok((app, map))
}

// One source map for module lines at the given rows.
fn joined(
  pieces: &[Option<(SourceMap<'static>, u32)>],
  rows: impl Iterator<Item = (usize, usize)>,
) -> String {
  let mut builder = SourceMapBuilder::default();
  for (id, row) in rows {
    let Some((map, column)) = &pieces[id] else {
      continue;
    };
    let sources: Vec<_> = map
      .get_sources()
      .zip(map.get_source_contents())
      .map(|(source, content)| builder.add_source_and_content(source, content.unwrap_or_default()))
      .collect();
    let names: Vec<_> = map.get_names().map(|name| builder.add_name(name)).collect();
    for token in map.get_tokens() {
      let line = token.get_dst_line();
      // The factory code of a map starts after `$appsFactory=`.
      let Some(at) = (if line == 0 {
        (token.get_dst_col() + column).checked_sub("$appsFactory=".len() as u32)
      } else {
        Some(token.get_dst_col())
      }) else {
        continue;
      };
      builder.add_token(
        row as u32 + line,
        at,
        token.get_src_line(),
        token.get_src_col(),
        token.get_source_id().map(|id| sources[id as usize]),
        token.get_name_id().map(|id| names[id as usize]),
      );
    }
  }
  builder.into_sourcemap().to_json_string()
}

struct Unplaced;

impl VisitMut<'_> for Unplaced {
  fn visit_span(&mut self, span: &mut Span) {
    *span = Span::default();
  }
}

struct Slots<'a, 'b> {
  ast: AstBuilder<'a>,
  allocator: &'a Allocator,
  origin: &'b dyn Fn(usize, &str) -> (usize, String),
  flat: &'b [bool],
  slots: &'b HashMap<(usize, String), (usize, bool)>,
  namespaces: BTreeSet<usize>,
}

impl<'a> Slots<'a, '_> {
  fn import(expression: &Expression<'a>) -> Option<(usize, String)> {
    let dep = |object: &Expression<'a>| match object {
      Expression::Identifier(object) => namespace_id(&object.name),
      _ => None,
    };
    match expression {
      Expression::StaticMemberExpression(member) => {
        Some((dep(&member.object)?, member.property.name.to_string()))
      }
      Expression::ComputedMemberExpression(member) => match &member.expression {
        Expression::StringLiteral(key) => {
          Some((dep(&member.object)?, key.value.as_str()?.to_owned()))
        }
        _ => None,
      },
      _ => None,
    }
  }

  fn read(&mut self, span: Span, dep: usize, name: &str) -> Expression<'a> {
    let (origin, name) = (self.origin)(dep, name);
    if let Some(&(slot, late)) = self.slots.get(&(origin, name.clone())) {
      let read = Expression::new_computed_member_expression(
        span,
        Expression::new_identifier(span, "$appsS", &self.ast),
        Expression::new_numeric_literal(span, slot as f64, None, NumberBase::Decimal, &self.ast),
        false,
        &self.ast,
      );
      return if late {
        Expression::new_call_expression(
          span,
          read,
          None,
          ArenaVec::new_in(&self.ast),
          false,
          &self.ast,
        )
      } else {
        read
      };
    }
    if self.flat[origin] {
      return Expression::new_unary_expression(
        span,
        UnaryOperator::Void,
        Expression::new_numeric_literal(span, 0., None, NumberBase::Decimal, &self.ast),
        &self.ast,
      );
    }
    self.namespaces.insert(origin);
    namespace_read(&self.ast, self.allocator, span, origin, &name)
  }

  fn callee(&mut self, expression: &mut Expression<'a>) {
    if let Some((dep, name)) = Self::import(expression) {
      let span = expression.span();
      let read = self.read(span, dep, &name);
      *expression = unbound(&self.ast, span, read);
    }
  }
}

impl<'a> VisitMut<'a> for Slots<'a, '_> {
  fn visit_expression(&mut self, expression: &mut Expression<'a>) {
    if let Some((dep, name)) = Self::import(expression) {
      *expression = self.read(expression.span(), dep, &name);
      return;
    }
    walk_mut::walk_expression(self, expression);
  }

  fn visit_call_expression(&mut self, call: &mut CallExpression<'a>) {
    self.callee(&mut call.callee);
    walk_mut::walk_call_expression(self, call);
  }

  fn visit_tagged_template_expression(&mut self, tagged: &mut TaggedTemplateExpression<'a>) {
    self.callee(&mut tagged.tag);
    walk_mut::walk_tagged_template_expression(self, tagged);
  }

  fn visit_identifier_reference(&mut self, ident: &mut IdentifierReference<'a>) {
    if let Some(dep) = namespace_id(&ident.name) {
      self.namespaces.insert(dep);
    }
  }
}

fn in_cycles(modules: &[Module]) -> Vec<bool> {
  let edges = |id: usize| -> Vec<usize> {
    let module = &modules[id];
    [&module.deps, &module.stars, &module.required]
      .into_iter()
      .flatten()
      .copied()
      .collect()
  };
  let mut cyclic = vec![false; modules.len()];
  let (mut index, mut low, mut on) = (
    vec![usize::MAX; modules.len()],
    vec![0; modules.len()],
    vec![false; modules.len()],
  );
  let (mut stack, mut next) = (Vec::new(), 0);
  for root in 0..modules.len() {
    if index[root] != usize::MAX {
      continue;
    }
    let mut work = vec![(root, edges(root), 0)];
    index[root] = next;
    low[root] = next;
    next += 1;
    stack.push(root);
    on[root] = true;
    while let Some((id, deps, at)) = work.last_mut() {
      let id = *id;
      if let Some(&dep) = deps.get(*at) {
        *at += 1;
        cyclic[id] |= dep == id;
        if index[dep] == usize::MAX {
          index[dep] = next;
          low[dep] = next;
          next += 1;
          stack.push(dep);
          on[dep] = true;
          work.push((dep, edges(dep), 0));
        } else if on[dep] {
          low[id] = low[id].min(index[dep]);
        }
        continue;
      }
      work.pop();
      if let Some((parent, ..)) = work.last() {
        low[*parent] = low[*parent].min(low[id]);
      }
      if low[id] == index[id] {
        let top = stack.iter().rposition(|&item| item == id).unwrap();
        let members = stack.split_off(top);
        let many = members.len() > 1;
        for member in members {
          on[member] = false;
          cyclic[member] |= many;
        }
      }
    }
  }
  cyclic
}

struct Uses(Vec<(usize, Option<String>)>);

impl<'a> Visit<'a> for Uses {
  fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
    if let Expression::Identifier(object) = &member.object
      && let Some(dep) = namespace_id(&object.name)
    {
      self.0.push((dep, Some(member.property.name.to_string())));
    } else {
      walk::walk_static_member_expression(self, member);
    }
  }

  fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
    if let (Expression::Identifier(object), Expression::StringLiteral(key)) =
      (&member.object, &member.expression)
      && let Some(dep) = namespace_id(&object.name)
    {
      self.0.push((dep, key.value.as_str().map(str::to_owned)));
    } else {
      walk::walk_computed_member_expression(self, member);
    }
  }

  fn visit_identifier_reference(&mut self, ident: &IdentifierReference<'a>) {
    if let Some(dep) = namespace_id(&ident.name) {
      self.0.push((dep, None));
    }
  }
}

// The code of a module factory. With source maps on, also the map from it to the module source.
fn factory(
  program: &Program,
  result: MinifierReturn,
  module: &Module,
  flat: bool,
) -> Result<(String, Option<(SourceMap<'static>, u32)>)> {
  let Some(Statement::ExpressionStatement(statement)) = program.body.first() else {
    bail!("Missing module factory");
  };
  let Expression::AssignmentExpression(assignment) = &statement.expression else {
    bail!("Invalid module factory");
  };
  let mut codegen = Codegen::new()
    .with_options(CodegenOptions {
      minify: true,
      ascii_only: true,
      comments: CommentOptions::disabled(),
      source_map_path: module.map.as_ref().map(|_| PathBuf::from("module")),
      ..CodegenOptions::default()
    })
    .with_scoping(result.scoping)
    .with_private_member_mappings(result.class_private_mappings);
  let Some(input) = &module.map else {
    codegen.print_expression(&assignment.right);
    return Ok((codegen.into_source_text(), None));
  };
  let output = codegen.build(program);
  let code = output
    .code
    .trim_end()
    .strip_suffix(';')
    .and_then(|code| code.strip_prefix("$appsFactory="))
    .context("Invalid module factory")?
    .to_owned();
  // The module code starts on the second line of the factory source, or on the first for a flat module.
  let mut input = input.clone();
  if flat {
    input["mappings"] = input["mappings"].as_str().unwrap_or_default()[1..].into();
  }
  let input = SourceMap::from_json_string(&input.to_string())
    .map_err(|error| anyhow::anyhow!("{error:?}"))?
    .into_owned();
  let map = output.map.map(|map| (map.into_owned().compose(input), 0));
  Ok((code, map))
}
