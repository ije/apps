use super::*;

#[test]
#[ignore = "requires the macOS window server"]
fn observers_rects_hits_and_reloads_like_chrome() {
  run_hidden(
    r#"
        const input = body => fetch(MCP + '/input', { method: 'POST', body: JSON.stringify({ window: win.id, ...body }) }).then(response => response.text());
        const errors = [], check = (ok, what) => ok || errors.push(what);
        const frames = async () => { for (let n = 0; n < 3; n++) await win.webContents.capturePage(); };
        await load('page.html');
        await run("document.getElementById('o').style.setProperty('--o', '1')");
        await frames();
        const seen = await run('JSON.stringify(seen)');
        check(seen === '[[56,30]]', 'resize entries for a transform: ' + seen);
        const boxes = await run('JSON.stringify(boxes)');
        check(boxes === '{"in":[0,0,0,0],"sr":[20,10,20,10]}', 'resize entries for an inline box and an SVG shape: ' + boxes);
        await input({ action: 'scroll', x: 50, y: 150, delta_x: 0, delta_y: 60 });
        await frames();
        const offsets = await run('JSON.stringify(offsets)');
        check(/^\[100(,100)*\]$/.test(offsets), 'row offsets in scroll listeners: ' + offsets);
        // A gesture spreads its delta over frames, so the offsets between them have fractions.
        for (const [phase, delta_y] of [['began', 0], ['changed', -40], ['ended', 0]]) await input({ action: 'scroll', x: 50, y: 150, delta_x: 0, delta_y, phase });
        await new Promise(resolve => setTimeout(resolve, 300));
        await frames();
        const gesture = await run('JSON.stringify([offsets, texts])');
        check(/^\[\[100(,100)*\],\[0(,0)*\]\]$/.test(gesture), 'row and text offsets in a scroll gesture: ' + gesture);
        await input({ action: 'scroll', x: 150, y: 140, delta_x: 0, delta_y: 30 });
        await frames();
        const scaled = await run('JSON.stringify(scaled)');
        check(/^\[40(,40)*\]$/.test(scaled) && scaled !== '[40]', 'row offsets in a scaled scroll: ' + scaled);
        await input({ action: 'click', x: 203, y: 103 });
        await input({ action: 'click', x: 250, y: 150 });
        await input({ action: 'click', x: 302, y: 202 });
        await frames();
        const downs = await run('downs.join()');
        const hits = await run("[[203, 103], [302, 202], [320, 220]].map(([x, y]) => (e => e.id || e.localName)(document.elementFromPoint(x, y))).join()");
        check(downs === 'html,r,html' && hits === 'html,html,k', 'presses in rounded corners: ' + downs + ' ' + hits);
        await run("document.getElementById('m').style.top = '200px'");
        for (let n = 0; n < 3; n++) {
            await frames();
            const [top, y] = (await run("(m => [parseFloat(getComputedStyle(m).top), m.getBoundingClientRect().y].join())(document.getElementById('m'))")).split(',').map(Number);
            check(top > 0 && top < 200 && Math.abs(top - y) < 0.01, 'a transition between frames: ' + [top, y]);
        }
        await run("document.getElementById('f').style.opacity = '0'");
        await frames();
        const fades = [await run("getComputedStyle(document.getElementById('f')).opacity")];
        await new Promise(resolve => setTimeout(resolve, 300));
        fades.push(await run("getComputedStyle(document.getElementById('f')).opacity"));
        check(fades[1] < fades[0] && fades[0] < 1, 'an opacity transition without frames: ' + fades);
        await run('globalThis.mark = 1; location.search = location.search');
        for (let n = 0; n < 40 && await run('typeof mark') !== 'undefined'; n++) await new Promise(resolve => setTimeout(resolve, 50));
        check(await run('typeof mark') === 'undefined', 'the same URL did not load the page again');
        await run("globalThis.mark = 2; globalThis.hashes = []; addEventListener('hashchange', () => hashes.push('hash')); addEventListener('popstate', () => hashes.push('pop')); location.hash = 'x'");
        await run("location.hash = ''");
        await new Promise(resolve => setTimeout(resolve, 100));
        check(await run("[typeof mark, location.href.endsWith('.html#'), hashes.sort().join()].join()") === 'number,true,hash,hash,pop,pop', 'an empty hash: ' + await run("[location.href, hashes.join()].join()"));
        if (errors.length) fail(errors.join('; '));
        "#,
    &[(
      "page.html",
      "<body style='margin:0'><div id=o style='width:56px;perspective:300px'>\
             <div id=t style='height:30px;transform:rotateX(calc(var(--o, 0) * 40deg))'>t</div></div>\
             <div id=s style='position:absolute;left:0;top:100px;width:100px;height:100px;overflow:auto'>\
             <div style='height:20px'></div><div style='height:20px'></div><div style='height:20px'></div>\
             <div style='height:20px'></div><div style='height:20px'></div><div style='height:20px'><span>row</span></div>\
             <div style='height:400px'></div></div>\
             <div id=r style='position:absolute;left:200px;top:100px;width:100px;height:100px;border-radius:20px;background:red'></div>\
             <div style='position:absolute;left:120px;top:100px;transform:scale(2);transform-origin:0 0'>\
             <div id=z style='width:40px;height:40px;overflow:auto'><div style='height:10px'></div><div style='height:10px'></div>\
             <div style='height:10px'></div><div style='height:10px'></div><div style='height:200px'></div></div></div>\
             <div id=m style='position:fixed;left:350px;top:0;width:10px;height:10px;transition:top 10s linear'></div>\
             <div id=f style='position:fixed;left:350px;top:50px;width:10px;height:10px;background:blue;transition:opacity 10s linear'></div>\
             <div id=c style='position:absolute;left:300px;top:200px;width:60px;height:60px;border-radius:30px;overflow:hidden'>\
             <div id=k style='height:60px;background:green'></div></div>\
             <div style='position:absolute;left:0;top:250px'><span id=in style='padding:3px'>i</span><svg width=30 height=20><rect id=sr x=2 y=3 width=20 height=10 /></svg></div>\
             <script>globalThis.seen = []; globalThis.offsets = []; globalThis.downs = []; globalThis.boxes = {};\
             const sizes = new ResizeObserver(entries => { for (const e of entries) boxes[e.target.id] = [e.contentRect.width, e.contentRect.height, e.borderBoxSize[0].inlineSize, e.borderBoxSize[0].blockSize]; });\
             sizes.observe(document.getElementById('in')); sizes.observe(document.getElementById('sr'));\
             new ResizeObserver(entries => { for (const e of entries) seen.push([e.borderBoxSize[0].inlineSize, e.borderBoxSize[0].blockSize]); }).observe(document.getElementById('t'));\
             const s = document.getElementById('s'); s.scrollTop = 30;\
             globalThis.texts = []; const row = s.children[5].firstChild, range = new Range(); range.selectNodeContents(row.firstChild);\
             s.addEventListener('scroll', () => { offsets.push(s.children[5].getBoundingClientRect().top - s.getBoundingClientRect().top + s.scrollTop); texts.push(range.getBoundingClientRect().top - row.getBoundingClientRect().top); });\
             globalThis.scaled = []; const z = document.getElementById('z'); z.scrollTop = 10;\
             z.addEventListener('scroll', () => scaled.push(Math.round((z.children[4].getBoundingClientRect().top - z.getBoundingClientRect().top) / 2 + z.scrollTop)));\
             addEventListener('pointerdown', e => downs.push(e.target.id || e.target.localName));</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn reloads_never_show_boxes_of_the_old_page() {
  run_hidden(
    r#"
        const width = () => run("document.getElementById('t').getBoundingClientRect().width");
        await load('a.html');
        const narrow = await width();
        await load('b.html');
        const wide = await width();
        if (!(wide > narrow * 4)) fail('old boxes after a navigation: ' + narrow + ' ' + wide);
        "#,
    &[
      (
        "a.html",
        "<body style='margin:0'><span id=t>i</span></body>",
      ),
      (
        "b.html",
        "<body style='margin:0'><span id=t>WWWWWWWW</span></body>",
      ),
    ],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn stretched_images_keep_their_size_when_they_restyle_in_place() {
  run_hidden(
    r#"
        await load('page.html');
        const input = body => fetch(MCP + '/input', { method: 'POST', body: JSON.stringify({ window: win.id, ...body }) }).then(response => response.text());
        const look = async () => {
            for (let n = 0; n < 3; n++) await win.webContents.capturePage();
            return run("['i','j'].map(id => (r => [r.x, r.y, r.width, r.height].join())(document.getElementById(id).getBoundingClientRect())).join(' | ') + ' ' + getComputedStyle(document.getElementById('i')).opacity");
        };
        const before = await look();
        await input({ action: 'move', x: 10, y: 10 });
        const hover = await look();
        if (!before.startsWith('0,0,48,48 | 48,0,') || hover !== before.replace(/ 1$/, ' 0.8')) fail('hover: ' + before + ' then ' + hover);
        "#,
    &[(
      "page.html",
      "<body style='margin:0'><style>img:hover{opacity:.8}</style><div style='display:flex;height:48px'>\
             <img id=i src='data:image/svg+xml,%3Csvg xmlns=%22http://www.w3.org/2000/svg%22 width=%2296%22 height=%2296%22%3E%3Crect width=%2296%22 height=%2296%22 fill=%22red%22/%3E%3C/svg%3E'>\
             <span id=j>after</span></div></body>",
    )],
  );
}

// Debug builds compare each patched frame with a full one: tree walks, visibility, boxes and layout.
#[test]
#[ignore = "requires the macOS window server"]
fn random_tree_changes_draw_like_full_frames() {
  for seed in ["4321", "31337"] {
    run_hidden(
    r#"
          await load('page.html');
          for (let frame = 0; frame < 80; frame++) {
              await run('change()');
              await win.webContents.capturePage();
          }
          const state = JSON.parse(await run(`JSON.stringify([...document.querySelectorAll('li')].map(li => {
              const boxed = !li.closest('.hide') && !li.classList.contains('flat');
              return boxed === li.getBoundingClientRect().height > 0;
          }))`));
          if (!state.length || state.includes(false)) fail('rows and boxes disagree: ' + state.join());
        "#,
    &[(
      "page.html",
      &"<body style='margin:0'><style>.hide{display:none} .flat{display:contents} li{height:12px} #pane{height:80px;overflow:auto}</style>\
             <div id=pane><ul id=list></ul></div><table><tbody id=rows></tbody></table><div id=box></div>\
             <script>\
             let seed = SEED;\
             const random = below => (seed = Math.imul(seed, 1103515245) + 12345 >>> 0, (seed >>> 8) % below);\
             const list = document.getElementById('list'), rows = document.getElementById('rows'), box = document.getElementById('box');\
             const make = (tag, text) => { const el = document.createElement(tag); if (text) el.textContent = text; return el; };\
             const item = () => { const li = make('li'); li.append(make('span', 'item'), make('b', 'bold')); return li; };\
             const any = () => { const all = document.body.querySelectorAll('li, li *, #box *, td'); return all[random(all.length)]; };\
             for (let i = 0; i < 40; i++) list.append(item());\
             const steps = [\
               () => list.insertBefore(item(), list.children[random(list.children.length + 1)] ?? null),\
               () => list.children.length > 5 && list.children[random(list.children.length)].remove(),\
               () => list.insertBefore(list.children[random(list.children.length)], list.children[random(list.children.length)]),\
               () => { const el = list.querySelectorAll('span, b')[random(60)]; if (el) el.textContent = 'text ' + random(9); },\
               () => any()?.classList.toggle(['hide', 'flat'][random(2)]),\
               () => { const row = make('tr'); for (let i = 1 + random(3); i--;) row.append(make('td', 'cell')); rows.insertBefore(row, rows.children[random(rows.children.length + 1)] ?? null); },\
               () => rows.children[random(rows.children.length)]?.remove(),\
               () => any()?.toggleAttribute('inert'),\
               () => box.append(make(['div', 'p', 'canvas'][random(3)], random(2) ? 'more' : '')),\
               () => box.children[random(box.children.length)]?.remove(),\
               () => { const el = box.children[random(box.children.length)]; if (el) { const wrap = make('div'); el.replaceWith(wrap); wrap.append(el); } },\
               () => { const el = list.children[random(list.children.length)]; if (el.parentNode === list) box.append(el); },\
               () => { const el = box.querySelector('li'); if (el) list.append(el); },\
             ];\
             globalThis.change = () => { for (let count = 1 + random(3); count--;) steps[random(steps.length)](); };\
             </script></body>".replace("SEED", seed),
    )],
  );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn crossing_a_height_bound_resolves_the_last_margin_in_one_layout() {
  let text = run_hidden(
    r#"
      await load('bounds.html');
      console.log('LAYOUT_COUNTS');
      for (const id of ['min', 'max']) {
        for (const height of [40, 20]) {
          console.error('CHANGE ' + id + height);
          await run("document.getElementById('" + id + "').firstElementChild.style.height='" + height + "px'");
          await win.webContents.capturePage();
          const geometry = await run("(e => [e.offsetHeight, e.nextElementSibling.offsetTop - e.offsetTop - e.offsetHeight].join())(document.getElementById('" + id + "'))");
          const open = id === 'min' ? height > 30 : height < 30;
          const expected = open ? height + ',12' : '30,0';
          if (geometry !== expected) fail(id + height + ' gave ' + geometry);
        }
      }
    "#,
    &[(
      "bounds.html",
      "<!doctype html><style>*{margin:0}section{display:flow-root}i,b{display:block}i{height:20px;margin-bottom:12px}b{height:2px}</style>\
       <section><div id=min style='min-height:30px'><i></i></div><b></b></section>\
       <section><div id=max style='max-height:30px'><i></i></div><b></b></section>",
    )],
  );
  if cfg!(debug_assertions) {
    for change in ["min40", "min20", "max40", "max20"] {
      let marker = format!("CHANGE {change}");
      let line = text
        .lines()
        .skip_while(|line| *line != marker)
        .skip(1)
        .take_while(|line| !line.starts_with("CHANGE "))
        .find(|line| line.starts_with("LAYOUT "))
        .unwrap_or_else(|| panic!("missing frame for {change}: {text}"));
      assert!(line.contains(" Builds=1 Layouts=1 "), "{change}: {line}");
    }
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn kept_boxes_build_again_when_their_parent_turns_into_contents() {
  // #w turns into `display: contents`, which changes how the margin of the paragraph collapses through #a. Debug
  // builds check each kept box against a fresh build.
  run_hidden(
    r#"
        await load('page.html');
        for (let step = 0; step < 6; step++) {
            await run("w.style.display = w.style.display ? '' : 'contents'");
            await win.webContents.capturePage();
        }
        "#,
    &[(
      "page.html",
      "<body style='margin:0'><div><div id=w><div id=a><div><p style='margin:16px 0'>text</p></div></div></div>\
             <p>after</p></div><script>globalThis.w = document.getElementById('w');</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn kept_boxes_follow_what_their_build_read_outside_them() {
  run_hidden(
    r#"
        const at = id => `(r => [r.x, r.y].join())(document.getElementById('${id}').getBoundingClientRect())`;
        await load('changed.html');
        const top = await run(at('t'));
        const scrolled = await run("document.getElementById('h').scrollTop = 40;" + at('t'));
        if (+scrolled.split(',')[1] !== +top.split(',')[1] - 40) fail('script scroll: ' + top + ' then ' + scrolled);
        const ltr = await run("document.getElementById('d').style.direction = 'ltr';" + at('c'));
        const font = await run("document.getElementById('p').style.fontSize = '40px';" + at('s'));
        await load('fresh.html');
        const fresh = [await run(at('c')), await run(at('s'))];
        if (ltr !== fresh[0]) fail('parent direction: ' + ltr + ' instead of ' + fresh[0]);
        if (font !== fresh[1]) fail('parent font: ' + font + ' instead of ' + fresh[1]);
        "#,
    &[
      (
        "changed.html",
        "<body style='margin:0'><div style='padding:10px'><div id=h style='overflow:hidden;height:50px'>\
                 <div style='height:200px'><i id=t style='display:block;height:10px;margin-top:60px'></i></div></div></div>\
                 <div id=d style='direction:rtl;width:300px'><div id=c style='direction:ltr;width:100px;height:10px'></div></div>\
                 <p id=p style='font-size:20px;line-height:30px;margin:0'>x<span id=s \
                 style='display:inline-block;vertical-align:super;font-size:10px;line-height:10px'>y</span></p></body>",
      ),
      (
        "fresh.html",
        "<body style='margin:0'><div style='padding:10px'><div id=h style='overflow:hidden;height:50px'>\
                 <div style='height:200px'><i id=t style='display:block;height:10px;margin-top:60px'></i></div></div></div>\
                 <div id=d style='direction:ltr;width:300px'><div id=c style='direction:ltr;width:100px;height:10px'></div></div>\
                 <p id=p style='font-size:40px;line-height:30px;margin:0'>x<span id=s \
                 style='display:inline-block;vertical-align:super;font-size:10px;line-height:10px'>y</span></p></body>",
      ),
    ],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn new_nodes_read_styles_like_a_full_pass_before_the_first_frame() {
  run_hidden(
    r#"
        await load('new.html');
        const got = await run('window.got');
        if (got !== ',rgb(255, 0, 0)') fail('styles of new nodes: ' + got);
        "#,
    &[(
      "new.html",
      "<body><script>getComputedStyle(document.body).color;\
             const got = [getComputedStyle(document.createElement('i')).color];\
             const x = document.createElement('div'); x.style.color = 'red'; document.body.append(x);\
             got.push(getComputedStyle(x).color); window.got = got.join();</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn grid_items_build_again_only_when_they_read_a_new_area_or_window_height() {
  let page = "<body style='margin:0'><div id=g style='display:grid;grid-template-columns:1fr 1fr;width:400px'>\
       <div id=p><div id=pc style='margin-left:10%;padding:0 5%'><i id=pi style='display:block;margin-right:20%;height:5px'></i></div></div>\
       <div id=r><div id=rc style='width:fit-content'>fit</div></div><div id=v style='height:10vh'></div>\
       <div id=d><div id=dc style='margin-top:10%'>margin</div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('grid.html');
            await step('width', () => run("document.getElementById('g').style.width = '300px'"));
            const offset = await run("document.getElementById('dc').getBoundingClientRect().top - document.getElementById('d').getBoundingClientRect().top");
            if (offset !== 15) fail('grid item margin ' + offset);
            await step('height', async () => {{ const [width, height] = win.getContentSize(); win.setContentSize(width, height - 100); await wait(100); }});
            "#
    ),
    &[("grid.html", page)],
  );
  if cfg!(debug_assertions) {
    let width = built(&text, "width");
    assert!(
      width.contains(&"dc")
        && !width
          .iter()
          .any(|id| ["p", "pc", "pi", "r", "rc"].contains(id)),
      "width builds {width:?}"
    );
    let height = built(&text, "height");
    assert!(
      height.contains(&"v")
        && !height
          .iter()
          .any(|id| ["p", "pc", "pi", "r", "rc"].contains(id)),
      "height builds {height:?}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn a_resized_grid_container_builds_again_when_its_query_changes() {
  let page = "<body style='margin:0'><style>#g{display:grid;width:400px;grid-template-columns:1fr 30px;grid-template-rows:80px}\
       #c{container-type:size}#v{width:90px;height:10px}@container(width < 190px){#v{width:30px}}\
       @container(height < 60px){#v{height:20px}}</style><div id=g><div id=c><div id=v></div></div></div>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}
          console.log('LAYOUT_COUNTS');
          await load('grid.html');
          await step('same', () => run("document.getElementById('g').style.width = '220px'"));
          const size = () => run("(() => {{const v = document.getElementById('v'); return [v.offsetWidth,v.offsetHeight].join()}})()");
          if (await size() !== '90,10') fail('unchanged queries ' + await size());
          await step('width', () => run("document.getElementById('g').style.width = '219.75px'"));
          if (await size() !== '30,10') fail('width query ' + await size());
          await step('height', () => run("document.getElementById('g').style.gridTemplateRows = '40px'"));
          if (await size() !== '30,20') fail('height query ' + await size());
          "#
    ),
    &[("grid.html", page)],
  );
  if cfg!(debug_assertions) {
    let same = text
      .split_once("STEP same")
      .unwrap()
      .1
      .split_once("DONE same")
      .unwrap()
      .0;
    let mut frames = same
      .lines()
      .filter(|line| line.starts_with("LAYOUT "))
      .peekable();
    assert!(
      frames.peek().is_some() && frames.all(|line| line.starts_with("LAYOUT Passes=1 Settles=0 ")),
      "{same}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn grid_items_keep_their_boxes_when_only_an_unread_area_height_changes() {
  let page = "<body style='margin:0;font:16px/20px Helvetica'><div id=g style='display:grid;grid-template-columns:1fr 1fr;width:400px'>\
       <div id=p style='container-type:inline-size'><div id=pc style='width:fit-content'>fit</div>\
       <div id=pf style='display:flex'><i id=pi style='flex:1;height:5px'></i></div><i id=pq style='display:block;font-size:5cqw'>q</i></div>\
       <div id=s style='height:50px'></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            await load('grid.html');
            await step('height', () => run("document.getElementById('s').style.height = '80px'"));
            "#
    ),
    &[("grid.html", page)],
  );
  if cfg!(debug_assertions) {
    let height = built(&text, "height");
    assert!(
      !height.iter().any(|id| id.starts_with('p')),
      "height builds {height:?}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn subgrid_items_size_the_parent_tracks_in_layout_without_builds() {
  // A new width of the parent and a new size of an item in a subgrid lay out the tracks again. Only the changed
  // item builds again, and the kept subgrid and its other items take the new tracks.
  let page = "<body style='margin:0'><div class=w><div id=g style='display:grid;grid-template-columns:auto auto 1fr;width:400px'>\
       <div id=s style='display:grid;grid-column:1/-1;grid-template-columns:subgrid'>\
       <i id=a style='display:block;width:40px;height:10px'></i><i id=b style='display:block;width:20px;height:10px'></i>\
       <i id=c style='display:block;height:10px'></i></div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('grid.html');
            await step('width', () => run("document.getElementById('g').style.width = '300px'"));
            await step('item', () => run("document.getElementById('a').style.width = '60px'"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("grid.html", page)],
  );
  let rects = rects(&text);
  assert_eq!(
    ["s", "b", "c"].map(|id| &*rects[id]),
    ["0,0,300,10", "60,0,20,10", "80,0,220,10"],
    "{text}"
  );
  if cfg!(debug_assertions) {
    let width = built(&text, "width");
    assert!(
      !width.iter().any(|id| ["s", "a", "b", "c"].contains(id)),
      "width builds {width:?}"
    );
    let item = built(&text, "item");
    assert!(
      item.contains(&"a") && !item.iter().any(|id| ["b", "c"].contains(id)),
      "item builds {item:?}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn kept_subgrids_place_their_items_by_the_new_names_of_their_parent() {
  // The parent changes its line names and its areas, and the kept subgrids place their items by them, as on a fresh
  // page in Chrome.
  let page = "<body style='margin:0;font:16px/20px Helvetica'><style>.g{display:grid;width:400px}</style>\
       <div class=w><div class=g id=a style='grid-template-columns:[a] 100px [b] 100px [c] 100px [d]'>\
       <div class=g id=s style='grid-column:1/-1;grid-template-columns:subgrid'><div id=s1 style='grid-column:b'>b</div>\
       <div id=s2 style='grid-column:c/d'>c</div></div></div></div>\
       <div class=w><div class=g id=m style='grid-template-columns:100px 100px 100px;grid-template-areas:\"x y z\"'>\
       <div class=g id=n style='grid-column:1/-1;grid-template-columns:subgrid'><div id=n1 style='grid-column:y'>y</div></div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('grid.html');
            await step('names', () => run("document.getElementById('a').style.gridTemplateColumns = '[b] 100px [a] 100px [d] 100px [c]'; document.getElementById('m').style.gridTemplateAreas = '\"y x z\"'"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("grid.html", page)],
  );
  let rects = rects(&text);
  assert_eq!(
    ["s1", "s2", "n1"].map(|id| &*rects[id]),
    ["0,0,100,20", "200,0,100,20", "0,0,100,20"],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn grid_items_with_positioned_boxes_and_controls_keep_their_boxes_on_a_new_area() {
  // Layout resolves the percent insets of an absolute box against its parent and the percent width of a button, so
  // a new area builds none of these items again. The places are Chrome's.
  let page = "<body style='margin:0;font:16px/20px Helvetica'><div id=g class=w style='display:grid;grid-template-columns:1fr 1fr 1fr;width:600px'>\
       <div id=a style='position:relative;height:40px'><i id=ai style='position:absolute;left:50%;top:10%;width:10px;height:5px'></i></div>\
       <div id=b><button id=bb style='width:100%;padding:0;border:0;font:inherit'>x</button></div><div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('grid.html');
            await step('width', () => run("document.getElementById('g').style.width = '300px'"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("grid.html", page)],
  );
  let rects = rects(&text);
  assert_eq!(
    ["ai", "bb"].map(|id| &*rects[id]),
    ["50,4,10,5", "100,0,100,20"],
    "{text}"
  );
  if cfg!(debug_assertions) {
    let width = built(&text, "width");
    assert!(
      !width.iter().any(|id| ["a", "ai", "b", "bb"].contains(id)),
      "width builds {width:?}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn boxes_that_read_no_viewport_keep_their_sizes_over_a_new_window_height() {
  // A `calc-size()` height and a float shape keep their records over a new window height, so their keys must not
  // hold it. Debug builds check each kept box against a fresh build.
  let page = "<body style='margin:0;font:16px/20px Helvetica'><div id=g style='display:grid;grid-template-columns:100px 1fr'>\
       <div id=h style='height:calc-size(auto, size * 0.5 + 10px)'>a<br>b</div>\
       <div><div id=f style='float:left;width:30px;height:30px;shape-outside:inset(0 round 50%);border-radius:50%'></div>text</div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('grid.html');
            await step('height', async () => {{ const [width, height] = win.getContentSize(); win.setContentSize(width, height - 100); await wait(100); }});
            console.log('FRAMED ' + await run("document.getElementById('h').getBoundingClientRect().height"));
            "#
    ),
    &[("grid.html", page)],
  );
  assert!(text.contains("FRAMED 25"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn vertical_grid_text_edits_rebuild_only_the_changed_item() {
  let items: String = (0..100)
    .map(|id| format!("<div id=v{id}>x</div>"))
    .collect();
  let page = format!(
    "<style>body{{margin:0;font:16px/20px Helvetica}}main{{width:400px;display:grid;grid-template-columns:repeat(4,1fr)}}main div{{writing-mode:vertical-rl}}</style><body><main id=g>{items}</main>"
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}
      await load('grid.html');
      for (const [name, count] of [['grow',10],['shrink',4]]) {{
        const sizes = await step(name, () => run(`{{const item=document.getElementById('v5'), next=document.getElementById('v6'); item.textContent='x'.repeat(${{count}}); const r=item.getBoundingClientRect(); [r.width,r.height,next.getBoundingClientRect().height].join(',')}}`));
        console.log(name + ' ' + sizes);
      }}
    "#
    ),
    &[("grid.html", &page)],
  );
  for (step, sizes) in [("grow", "100,80,80"), ("shrink", "100,32,32")] {
    assert!(
      text.lines().any(|line| line == format!("{step} {sizes}")),
      "{text}"
    );
    if cfg!(debug_assertions) {
      assert_eq!(built(&text, step), ["v5"], "{text}");
    }
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn nested_grids_relayout_their_tracks_when_a_text_item_builds_in_place() {
  let page = "<body style='margin:0;font:16px/20px Helvetica'><div id=outer style='display:inline-grid;grid-template-columns:max-content 20px'>\
       <div id=inner style='display:grid;grid-template-columns:max-content 12px'><div id=item>x</div><div id=a></div></div><div id=b></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}
          await load('grid.html');
          for (const [name, count] of [['grow', 10], ['shrink', 4]]) {{
            await step(name, () => run(`document.getElementById('item').textContent = 'x'.repeat(${{count}})`));
            console.log(name + ' ' + await run("['outer', 'inner', 'a', 'b'].map((id, i) => document.getElementById(id).getBoundingClientRect()[i < 2 ? 'width' : 'x']).join()"));
          }}
          "#
    ),
    &[("grid.html", page)],
  );
  assert!(text.contains("grow 112,92,80,92"), "{text}");
  assert!(text.contains("shrink 64,44,32,44"), "{text}");
  if cfg!(debug_assertions) {
    for step in ["grow", "shrink"] {
      assert_eq!(built(&text, step), ["item"], "{text}");
    }
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn grid_items_build_in_place_when_only_their_paint_changes() {
  let page = r#"<style>
        body { margin: 0; }
        #list { display: grid; grid-template-columns: 200px; width: 200px; }
        .row { position: relative; height: 20px; background: rgb(255, 255, 255); --p: 0; }
        .row::after { content: ""; position: absolute; left: 0; top: 0; height: 20px; width: calc(200px * var(--p)); background: rgb(0, 0, 255); }
        </style>
        <div id="list"><div class="row" id="r0"></div><div class="row" id="r1"></div><div class="row" id="r2"></div></div>"#;
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            await load('rows.html');
            for (let index = 1; index <= 4; index++) {{
                await step('p' + index, () => run(`document.getElementById('r1').style.setProperty('--p', '${{index / 4}}')`));
                // The progress of the middle row reaches index / 4 of its width.
                console.log('ROW ' + index + ' ' + await pixel(index * 50 - 5, 30) + ' ' + await pixel(index * 50 + 5, 30));
            }}
            await step('paint', () => run("document.getElementById('r2').style.background = 'rgb(0, 255, 0)'"));
            console.log('PAINT ' + await pixel(100, 50));
            "#
    ),
    &[("rows.html", page)],
  );
  let rows: Vec<&str> = text
    .lines()
    .filter(|line| line.starts_with("ROW "))
    .collect();
  assert_eq!(rows.len(), 4, "{text}");
  for (index, line) in rows.iter().enumerate() {
    // Bitmaps are BGRA. Past the end of the row the next pixel is outside the window at 200px.
    let tail = if index == 3 { "" } else { " 255,255,255" };
    assert!(
      line.contains(" 255,0,0") && line.ends_with(tail),
      "the progress draws to its width: {line}"
    );
  }
  assert!(text.contains("PAINT 0,255,0"), "{text}");
  // Only debug builds name the boxes they build. The rows build in place, and the grid stays.
  for step in ["p2", "p3", "p4", "paint"]
    .into_iter()
    .filter(|_| cfg!(debug_assertions))
  {
    let built = built(&text, step);
    assert!(
      !built.contains(&"list") && !built.is_empty(),
      "{step} builds {built:?}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn animated_boxes_in_positioned_boxes_draw_each_frame() {
  let page = r#"<style>
        body { margin: 0; }
        #card { position: relative; width: 200px; height: 100px; background: rgb(255, 255, 255); overflow: hidden; border-radius: 8px; box-shadow: inset 0 0 4px rgb(0 0 0 / 0.2); }
        #card::before { content: ""; position: absolute; inset: 0; z-index: 1; background: rgb(0 0 0 / 0.01); mix-blend-mode: multiply; }
        #art { position: absolute; inset: 0; z-index: 0; }
        #bars { position: absolute; left: 10px; bottom: 10px; height: 60px; display: flex; align-items: flex-end; z-index: 1; }
        #bars i { width: 20px; height: 10px; background: rgb(0, 0, 255); box-shadow: 0 0 3px rgb(0 0 0 / 0.5); animation: grow 500ms linear infinite alternate; }
        @keyframes grow { from { height: 10px; } to { height: 50px; } }
        </style>
        <div id="card"><div id="art"><div id="bars"><i id="a"></i></div></div></div>"#;
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            await load('anim.html');
            for (let index = 0; index < 8; index++) {{
                await wait(130);
                await win.webContents.capturePage();
                // The drawn height of the bar: its blue pixels in a column through it.
                const column = (await win.webContents.capturePage({{ x: 20, y: 30, width: 1, height: 60 }})).toBitmap();
                let blue = 0;
                for (let at = 0; at < column.length; at += 4) blue += column[at] > 200 && column[at + 2] < 60 ? 1 : 0;
                console.log('BAR ' + blue);
            }}
            "#
    ),
    &[("anim.html", page)],
  );
  let bars: Vec<&str> = text
    .lines()
    .filter(|line| line.starts_with("BAR "))
    .collect();
  assert_eq!(bars.len(), 8, "{text}");
  // Bitmaps are BGRA.
  let mut heights = bars.clone();
  heights.sort_unstable();
  heights.dedup();
  assert!(heights.len() >= 4, "the bar draws at new heights: {bars:?}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn positioned_boxes_build_in_place_on_each_frame() {
  let page = r#"<style>
        body { margin: 0; }
        #card { position: relative; width: 200px; height: 100px; background: rgb(255, 255, 255); }
        #bars { position: absolute; left: 10px; bottom: 10px; height: 60px; display: flex; align-items: flex-end; gap: 2px; }
        #bars i { width: 20px; height: 10px; background: rgb(0, 0, 255); }
        </style>
        <div id="card"><div id="bars"><i id="a"></i><i id="b"></i></div></div>"#;
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            await load('bars.html');
            for (let index = 0; index < 12; index++) {{
                const height = 10 + (index * 7) % 50;
                await step('bar' + index, () => run(`document.getElementById('a').style.height = '${{height}}px'`));
                // A pixel 5px above the bottom of the bar is blue, and 5px above its top is white.
                const top = 90 - height;
                console.log('BAR ' + index + ' ' + await pixel(20, top + 5) + ' ' + await pixel(20, top - 5));
            }}
            "#
    ),
    &[("bars.html", page)],
  );
  let bars: Vec<&str> = text
    .lines()
    .filter(|line| line.starts_with("BAR "))
    .collect();
  assert_eq!(bars.len(), 12, "{text}");
  // After the first build, the bars build again in place and the card around them stays. Only debug builds
  // name the boxes they build.
  for index in (1..12).filter(|_| cfg!(debug_assertions)) {
    let built = built(&text, &format!("bar{index}"));
    assert!(
      built.contains(&"bars") && !built.contains(&"card"),
      "step {index} builds {built:?}"
    );
  }
  for line in bars {
    // Bitmaps are BGRA.
    assert!(
      line.ends_with(" 255,0,0 255,255,255"),
      "the bar draws at its height: {line}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn boxes_that_never_cull_keep_the_boxes_around_them() {
  let mut page = String::from(
    "<body id=body style='margin:0'><p id=o style='margin:0'>x</p>\
         <div id=s style='height:200px;overflow:auto'><div id=t style='transform:translateZ(0)'>",
  );
  for index in 0..400 {
    page.push_str(&format!(
      "<div id=r{index} style='height:20px'>row {index}</div>"
    ));
  }
  page.push_str("</div></div></body>");
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            await load('moved.html');
            await win.webContents.capturePage();
            await step('idle', () => run("document.getElementById('o').textContent = 'y'"));
            await step('scroll', () => run("document.getElementById('s').scrollTop = 4000"));
            "#
    ),
    &[("moved.html", &page)],
  );
  for step in ["idle", "scroll"] {
    let built = built(&text, step);
    assert!(
      built.iter().all(|id| ["o", "body"].contains(id)),
      "a transformed box culls nothing, so it is kept: {step} {built:?}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn fields_that_a_scroll_moves_take_clicks_and_draw_their_selection() {
  // The page scrolls the field without a prepaint of it. Debug builds prepaint all boxes in every third pass, so
  // each check runs three times with one frame before it.
  let text = run_hidden(
    &format!(
      r#"{INPUT}
        const capture = () => win.webContents.capturePage({{ x: 0, y: 0, width: 400, height: 300 }});
        const pixel = async (x, y) => [...(await win.webContents.capturePage({{ x, y, width: 1, height: 1 }})).toBitmap()].slice(0, 3).join();
        const place = async () => JSON.parse(await run("(r => JSON.stringify([Math.round(r.x), Math.round(r.y + r.height / 2)]))(document.getElementById('f').getBoundingClientRect())"));
        await load('field.html');
        await frames(50);
        const seen = [];
        for (let n = 0; n < 3; n++) {{
            await run("document.getElementById('f').blur(); scrollBy(0, 20)");
            await capture();
            const [x, y] = await place();
            await fetch(MCP + '/input', {{ method: 'POST', body: JSON.stringify({{ window: win.id, action: 'click', x: x + 48, y }}) }});
            seen.push(await run("[document.activeElement.id, document.getElementById('f').selectionStart].join()"));
            for (const [end, color] of [[11, 'blue'], [0, 'white']]) {{
                await run(`document.getElementById('f').setSelectionRange(0, ${{end}})`);
                seen.push(color + ':' + await pixel(x + 4, y));
            }}
        }}
        console.log('SEEN ' + seen.join(' '));
        "#
    ),
    &[(
      "field.html",
      "<body style='margin:0;background:#fff'><div style='height:150px'></div><div style='padding:10px'>\
             <input id=f value='hello world' style='font:16px monospace;width:200px;border:0;padding:0;outline:0;background:#fff;color:#fff;caret-color:#fff'>\
             </div><div style='height:3000px'></div><style>#f::selection{background:#00f}</style></body>",
    )],
  );
  let seen = (text.lines()).find_map(|line| line.strip_prefix("SEEN "));
  assert_eq!(
    seen,
    Some(["f,5 blue:255,0,0 white:255,255,255"; 3].join(" ").as_str()),
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_tiles_place_the_items_of_a_flexed_grid_at_its_new_size() {
  // The grid of a tile takes the rest of its column, so a taller caption moves its item up.
  let mut page = String::from(
    "<style>body{margin:0;font:14px sans-serif}#g{display:grid;grid-template-columns:1fr 1fr;\
         grid-auto-rows:200px;gap:10px}.t{display:flex;flex-direction:column}\
         .s{flex:1;display:grid;place-items:center}</style><body><main id=g>",
  );
  for index in 0..30 {
    page.push_str(&format!(
      "<article class=t id=t{index}><div class=s><span id=r{index}>R</span></div>\
             <p id=c{index} style='margin:0'>tile</p></article>"
    ));
  }
  page.push_str("</main></body>");
  let text = run_hidden(
    r#"
        const top = () => run("Math.round(document.getElementById('r25').getBoundingClientRect().y - document.getElementById('t25').getBoundingClientRect().y)");
        await load('tiles.html');
        await win.webContents.capturePage();
        await run("document.getElementById('c25').style.height = '40px'");
        for (let n = 0; n < 3; n++) await win.webContents.capturePage();
        console.log('FAR ' + await top());
        await run("document.getElementById('t25').scrollIntoView()");
        for (let n = 0; n < 3; n++) await win.webContents.capturePage();
        console.log('NEAR ' + await top());
        "#,
    &[("tiles.html", &page)],
  );
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  assert!(
    line("FAR ").is_some() && line("FAR ") == line("NEAR "),
    "the item of a far tile takes the new size of its grid: {text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn spacers_in_items_sized_by_their_content_give_the_items_a_new_window_width() {
  // Far blocks in a grid item and in a flex item are spacers, whose width is the content of the item.
  let style = "<style>body{margin:0;font:14px sans-serif}p{margin:0}#g{display:grid;grid-template-columns:1fr 1fr;\
     grid-auto-rows:200px;gap:10px}.t{display:flex;flex-direction:column}</style>";
  let tiles: String = (0..30)
    .map(|index| format!("<article class=t id=t{index}><div>tile</div></article>"))
    .collect();
  let rows: String = (0..200)
    .map(|index| format!("<p>row {index}</p>"))
    .collect();
  let grid = format!("{style}<body><main id=g>{tiles}</main><i id=m></i></body>");
  let flex = format!(
    "{style}<body><div style='display:flex'><div id=m style='flex:1'>{rows}</div></div></body>"
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            const read = () => run("(document.getElementById('g') ? getComputedStyle(document.getElementById('g')).gridTemplateColumns + ' ' : '') + document.getElementById('m').parentNode.firstChild.getBoundingClientRect().width");
            for (const name of ['grid.html', 'flex.html']) {{
                win.setContentSize(800, 300);
                await wait(100);
                await load(name);
                await win.webContents.capturePage();
                win.setContentSize(400, 300);
                await wait(100);
                for (let n = 0; n < 3; n++) await win.webContents.capturePage();
                console.log('RESIZED ' + name + ' ' + await read());
                await load(name);
                console.log('FRESH ' + name + ' ' + await read());
            }}
            "#
    ),
    &[("grid.html", &grid), ("flex.html", &flex)],
  );
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  assert_eq!(line("FRESH grid.html "), Some("195px 195px 400"), "{text}");
  assert_eq!(line("FRESH flex.html "), Some("400"), "{text}");
  for name in ["grid.html ", "flex.html "] {
    assert_eq!(
      line(&format!("RESIZED {name}")),
      line(&format!("FRESH {name}")),
      "{text}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_table_rows_stand_in_for_their_cells_and_keep_the_columns_and_rows() {
  // Runs of far rows of a table are spacers, so a near change visits only the near cells, and a far text that widens
  // its column, a far row height and a scroll there give the boxes of a fresh load.
  let rows: String = (0..300)
    .map(|row| {
      let cells: String = (0..4)
        .map(|column| {
          format!(
            "<td id=c{row}_{column}>{}</td>",
            "word ".repeat(1 + (row + column) % 4)
          )
        })
        .collect();
      let tall = if row % 7 == 3 {
        " style=height:31px"
      } else {
        ""
      };
      format!("<tr id=r{row}{tall}>{cells}</tr>")
    })
    .collect();
  let page = |script: &str| {
    format!(
      "<style>body{{margin:0;font:14px sans-serif}}td{{padding:2px 4px}}</style><body><div id=w style='width:1200px'><table id=t \
       style='border-spacing:5px 3px'><tbody>{rows}</tbody></table></div><script>{script}</script></body>"
    )
  };
  let wide = "document.getElementById('c250_1').textContent = 'a much longer far text that widens its column'";
  let (start, end) = (page(""), page(wide));
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            const read = () => run("['r150', 'c150_1', 'c280_3', 'r250'].map(id => JSON.stringify(document.getElementById(id).getBoundingClientRect())).join(' ') + ' ' + document.documentElement.scrollHeight");
            await load('start.html');
            await step('settle', () => {{}});
            console.log('LAYOUT_COUNTS');
            await step('short-scroll', () => run("scrollBy(0, 180);0"));
            await step('return', () => run("scrollTo(0, 0);0"));
            await step('near', () => run("document.getElementById('c1_1').textContent = 'near'"));
            await step('resize', () => run("document.getElementById('w').style.width='1100px';0"));
            await step('far', () => run({wide:?}));
            await step('back', () => run("document.getElementById('c1_1').textContent = 'word '.repeat(3)"));
            console.log('CHANGED ' + await read());
            await step('scroll', () => run("document.getElementById('r250').scrollIntoView()"));
            console.log('NEAR ' + await read());
            await load('end.html');
            await run("document.getElementById('r250').scrollIntoView()");
            await win.webContents.capturePage();
            console.log('FRESH ' + await read());
            await run("scrollTo(0, 0)");
            await win.webContents.capturePage();
            console.log('TOP ' + await read());
            "#
    ),
    &[("start.html", &start), ("end.html", &end)],
  );
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  let fresh = line("FRESH ").unwrap_or_else(|| panic!("{text}"));
  assert_eq!(line("NEAR "), Some(fresh), "{text}");
  assert_eq!(line("CHANGED "), line("TOP "), "{text}");
  if cfg!(debug_assertions) {
    let sum = |step: &str, counter: &str| -> u32 {
      let (start, done) = (format!("STEP {step}"), format!("DONE {step}"));
      let counter = format!(" {counter}=");
      (text.lines())
        .skip_while(|line| *line != start)
        .take_while(|line| *line != done)
        .filter_map(|line| {
          line
            .split(&counter)
            .nth(1)?
            .split(' ')
            .next()?
            .parse::<u32>()
            .ok()
        })
        .sum()
    };
    // The table builds again after its first layout, without a change, so its far rows stand in.
    let spacers: u32 = (text.lines())
      .take_while(|line| *line != "STEP near")
      .filter_map(|line| {
        line
          .split(" Spacers=")
          .nth(1)?
          .split(' ')
          .next()?
          .parse::<u32>()
          .ok()
      })
      .sum();
    assert!(spacers > 0, "{text}");
    assert_eq!(sum("short-scroll", "Spacers"), 0, "{text}");
    for step in ["near", "resize"] {
      let elements = sum(step, "Elements");
      assert!(
        elements > 0 && elements < 600,
        "{step} visits {elements} elements"
      );
    }
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_table_rows_keep_rtl_columns_and_distribute_table_height() {
  let rows: String = (0..130)
    .map(|_| "<tr><td>one</td><td>two two</td><td>three three three</td></tr>")
    .collect();
  let page = format!(
    "<style>body{{margin:0;font:14px Helvetica}}table{{direction:rtl;border-spacing:0}}td{{padding:0}}tr:nth-child(even) td{{height:32px}}</style><table>{rows}</table>"
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}
      win.setContentSize(800, 300);
      await load('table.html');
      await step('settle', () => {{}});
      console.log('COLUMNS ' + await run("let rows = document.querySelector('table').rows; rows[1].cells[0].getBoundingClientRect().left === rows[80].cells[0].getBoundingClientRect().left"));
      await step('height', () => run("document.querySelector('table').style.height='6000px';0"));
      console.log('ROWS ' + await run("Math.round(rows[1].getBoundingClientRect().top) + ' ' + Math.round(rows[80].getBoundingClientRect().top)"));
      await step('settle-height', () => run("rows[1].cells[0].style.color='blue';0"));
      console.log('KEPT ' + await run("Math.round(rows[1].getBoundingClientRect().top) + ' ' + Math.round(rows[80].getBoundingClientRect().top)"));
      "#
    ),
    &[("table.html", &page)],
  );
  for line in ["COLUMNS true", "ROWS 60 3692", "KEPT 60 3692"] {
    assert!(text.lines().any(|value| value == line), "{text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn reversing_rows_keeps_the_widths_of_nested_tables() {
  let words = [
    "lorem",
    "lorem ipsum",
    "lorem ipsum dolor",
    "lorem ipsum dolor sit",
  ];
  let mut page = String::from(
    "<style>body{margin:0;font:14px Helvetica}td{padding:2px 4px}.big td{font-size:24px}</style><body><table id=t><tbody id=b>",
  );
  for row in 0..150 {
    page.push_str("<tr>");
    for col in 0..4 {
      let content = if row % 4 == 1 && col == 3 {
        "<table><tr><td>lorem ipsum</td><td>3</td></tr></table>"
      } else {
        words[(row + col) % 4]
      };
      page.push_str(&format!("<td>{content}</td>"));
    }
    page.push_str("</tr>");
  }
  page.push_str("</tbody></table>");
  run_hidden(
    r#"
        const window = new BrowserWindow({width:500,height:300,useContentSize:true,show:false,focusable:false});
        const read = code => window.webContents.executeJavaScript(code);
        const frame = () => window.webContents.capturePage({x:0,y:0,width:1,height:1});
        await window.loadFile('apps:///nested.html');
        await frame();
        await read('document.fonts.ready.then(()=>1)');
        await frame();
        const size = () => read("[document.getElementById('t').getBoundingClientRect().height, document.getElementById('b').rows[0].cells[3].getBoundingClientRect().width].join(',')");
        await size();
        await frame();
        await read("document.getElementById('b').rows[90].className='big'; 0");
        await frame();
        const before = await size();
        await frame();
        await read("{const b = document.getElementById('b'); [...b.rows].reverse().forEach(row => b.appendChild(row)); 0}");
        await frame();
        const after = await size();
        if (before !== after) fail('table height and column width changed from ' + before + ' to ' + after);
    "#,
    &[("nested.html", &page)],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_table_rows_that_moved_take_the_heights_of_their_own_cells() {
  // Far texts that widen and then narrow a column, rows that join, leave, grow and move, and a narrower window: the
  // far rows keep the heights of their own cells, as in a fresh load.
  let cells = |row: usize, text: &str| -> String {
    let words = |at: usize| ["lorem", "ipsum", "dolor", "sit"][..1 + at % 4].join(" ");
    let text = if text.is_empty() {
      words(row + 1)
    } else {
      text.to_owned()
    };
    format!(
      "<td>{}</td><td id=c{row}>{text}</td><td>{}</td><td>{}</td>",
      words(row),
      words(row + 2),
      words(row + 3)
    )
  };
  let page = |rows: String| {
    format!(
      "<style>body{{margin:0;font:14px Helvetica}}td{{padding:2px 4px}}.big td{{font-size:24px}}</style><body><table \
       style=width:100%><colgroup><col style=width:30%><col style=width:80px><col><col></colgroup><tbody \
       id=b>{rows}</tbody></table></body>"
    )
  };
  let start = page(
    (0..150)
      .map(|row| format!("<tr id=r{row}>{}</tr>", cells(row, "")))
      .collect(),
  );
  let end = page(
    (0..150)
      .rev()
      .filter(|&row| row != 110)
      .flat_map(|row| {
        let class = if row == 90 { " class=big" } else { "" };
        let text = if row == 120 { "x" } else { "" };
        let new = (row == 100)
          .then(|| "<tr><td>new</td><td>row with words</td><td>x</td><td>y</td></tr>".to_owned());
        [
          Some(format!("<tr id=r{row}{class}>{}</tr>", cells(row, text))),
          new,
        ]
      })
      .flatten()
      .collect(),
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            const read = () => run("[...document.querySelectorAll('tr')].map(row => row.id + ':' + row.getBoundingClientRect().height).join(' ')");
            const probe = async (name, code) => {{ await step(name, code); await read(); }};
            win.setContentSize(800, 300);
            await load('start.html');
            await step('settle', () => {{}});
            await probe('wide', () => run("document.getElementById('c120').textContent = 'a much longer far text that widens its column'; 0"));
            await probe('add', () => run("{{const row = document.createElement('tr'); row.innerHTML = '<td>new</td><td>row with words</td><td>x</td><td>y</td>'; document.getElementById('b').insertBefore(row, document.getElementById('r100')); 0}}"));
            await probe('remove', () => run("document.getElementById('r110').remove(); 0"));
            await probe('big', () => run("document.getElementById('r90').className = 'big'; 0"));
            win.setContentSize(500, 300);
            await probe('narrow', () => {{}});
            await probe('sort', () => run("{{const body = document.getElementById('b'); [...body.rows].reverse().forEach(row => body.append(row)); 0}}"));
            await probe('there', () => run("scrollTo(0, document.getElementById('r75').offsetTop)"));
            await probe('top', () => run("scrollTo(0, 0)"));
            await probe('short', () => run("document.getElementById('c120').textContent = 'x'; 0"));
            await probe('scroll', () => run("document.getElementById('r120').scrollIntoView()"));
            console.log('CHANGED ' + await read());
            await load('end.html');
            await win.webContents.capturePage();
            console.log('FRESH ' + await read());
            "#
    ),
    &[("start.html", &start), ("end.html", &end)],
  );
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  assert_eq!(
    line("CHANGED "),
    Some(line("FRESH ").unwrap_or_else(|| panic!("{text}"))),
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_grid_items_are_spacers_that_keep_the_tracks() {
  // Far items of a grid with content-sized columns are spacers, so a new item builds the grid and visits only the
  // near items, and the tracks stay those of a fresh load, also after a far item changes and when the view comes to
  // it.
  let cards: String = (0..240)
    .map(|index| {
      let text = match index {
        200 => "Supercalifragilisticexpialidocious_wide".to_owned(),
        _ => format!("card {index} text"),
      };
      format!("<div class=c id=i{index}><b>{index}</b><p>{text}</p></div>")
    })
    .collect();
  let add = "document.getElementById('g').append(Object.assign(document.createElement('div'), { className: 'c', id: 'i240', textContent: 'new' }))";
  let page = |script: &str| {
    format!(
      "<style>body{{margin:0;font:14px sans-serif}}p{{margin:0}}.c{{padding:4px}}#g{{display:grid;\
       grid-template-columns:auto auto auto}}</style><body><main id=g>{cards}</main><script>{script}</script></body>"
    )
  };
  let far = "document.getElementById('i230').lastChild.textContent = 'Supercalifragilisticexpialidocious_far_and_wider'";
  let (start, end) = (page(""), page(&format!("{add}; {far}")));
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            const read = () => run("getComputedStyle(document.getElementById('g')).gridTemplateColumns + ' ' + JSON.stringify(document.getElementById('i231').getBoundingClientRect())");
            await load('start.html');
            await step('settle', () => {{}});
            console.log('LAYOUT_COUNTS');
            await step('add', () => run({add:?}));
            await step('far', () => run({far:?}));
            console.log('CHANGED ' + await read());
            await step('near', () => run("document.getElementById('i231').scrollIntoView()"));
            console.log('NEAR ' + await read());
            await load('end.html');
            await run("document.getElementById('i231').scrollIntoView()");
            await win.webContents.capturePage();
            console.log('FRESH ' + await read());
            "#
    ),
    &[("start.html", &start), ("end.html", &end)],
  );
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  let fresh = line("FRESH ").unwrap_or_else(|| panic!("{text}"));
  assert_eq!(line("NEAR "), Some(fresh), "{text}");
  let columns = |line: Option<&str>| {
    line
      .and_then(|line| line.split(" {").next())
      .map(str::to_owned)
  };
  assert_eq!(columns(line("CHANGED ")), columns(Some(fresh)), "{text}");
  if cfg!(debug_assertions) {
    let lines: Vec<_> = text
      .lines()
      .skip_while(|line| *line != "STEP add")
      .take_while(|line| *line != "DONE add")
      .filter(|line| line.starts_with("LAYOUT "))
      .collect();
    let elements: u32 = (lines.iter())
      .filter_map(|line| {
        line
          .split(" Elements=")
          .nth(1)?
          .split(' ')
          .next()?
          .parse::<u32>()
          .ok()
      })
      .sum();
    assert!(
      !lines.is_empty() && elements < 240,
      "far items are visited: {elements} {lines:?}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_grid_items_wake_for_questions_that_their_last_layout_did_not_answer() {
  // A grid that fits asks its items only for their max-content widths. When a near item and then a deep box in a far
  // item make it ask for min-content widths, the far items answer with their boxes, so the tracks are those of a
  // fresh load, for each kind of content-sized track.
  let long = "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore";
  let near = format!("document.querySelector('#i1 p').textContent = '{long}'");
  let deep = "document.querySelector('#i200 b').className = 'wide'";
  let cards: String = (0..240)
    .map(|index| {
      format!("<div class=c id=i{index}><b>card {index}</b><p>lorem ipsum {index}</p></div>")
    })
    .collect();
  for track in [
    "auto",
    "min-content",
    "minmax(min-content,1fr)",
    "fit-content(200px)",
  ] {
    let page = |script: &str| {
      format!(
        "<style>body{{margin:0;font:14px Helvetica}}p{{margin:0}}.c{{border:1px solid;padding:4px}}\
         .wide{{display:inline-block;width:300px}}#g{{display:grid;grid-template-columns:repeat(3,{track})}}</style>\
         <body><main id=g>{cards}</main><script>{script}</script></body>"
      )
    };
    let (start, one, two) = (page(""), page(&near), page(&format!("{near}; {deep}")));
    run_hidden(
      &format!(
        r#"{STEPS}
            win.setContentSize(800, 300);
            await wait(100);
            const read = () => run("getComputedStyle(document.getElementById('g')).gridTemplateColumns + ' ' + document.documentElement.scrollHeight");
            // The first page can lay out before the window has its size.
            await load('start.html');
            await load('start.html');
            await run({near:?});
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            const near = await read();
            await run({deep:?});
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            const deep = await read();
            await load('one.html');
            if (near !== await read()) fail({track:?} + ' near: ' + near + ' against ' + await read());
            await load('two.html');
            if (deep !== await read()) fail({track:?} + ' deep: ' + deep + ' against ' + await read());
            "#
      ),
      &[
        ("start.html", &start),
        ("one.html", &one),
        ("two.html", &two),
      ],
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_grid_items_that_keep_their_size_stay_spacers_in_a_resize() {
  // A narrower window gives the far items of a `1fr` column another width, so only they build again. The far items of
  // a fixed column keep their size and stay spacers, and the page lays out as a fresh load, in debug builds also as
  // the exact relayout does with the clipped wide item.
  let cards: String = (0..240)
    .map(|index| {
      let text = match index {
        201 => "W".repeat(60),
        _ => format!("lorem ipsum {index}"),
      };
      format!("<div class=c id=i{index}><b>card {index}</b><p>{text}</p></div>")
    })
    .collect();
  let page = format!(
    "<style>body{{margin:0;font:14px sans-serif}}p{{margin:0}}.c{{overflow:hidden;border:1px solid;padding:4px}}\
     #g{{display:grid;grid-template-columns:200px 1fr}}</style><body><main id=g>{cards}</main></body>"
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            // BUILT
            win.setContentSize(800, 300);
            await wait(100);
            const read = () => run("getComputedStyle(document.getElementById('g')).gridTemplateRows.length + ' ' + document.documentElement.scrollHeight + ' ' + JSON.stringify(document.getElementById('i239').getBoundingClientRect())");
            await load('page.html');
            await step('settle', () => {{}});
            await step('resize', () => win.setContentSize(500, 300));
            console.log('RESIZED ' + await read());
            await load('page.html');
            console.log('FRESH ' + await read());
            "#
    ),
    &[("page.html", &page)],
  );
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  assert_eq!(line("RESIZED "), line("FRESH "), "{text}");
  if cfg!(debug_assertions) {
    let built: Vec<usize> = text
      .lines()
      .skip_while(|line| *line != "STEP resize")
      .take_while(|line| *line != "DONE resize")
      .filter_map(|line| line.strip_prefix("BUILT i")?.parse().ok())
      .collect();
    assert!(
      built.iter().all(|index| index % 2 == 1 || *index < 40) && built.contains(&239),
      "{built:?}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_grid_items_answer_with_sizes_of_the_new_pixel_ratio() {
  // A zoom gives the page another pixel ratio, so far items answer with the sizes of boxes that laid out at it, and
  // the tracks are those of a fresh load at that zoom.
  let cards: String = (0..240)
    .map(|index| {
      format!("<div class=c id=i{index}><b>card {index}</b><p>lorem ipsum {index}</p></div>")
    })
    .collect();
  let page = format!(
    "<style>body{{margin:0;font:14px sans-serif}}p{{margin:0}}.c{{border:1px solid;padding:4px}}\
     #g{{display:grid;grid-template-columns:auto auto auto}}</style><body><main id=g>{cards}</main></body>"
  );
  run_hidden(
    &format!(
      r#"{STEPS}
            win.setContentSize(800, 300);
            await wait(100);
            const read = () => run("getComputedStyle(document.getElementById('g')).gridTemplateColumns + ' ' + document.documentElement.scrollHeight");
            await load('page.html');
            for (const zoom of [1.25, 1]) {{
              win.webContents.setZoomFactor(zoom);
              await win.webContents.capturePage();
              await run("document.querySelector('#i1 p').textContent += ' and more words'");
              await win.webContents.capturePage();
              const changed = await read();
              await load('page.html');
              await run("document.querySelector('#i1 p').textContent += ' and more words'");
              await win.webContents.capturePage();
              if (changed !== await read()) fail(zoom + ': ' + changed + ' against ' + await read());
              await load('page.html');
            }}
            "#
    ),
    &[("page.html", &page)],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn spacers_give_the_content_widths_of_their_blocks_and_wake_only_for_their_own_room() {
  // A `flex: 1` item with far blocks takes the room that a wider sibling leaves, as in Chrome. In a grid column of a
  // fixed width, far blocks don't build again when the window gets narrower.
  let style = "<style>body{margin:0;font:14px sans-serif}p{margin:0}</style>";
  let rows = |prefix: &str| -> String {
    (0..200)
      .map(|index| format!("<p id={prefix}{index}>row {index}</p>"))
      .collect()
  };
  let sibling = format!(
    "{style}<body><div style='display:flex'><div id=m style='flex:1'>{}</div><aside id=a style='width:100px'>side</aside></div></body>",
    rows("s")
  );
  let fixed = format!(
    "{style}<body><div style='display:grid;grid-template-columns:300px 1fr'><div id=f>{}</div><div>text</div></div></body>",
    rows("p")
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            win.setContentSize(800, 300);
            await wait(100);
            await load('sibling.html');
            await step('wide', () => run("document.getElementById('a').style.width = '500px'"));
            console.log('SIBLING ' + await run("document.getElementById('m').getBoundingClientRect().width"));
            await load('fixed.html');
            await step('settle', () => {{}});
            await step('narrow', async () => {{ win.setContentSize(600, 300); await wait(100); }});
            console.log('FIXED ' + await run("document.getElementById('f').getBoundingClientRect().width"));
            "#
    ),
    &[("sibling.html", &sibling), ("fixed.html", &fixed)],
  );
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  assert_eq!(line("SIBLING "), Some("300"), "{text}");
  assert_eq!(line("FIXED "), Some("300"), "{text}");
  let far: Vec<_> = (built(&text, "narrow").into_iter())
    .filter(|id| id[1..].parse::<usize>().is_ok_and(|index| index >= 50))
    .collect();
  assert!(far.is_empty(), "far blocks build again: {text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn clipping_tiles_far_from_the_view_are_spacers_with_exact_boxes_inside() {
  // Each tile clips and positions what is in it, like the tiles of ui-sink. Tile 28 has a canvas, which is
  // uncullable inside any box.
  let mut page = String::from(
    "<style>body{margin:0;font:14px sans-serif}#g{display:grid;grid-template-columns:1fr 1fr;\
         grid-auto-rows:200px;gap:10px}.t{position:relative;display:flex;flex-direction:column;overflow:hidden}\
         .s{position:relative;flex:1;display:grid;place-items:center;overflow:hidden}\
         .r{display:inline-block;transform:rotate(10deg);padding:4px}.a{position:absolute;right:4px;top:4px}</style><body id=body><p id=o style='margin:0'>x</p><main id=g>",
  );
  for index in 0..30 {
    let canvas = ["", "<canvas width=8 height=8></canvas>"][usize::from(index == 28)];
    page.push_str(&format!(
            "<article class=t id=t{index}><div class=s id=s{index}><span class=r id=r{index}>R</span>\
             <b class=a id=a{index}>A</b>{canvas}</div><p id=c{index} style='margin:0'>tile</p></article>"
        ));
  }
  page.push_str("</main></body>");
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            const rects = id => run(`JSON.stringify(['r', 'a', 's'].map(part => {{
                const box = document.getElementById(part + '${{id}}').getBoundingClientRect(), tile = document.getElementById('t${{id}}').getBoundingClientRect();
                return [box.x - tile.x, box.y - tile.y, box.width, box.height].map(v => Math.round(v * 10) / 10).join();
            }}))`);
            await load('tiles.html');
            await win.webContents.capturePage();
            await step('edit', () => run("document.getElementById('c0').style.height = '30px'"));
            await step('pinned', () => run("document.getElementById('t28').scrollIntoView()"));
            await step('back', () => run("scrollTo(0, 0)"));
            await step('far', () => run("document.getElementById('c25').style.height = '40px'; document.getElementById('r25').style.transform = 'rotate(45deg)'; document.getElementById('a25').textContent = 'longer'"));
            console.log('FAR ' + await rects(25));
            await step('near', () => run("document.getElementById('t25').scrollIntoView()"));
            console.log('NEAR ' + await rects(25));
            "#
    ),
    &[("tiles.html", &page)],
  );
  let built = built(&text, "pinned");
  assert!(
    built.contains(&"s29") && !built.contains(&"s28"),
    "far tiles are spacers that build again near the view, but not one with a canvas: {built:?}"
  );
  let line = |prefix: &str| {
    (text.lines())
      .find_map(|line| line.strip_prefix(prefix))
      .unwrap_or_default()
      .to_string()
  };
  assert_eq!(
    line("FAR "),
    line("NEAR "),
    "boxes in a far tile take its changes: {text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_blocks_around_clipping_tiles_take_the_transforms_in_them() {
  // The row is a plain block far below the view, so it becomes a spacer when its tiles confine their cards.
  let tiles = "<div class=t><div class=f id=f><div class=c></div></div></div>".repeat(4);
  let page = format!(
    "<style>body{{margin:0}}.t{{position:relative;display:inline-block;width:200px;height:200px;overflow:hidden}}\
         .f{{position:absolute;left:50%;top:50%;translate:-50% -50%;scale:var(--s,1)}}.c{{width:300px;height:300px}}</style>\
         <body><div style='height:3000px'></div><div id=row>{tiles}</div><div style='height:3000px'></div></body>"
  );
  let text = run_hidden(
    r#"
        const width = () => run("String(Math.round(document.getElementById('f').getBoundingClientRect().width))");
        await load('row.html');
        for (let n = 0; n < 3; n++) await win.webContents.capturePage();
        await run("document.getElementById('f').style.setProperty('--s', '0.5')");
        for (let n = 0; n < 3; n++) await win.webContents.capturePage();
        console.log('FAR ' + await width());
        "#,
    &[("row.html", &page)],
  );
  assert!(
    text.contains("FAR 150"),
    "a far card takes its new scale: {text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn cleared_blocks_far_below_floats_stay_spacers() {
  let mut page = String::from("<body id=body style='margin:0'><p id=o style='margin:0'>x</p><div>");
  for _ in 0..300 {
    page.push_str("<div style='float:left;width:90px;height:40px'></div>");
  }
  page.push_str("</div><div id=g style='clear:both'>");
  for index in 0..50 {
    page.push_str(&format!("<div id=c{index}>row {index}</div>"));
  }
  page.push_str("</div></body>");
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            await load('cleared.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            await step('edit', () => run("document.getElementById('o').textContent = 'y'"));
            console.log('TOP ' + await run("Math.round(document.getElementById('g').getBoundingClientRect().top)"));
            "#
    ),
    &[("cleared.html", &page)],
  );
  let built = built(&text, "edit");
  assert!(
    !built.iter().any(|id| *id == "g" || id.starts_with('c')),
    "a cleared block far below floats is a spacer, which stays: {built:?}"
  );
  assert!(
    text.contains("TOP 3019"),
    "the spacer keeps the clearance: {text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn first_builds_log_reads_that_replay_the_same() {
  // Debug builds build the second wrapper again when it takes the style of the first.
  let wrapper = "<div class=w><div style='height:50px;overflow:auto'>short</div>\
                   <div class=b></div><span>inline</span><p>block</p></div>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            await load('reads.html');
            await win.webContents.capturePage();
            await step('text', () => run("document.getElementById('o').textContent = 'y'"));
            await step('scroller', () => run("document.getElementById('a').innerHTML = '<div id=s style=\"height:50px;overflow:auto\">short</div>'"));
            await step('grid', () => run("for (const box of document.querySelectorAll('.b')) box.innerHTML = '<div style=\"display:grid\"><span>cell</span></div>'"));
            "#
    ),
    &[(
      "reads.html",
      &format!(
        "<body id=body style='margin:0'><p id=o style='margin:0'>x</p>\
                 <svg style='display:none'><symbol id=dot viewBox='0 0 10 10'><circle cx=5 cy=5 r=4 /></symbol></svg>\
                 <div id=i><svg width=10 height=10><use href='#dot' /></svg></div><div id=a></div>{wrapper}{wrapper}</body>"
      ),
    )],
  );
  let texted = built(&text, "text");
  assert!(
    !texted.contains(&"i"),
    "a box with a <use> icon is kept: {texted:?}"
  );
  let scroller = built(&text, "scroller");
  assert_eq!(
    scroller.iter().filter(|id| **id == "s").count(),
    1,
    "a new scroll box builds once: {scroller:?}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn shrunk_grids_with_new_content_replay_their_width_in_the_same_build() {
  // Debug builds build the second flex item again when it takes the style of the first, and visit the grid
  // that just took a narrower content width.
  run_hidden(
    r#"
        await load('page.html');
        await run("document.getElementById('g').textContent = 'ab'");
        await win.webContents.capturePage();
        const width = await run("document.getElementById('g').getBoundingClientRect().width");
        const want = await run("(r => (r.selectNodeContents(document.getElementById('g')), r.getBoundingClientRect().width))(document.createRange())");
        if (Math.abs(width - want) > 1) fail('the grid fits its new text: ' + width + ' ' + want);
        "#,
    &[(
      "page.html",
      "<body style='margin:0'><div style='display:flex'><div><div style='display:grid'>first</div></div></div>\
             <div style='display:flex'><div><div id=g style='display:grid'>second row</div></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn the_only_box_of_a_run_paints_its_new_color() {
  run_hidden(
    r#"
        await load('run.html');
        await win.webContents.capturePage();
        const pixel = async () => [...(await win.webContents.capturePage({ x: 10, y: 20, width: 1, height: 1 })).toBitmap()].slice(0, 3).reverse().join();
        if (await pixel() !== '0,128,0') fail('first color: ' + await pixel());
        await run("document.getElementById('l').style.color = 'rgb(255, 0, 0)'");
        await win.webContents.capturePage();
        if (await pixel() !== '255,0,0') fail('the new color did not draw: ' + await pixel());
        "#,
    &[(
      "run.html",
      "<body style='margin:0;font:40px/40px Menlo'><div><div></div><span id=l style='color:rgb(0,128,0)'>\u{2588}</span></div>\
             <script>getComputedStyle(document.getElementById('l')).color</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn animated_custom_properties_restyle_slotted_children() {
  let text = run_hidden(
    r#"
        await load('t.html');
        for (let n = 0; n < 4; n++) await win.webContents.capturePage();
        console.log('WIDTH ' + await run("document.getElementById('a').getBoundingClientRect().width"));
        "#,
    &[(
      "t.html",
      "<body style='margin:0'><style>@property --w{syntax:'<length>';inherits:false;initial-value:0px}\
             @keyframes grow{from{--w:10px}to{--w:90px}}#a{display:block;height:20px;width:var(--w);animation:grow 1s linear infinite}</style>\
             <div id=h><span id=a></span></div>\
             <script>document.getElementById('h').attachShadow({mode:'open'}).innerHTML='<p><slot></slot></p>'</script></body>",
    )],
  );
  let width: f32 = text
    .lines()
    .find_map(|line| line.strip_prefix("WIDTH "))
    .and_then(|width| width.trim().parse().ok())
    .unwrap_or_else(|| panic!("{text}"));
  assert!((10. ..=90.).contains(&width), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn columns_break_text_rows_and_move_kept_boxes_like_chrome() {
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('columns.html');
            console.log('RECTS ' + await rects());
            await run(`document.getElementById('a').style.height = '40px'`);
            await win.webContents.capturePage();
            console.log('MOVED ' + await rects());
            console.log('HITS ' + await run(`(() => {{
                const p = document.getElementById('p').getBoundingClientRect();
                return [50, 150, 250].map(x => document.elementFromPoint(x, p.y + 10)?.id).join();
            }})()`));
            "#
    ),
    &[(
      "columns.html",
      "<body style='margin:0;font:10px/20px sans-serif'><style>.w{columns:3;column-gap:0;width:300px}             .w div{height:20px;break-inside:avoid}p{margin:0}</style>             <div class=w><p id=p>One paragraph with enough words to run over all three columns of this box,              line after line, so each column holds two of its rows.</p></div>             <div class=w><div id=a></div><div id=b></div><div id=c></div><div id=d></div><div id=e></div><div id=f></div></div>             </body>",
    )],
  );
  let before = rects(&text);
  let line = |prefix: &str| {
    let line = text.lines().find_map(|line| line.strip_prefix(prefix));
    line.unwrap_or_else(|| panic!("{text}")).to_owned()
  };
  let moved: std::collections::HashMap<String, String> =
    serde_json::from_str(&line("MOVED ")).unwrap();
  let at = |rects: &std::collections::HashMap<String, String>, ids: &str| {
    ids
      .chars()
      .map(|id| rects[&id.to_string()].clone())
      .collect::<Vec<_>>()
  };
  assert!(
    before["p"].starts_with("0,0,300,"),
    "the text spans three columns: {before:?}"
  );
  assert_eq!(
    at(&before, "abcdef"),
    [
      "0,0,100,20",
      "0,20,100,20",
      "100,0,100,20",
      "100,20,100,20",
      "200,0,100,20",
      "200,20,100,20"
    ]
  );
  assert_eq!(
    at(&moved, "abcdef"),
    [
      "0,0,100,40",
      "0,40,100,20",
      "100,0,100,20",
      "100,20,100,20",
      "100,40,100,20",
      "200,0,100,20"
    ],
    "kept boxes move to the next columns like in Chrome"
  );
  assert_eq!(
    line("HITS "),
    "p,p,p",
    "each column of the text takes pointer events"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn font_loads_build_only_the_boxes_that_use_the_family() {
  let font = base64::Engine::encode(
    &base64::engine::general_purpose::STANDARD,
    include_bytes!("../../fonts/test.woff2"),
  );
  let mut page = format!(
    "<body id=body style='margin:0;font:10px sans-serif'><style>@font-face{{font-family:Late;\
     src:url(data:font/woff2;base64,{font});unicode-range:U+0416}}.r{{height:20px}}.fl::first-letter,.fn::first-line,#ph::placeholder{{font-family:Added}}\
     </style>\
     <div id=box><p id=late style='font-family:Late,sans-serif;margin:0'><span id=a>AB</span></p>\
     <p id=other style='font-family:Added,sans-serif;margin:0'><span id=b>AB</span></p></div>\
     <p class=fl style='margin:0'>ABAB<span id=c>x</span></p><p class=fn style='margin:0'>ABAB <span id=d>x</span></p>\
     <input id=ph placeholder=ABAB style='font:10px sans-serif'>"
  );
  for index in 0..50 {
    page.push_str(&format!("<div id=r{index} class=r>row {index}</div>"));
  }
  let add =
    format!("new FontFace('Added', Uint8Array.from(atob('{font}'), c => c.charCodeAt(0)).buffer)");
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            const widths = async name => console.log(name + ' ' + await run("['a', 'b'].map(id => document.getElementById(id).getBoundingClientRect().width).join()"));
            // The x of text after a first letter and in a first line, and a hash of the pixels of a placeholder.
            const pseudos = async name => {{
                const box = JSON.parse(await run("JSON.stringify((b => [b.x, b.y, b.width, b.height].map(Math.round))(document.getElementById('ph').getBoundingClientRect()))"));
                const bits = (await win.webContents.capturePage({{ x: box[0], y: box[1], width: box[2], height: box[3] }})).toBitmap();
                let hash = 0;
                for (const value of bits) hash = (hash * 31 + value) >>> 0;
                console.log(name + ' ' + await run("['c', 'd'].map(id => document.getElementById(id).getBoundingClientRect().x).join()") + ' ' + hash);
            }};
            await load('fonts.html');
            await widths('BEFORE');
            await pseudos('PSEUDO_BEFORE');
            await step('range', () => run("document.getElementById('a').textContent = 'ABЖ'"));
            await step('face', () => run("{add}; 0"));
            await widths('AFTER');
            await pseudos('PSEUDO_AFTER');
            await load('fresh.html');
            await widths('FRESH');
            await pseudos('PSEUDO_FRESH');
            "#
    ),
    &[
      ("fonts.html", &page),
      (
        "fresh.html",
        &format!(
          "{}<script>{add}</script>",
          page.replacen(">AB<", ">ABЖ<", 1)
        ),
      ),
    ],
  );
  let widths = |name: &str| {
    let line = text.lines().find_map(|line| line.strip_prefix(name));
    line.unwrap_or_else(|| panic!("{text}")).to_owned()
  };
  // The added face draws `AB` 15px wide at 10px, unlike the fallback.
  assert!(widths("AFTER ").ends_with(",15"), "{text}");
  assert_ne!(widths("BEFORE "), widths("AFTER "), "{text}");
  assert_eq!(widths("AFTER "), widths("FRESH "), "{text}");
  // `::first-letter`, `::first-line` and `::placeholder` take the new face too.
  assert_eq!(widths("PSEUDO_AFTER "), widths("PSEUDO_FRESH "), "{text}");
  assert_ne!(widths("PSEUDO_BEFORE "), widths("PSEUDO_AFTER "), "{text}");
  for (step, own) in [("range", "late"), ("face", "other")]
    .into_iter()
    .filter(|_| cfg!(debug_assertions))
  {
    let built = built(&text, step);
    assert!(
      built.contains(&own) && !built.iter().any(|id| id.starts_with('r')),
      "{step} builds {built:?}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn resized_windows_measure_again_only_what_reads_the_viewport() {
  let mut page = String::from(
    "<body style='margin:0;font:10px/12px sans-serif'><div class=w>\
     <div id=g style='display:grid;grid-template-columns:auto 1fr;width:50vw'><span id=a>a few words that wrap</span>\
     <span id=b>more words here</span></div>\
     <div id=h style='display:grid;grid-template-columns:auto auto'><span id=c style='font-size:3vh'>tall words</span>\
     <span id=d>side</span></div>\
     <div id=i style='display:grid;grid-template-columns:auto auto'><span id=e>plain words in a grid cell</span>\
     <span id=f>cell</span></div>\
     <div style='display:grid;grid-template-columns:auto 1fr'><div id=x style='width:10vw;height:10px'></div>     <span id=y>next</span></div><div style='display:flex'><p id=v style='writing-mode:vertical-rl;margin:0'>turned words in a column</p></div>\
     <p id=m style='margin:0;padding-left:5vw'>a paragraph with words that wrap at the width of the window</p></div>",
  );
  for index in 0..40 {
    page.push_str(&format!(
      "<div class=r style='height:20px'>row {index}</div>"
    ));
  }
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('sizes.html');
            const size = async (width, height) => {{ win.setContentSize(width, height); await wait(100); await win.webContents.capturePage(); await win.webContents.capturePage(); }};
            await size(400, 360);
            console.log('TALL ' + await rects());
            await load('sizes.html');
            console.log('TALLFRESH ' + await rects());
            await size(300, 360);
            console.log('NARROW ' + await rects());
            await load('sizes.html');
            console.log('FRESH ' + await rects());
            "#
    ),
    &[("sizes.html", &page)],
  );
  let line = |name: &str| {
    let line = text.lines().find_map(|line| line.strip_prefix(name));
    line.unwrap_or_else(|| panic!("{text}")).to_owned()
  };
  assert_ne!(line("TALL "), line("NARROW "), "{text}");
  assert_eq!(line("TALL "), line("TALLFRESH "), "{text}");
  assert_eq!(line("NARROW "), line("FRESH "), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn counter_texts_that_a_recount_changes_draw_like_a_fresh_load() {
  let style = "<style>body{margin:0;font:16px Menlo}.c{counter-reset:s}.c p{margin:0;counter-increment:s}.c p::before{content:counter(s) '. '}.c p::after{content:' [' counter(s) ']'}</style>";
  let page = |body: &str| format!("<body>{style}<div class=c id=c>{body}</div></body>");
  let pages = [
    page("<p id=a>a</p><p>b</p><div id=w><p>w</p></div><p hidden id=h>h</p><p>z</p>"),
    page(
      "<p>n</p><p id=a style='counter-increment:s 5'>a</p><p>b</p><div id=w style='display:none'><p>w</p></div><p id=h>h</p><p>z</p>",
    ),
  ];
  run_hidden(
    r#"
        const shot = async () => [...(await win.webContents.capturePage({ x: 0, y: 0, width: 300, height: 140 })).toBitmap()].join();
        await load('changed.html');
        await run(`const n = document.createElement('p'); n.textContent = 'n'; document.getElementById('c').prepend(n);`);
        await win.webContents.capturePage();
        await run(`document.getElementById('a').style.counterIncrement = 's 5';`);
        await win.webContents.capturePage();
        await run(`document.getElementById('w').style.display = 'none'; document.getElementById('h').hidden = false;`);
        const changed = await shot();
        await load('fresh.html');
        if (changed !== await shot()) fail('counter texts differ from a fresh load');
        "#,
    &[("changed.html", &pages[0]), ("fresh.html", &pages[1])],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_keyword_widths_stay_kept_over_a_new_window_width() {
  // The sizing function of a `fit-content` width doesn't read the window, so a box in a container of a fixed width
  // stays kept, and the debug check builds it the same way.
  let page = "<body style='margin:0;font:16px/20px Helvetica'><div class=w><form style='container-type:inline-size;\
       display:flex;flex-direction:column;width:300px'><label id=l style='width:fit-content'>Save card</label></form></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('form.html');
            await step('width', async () => {{ const [width, height] = win.getContentSize(); win.setContentSize(width - 40, height); await wait(100); }});
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("form.html", page)],
  );
  // Chrome's numbers.
  assert_eq!(rects(&text)["l"], "0,0,72.04,20", "{text}");
  if cfg!(debug_assertions) {
    let built = built(&text, "width");
    assert!(!built.contains(&"l"), "width builds {built:?}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn tables_far_below_the_view_follow_moved_rows_and_row_heights() {
  // Rows and row groups are not boxes, so a spacer that stands for a far table must see their changes.
  let page = "<body style='margin:0;font:16px/20px Helvetica'><div style='height:1700px'></div><div class=w>\
       <table id=t><tbody id=g1><tr id=r1><td id=a rowspan=3>span</td><td id=b>b</td></tr><tr id=r2><td id=c>c</td></tr>\
       </tbody><tbody id=g2><tr id=r3><td id=d>d</td></tr></tbody></table></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('table.html');
            await step('move', () => run("document.getElementById('g2').prepend(document.getElementById('r2'))"));
            await step('height', () => run("document.getElementById('r1').style.height = '60px'"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("table.html", page)],
  );
  let rects = rects(&text);
  // Chrome's numbers.
  assert_eq!(
    ["t", "a", "b", "c", "d"].map(|id| &*rects[id]),
    [
      "0,0,53.59,112",
      "2,2,36.7,60",
      "40.7,2,10.9,60",
      "2,64,36.7,22",
      "2,88,36.7,22"
    ],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn inserted_table_rows_get_a_box_also_on_node_numbers_of_hidden_nodes() {
  // The new row takes the number of a removed text node of a hidden box, whose hidden flag must not hide the row.
  let page = "<body style='margin:0;font:16px/20px Helvetica'><div class=w><table id=t><tr id=r1><td id=a>a</td>\
       <td id=b>b</td></tr></table></div><pre id=o style='display:none'>one</pre></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('table.html');
            await step('hidden', () => run("const o = document.getElementById('o'); for (let i = 0; i < 8; i++) o.textContent = 'x' + i"));
            await step('row', () => run("const r = document.createElement('tr'); r.id = 'n'; r.innerHTML = '<td id=n1>new</td><td>row</td>'; document.getElementById('r1').before(r)"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("table.html", page)],
  );
  // Chrome's numbers.
  assert_eq!(rects(&text)["n"], "2,2,61.13,22", "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn table_cells_build_alone_when_their_text_rows_or_spans_change() {
  // A cell of a table is an item of a renderer grid: a new text, a new row before it, a new span of a sibling and a
  // new column width lay out the table again, and build only the cells that changed.
  let page = "<body style='margin:0;font:16px/20px Helvetica'><div class=w><table id=t><colgroup><col id=k><col></colgroup>\
       <tr id=r1><td id=a>a</td><td id=b>b</td></tr><tr id=r2><td id=c>c</td><td id=d>d</td></tr></table></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('table.html');
            await step('text', () => run("document.getElementById('a').textContent = 'a much longer text'"));
            await step('row', () => run("const r = document.createElement('tr'); r.innerHTML = '<td id=n>new</td>'; document.getElementById('r1').before(r)"));
            await step('span', () => run("document.getElementById('c').colSpan = 2; document.getElementById('d').remove()"));
            await step('col', () => run("document.getElementById('k').style.width = '150px'"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("table.html", page)],
  );
  let rects = rects(&text);
  // Chrome's numbers.
  assert_eq!(
    ["n", "a", "b", "c"].map(|id| &*rects[id]),
    [
      "2,2,150,22",
      "2,26,150,22",
      "154,26,10.9,22",
      "2,50,162.9,22"
    ],
    "{text}"
  );
  if cfg!(debug_assertions) {
    for (step, own) in [("text", "a"), ("row", "n"), ("span", "c")] {
      let built = built(&text, step);
      let others = ["a", "b", "c", "d"].iter().filter(|id| **id != own);
      assert!(
        !others.clone().any(|id| built.contains(id)),
        "{step} builds {built:?}"
      );
    }
    let col = built(&text, "col");
    assert!(
      !["a", "b", "c", "n"].iter().any(|id| col.contains(id)),
      "col builds {col:?}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn percent_atoms_fit_their_line_and_give_their_natural_size_to_boxes_that_shrink() {
  // A percent size resolves against the block, and counts as `auto` in what the atom gives a box that shrinks to fit.
  let src =
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='150' height='20'/%3E";
  let page = format!(
    "<body style='margin:8px;font:14px/1.4 Helvetica'><style>td{{padding:2px}}img{{max-width:100%}}.w>div{{margin-bottom:4px}}</style><div class=w>\
       <div style='width:60px'>aa <img id=a1 src=\"{src}\"> bb</div>\
       <div style='display:flex;width:80px'><div>aa <img id=a2 src=\"{src}\"> bb</div></div>\
       <div style='display:grid;grid-template-columns:1fr;width:80px'><div>aa <img id=a3 src=\"{src}\"></div></div>\
       <div><table style='width:50px'><tr><td>aa <img id=a4 src=\"{src}\"></td></tr></table></div>\
       <div style='width:60px'><span style='display:inline-block'>aa <img id=a5 src=\"{src}\"></span></div>\
       <div style='width:300px;overflow:hidden'><div style='float:left;width:50px'>aa <img id=a6 src=\"{src}\"></div></div>\
       <div style='width:300px'><table><tr><td>aa <img id=b1 alt=''></td></tr></table></div>\
       <div style='width:300px'><span style='display:inline-block'>aa <img id=b2 alt=''></span></div>\
       <div style='width:300px'><table><tr><td>aa <img id=b3 alt='' style='width:50%'></td></tr></table></div>\
       <div style='width:300px'><table><tr><td>aa <span id=b4 style='display:inline-block;width:50%'>ib</span></td></tr></table></div>\
       </div></body>"
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('atoms.html');
            await step('load', () => run(`Promise.all(['b1', 'b2', 'b3'].map(id => {{
              const img = document.getElementById(id); img.src = "{src}"; return img.decode();
            }}))`));
            await step('settle', () => wait(100));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("atoms.html", &page)],
  );
  let rects = rects(&text);
  // Chrome's widths.
  for (id, width) in [
    ("a1", 60.),
    ("a2", 80.),
    ("a3", 80.),
    ("a4", 42.),
    ("a5", 60.),
    ("a6", 50.),
    ("b1", 150.),
    ("b2", 150.),
    ("b3", 84.73),
    ("b4", 15.2),
  ] {
    let got: f32 = rects[id].split(',').nth(2).unwrap().parse().unwrap();
    assert!((got - width).abs() < 0.3, "{id}: {got} {text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn atoms_below_the_window_give_their_new_size_to_their_line() {
  // The blocks above shrink when their images change, so the last one comes up from far below the window. Its boxes
  // and the far block, grid and table must not stay spacers with the height of the image before.
  let img = "<img class=i width=150 height=20 style='max-width:100%;height:auto'>";
  let blocks = [
    "<div style='width:60px'>aa # bb</div>",
    "<p style='width:120px;margin:0'>Lorem ipsum dolor # sit amet consectetur</p>",
    "<div style='display:flex;width:80px'><div>aa # bb</div></div>",
    "<div style='display:flex;width:80px'><div style='min-width:0'>aa # bb</div></div>",
    "<div style='display:grid;grid-template-columns:auto;width:80px'><div>aa #</div></div>",
    "<div style='display:grid;grid-template-columns:1fr;width:80px'><div>aa #</div></div>",
    "<div style='display:grid;grid-template-columns:minmax(0,1fr);width:80px'><div>aa #</div></div>",
    "<div style='width:300px'><table><tr><td>aa #</td></tr></table></div>",
    "<div style='width:300px'><table style='width:50px'><tr><td>aa #</td></tr></table></div>",
    "<table style='width:80px;table-layout:fixed'><tr><td>aa #</td><td>b</td></tr></table>",
    "<div style='width:300px'><span style='display:inline-block'>aa #</span></div>",
    "<div style='width:60px'><span style='display:inline-block'>aa #</span></div>",
    "<div style='width:300px'><span id=o style='display:inline-block'><table><tr><td>aa <span id=n style='display:inline-block'>bb #</span></td></tr></table></span></div>",
  ]
  .map(|block| format!("<section>{}</section>", block.replace('#', img)))
  .concat()
    + &format!(
      "<div style='height:3000px'></div><div id=b style='width:60px'>aa {img} bb</div><div id=g style='display:grid;\
       grid-template-columns:1fr 1fr;width:160px'><div>aa {img}</div><div>x</div></div><table id=t><tr><td>aa {img}</td></tr></table>"
    );
  let page = format!(
    "<body style='margin:8px;font:14px/1.4 Helvetica'><style>td{{padding:2px}}div,p,table{{margin-bottom:4px}}</style><div class=w>{blocks}</div></body>"
  );
  let src = |[width, height]: [u32; 2]| {
    format!(
      "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}'/%3E"
    )
  };
  let set = |size| {
    format!(
      r#"await step('src', () => run(`Promise.all([...document.querySelectorAll('.i')].map(img => {{ img.src = "{}"; return img.decode(); }}))`));
            await step('settle', () => wait(100));"#,
      src(size)
    )
  };
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('far.html');
            {}
            {}
            {}
            console.log('RECTS ' + await rects());
            "#,
      set([150, 20]),
      set([40, 30]),
      set([300, 20])
    ),
    &[("far.html", &page)],
  );
  let rects = rects(&text);
  // Chrome's heights.
  assert_eq!(
    ["o", "n", "b", "g", "t"].map(|id| rects[id].split(',').nth(3).unwrap().to_string()),
    ["31.59", "19.59", "58.78", "43.19", "27.59"],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn atom_layout_reuse_tracks_descendant_size_and_available_width() {
  let text = run_hidden(
    r#"await load('atoms.html');
       console.log('SIZES ' + await run(`(() => {
         const box = id => document.getElementById(id);
         const line = box('line'), child = box('child'), sibling = box('sibling');
         const read = () => [line.getBoundingClientRect().height, sibling.getBoundingClientRect().x,
           sibling.getBoundingClientRect().y].join('/');
         const steps = [read()];
         child.style.height = '40px'; steps.push(read());
         line.style.width = '110px'; steps.push(read());
         child.style.width = '20px'; steps.push(read());
         child.style.height = '10px'; steps.push(read());
         return steps.join(' ');
       })()`));"#,
    &[(
      "atoms.html",
      "<style>body{margin:0;font:12px/18px Helvetica}#line{width:120px}span{display:inline-block;vertical-align:top}#child{display:block;width:65px;height:10px}#sibling{width:50px;height:30px}</style><div id=line><span><i id=child></i></span><span id=sibling></span></div>",
    )],
  );
  assert!(
    text.contains("SIZES 30/65/0 40/65/0 70/0/40 40/20/0 30/20/0"),
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn atoms_give_boxes_that_shrink_the_content_widths_of_their_layout() {
  // A cell around nested inline-blocks takes their content widths of the same layout, so it is right in the frame of
  // each change, and it doesn't keep a width of the last frame.
  let src =
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='150' height='20'/%3E";
  let long = "a much longer text in the box";
  let page = format!(
    "<body style='margin:8px;font:14px/1.4 Helvetica'><style>td{{padding:2px}}div,table{{margin-bottom:4px}}</style>\
       <div class='w o' style='width:300px'><span style='display:inline-block'><table><tr><td id=ibt>aa <span \
       style='display:inline-block'>bb <span class=t style='display:inline-block'>x</span></span></td></tr></table></span></div>\
       <div class='w o' style='width:300px'><span style='display:inline-block'><table><tr><td id=img>aa <span \
       style='display:inline-block'>bb <img alt=''></span></td></tr></table></span></div>\
       <div class='w o' style='width:400px'><table><tr><td id=deep>a <span style='display:inline-block'>b <span \
       style='display:inline-block'>c <span style='display:inline-block'>d <span class=t style='display:inline-block'>x\
       </span></span></span></span></td></tr></table></div>\
       <div class=w style='width:300px'><table><tr><td id=minmax>aa <span style='display:inline-block;min-width:120px;\
       max-width:160px'>{long} and more words</span></td></tr></table></div>\
       <div class=w style='width:60px'><span id=ib60 style='display:inline-block'>aa <span style='display:inline-block'>\
       {long}</span></span></div>\
       <div class=w style='width:300px'><table><tr><td id=pct>aa <span style='display:inline-block'>bb <span \
       style='display:inline-block;width:50%'>{long}</span></span></td></tr></table></div></body>"
  );
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('atoms.html');
            const widths = async () => Object.entries(JSON.parse(await rects())).map(([id, rect]) => id + ' ' + rect.split(',')[2]).join(' ');
            const change = async code => {{ await run(code); await win.webContents.capturePage(); return widths(); }};
            console.log('W0 ' + await widths());
            console.log('W1 ' + await change(`for (const t of document.querySelectorAll('.t')) t.textContent = '{long}'; const img = document.querySelector('img'); img.src = "{src}"; img.decode()`));
            console.log('W2 ' + await change(`for (const o of document.querySelectorAll('.o')) o.style.width = '150px'`));
            console.log('W3 ' + await change(`for (const o of document.querySelectorAll('.o')) o.style.width = '420px'`));
            console.log('W4 ' + await change(`for (const t of document.querySelectorAll('.t')) t.textContent = 'short'`));
            "#
    ),
    &[("atoms.html", &page)],
  );
  let widths = |name: &str| {
    let line = text
      .lines()
      .find_map(|line| line.strip_prefix(name))
      .unwrap_or_else(|| panic!("{text}"));
    let words: Vec<_> = line.split_whitespace().collect();
    let widths: Vec<(&str, f32)> = words
      .chunks(2)
      .map(|pair| (pair[0], pair[1].parse().unwrap()))
      .collect();
    widths
  };
  // Chrome's widths after each change.
  for (name, chrome) in [
    ("W0 ", [49.9, 42.9, 56.9]),
    ("W1 ", [222.7, 192.9, 229.7]),
    ("W2 ", [146., 154., 146.]),
    ("W3 ", [222.7, 192.9, 229.7]),
    ("W4 ", [74.1, 192.9, 81.1]),
  ] {
    let got = widths(name);
    for (id, width) in ["ibt", "img", "deep"].into_iter().zip(chrome) {
      let found = got.iter().find(|(key, _)| *key == id).unwrap().1;
      assert!((found - width).abs() < 0.3, "{name}{id}: {found} {text}");
    }
    for (id, width) in [("minmax", 183.5), ("ib60", 60.), ("pct", 222.7)] {
      let found = got.iter().find(|(key, _)| *key == id).unwrap().1;
      assert!((found - width).abs() < 0.3, "{name}{id}: {found} {text}");
    }
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn images_that_load_in_cells_and_inline_blocks_widen_them() {
  // The line measures an image with its size of the last frame, which must not be bound by the old width of the box.
  let page = "<body style='margin:8px;font:14px/1.4 Helvetica'><style>table{border-spacing:3px}td{padding:2px;vertical-align:top}</style>\
       <div class=w><table><tr><td id=c><img id=a alt=''>t</td><td>x</td></tr></table>\
       <div id=e style='display:inline-block'><img id=b alt=''>t</div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('table.html');
            await step('load', () => run(`(() => {{
              const src = 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="150" height="30"/>');
              return Promise.all(['a', 'b'].map(id => {{ const img = document.getElementById(id); img.src = src; return img.decode(); }}));
            }})()`));
            await step('settle', () => wait(100));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("table.html", page)],
  );
  let rects = rects(&text);
  // Chrome's widths.
  assert_eq!(rects["c"].split(',').nth(2), Some("157.89"), "{text}");
  assert_eq!(rects["e"].split(',').nth(2), Some("153.89"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn rows_without_cells_are_rows_and_empty_row_groups_have_a_box() {
  // A `<tr>` without cells takes its height and a row that spans rows, and a group that lost its only row is empty.
  let page = "<body style='margin:8px;font:14px/1.4 Helvetica'><style>table{border-spacing:3px}td{padding:2px}</style>\
       <div class=w><table><tr><td id=s rowspan=3>span</td><td>a</td></tr><tr id=e style='height:40px'></tr>\
       <tr><td>c</td></tr></table><table><tbody id=g><tr id=r><td>moved</td></tr></tbody><tbody><tr><td>b</td></tr>\
       </tbody></table><table id=o><tr><td>other</td></tr></table></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('table.html');
            await step('move', () => run("document.getElementById('o').append(document.getElementById('r'))"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("table.html", page)],
  );
  let rects = rects(&text);
  // Chrome's numbers.
  assert_eq!(
    ["s", "e", "g", "r"].map(|id| rects[id].as_str()),
    [
      "3,3,34.36,93.19",
      "3,29.59,49.15,40",
      "3,99.19,11.79,0",
      "3,158.38,46.02,23.59"
    ],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn row_groups_with_only_white_space_have_a_box() {
  let page = "<body style='margin:8px;font:14px/1.4 Helvetica'><div class=w><table><tbody id=a> </tbody><tbody><tr><td>q</td></tr>\
       </tbody><tbody id=b>\n<!-- c --></tbody></table></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('table.html');
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("table.html", page)],
  );
  let rects = rects(&text);
  // Chrome's numbers.
  assert_eq!(
    ["a", "b"].map(|id| rects[id].as_str()),
    ["2,0,9.79,0", "2,23.59,9.79,0"],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn lifted_baseline_cells_lay_out_the_same_in_the_exact_layout() {
  // Debug builds lay out each frame again from scratch: a text block, a nested table and a scroller in cells that a
  // taller line moves to its baseline must land in the same places.
  let page = "<body style='margin:8px;font:14px/1.4 Helvetica'><style>td{padding:2px;vertical-align:baseline}</style>\
       <div class=w><table><tr><td style='font-size:30px'>A</td><td><div id=d>b</div></td><td><table><tr><td id=n>n</td>\
       </tr></table></td><td><div id=s style='overflow:auto;height:40px'><p id=p style='margin:4px 0'>s</p></div></td>\
       </tr></table></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('table.html');
            await step('text', () => run("document.getElementById('d').textContent = 'bb'"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("table.html", page)],
  );
  let rects = rects(&text);
  // Chrome's places from the top of the table, which the step doesn't change.
  let top = |id: &str| rects[id].split(',').nth(1).unwrap().to_owned();
  assert_eq!(
    ["d", "n", "s", "p"].map(top),
    ["20.5", "18.5", "16.5", "20.5"],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_tables_follow_rows_with_viewport_heights_when_the_window_resizes() {
  // Rows are not boxes of their own, so their table reads the viewport for them.
  let page = "<body style='margin:8px;font:14px/1.4 Helvetica'><div style='height:3000px'></div><div class=w><table>\
       <tr id=r style='height:10vh'><td>a</td></tr><tr><td id=b>b</td></tr></table></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            const size = async (width, height) => {{ win.setContentSize(width, height); await wait(100); await win.webContents.capturePage(); await win.webContents.capturePage(); }};
            await size(400, 600);
            await load('table.html');
            await size(400, 300);
            console.log('RESIZED ' + await rects());
            await load('table.html');
            console.log('FRESH ' + await rects());
            "#
    ),
    &[("table.html", page)],
  );
  let line = |name: &str| {
    let line = text.lines().find_map(|line| line.strip_prefix(name));
    line.unwrap_or_else(|| panic!("{text}")).to_owned()
  };
  assert_eq!(line("RESIZED "), line("FRESH "), "{text}");
  assert!(line("FRESH ").contains("\"r\":\"2,2,9.79,30\""), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn table_cells_take_a_width_that_a_script_sets_on_them() {
  // `td.width` reflects the `width` attribute, which sizes the column.
  let page = "<body style='margin:8px;font:14px/1.4 Helvetica'><div class=w><table><tr><td id=n width=40>w</td><td>x</td></tr>\
       <tr><td>abc</td><td>y</td></tr></table></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('table.html');
            await step('wide', () => run("document.getElementById('n').width = '200'"));
            await step('narrow', () => run("document.getElementById('n').width = '10'"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("table.html", page)],
  );
  // Chrome's numbers.
  assert_eq!(rects(&text)["n"], "2,2,24.58,21.59", "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn absolute_boxes_in_kept_scrollers_keep_the_clip_of_their_containing_block() {
  // The containing block of the absolute box is outside the scroll container, so the scroll doesn't clip it, as
  // in Chrome. Debug builds check that kept frames list the box with the clip of a full prepaint.
  let page = "<body style='margin:8px'><div style='position:relative;width:240px;height:180px'>\
       <div id=s style='width:160px;height:120px;overflow:auto'><div><div id=a style='position:absolute;top:20px;width:220px;height:16px;background:rgb(0,0,255)'></div>\
       </div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            await load('clip.html');
            for (let index = 0; index < 6; index++) console.log('FAR ' + index + ' ' + await pixel(200, 36));
            await step('color', () => run("document.body.style.background = 'rgb(255, 255, 0)'"));
            for (let index = 0; index < 6; index++) console.log('FAR ' + index + ' ' + await pixel(200, 36));
            "#
    ),
    &[("clip.html", page)],
  );
  let far: Vec<_> = text
    .lines()
    .filter(|line| line.starts_with("FAR "))
    .collect();
  assert_eq!(far.len(), 12, "{text}");
  // Bitmaps are BGRA.
  assert!(far.iter().all(|line| line.ends_with(" 255,0,0")), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn absolute_boxes_keep_the_clip_of_the_scroller_that_contains_them() {
  // The scroller is the containing block and the stacking context of the absolute box, so a scroll moves the box but
  // not its clip. Debug builds check that kept frames list the box with the clip of a full prepaint.
  let page = "<body style='margin:8px;height:900px'><div style='position:relative;width:300px;height:200px'>\
       <div id=s style='position:relative;z-index:0;width:160px;height:120px;overflow:auto'><div style='height:400px'>\
       <div style='position:absolute;top:40px;z-index:1;width:220px;height:16px;background:rgb(0,0,255)'></div></div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            win.setContentSize(600, 400);
            await load('clip.html');
            const s = "document.getElementById('s')";
            for (const code of [`${{s}}.scrollTop = 30`, "document.body.style.background = 'rgb(255, 255, 200)'", `${{s}}.scrollTop = 70`, 450, `${{s}}.scrollTop = 10`, 600, 'document.scrollingElement.scrollTop = 20', "document.body.style.color = 'rgb(1, 1, 1)'"]) {{
              await step('change', () => typeof code === 'number' ? (win.setContentSize(code, 400), wait(50)) : run(code));
            }}
            console.log('PIXELS ' + await pixel(100, 26) + ' ' + await pixel(100, 40));
            "#
    ),
    &[("clip.html", page)],
  );
  // Bitmaps are BGRA: the box is at y 18 to 34.
  assert!(text.contains("PIXELS 255,0,0 200,255,255"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn links_in_mixed_text_that_moves_keep_their_hit_regions_on_the_text() {
  // Text with a bold run is measured by its hook. When a change above moves it, the cursor region of its link
  // moves with it. Debug builds also check the regions against a full prepaint.
  let page = "<body style='margin:0;font:14px/18px Helvetica'><div id=top style='height:20px'></div>\
       <p style='width:220px;margin:0'>some words <b>bold</b> and a <a href='#x' id=l style='cursor:pointer'>link</a> in it</p></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            const post = (tool, body) => fetch(MCP + '/' + tool, {{ method: 'POST', body: JSON.stringify(body) }});
            await load('text.html');
            for (const height of [70, 20, 45]) {{
              await step('move', () => run(`document.getElementById('top').style.height = '${{height}}px'`));
              for (let index = 0; index < 4; index++) await win.webContents.capturePage();
              const [x, y] = JSON.parse(await run("(r => JSON.stringify([r.x + r.width / 2, r.y + r.height / 2]))(document.getElementById('l').getBoundingClientRect())"));
              await post('input', {{ window: win.id, action: 'move', x, y }});
              await win.webContents.capturePage();
              const list = await (await post('windows', {{}})).json();
              console.log('CURSOR ' + list.find(view => view.id === win.id).state.cursor);
            }}
            "#
    ),
    &[("text.html", page)],
  );
  let cursors: Vec<_> = text
    .lines()
    .filter_map(|line| line.strip_prefix("CURSOR "))
    .collect();
  assert_eq!(cursors, ["Pointer"; 3], "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn kept_turned_boxes_keep_their_turn_when_their_parent_builds_again() {
  // The removed child builds the vertical parent again, and the horizontal box in it stays kept with its frame.
  let page = "<body style='margin:0'><div class=w><div id=v style='writing-mode:vertical-rl;height:80px;width:50%'>\
       <div id=h style='writing-mode:horizontal-tb'><b id=k style='display:block;width:100px;height:20px;background:blue'></b></div>\
       <i id=t style='display:none'></i></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('turn.html');
            await step('remove', () => run("document.getElementById('t').remove()"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("turn.html", page)],
  );
  // Chrome's numbers.
  assert_eq!(rects(&text)["k"], "100,0,100,20", "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn turned_boxes_take_no_shared_style() {
  // The second text builds the horizontal box again with the inputs of its first build. Debug builds check that a
  // box that takes a shared style keeps it.
  let page = "<body style='margin:8px;font:14px/18px Helvetica'><div class=w><div id=v style='writing-mode:vertical-rl;width:60%'>\
       <div id=h style='writing-mode:horizontal-tb'>horizontal text in a vertical box</div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('turn.html');
            for (const words of ['other horizontal text in a vertical box', 'horizontal text in a vertical box']) {{
              await step('text', () => run(`document.getElementById('h').textContent = '${{words}}'`));
            }}
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("turn.html", page)],
  );
  // Chrome's numbers: 42.08,0,188.32,18.
  let rect: Vec<f32> = rects(&text)["h"]
    .split(',')
    .map(|value| value.parse().unwrap())
    .collect();
  assert!(
    (rect[0] - 42.08).abs() < 0.1 && rect[1..] == [0., 188.32, 18.],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn turned_boxes_build_again_over_a_new_window_size() {
  // A horizontal box in a vertical box takes the window height as its room, and percentages of its parent.
  let page = "<body style='margin:0;font:16px/20px Helvetica'><div class=w><div id=v style='writing-mode:vertical-rl;width:50%'>\
       <div id=h style='writing-mode:horizontal-tb'>long horizontal words that go on and on and wrap at some place in the room</div></div>\
       <div style='writing-mode:vertical-rl;width:50%;height:120px'><div id=g style='writing-mode:horizontal-tb;height:50%'>words</div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            win.setContentSize(400, 300);
            await load('turn.html');
            await step('size', async () => {{ win.setContentSize(300, 200); await wait(100); }});
            console.log('RESIZED ' + await rects());
            await load('turn.html');
            console.log('FRESH ' + await rects());
            "#
    ),
    &[("turn.html", page)],
  );
  let line = |name: &str| text.lines().find_map(|line| line.strip_prefix(name));
  assert!(line("FRESH ").is_some(), "{text}");
  assert_eq!(line("RESIZED "), line("FRESH "), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn boxes_that_read_no_block_width_keep_their_records_over_a_new_window_width() {
  // The boxes in a card of a fixed width read neither the window nor their containing block, so a new window
  // width keeps them, and layout moves the card. A percentage in `round()`, percent padding, the percent padding of
  // a pseudo-element and the boxes that their vertical parent turns are resolved at build, so these boxes build
  // again, as a fresh load at the new width shows. Debug builds check each kept box against a fresh build.
  let page = "<body style='margin:0;font:16px/20px Helvetica'><style>.m{display:flex}.m::before{content:'';display:flex;padding-left:25%}</style><div class=w>\
       <div id=c style='width:300px;margin:0 auto'><p id=p style='margin:0'>words that wrap in a card</p><a id=a href='#x'>link</a></div>\
       <div id=f style='width:50%'><div id=r style='width:round(down, 68%, 10px);height:10px'></div>\
       <p id=q style='margin:0;padding-left:10%'>pad</p></div><p id=m class=m style='margin:0'><span id=s>after</span></p>\
       <div id=v style='writing-mode:vertical-rl;height:60px;width:50%'><div id=h style='writing-mode:horizontal-tb'>horizontal words</div>\
       <div id=g style='writing-mode:horizontal-tb;width:50%'>half</div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('card.html');
            await step('width', async () => {{ const [width, height] = win.getContentSize(); win.setContentSize(width - 40, height); await wait(100); }});
            console.log('RECTS ' + await rects());
            await load('card.html');
            console.log('FRESH ' + await rects());
            "#
    ),
    &[("card.html", page)],
  );
  // Chrome's numbers in a 360px window.
  let rects = rects(&text);
  assert_eq!(rects["c"], "30,0,300,40", "{text}");
  assert_eq!(rects["r"], "0,40,120,10", "{text}");
  assert_eq!(rects["q"], "0,50,180,20", "{text}");
  assert_eq!(rects["s"], "90,70,32.02,20", "{text}");
  assert_eq!(rects["h"], "63.5,90,116.5,20", "{text}");
  let fresh = text.lines().find_map(|line| line.strip_prefix("FRESH "));
  assert_eq!(
    Some(rects),
    fresh.map(|line| serde_json::from_str(line).unwrap()),
    "{text}"
  );
  if cfg!(debug_assertions) {
    let built = built(&text, "width");
    assert!(
      !built.contains(&"p")
        && !built.contains(&"a")
        && ["r", "q", "m", "h", "g"]
          .iter()
          .all(|id| built.contains(id)),
      "width builds {built:?}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn a_new_page_keeps_no_box_of_the_last_page_under_the_same_id() {
  // The new page reuses the node IDs of the last one. Its first build must not take the boxes of the last page as
  // the boxes of its nodes, here the share of the width of a field in a line of its parent. Debug builds check each
  // kept box against a fresh build.
  let first = "<style>body{margin:8px;font:14px/1.4 Helvetica}.g{border:8px solid #999;border-image:linear-gradient(90deg,#f00,#00f) 1}\
       .p::before{content:'before';display:inline-block;width:80px;height:30px;border:6px solid #999}\
       .p::after{content:'after';display:block;height:20px;border:6px solid #999}button,input{margin:6px}td{padding:6px}</style>\
       <div class=p style='height:90px;width:200px'>pseudo</div><p>text <span class=g>inline span</span> more</p>\
       <button class=g>button</button><input class=g value=input><img class=g width=40 height=30>\
       <table style='border-collapse:separate'><tr><td class=g>cell</td><td>plain</td></tr></table>\
       <ul><li class=g style='width:200px'>list item</li></ul><div style='display:flex;gap:8px'><div class=g style='width:60px;height:30px'>flex</div>\
       <div class=g style='width:60px;height:30px;transform:rotate(10deg)'>rotate</div><div class=g style='width:60px;height:30px;opacity:.5'>opacity</div></div>\
       <div style='height:60px;overflow:auto;width:200px;margin-top:10px'><div class=g style='height:100px'>scroll child</div></div>\
       <div class=g style='height:60px;overflow:auto;width:200px;margin-top:10px'><div style='height:100px'>scroller itself</div></div>";
  let second = "<style>body{margin:8px;font:12px/1.3 Helvetica}.c{display:inline-block;vertical-align:top;width:180px;margin:0 8px 8px 0}\
       .l{float:left;width:50px;height:40px}</style><div class=w>\
       <div class=c id=c4><div class=l style='width:30%'></div><div class=l style='width:30%'></div><div class=l style='width:30%'></div><div class=l style='width:30%'></div></div>\
       <div class=c id=c5><label class=l style='width:60px;height:auto'>Name</label><div style='overflow:hidden'><input style='width:100%;box-sizing:border-box' id=in></div></div></div>";
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            win.setContentSize(800, 600);
            await load('first.html');
            await load('second.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("first.html", first), ("second.html", second)],
  );
  // Chrome's numbers.
  assert_eq!(rects(&text)["in"], "248,0,120,21.5", "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_grid_items_with_boxes_that_read_their_area_stay_boxes() {
  // The build gives a percentage in `round()` against the area of the last layout, so the content sizes of such an
  // item change with its area, and no spacer can answer for them. The tracks and the far boxes follow a new window
  // width as in a fresh load.
  let cards: String = (0..300)
    .map(|index| {
      format!("<div class=c id=i{index}><b>card {index}</b><div id=r{index} class=r>r</div></div>")
    })
    .collect();
  let page = format!(
    "<style>body{{margin:0;font:14px Helvetica}}.c{{border:1px solid;padding:4px}}.r{{width:round(down,50%,10px)}}\
     #g{{display:grid;grid-template-columns:1fr 1fr}}</style><body><main id=g>{cards}</main></body>"
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            const read = () => run("getComputedStyle(document.getElementById('g')).gridTemplateColumns + ' ' + ['r0', 'r150', 'r299'].map(id => document.getElementById(id).getBoundingClientRect().width).join()");
            win.setContentSize(800, 300);
            await wait(100);
            await load('cards.html');
            for (let n = 0; n < 3; n++) await win.webContents.capturePage();
            win.setContentSize(500, 300);
            await wait(100);
            for (let n = 0; n < 3; n++) await win.webContents.capturePage();
            console.log('RESIZED ' + await read());
            await load('cards.html');
            console.log('FRESH ' + await read());
            "#
    ),
    &[("cards.html", &page)],
  );
  let line = |name: &str| text.lines().find_map(|line| line.strip_prefix(name));
  // Chrome's numbers.
  assert_eq!(line("FRESH "), Some("250px 250px 120,120,120"), "{text}");
  assert_eq!(line("RESIZED "), line("FRESH "), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_grid_items_that_a_new_width_woke_stay_kept_boxes_over_the_next_width() {
  // A new window width gives the far items of `1fr` columns another size, so they build again. They stay boxes then,
  // and the next new width lays them out as kept boxes, without a build, until a scroll makes them spacers again.
  let cards: String = (0..240)
    .map(|index| {
      format!("<div class=c id=i{index}><b>card {index}</b><p>lorem ipsum {index}</p></div>")
    })
    .collect();
  let page = format!(
    "<style>body{{margin:0;font:14px sans-serif}}p{{margin:0}}.c{{border:1px solid;padding:4px}}\
     #g{{display:grid;grid-template-columns:1fr 1fr}}</style><body><main id=g>{cards}</main></body>"
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            // BUILT
            win.setContentSize(800, 300);
            await wait(100);
            const read = () => run("getComputedStyle(document.getElementById('g')).gridTemplateColumns + ' ' + document.documentElement.scrollHeight + ' ' + JSON.stringify(document.getElementById('i239').getBoundingClientRect())");
            await load('page.html');
            await step('settle', () => {{}});
            await step('one', () => win.setContentSize(700, 300));
            await step('rest', () => {{}});
            await step('two', () => win.setContentSize(600, 300));
            console.log('RESIZED ' + await read());
            await load('page.html');
            console.log('FRESH ' + await read());
            "#
    ),
    &[("page.html", &page)],
  );
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  assert_eq!(line("RESIZED "), line("FRESH "), "{text}");
  if cfg!(debug_assertions) {
    let built = |name: &str| -> Vec<usize> {
      text
        .lines()
        .skip_while(|line| *line != format!("STEP {name}"))
        .take_while(|line| *line != format!("DONE {name}"))
        .filter_map(|line| line.strip_prefix("BUILT i")?.parse().ok())
        .collect()
    };
    assert!(built("one").contains(&239), "{text}");
    assert!(
      built("two").iter().all(|&index| index < 40),
      "{:?}",
      built("two")
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_grid_items_take_their_new_height_in_the_frame_of_a_new_window_width() {
  // As in Chrome, the first frame at a new window width shows the far items at their new height: the items that
  // the new rows stretch wake in a later pass of the same frame, not in the next frame.
  let cards: String = (0..240)
    .map(|index| {
      let text = match index {
        200 => "W".repeat(25),
        _ => format!("lorem ipsum {index}"),
      };
      format!("<div class=c id=i{index}><b>card {index}</b><p>{text}</p></div>")
    })
    .collect();
  let page = format!(
    "<style>body{{margin:0;font:14px Helvetica}}p{{margin:0}}.c{{background:#eef;border:1px solid #99a;padding:4px}}</style>\
     <body><main id=g style='display:grid;grid-template-columns:1fr 1fr 1fr'>{cards}</main></body>"
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            win.setContentSize(800, 300);
            await wait(100);
            await load('cards.html');
            for (let n = 0; n < 3; n++) await win.webContents.capturePage();
            await run(`{{globalThis.seen = []; const tick = () => {{ const a = document.getElementById('i200').getBoundingClientRect(), b = document.getElementById('i239').getBoundingClientRect(); const s = innerWidth + ':' + Math.round(a.height) + ',' + Math.round(b.height); if (seen.at(-1) !== s) seen.push(s); requestAnimationFrame(tick); }}; requestAnimationFrame(tick); 1}}`);
            await win.webContents.capturePage();
            win.setContentSize(500, 300);
            await wait(100);
            for (let n = 0; n < 3; n++) await win.webContents.capturePage();
            console.log('SEEN ' + await run('seen.join(" ")'));
            "#
    ),
    &[("cards.html", &page)],
  );
  // Chrome's heights: 42 at 800 px, 58 at 500 px.
  let seen = text.lines().find_map(|line| line.strip_prefix("SEEN "));
  assert_eq!(seen, Some("800:42,42 500:58,58"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn a_near_text_change_after_the_fonts_load_gives_the_auto_tracks_of_far_items_like_chrome() {
  // A font load clears the sizes that spacers keep, so the change comes after `document.fonts.ready` and a few
  // frames: the far items are spacers that answer with the sizes that their boxes kept.
  let cards: String = (0..240)
    .map(|index| {
      format!("<div class=c id=i{index}><b>card {index}</b><p>lorem ipsum {index}</p></div>")
    })
    .collect();
  let page = format!(
    "<style>body{{margin:0;font:14px Helvetica}}p{{margin:0}}.c{{background:#eef;border:1px solid #99a;padding:4px}}</style>\
     <body><main id=g style='display:grid;grid-template-columns:auto auto auto'>{cards}</main></body>"
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            win.setContentSize(800, 300);
            await wait(100);
            await load('cards.html');
            await run('document.fonts.ready.then(() => 1)');
            for (let n = 0; n < 3; n++) await win.webContents.capturePage();
            await run("document.querySelector('#i1 p').textContent = 'lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore et dolore magna aliqua'; 1");
            for (let n = 0; n < 2; n++) await win.webContents.capturePage();
            console.log('WIDTHS ' + await run("['i0', 'i1', 'i2'].map(id => Math.round(document.getElementById(id).getBoundingClientRect().width * 10) / 10).join()"));
            "#
    ),
    &[("cards.html", &page)],
  );
  // Chrome's widths.
  let widths = text.lines().find_map(|line| line.strip_prefix("WIDTHS "));
  assert_eq!(widths, Some("113.5,573,113.5"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn far_grid_items_that_a_new_width_woke_stay_kept_boxes_over_a_scroll_while_the_width_changes() {
  // A window whose width keeps changing keeps the far items that a new width woke as boxes, also over a scroll of
  // half a view between two widths, so the next width lays them out without a build.
  let cards: String = (0..240)
    .map(|index| {
      format!("<div class=c id=i{index}><b>card {index}</b><p>lorem ipsum {index}</p></div>")
    })
    .collect();
  let page = format!(
    "<style>body{{margin:0;font:14px sans-serif}}p{{margin:0}}.c{{border:1px solid;padding:4px}}\
     #g{{display:grid;grid-template-columns:1fr 1fr}}</style><body><main id=g>{cards}</main></body>"
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            // BUILT
            win.setContentSize(800, 300);
            await wait(100);
            const read = () => run("getComputedStyle(document.getElementById('g')).gridTemplateColumns + ' ' + document.documentElement.scrollHeight + ' ' + scrollY + ' ' + JSON.stringify(document.getElementById('i239').getBoundingClientRect())");
            await load('page.html');
            await step('settle', () => {{}});
            await step('one', () => win.setContentSize(700, 300));
            await step('scroll', () => run('scrollBy(0, 200)'));
            await step('two', () => win.setContentSize(600, 300));
            console.log('RESIZED ' + await read());
            await load('page.html');
            await run('scrollBy(0, 200)');
            console.log('FRESH ' + await read());
            "#
    ),
    &[("page.html", &page)],
  );
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  assert_eq!(line("RESIZED "), line("FRESH "), "{text}");
  if cfg!(debug_assertions) {
    let built = |name: &str| -> Vec<usize> {
      text
        .lines()
        .skip_while(|line| *line != format!("STEP {name}"))
        .take_while(|line| *line != format!("DONE {name}"))
        .filter_map(|line| line.strip_prefix("BUILT i")?.parse().ok())
        .collect()
    };
    assert!(built("one").contains(&239), "{text}");
    assert!(
      built("two").iter().all(|&index| index < 60),
      "{:?}",
      built("two")
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn boxes_in_view_build_in_place_in_the_frame_after_a_scroll() {
  let rows: String = (0..60)
    .map(|row| format!("<div class=row id=r{row}></div>"))
    .collect();
  let page = format!(
    "<style>body {{ margin: 0; }} .row {{ height: 20px; background: rgb(255, 255, 255); }}</style>\
     <div id=page>{rows}</div>"
  );
  // The change comes in the frame after the one that scrolled by more than a view.
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            await load('rows.html');
            await step('paint', () => run(`window.scrollTo(0, 450);
                requestAnimationFrame(() => requestAnimationFrame(() => document.getElementById('r23').style.background = 'rgb(0, 255, 0)'))`));
            await wait(100);
            await win.webContents.capturePage();
            console.log('PAINT ' + await pixel(100, 15));
            "#
    ),
    &[("rows.html", &page)],
  );
  assert!(text.contains("PAINT 0,255,0"), "{text}");
  // Only debug builds name the boxes they build. The scroll builds the page with the rows that come into view, and
  // in the next frame the row builds in place.
  if cfg!(debug_assertions) {
    let built = built(&text, "paint");
    let pages = built.iter().filter(|&&name| name == "page").count();
    assert!(built.ends_with(&["r23"]) && pages == 1, "{built:?}");
  }
}
