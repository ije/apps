use super::*;

#[test]
#[ignore = "requires the macOS window server"]
fn a_grid_item_moved_into_a_line_updates_its_scroll_container() {
  run_hidden(
    r#"
      await load('page.html');
      const boxes = await run(`(() => {
        const box = document.querySelector('section'), child = box.firstChild;
        const measure = () => [child.getBoundingClientRect().left, box.scrollWidth];
        const before = measure();
        box.style.cssText = 'display:block;direction:ltr;width:200px';
        return [before, measure()].join(';');
      })()`);
      if (boxes !== '360,400;0,200') fail(boxes);
    "#,
    &[(
      "page.html",
      "<style>body{margin:0}section{display:grid;direction:rtl;width:400px;height:60px;\
       grid-template-columns:40px;overflow:auto}canvas{width:40px}</style>\
       <section><canvas width=300 height=50></canvas></section>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn inline_atoms_stay_in_their_bidi_isolate() {
  run_hidden(
    r#"
      await load('page.html');
      const values = await run(`(() => {
        const inner = document.querySelector('bdi'), atom = document.querySelector('i');
        return [inner.getBoundingClientRect().left, atom.getBoundingClientRect().left,
          ...[12, 30, 58, 70, 90].map(x => document.elementFromPoint(x, 15).tagName)].join();
      })()`);
      const [inner, atom, ...hits] = values.split(',');
      if (Math.abs(inner - 21.86) > 0.3 || Math.abs(atom - 48.33) > 0.3 ||
          hits.join() !== 'SPAN,BDI,I,BDI,SPAN') fail(values);
      const counts = await run(`(() => {
        const outer = document.querySelector('span'), inner = outer.querySelector('bdi');
        const read = () => [outer, inner, ...inner.querySelectorAll('*')].map(n => n.getClientRects().length).join();
        const ordered = Array.from(outer.getClientRects(), r => Math.round(r.left)).join();
        const atom = read();
        inner.querySelector('i').style.display = 'inline';
        const inline = read();
        inner.innerHTML = 'abc <span dir=rtl>אב <i>12</i> ה</span> גד';
        return [ordered, atom, inline, read()].join('/');
      })()`);
      if (counts !== '81,22,8/3,1,1/6,4,1/6,4,1,1') fail(counts);
      const fonts = await run(`(() => {
        const outer = document.querySelector('span'), inner = outer.querySelector('bdi');
        inner.innerHTML = 'abc <i style="display:inline">12</i> גד';
        const read = () => [outer, inner].map(n => n.getClientRects().length).join();
        outer.style.color = 'red'; inner.style.color = 'blue';
        const colors = read();
        outer.style.fontSize = '24px'; inner.style.fontSize = '14px';
        const mixed = read();
        document.querySelector('p').innerHTML = '<span style="font-size:24px">ab <span style="font-size:14px">abc <i style="display:inline">12</i> de</span> f</span>';
        const ltr = document.querySelector('span').getClientRects().length;
        return [colors, mixed, ltr].join('/');
      })()`);
      if (fonts !== '6,4/1,4/1') fail(fonts);
    "#,
    &[(
      "page.html",
      "<style>body{margin:8px;font:14px/1.4 Helvetica}p{margin:0}i{display:inline-block;font-style:normal}</style>\
       <p><span dir=rtl>אב <bdi dir=ltr>abc <i>12</i> גד</bdi> ה</span></p>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn inline_atoms_wrap_at_the_fractional_layout_width() {
  run_hidden(
    r#"
      await load('page.html');
      for (const [width, expected] of [[100, 0], [99.984375, 0], [99.96875, 20], [100, 0]]) {
        const tops = await run(`Array.from(document.querySelectorAll('section'), parent => {
          parent.style.width = '${width}px';
          const [a, b] = parent.querySelectorAll('i,b');
          return b.getBoundingClientRect().top - a.getBoundingClientRect().top;
        }).join()`);
        if (tops !== [expected, expected].join()) fail([width, tops, expected].join());
      }
    "#,
    &[(
      "page.html",
      "<style>section{font:16px/20px Arial}i,b{display:inline-block;vertical-align:top;height:14px}\
       i{width:33.3333px}b{width:66.6667px}</style><section><i></i><b></b></section>\
       <section><div>before</div><i></i><b></b><div>after</div></section>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn text_between_atoms_accumulates_at_layout_precision() {
  run_hidden(
    r#"
      await load('page.html');
      const tops = await run(`(() => {
        const row = document.querySelector('p');
        row.innerHTML = Array.from({length:45}, (_, i) => 'a <img> b <span>' + (i ? 'c' : 'longer atom') + '</span> ').join('');
        const box = i => row.children[i].getBoundingClientRect();
        return [box(79).left, box(79).top - box(78).top].join();
      })()`);
      if (tops !== '8,15.09375') fail('row break ' + tops);
    "#,
    &[(
      "page.html",
      "<style>body{margin:8px;font:14px/1.4 Helvetica}p{margin:0;width:500px}img{width:10px;height:10px}span{display:inline-block}</style><p></p>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn an_inline_run_keeps_its_first_atoms_paragraph_separate() {
  run_hidden(
    r#"
      await load('page.html');
      const width = await run(`(() => {
        const box = document.querySelector('section');
        const button = box.querySelector('button');
        const before = button.getBoundingClientRect().width;
        box.firstChild.remove();
        return [before, button.getBoundingClientRect().width].join();
      })()`);
      if (width !== '50,50') fail('button width ' + width);
    "#,
    &[(
      "page.html",
      "<section><input><button style='width:50px'>b</button><div>d</div></section>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn pseudo_elements_report_the_sizes_of_their_boxes() {
  run_hidden(
    r#"
        await load('page.html');
        const sizes = await run(`JSON.stringify(['f', 'b', 'n'].map(id => (s => [s.width, s.height])(getComputedStyle(document.getElementById(id), '::before'))))`);
        if (sizes !== '[["200px","20px"],["400px","18px"],["50%","auto"]]') fail('pseudo sizes: ' + sizes);
        const box = await run(`(s => [s.top, s.right, s.bottom, s.left, s.paddingLeft, s.width].join())(getComputedStyle(document.getElementById('x'), '::before'))`);
        if (box !== '0px,270px,90px,0px,10px,20px') fail('an absolute pseudo-element box: ' + box);
        const scrolled = await run(`(s => (s.scrollTop = 40, (b => [s.scrollTop, b.top, b.left].join())(getComputedStyle(s, '::before'))))(document.getElementById('s'))`);
        if (scrolled !== '40,0px,0px') fail('the pseudo-element of a scroll box: ' + scrolled);
        "#,
    &[(
      "page.html",
      "<head><style>#f{display:flex;width:300px;height:20px} #f::before{content:'';flex:1}\
             #b{width:400px} #b::before{content:'x';display:block;line-height:18px} #n::before{content:'x';display:none;width:50%}\
             #x{position:relative;width:300px;height:100px} #x::before{content:'';position:absolute;width:20px;height:10px;padding-left:10px;rotate:30deg}\
             #s{position:relative;overflow:auto;width:200px;height:100px} #s::before{content:'';position:absolute;width:10px;height:10px}</style></head>\
             <body style='margin:0'><div id=f><i style='display:block;width:100px'></i></div><div id=b></div><div id=n></div><div id=x></div><div id=s><div style='height:1000px'></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn absolute_pseudo_elements_of_static_boxes_take_the_containing_block_of_an_ancestor() {
  run_hidden(
    r#"
        await load('page.html');
        const read = (id, pseudo) => run(`(s => [s.top, s.right, s.bottom, s.left, s.width, s.height].join())(getComputedStyle(document.getElementById('${id}'), '${pseudo}'))`);
        const corner = await read('e', '::before');
        if (corner !== '110px,0px,0px,200px,20px,10px') fail('a corner of the ancestor block: ' + corner);
        const stretched = await read('e', '::after');
        if (stretched !== '114px,0px,0px,0px,220px,6px') fail('stretched across the ancestor block: ' + stretched);
        const percent = await read('a', '::before');
        if (percent !== '12px,55px,84px,110px,55px,24px') fail('percentages of the ancestor block: ' + percent);
        "#,
    &[(
      "page.html",
      "<head><style>#p{position:relative;width:200px;height:100px;padding:10px} #p>div{margin:20px;height:30px;overflow:hidden}\
             #e::before{content:'';position:absolute;right:0;bottom:0;width:20px;height:10px;background:red}\
             #e::after{content:'';position:absolute;left:0;right:0;bottom:0;height:6px;background:blue}\
             #a::before{content:'';position:absolute;left:50%;top:10%;width:25%;height:20%;background:green}</style></head>\
             <body style='margin:0'><div id=p><div id=e></div><div id=a></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn absolute_boxes_in_contents_boxes_keep_their_static_place_in_the_line() {
  run_hidden(
    r#"
        await load('page.html');
        const box = await run(`(r => [r.left, r.top].map(Math.round).join())(document.getElementById('i').getBoundingClientRect())`);
        const text = await run(`Math.round((g => (g.selectNodeContents(document.getElementById('t')), g.getClientRects()[0].right))(document.createRange()))`);
        if (box !== text + ',0') fail('the box after the text: ' + box + ' text ' + text);
        "#,
    &[(
      "page.html",
      "<head><style>body{margin:0;font:14px/18px Helvetica} b{display:contents}\
             i{position:absolute;width:8px;height:8px}</style></head>\
             <body><div><span id=t>aaa</span><b><i id=i></i></b>bbb</div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn individual_transforms_hold_their_z_indexed_children() {
  let text = run_hidden(
    r#"
        await load('stack.html');
        for (const value of ['scale: 1.05', 'translate: 1px', 'rotate: 1deg', 'transform: scale(1.05)']) {
            await run(`document.getElementById('outer').style.cssText = '${value}'`);
            const image = await win.webContents.capturePage({ x: 20, y: 80, width: 1, height: 1 });
            console.log('PIXEL ' + value + ' ' + image.toBitmap()[1]);
        }
        "#,
    &[(
      "stack.html",
      "<body style='margin:0;background:white'>\
             <div id=outer><div style='position:relative;z-index:10;background:red;width:100px;height:100px'></div></div>\
             <div style='position:relative;z-index:5;background:lime;width:100px;height:100px;margin-top:-50px'></div></body>",
    )],
  );
  let green: Vec<_> = text
    .lines()
    .filter_map(|line| line.strip_prefix("PIXEL "))
    .collect();
  assert_eq!(green.len(), 4, "{text}");
  for line in green {
    let value: u8 = line.rsplit(' ').next().unwrap().parse().unwrap();
    assert!(value > 200, "the later z-index:5 box must cover: {line}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn script_animations_show_boxes_that_the_cascade_hides() {
  run_hidden(
    r#"
        const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
        const pixel = async (x, y) => [...(await win.webContents.capturePage({ x, y, width: 1, height: 1 })).toBitmap().subarray(0, 3)].reverse();
        const frames = async ms => { for (const end = Date.now() + ms; Date.now() < end; await wait(16)) await win.webContents.capturePage(); };
        await load('hidden.html');
        const width = () => run("document.getElementById('h').getBoundingClientRect().width");
        await run("globalThis.shown = document.getElementById('h').animate([{ display: 'block', opacity: 1 }, { display: 'block', opacity: 1 }], 100000)");
        let got = await width();
        if (got !== 100) fail('shown width: ' + got);
        let color = await pixel(50, 50);
        if (!(color[2] > 200 && color[1] < 60)) fail('shown pixel: ' + color);
        await run("shown.cancel()");
        got = await width();
        if (got !== 0) fail('canceled width: ' + got);
        await run("globalThis.events = []; const timed = document.getElementById('t').animate([{ opacity: 0 }, { opacity: 1 }], 100); timed.onfinish = () => events.push('finish'); timed.finished.then(() => events.push('finished'));\
            globalThis.filled = document.getElementById('h').animate([{ display: 'block' }], { duration: 50, fill: 'forwards' })");
        await frames(400);
        got = await run("[events.join(), filled.playState, document.getElementById('h').getBoundingClientRect().width].join()");
        if (got !== 'finished,finish,finished,100') fail('timing without a box: ' + got);
        "#,
    &[(
      "hidden.html",
      "<body style='margin:0;background:white'>\
             <div id=h style='display:none;width:100px;height:100px;background:blue'></div><div id=t style='display:none'></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn table_cells_keep_their_boxes_and_follow_their_rows() {
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            await load('table.html');
            console.log('PLAIN ' + await inside('c2'));
            await step('row', () => run("document.getElementById('r2').className = 'on'"));
            console.log('ROW ' + await inside('c2') + ' ' + await inside('c5'));
            await step('collapse', () => run("document.getElementById('t').style.borderCollapse = 'separate'"));
            await step('block', () => run("document.getElementById('b').style.borderCollapse = 'separate'"));
            const boxes = () => run("JSON.stringify(['c2', 'c3', 'c4'].map(id => document.getElementById(id).getBoundingClientRect()).map(r => [r.x, r.width]))");
            await step('fixed', () => run("document.getElementById('t').style.width = '300px'; document.getElementById('c4').style.width = 'auto'"));
            const narrow = await boxes();
            await step('wide', () => run("const c1 = document.getElementById('c1'); c1.style.width = 'auto'; c1.textContent = 'wide'.repeat(4)"));
            console.log('WIDE ' + narrow + ' ' + await boxes());
            "#
    ),
    &[(
      "table.html",
      "<body style='margin:0'><table id=t style='border-collapse:collapse'><style>td{border:4px solid #000;width:40px;height:20px} \
             tr.on{background-color:rgb(0,255,0)} .own{border-collapse:separate}</style>\
             <tr id=r1><td id=c1></td><td id=c4></td></tr><tr id=r2><td id=c2 class=own></td><td id=c3></td></tr>\
             <tr id=r3><td id=c5></td><td id=c6></td></tr></table>\
             <table id=b style='display:block;border-collapse:collapse'><tr><td id=c7 class=own></td></tr></table></body>",
    )],
  );
  let line = |name: &str| {
    text
      .lines()
      .find_map(|line| line.strip_prefix(name))
      .unwrap_or_else(|| panic!("{text}"))
      .trim()
      .to_owned()
  };
  assert_eq!(line("PLAIN"), "255,255,255", "{text}");
  assert_eq!(
    line("ROW"),
    "0,255,0 255,255,255",
    "a cell shows its row's new background: {text}"
  );
  let row = built(&text, "row");
  assert!(
    row.contains(&"c2") && !row.contains(&"c5") && !row.contains(&"c1"),
    "only the cells of the row build again: {row:?}"
  );
  assert!(built(&text, "collapse").contains(&"c2"), "{text}");
  assert!(
    built(&text, "block").contains(&"c7"),
    "a cell follows its table's border-collapse: {text}"
  );
  let wide = built(&text, "wide");
  assert!(
    wide.contains(&"c1")
      && !["c2", "c3", "c4", "c5", "c6"]
        .iter()
        .any(|id| wide.contains(id)),
    "in a table of a set width, cells that only take a new place keep their boxes: {wide:?}"
  );
  let boxes: Vec<Vec<[f32; 2]>> = line("WIDE")
    .split(' ')
    .map(|boxes| serde_json::from_str(boxes).unwrap())
    .collect();
  let [[first, next, fill], [first_after, next_after, fill_after]] =
    [0, 1].map(|at| [0, 1, 2].map(|cell| boxes[at][cell]));
  assert!(
    first[0] == first_after[0]
      && first_after[1] > first[1] + 20.
      && next_after[0] > next[0] + 20.
      && fill_after[1] < fill[1] - 20.,
    "like Chrome, a cell of a set width fills its widened column, and the next column moves and narrows: {boxes:?}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn computed_grid_templates_give_used_tracks_like_chrome() {
  run_hidden(
    r#"
        await load('grid.html');
        const read = () => run("['a', 'b', 'c', 'd', 'e', 'h'].map(id => getComputedStyle(document.getElementById(id)).gridTemplateColumns + ' / ' + getComputedStyle(document.getElementById(id)).gridTemplateRows).join('|')");
        const first = await read();
        const expected = '264px 32px / 10px|100px 100px 100px / 20px 10px|50px 50px 50px 50px 50px 50px / 10px|[a] 100px [b c] 200px [d] / 10px|300px / 10px 10px|1fr 2fr / none';
        if (first !== expected) fail('tracks: ' + first);
        await run("document.getElementById('a').style.width = '200px'");
        await win.webContents.capturePage();
        const second = await read();
        if (!second.startsWith('164px 32px / 10px|')) fail('resized: ' + second);
        "#,
    &[(
      "grid.html",
      "<body style='margin:0'><style>.g{display:grid;width:300px}.g>div{height:10px}</style>\
             <div class=g id=a style='grid-template-columns:1fr 32px;gap:4px'><div></div><div></div></div>\
             <div class=g id=b style='grid-template-columns:repeat(3,1fr);grid-template-rows:20px auto'><div></div><div></div><div></div><div></div></div>\
             <div class=g id=c style='grid-template-columns:repeat(auto-fill,minmax(50px,1fr))'><div></div></div>\
             <div class=g id=d style='grid-template-columns:[a] 100px [b c] auto [d]'><div></div></div>\
             <div class=g id=e><div></div><div></div></div>\
             <div id=h style='grid-template-columns:1fr 2fr'></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn grid_tracks_take_content_only_where_their_sizing_reads_it() {
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('grid.html');
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "grid.html",
      "<body style='margin:0;font:16px sans-serif'><style>.w{display:grid;width:200px}</style>\
             <div class=w style='grid-template-columns:repeat(2,minmax(0,1fr))'><span id=a>Wwwwwwwwwwwwwwwwwwwwwww</span><span id=b>x</span></div>\
             <div class=w style='grid-template-columns:repeat(2,1fr)'><span id=c>Wwwwwwwwwwwwwwwwwwwwwww</span><span id=d>x</span></div>\
             <div class=w style='grid-template-columns:30px 70px;column-gap:10px'>\
             <div style='grid-column:1/3;display:grid;grid-template-columns:subgrid'><i id=e>e</i><i id=f>f</i></div></div>\
             <div class=w style='grid-template-columns:100px 100px'><i id=g style='margin:5px'>g</i><b id=h style='margin:0 10px'>h</b></div>\
             </body>",
    )],
  );
  let rects = rects(&text);
  let field =
    |id: &str, index: usize| -> f32 { rects[id].split(',').nth(index).unwrap().parse().unwrap() };
  assert_eq!([field("a", 2), field("b", 0)], [100., 100.], "{rects:?}");
  assert!(field("c", 2) > 150. && field("d", 0) > 150., "{rects:?}");
  assert_eq!(
    [field("e", 2), field("f", 0), field("f", 2)],
    [30., 40., 70.],
    "{rects:?}"
  );
  assert_eq!(
    [field("g", 0), field("g", 2), field("h", 0), field("h", 2)],
    [5., 90., 110., 80.],
    "each item takes its own margins: {rects:?}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn grids_size_like_chrome_in_flex_boxes_and_collapsed_rows() {
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('grid.html');
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "grid.html",
      "<body style='margin:0;font:16px sans-serif'><style>.w{width:300px}i{display:block;height:31px}li{height:30px}ul{margin:0}</style>\
             <div class=w style='display:flex;flex-direction:column;height:60px;gap:2px;overflow:auto'>\
             <div id=a style='display:grid'><i></i></div><div id=b style='display:grid;height:31px'><i></i></div><div style='display:grid'><i></i></div></div>\
             <div class=w><div id=c style='display:grid;grid-template-rows:0fr'><ul style='min-height:0;overflow:hidden'><li></li><li></li></ul></div></div>\
             <div class=w><div id=d style='display:grid;grid-template-rows:0fr'><ul style='min-height:0'><li></li><li></li></ul></div></div>\
             <div class=w><div id=e style='display:grid;grid-template-rows:0fr'><ul><li></li><li></li></ul></div></div>\
             <div class=w><button id=f style='display:grid;padding:0 6px;border:0;font:inherit'>212</button></div>\
             <div class=w><button id=g style='display:block;padding:0 6px;border:0;font:inherit'>212</button></div>\
             <div class=w><ul style='display:flex;padding:0;list-style:none'><li><div id=h style='display:grid;padding:0 6px'>212</div></li></ul></div>\
             <div class=w style='display:grid;place-items:center'><div id=k style='display:flex;flex-wrap:wrap;gap:20px;width:100%'>\
             <div id=m style='flex:1 1 100px;min-width:0'><div style='aspect-ratio:4'></div></div>\
             <div style='flex:1 1 100px;min-width:0;padding:0 20px;border:5px solid;box-sizing:border-box;height:10px'></div></div></div>\
             <div class=w style='display:grid;place-items:center'><div id=n style='display:flex;flex-wrap:wrap;gap:20px;width:100%'>\
             <div style='flex:0 0 0px'></div><div style='flex:1 1 350px;min-width:0'><div style='aspect-ratio:4'></div></div></div></div>\
             <div class=w><div id=o style='display:grid;grid-template-rows:0.5fr'><i style='overflow:hidden'></i></div></div>\
             <div class=w><div id=p style='display:grid;grid-template-rows:0fr 1fr'><i style='overflow:hidden'></i><i style='overflow:hidden'></i></div></div>\
             <div class=w><div id=q style='display:grid;grid-template-rows:minmax(auto,10px)'><i style='min-height:0'></i></div></div>\
             <div class=w style='display:flex;align-items:flex-start'><div id=r style='display:grid;grid-template-rows:0.3fr'><i style='overflow:hidden'></i></div></div>\
             <div class=w style='display:grid;width:150px;grid-template-columns:1fr'><div id=s style='width:100%;overflow:hidden;white-space:nowrap'>a very long single line label that overflows</div></div>\
             <div class=w style='display:grid;width:60px'><b id=t style='overflow:hidden;width:50%'>longwordhere</b></div>\
             <div class=w><div id=u style='display:grid;grid-template-rows:0fr'><b style='display:block;min-height:min-content;overflow:hidden'><i></i></b></div></div>\
             <div class=w><div id=w style='display:grid;grid-template-rows:0fr'><b id=v style='display:block;aspect-ratio:6;overflow:hidden'></b></div></div>\
             <div class=w><div id=x style='display:grid;grid-template-rows:0.5fr'><ul id=y style='min-height:0;overflow:hidden'><li></li><li></li></ul></div></div>\
             <div class=w><div id=z style='display:grid;grid-template-rows:0fr'><ul id=zz style='min-height:min-content'><li></li><li></li></ul></div></div>\
             <div class=w><div id=mx style='display:grid;grid-template-rows:0.5fr;max-height:30px'><ul id=my style='min-height:0;overflow:hidden'><li></li><li></li><li></li><li></li></ul></div></div>\
             </body>",
    )],
  );
  let rects = rects(&text);
  let field =
    |id: &str, index: usize| -> f32 { rects[id].split(',').nth(index).unwrap().parse().unwrap() };
  assert_eq!(
    [field("a", 3), field("b", 3)],
    [31., 31.],
    "grid flex items keep their rows: {rects:?}"
  );
  assert_eq!(
    [field("c", 3), field("d", 3), field("e", 3)],
    [0., 0., 60.],
    "0fr rows collapse to the minimum contributions: {rects:?}"
  );
  assert!(field("f", 2) > 20., "{rects:?}");
  assert_eq!(field("f", 2), field("g", 2), "{rects:?}");
  assert_eq!(field("h", 2), field("g", 2), "{rects:?}");
  assert_eq!(
    [field("m", 2), field("k", 3)],
    [140., 35.],
    "wrapped lines grow their items before they size: {rects:?}"
  );
  assert_eq!(
    field("n", 3),
    95.,
    "an empty first item takes a line: {rects:?}"
  );
  assert_eq!(
    [field("o", 3), field("p", 3), field("q", 3), field("r", 3)],
    [31., 62., 31., 31.],
    "items with a height keep it as their minimum: {rects:?}"
  );
  assert_eq!(
    [
      field("s", 2),
      field("t", 2),
      field("u", 3),
      field("v", 3),
      field("w", 3)
    ],
    [150., 30., 0., 50., 0.],
    "percent sizes and content keywords count as auto, a ratio keeps its height: {rects:?}"
  );
  assert_eq!(
    [
      field("x", 3),
      field("y", 3),
      field("z", 3),
      field("zz", 3),
      field("mx", 3),
      field("my", 3)
    ],
    [30., 15., 0., 60., 30., 15.],
    "rows below 1fr size again in the grid height, a content keyword min-height gives no row size: {rects:?}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn grid_items_take_percentages_from_their_grid_area() {
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('grid.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('PADDING ' + await run("['a', 'd', 'e'].map(id => getComputedStyle(document.getElementById(id)).paddingLeft).join()"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "grid.html",
      "<body style='margin:0'><style>.w{width:400px;display:grid}</style>\
             <div class=w style='grid-template-columns:200px 100px'><div id=a style='padding:10% 5%;margin:5%;width:50px;height:20px'></div></div>\
             <div class=w style='height:200px;grid-template-rows:1fr 1fr'><div id=b style='min-height:75%;height:0'></div><div></div></div>\
             <div class=w style='grid-template-columns:200px;grid-template-rows:100px'><div id=c style='width:50%;max-width:40%;max-height:30%'></div></div>\
             <div class=w style='grid-template-columns:300px'><div id=d style='display:table-cell;padding-left:10%;height:10px'></div></div>\
             <div class=w style='grid-template-columns:200px 100px'><div style='display:contents'><div id=e style='padding-left:10%;height:5px'></div></div></div>\
             </body>",
    )],
  );
  let rects = rects(&text);
  let padding = text
    .lines()
    .find_map(|line| line.strip_prefix("PADDING "))
    .unwrap();
  assert_eq!(
    [&*rects["a"], &*rects["b"], &*rects["c"], padding],
    ["10,10,70,60", "0,0,400,75", "0,0,80,30", "10px,30px,20px"],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn absolute_boxes_of_right_to_left_blocks_align_from_the_right() {
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('rtl.html');
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "rtl.html",
      "<body style='margin:0'><style>.w{position:relative;width:400px;height:20px;direction:rtl}\
             i{position:absolute;left:10px;right:10px;width:100px;height:10px}</style>\
             <div class=w><i id=a></i></div>\
             <div class=w><i id=b style='direction:ltr'></i></div>\
             <div class=w><i id=c style='margin:0 20px'></i></div>\
             <div class=w><i id=d style='width:500px;margin:0 auto'></i></div>\
             <div class=w><i id=e style='margin:0 auto'></i></div>\
             <div class=w><i id=f style='margin-right:auto'></i></div>\
             <div class=w style='direction:ltr'><i id=g></i></div>\
             <div class=w><div><p style='margin:0;direction:ltr'>x <i id=h></i></p></div></div>\
             <div class=w style='overflow:hidden'><i id=k></i></div>\
             <div class=w style='direction:ltr'><div style='direction:rtl'><i id=l></i></div></div>\
             <div class=w><i id=m style='left:0;right:0;justify-self:end'></i></div>\
             <div class=w><i id=n style='left:0;right:0;justify-self:center'></i></div>\
             <div class=w><i id=o style='left:auto;right:auto;margin-right:30px'></i></div>\
             <div class=w style='display:flex;justify-content:flex-end'><i id=p style='left:auto;right:auto'></i></div>\
             <div class=w style='display:grid;grid-template-columns:100px 200px'><i id=q style='grid-column:2'></i></div>\
             </body>",
    )],
  );
  let rects = rects(&text);
  let x = |id: &str| rects[id].split(',').next().unwrap().to_string();
  assert_eq!(
    [
      "a", "b", "c", "d", "e", "f", "g", "h", "k", "l", "m", "n", "o", "p", "q"
    ]
    .map(x),
    [
      "290", "290", "270", "-110", "150", "10", "10", "290", "290", "10", "0", "150", "270", "0",
      "190"
    ],
    "{rects:?}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn grids_of_the_renderer_resolve_percentages_like_chrome() {
  // An image of a percent width takes its natural width in an auto column, a leaf takes its calc width of the
  // area, and percent rows and row gaps of an auto height resolve against the height that they give the grid.
  let svg = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='60' height='20'%3E%3C/svg%3E";
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('grid.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('TRACKS ' + await run("['p', 'q'].map(id => getComputedStyle(document.getElementById(id)).gridTemplateRows).join('|')"));
            console.log('PADDING ' + await run("getComputedStyle(document.getElementById('d')).paddingLeft"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "grid.html",
      &format!(
        "<body style='margin:0;font:16px sans-serif'><style>.w{{width:400px;display:grid}}</style>\
             <div class=w style='grid-template-columns:auto 1fr'><img id=a src=\"{svg}\" style='width:100%'><i></i></div>\
             <div class=w style='grid-template-columns:100px 100px'><i></i><span id=b style='width:calc(50% + 20px)'>x</span></div>\
             <div class=w id=p style='grid-template-rows:25% 50px'><div style='height:20px'></div><div id=c></div></div>\
             <div class=w id=q style='row-gap:10%'><div style='height:20px'></div><div id=e style='height:20px'></div></div>\
             <div class=w style='grid-template-columns:200px 100px'><div></div><div id=d style='box-sizing:border-box;padding-left:10%;height:5px'></div></div>\
             </body>"
      ),
    )],
  );
  let rects = rects(&text);
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  assert_eq!(
    [
      &*rects["a"],
      &rects["b"][..9],
      &*rects["c"],
      &*rects["e"],
      &*rects["d"]
    ],
    [
      "0,0,60,20",
      "100,0,70,",
      "0,17.5,400,50",
      "0,24,400,20",
      "200,0,100,5"
    ],
    "{text}"
  );
  assert_eq!(line("TRACKS "), Some("17.5px 50px|20px 20px"), "{text}");
  assert_eq!(line("PADDING "), Some("10px"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn subgrids_size_the_tracks_of_their_parent_like_chrome() {
  // The items of a subgrid with its own gap, padding and line names size the tracks of the parent, also through a
  // nested subgrid, and the parent sizes them again when an item changes. A subgrid of rows takes its rows.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('grid.html');
            await win.webContents.capturePage();
            const tracks = "['s', 'p', 'q'].map(id => {{ const s = getComputedStyle(document.getElementById(id)); return id == 'q' ? s.gridTemplateRows : s.gridTemplateColumns; }}).join('|')";
            console.log('TRACKS ' + await run(tracks));
            console.log('RECTS ' + await rects());
            await run("document.getElementById('p').style.width = '500px'; document.getElementById('a').style.width = '60px'");
            await win.webContents.capturePage();
            console.log('MOVED ' + await run(tracks));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "grid.html",
      "<body style='margin:0;font:16px/20px Helvetica'><style>.g{display:grid}i{display:block;height:10px}</style>\
           <div class=w><div class=g id=p style='width:400px;grid-template-columns:auto auto 1fr;column-gap:10px'>\
           <div class=g id=s style='grid-column:1/-1;grid-template-columns:subgrid [x] [y];column-gap:30px;padding-left:5px'>\
           <i id=a style='width:40px'></i><i id=b style='width:20px;grid-column:y'></i>\
           <div class=g id=t style='grid-column:3;grid-template-columns:subgrid;padding-right:4px'><i id=c style='width:30px'></i></div></div></div></div>\
           <div class=w><div class=g id=q style='width:300px;grid-template-columns:1fr 1fr;grid-template-rows:auto auto;row-gap:4px'>\
           <div class=g id=r style='grid-row:1/3;grid-template-rows:subgrid;padding-top:6px;row-gap:10px'><i id=d style='height:20px'></i><i id=e></i></div>\
           <i id=f></i><i id=h></i></div></div></body>",
    )],
  );
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  assert_eq!(
    line("TRACKS "),
    Some("subgrid [x] [y] [] []|55px 40px 285px|29px 13px"),
    "{text}"
  );
  assert_eq!(
    line("MOVED "),
    Some("subgrid [x] [y] [] []|75px 40px 365px|29px 13px"),
    "{text}"
  );
  let [first, moved] = [0, 1].map(|at| {
    let line = (text.lines())
      .filter_map(|line| line.strip_prefix("RECTS "))
      .nth(at)
      .unwrap_or_default();
    rects(&format!("RECTS {line}"))
  });
  assert_eq!(
    ["a", "b", "t", "d", "e", "h"].map(|id| first[id].clone()),
    [
      "5,0,40,10",
      "75,0,20,10",
      "125,0,275,10",
      "0,6,150,20",
      "0,36,150,10",
      "150,33,150,10"
    ]
    .map(String::from),
    "{text}"
  );
  assert_eq!(
    ["a", "b", "t", "c"].map(|id| moved[id].clone()),
    ["5,0,60,10", "95,0,20,10", "145,0,355,10", "145,0,30,10"].map(String::from),
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_keyword_widths_take_the_content_sizes_of_layout_like_chrome() {
  // Layout sizes a `fit-content`, `min-content` or `max-content` width from the real boxes: a centered grid, a box
  // whose child has a ratio, an absolute box with both insets and a box with a percent padding inside.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('keywords.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "keywords.html",
      "<body style='margin:0;font:16px/20px Helvetica'><style>i{display:block}</style>\
           <div class=w><div id=g style='display:grid;grid-template-columns:auto auto;width:fit-content;margin:0 auto;\
           padding-left:10%'><i id=a>one</i><i id=b>two</i></div></div>\
           <div class=w><div id=r style='width:fit-content;border:2px solid'><i style='aspect-ratio:2;height:40px'></i></div></div>\
           <div class=w style='position:relative;height:30px'><div id=s style='position:absolute;left:10px;right:10px;\
           width:fit-content'>abs</div></div>\
           <div class=w><div id=t style='width:max-content'><i id=d style='padding-left:10%'>percent</i></div></div></body>",
    )],
  );
  let rects = rects(&text);
  // Chrome's numbers.
  assert_eq!(
    ["g", "a", "b", "r", "s", "t", "d"].map(|id| &*rects[id]),
    [
      "154.2,0,91.59,20",
      "194.2,0,26.7,20",
      "220.9,0,24.9,20",
      "0,0,84,44",
      "10,0,25.8,20",
      "0,0,53.37,20",
      "0,0,53.37,20"
    ],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_keyword_widths_beside_floats_take_the_room_only_for_fit_content_like_chrome() {
  // Boxes with their own formatting context beside a float: `fit-content` fills the room, the others keep their
  // content width, and a `max-content` box that doesn't fit goes below the float.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('floats.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "floats.html",
      "<body style='margin:0;font:16px/20px Helvetica'><style>.w{clear:both}.f{float:left;width:300px;height:20px}\
           .o{overflow:hidden}</style>\
           <div class=w><i class=f></i><div id=a class=o style='width:fit-content'>fit content words that wrap</div></div>\
           <div class=w><i class=f></i><div id=b class=o style='width:max-content'>max content</div></div>\
           <div class=w><i class=f></i><div id=c class=o style='width:min-content'>min content</div></div>\
           <div class=w><i class=f style='width:380px'></i><div id=d class=o style='width:max-content'>max content</div></div>\
           <div class=w><i class=f style='width:50px'></i><div id=e class=o style='width:fit-content'>fit content words</div></div>\
           <div class=w><i class=f style='width:50px'></i><div id=g style='width:max-content'>\
           <code style='white-space:break-spaces'>code</code></div></div></body>",
    )],
  );
  let rects = rects(&text);
  // Chrome's numbers. Chrome puts the line of `g` below the float (see the `float` row of COMPATIBILITY_CSS.md), so
  // only its width.
  assert_eq!(
    ["a", "b", "c", "d", "e"].map(|id| &*rects[id]),
    [
      "300,0,100,60",
      "300,0,87.16,20",
      "300,0,52.48,40",
      "0,20,87.16,20",
      "50,0,116.5,20"
    ],
    "{text}"
  );
  assert_eq!(rects["g"].split(',').nth(2), Some("38.53"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_keyword_flex_bases_take_the_content_size_over_the_width_like_chrome() {
  // A `max-content` or `min-content` basis is the content size, whatever the width says, also with a grid inside.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('bases.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "bases.html",
      "<body style='margin:0;font:16px/20px Helvetica'><div class=w style='display:flex;width:300px'>\
           <div id=k style='flex:0 0 max-content;width:50px'><div style='display:grid;grid-template-columns:auto auto'>\
           <span>w</span><span>x</span></div></div><div id=m style='flex:0 0 min-content;width:150px'>min basis words</div>\
           </div></body>",
    )],
  );
  let rects = rects(&text);
  // Chrome's numbers.
  assert_eq!(
    ["k", "m"].map(|id| &*rects[id]),
    ["0,0,19.55,60", "19.55,0,42.68,60"],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn inline_grids_tables_and_flex_items_take_their_content_widths_like_chrome() {
  run_hidden(
    r#"await load('page.html');
       const sizes = await run(`['g','f','n','t','p','x','m'].map(id => {
         const r = document.getElementById(id).getBoundingClientRect();
         return [r.width, r.height].map(v => Math.round(v * 100) / 100).join();
       }).join('|')`);
       if (sizes !== '18.67,20|47.14,20|8,20|24.01,20|200,20|19.55,20|25.78,20') fail(sizes);"#,
    &[(
      "page.html",
      "<body style='margin:0;font:16px/20px Helvetica'><p>text <span id=g style='display:inline-grid;\
           grid-template-columns:auto auto'><b>a</b><b>b</b></span> <span id=f style='display:inline-flex'>token \
           <span id=n style='display:grid'>x</span></span> <span id=t style='display:inline-table'><span \
           style='display:table-cell'>cell</span></span> <span id=p style='display:inline-grid;width:50%'><b>c</b></span></p><div style='display:flex'><div id=x style='flex:0 0 max-content;\
           width:50px'><div style='display:grid;grid-template-columns:auto auto'><i>w</i><i>x</i></div></div>\
           <div id=m style='flex:0 0 min-content'><div style='display:grid'><i>min</i></div></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn inline_block_fieldsets_with_a_legend_measure_their_content_box_few_times() {
  // The anonymous box below the legend is one more box, so the first frame of 100 inline-block fieldsets with a
  // legend computes few sizes and text measures for each of them.
  let page = (0..100)
    .map(|i| {
      format!(
        "<fieldset style='width:150px;display:inline-block'><legend>L{i}</legend><span>text {i}</span></fieldset>"
      )
    })
    .collect::<String>();
  let text = run_hidden(
    r#"await load('page.html');
            console.log('LAYOUT_COUNTS');
            "#,
    &[(
      "page.html",
      &format!("<!doctype html><body style='font:14px Helvetica'>{page}</body>"),
    )],
  );
  if cfg!(debug_assertions) {
    let count = |line: &str, name: &str| -> u32 {
      let key = format!(" {name}=");
      line
        .split(&key)
        .nth(1)
        .and_then(|rest| rest.split(' ').next()?.parse().ok())
        .unwrap()
    };
    let line = text.lines().find(|line| line.starts_with("LAYOUT "));
    let line = line.unwrap_or_else(|| panic!("{text}"));
    assert!(count(line, "Size") <= 60 * 100, "{line}");
    assert!(count(line, "Text") <= 7 * 100 + 10, "{line}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_widths_of_columns_read_the_heights_that_their_items_resolve_against_like_chrome() {
  // A column with a known height gives its items a base for percent heights, so an item with a ratio takes its width
  // from that height. Numbers from Chrome on the same page.
  let page = "<body style='margin:8px;font:14px/20px Helvetica'><style>.w{width:300px;margin-bottom:4px;display:flow-root}\
       .fl{float:left;width:40px;height:20px}.fr{float:right;width:30px;height:20px}\
       .s{display:inline-block;vertical-align:top}</style>\
       <div class=w><div class=s id=a><div style='height:100px'><div style='height:50%;aspect-ratio:1'></div>\
       </div></div></div>\
       <div class=w><div class=s id=b><div style='height:100px'><canvas width=50 height=10 style='display:block;\
       height:50%'></canvas></div></div></div>\
       <div class=w><div style='display:flex;height:100px'><div id=c><div style='height:50%;aspect-ratio:1'></div>\
       </div></div></div>\
       <div class=w><div class=s id=d><div style='display:flex;flex-direction:column;align-items:center;height:80px'>\
       <div style='height:50%;aspect-ratio:1'></div></div></div></div>\
       <div class=w><div class=s id=e><div style='box-sizing:border-box;padding:10px;height:100px'>\
       <div style='height:50%;aspect-ratio:1'></div></div></div></div>\
       <div class=w><div class=s id=f><div style='height:100px'><img style='display:block;height:50%;aspect-ratio:3'>\
       </div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('page.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("page.html", page)],
  );
  let rects = rects(&text);
  let chrome = [
    ("a", "0,0,50,100"),
    ("b", "0,0,250,100"),
    ("c", "0,0,50,100"),
    ("d", "0,0,40,80"),
    ("e", "0,0,60,100"),
    ("f", "0,0,150,100"),
  ];
  for (id, want) in chrome {
    assert_eq!(rects[id], want, "{id}\n{text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_widths_of_columns_measure_items_whose_columns_come_from_their_height_like_taffy() {
  // A wrapping column flex and a column-flow grid make their columns from their height, which Taffy knows when it
  // measures the item, so these items keep the column off the fast width. The grid numbers are from Chrome.
  let item = "<div style='height:30px;width:50px;flex:none'></div>".repeat(4);
  let page = format!(
    "<body style='margin:8px'><style>.w{{width:300px;margin-bottom:4px;display:flow-root}}\
       .s{{display:inline-block;vertical-align:top}}</style>\
       <div class=w><div class=s id=a><div style='display:flex;flex-direction:column;flex-wrap:wrap;max-height:60px'>\
       {item}</div></div></div>\
       <div class=w><div class=s id=b><div style='display:flex;flex-direction:column;flex-wrap:wrap;\
       max-height:calc(50px + 10px);margin:0 7px;border:2px solid;padding:1px'>{item}</div></div></div>\
       <div class=w><div class=s id=c><div style='display:grid;grid-auto-flow:column;\
       grid-template-rows:repeat(auto-fill,30px);max-height:60px'>{item}</div></div></div></body>"
  );
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('page.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("page.html", &page)],
  );
  let rects = rects(&text);
  assert_eq!(rects["c"], "0,0,100,60", "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_keyword_widths_measure_their_content_once_per_change() {
  // A box with a content keyword width keeps its min-content and max-content widths, and a block parent lays it out
  // once at its width, so a frame measures each box and its text only a few times.
  let boxes = (0..40)
    .map(|i| {
      format!("<div class=k id=k{i}>box {i} text</div><div class='k g'><b>a{i}</b><b>b</b></div>")
    })
    .collect::<String>();
  let page = format!(
    "<style>body{{margin:0;font:16px/20px Helvetica}}.k{{width:fit-content;border:1px solid}}\
     .g{{display:grid;grid-template-columns:auto auto}}</style><div id=w class=w style='width:300px'>{boxes}</div>"
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}{RECTS}
            await load('page.html');
            console.log('LAYOUT_COUNTS');
            await step('text', () => run("document.getElementById('k7').textContent = 'a longer text in box seven'"));
            await step('width', () => run("document.getElementById('w').style.width = '120px'"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("page.html", &page)],
  );
  // Chrome's numbers.
  let rects = rects(&text);
  assert_eq!(
    ["k0", "k7"].map(|id| &*rects[id]),
    ["0,0,71.38,22", "0,308,120,42"],
    "{text}"
  );
  if cfg!(debug_assertions) {
    let count = |line: &str, name: &str| -> u32 {
      let key = format!(" {name}=");
      line
        .split(&key)
        .nth(1)
        .and_then(|rest| rest.split(' ').next()?.parse().ok())
        .unwrap()
    };
    let lines: Vec<_> = text
      .lines()
      .filter(|line| line.starts_with("LAYOUT "))
      .collect();
    assert!(!lines.is_empty(), "{text}");
    for line in lines {
      assert!(count(line, "Size") <= 20 * 40, "{line}");
      assert!(count(line, "Text") <= 10 * 40 + 10, "{line}");
    }
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn flex_items_in_content_keyword_widths_take_percent_edges_of_their_row_like_chrome() {
  // Like Chrome, the percent padding and margins of a flex item count as 0 in the content width of a box with a
  // content keyword width, and then resolve against the row. In a grid item, they still count.
  let page = "<body style='margin:0;font:16px/20px Helvetica'><style>.w{width:400px}.k{width:fit-content;\
       border:2px solid}</style><div class=w><div class=k id=a><div style='display:flex'><div id=a1 \
       style='padding-left:10%'>flex item pct</div></div></div></div><div class=w><div class=k id=b \
       style='width:max-content'><div style='display:flex'><div id=b1 style='margin-left:10%'>flex margin pct</div>\
       </div></div></div><div class=w><div class=k id=c><div style='display:flex'><div style='display:flex'><div \
       id=c1 style='padding-right:20%'>deep flex</div></div></div></div></div><div class=w style='display:grid;\
       grid-template-columns:auto 1fr'><div>ab</div><div id=d style='min-width:0'><div style='display:flex'><div \
       id=d1 style='padding-left:10%'>a</div></div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('page.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("page.html", page)],
  );
  let rects = rects(&text);
  // Chrome's numbers.
  assert_eq!(
    ["a", "a1", "b", "b1", "c", "c1", "d", "d1"].map(|id| &*rects[id]),
    [
      "0,0,89.36,44",
      "2,2,85.36,40",
      "0,0,108.04,44",
      "12.4,2,93.64,40",
      "0,0,68.94,44",
      "2,2,64.94,40",
      "17.8,0,382.2,20",
      "17.8,0,47.12,20"
    ],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_keyword_widths_keep_their_min_content_contributions_like_chrome() {
  // A max-content box gives its max-content width as its min-content contribution to a min-content box, a table
  // cell, an absolute box and a flex row around it, but a flex item still shrinks to its min-content size.
  let page = "<body style='margin:0;font:16px/20px Helvetica'><style>.w{width:400px;position:relative;height:60px}\
       .mn{width:min-content}.mx{width:max-content}</style><div class=w><div class=mn id=a><div class=mx>max in min\
       </div></div></div><div class=w><table id=b style='width:1px'><tr><td><div class=mx>max in cell</div></td></tr>\
       </table></div><div class=w><div class=mn id=c><div class=mx style='display:inline-block'>inline max</div></div>\
       </div><div class=w><div class=mn id=d style='position:absolute'><div class=mx>abs parent</div></div></div><div \
       class=w><div class=mn id=e><div style='display:flex'><div class=mx>flex in min</div></div></div></div><div \
       class=w><div style='display:flex;width:80px'><div class=mx id=f>flex item max words</div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('page.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("page.html", page)],
  );
  let rects = rects(&text);
  // Chrome's numbers.
  assert_eq!(
    ["a", "b", "c", "d", "e", "f"].map(|id| &*rects[id]),
    [
      "0,0,77.35,20",
      "0,0,81.58,26",
      "0,0,72.03,20",
      "0,0,75.61,20",
      "0,0,72.02,20",
      "0,0,80,40"
    ],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_keyword_widths_keep_columns_ratios_flex_bases_and_percent_padding_like_chrome() {
  // A fit-content box with a column width has one column, a ratio gives it a height, a `min-content` flex basis
  // doesn't cap the content width of its row, a flex item takes its percent padding from its row, and a keyword
  // box counts its own percent padding as 0 in the content width around it.
  let page = "<body style='margin:8px;font:14px/1.4 Helvetica'><style>.w{width:400px}.fc{width:fit-content}\
       .mx{width:max-content}.ib{display:inline-block}</style>\
       <div class=w><div class=fc id=a style='column-width:60px'>colw fit content some words</div></div>\
       <div class=w><div class=fc id=b style='aspect-ratio:2'>ratio fit</div></div>\
       <div class=w><div class=fc id=c style='display:flex'><div style='flex-basis:min-content'>nested min words</div>\
       <div>b</div></div></div>\
       <div class=w><div class=fc><div style='display:flex'><i id=d style='padding-left:10%'>fp</i></div>\
       <span>a much much longer text now</span></div></div>\
       <div class=w><div class=mx id=e>x <span class=ib><div class=fc style='padding-left:5%'>deep kw</div></span></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('page.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("page.html", page)],
  );
  let rects = rects(&text);
  // Chrome's numbers, which are in 64ths of a pixel.
  let chrome = [
    "0,0,60,78.38",
    "0,0,42.02,21.01",
    "0,0,117.51,58.78",
    "0,0,29.96,19.59",
    "0,0,63.04,39.19",
  ];
  let numbers = |rect: &str| {
    rect
      .split(',')
      .map(|v| v.parse::<f32>().unwrap())
      .collect::<Vec<_>>()
  };
  for (id, want) in ["a", "b", "c", "d", "e"].into_iter().zip(chrome) {
    let near = (numbers(&rects[id]).iter().zip(numbers(want))).all(|(a, b)| (a - b).abs() < 0.02);
    assert!(near, "{id}: {} {want}\n{text}", rects[id]);
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn floats_in_content_keyword_widths_add_only_to_lines_and_formatting_contexts_like_chrome() {
  // A float with a percent width and padding counts as its content in the width of a fit-content box, floats add to
  // a line after them but not to a block, a percent padding adds to a width of the content box, and a flex item in a
  // min-content box keeps its content width beside its percent padding.
  let page = "<body style='margin:8px;font:14px/1.4 Helvetica'><style>.w{width:500px;display:flow-root}\
       .k{width:fit-content;border:2px solid}.fl{float:left;width:60px}.fr{float:right;width:40px}</style>\
       <div class=w><div class=k id=a><div class=fl style='width:30%;padding-left:10%'>fl</div>\
       <div>some wider text here</div></div></div>\
       <div class=w><div class=k id=b><div class=fl style='width:80px'>px</div><div>some wider text here</div></div></div>\
       <div class=w><div class=k id=c><div class=fl>fl</div><div class=fr>fr</div><div>block text</div></div></div>\
       <div class=w><div class=k id=d><div class=fl>fl</div><div class=fr>fr</div>inline text</div></div>\
       <div class=w><div class=k id=e><div class=fl>fl</div><div style='overflow:hidden'>bfc text</div></div></div>\
       <div class=w><div class=k><div id=f style='padding-left:10%;width:60px'>cb</div><span>text f</span></div></div>\
       <div class=w><div style='width:min-content;border:2px solid'><div style='display:flex'><div id=g \
       style='padding-left:10%'>min words here</div></div></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('page.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("page.html", page)],
  );
  let rects = rects(&text);
  // Chrome's numbers, which are in 64ths of a pixel.
  let chrome = [
    "0,0,133.95,43.19",
    "0,0,133.95,43.19",
    "0,0,104,43.19",
    "0,0,163.15,23.59",
    "0,0,109.13,23.59",
    "2,2,66,19.59",
    "2,2,41.08,58.78",
  ];
  let numbers = |rect: &str| {
    rect
      .split(',')
      .map(|v| v.parse::<f32>().unwrap())
      .collect::<Vec<_>>()
  };
  for (id, want) in ["a", "b", "c", "d", "e", "f", "g"].into_iter().zip(chrome) {
    let near = (numbers(&rects[id]).iter().zip(numbers(want))).all(|(a, b)| (a - b).abs() < 0.02);
    assert!(near, "{id}: {} {want}\n{text}", rects[id]);
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn replaced_boxes_and_controls_avoid_floats_like_chrome() {
  // Images, canvases, inputs, buttons and fieldsets make their own formatting context: a float before them adds to
  // the fit-content width of an inline-block, an absolute box and a float, and they go beside the float or below it.
  let page = "<body style='margin:8px;font:14px/20px Helvetica'><style>.w{width:400px;display:flow-root}\
       .fl{float:left;width:40px;height:20px}.s{display:inline-block}</style>\
       <div class=w><div class=s id=a><div class=fl></div><img id=a1 style='display:block;width:50px;height:10px'></div></div>\
       <div class=w style='position:relative;height:30px'><div id=b style='position:absolute'><div class=fl></div>\
       <canvas id=b1 style='display:block;width:50px;height:10px'></canvas></div></div>\
       <div class=w><div id=c style='float:left'><div class=fl></div><fieldset id=c1 style='margin:0;padding:0;\
       border:2px solid'><div style='width:30px;height:10px'></div></fieldset></div></div>\
       <div class=w><div class=s id=d><div class=fl></div><input id=d1 style='display:block;width:50px;padding:0;\
       border:0'></div></div>\
       <div class=w style='width:100px'><div class=fl></div><button id=e style='display:block;padding:0;border:0'>\
       <span style='display:inline-block;width:30px;height:10px'></span></button></div>\
       <div class=w style='width:70px'><div class=fl></div><img id=f style='display:block;width:50px;height:10px'></div>\
       <div class=w style='width:70px'><div class=fl></div><fieldset id=g style='margin:0;padding:0;border:2px solid'>\
       <div style='height:10px'></div></fieldset></div>\
       <div class=w style='font:13px/1.4 Helvetica'><div class=fl></div><div id=calc style='height:calc-size(auto,size + 6px)'>\
       <img id=calcImg width=20 height=30></div></div></body>";
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('page.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("page.html", page)],
  );
  let rects = rects(&text);
  let chrome = [
    ("a", "0,0,90,20"),
    ("a1", "40,0,50,10"),
    ("b", "0,0,90,20"),
    ("b1", "40,0,50,10"),
    ("c", "0,0,74,20"),
    ("c1", "40,0,34,14"),
    ("d", "0,3,90,20"),
    ("d1", "40,3,50,15.5"),
    ("e", "40,0,30,15.5"),
    ("f", "0,20,50,10"),
    ("g", "40,0,30,14"),
    ("calc", "0,0,400,40.7"),
    ("calcImg", "40,0,20,30"),
  ];
  for (id, want) in chrome {
    assert_eq!(rects[id], want, "{id}\n{text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn progress_and_meter_are_plain_blocks_beside_floats_and_output_avoids_them_like_chrome() {
  // Chrome lets replaced elements and form controls avoid floats, but `progress` and `meter` are plain blocks, and
  // `output` is a form control. Numbers from Chrome on the same page.
  let page = "<body style='margin:8px;font:14px/20px Helvetica'><style>.w{width:300px;margin-bottom:4px;display:flow-root}\
       .fl{float:left;width:40px;height:20px}.fr{float:right;width:30px;height:20px}\
       .s{display:inline-block;vertical-align:top}</style>\
       <div class=w><div class=fl></div><progress id=a style='display:block'></progress></div>\
       <div class=w><div class=fl></div><meter id=b value=0.5 style='display:block'></meter></div>\
       <div class=w><div class=fl></div><output id=c style='display:block'>out</output></div></body>";
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('page.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("page.html", page)],
  );
  let rects = rects(&text);
  for (id, want) in [
    ("a", "0,0,140,14"),
    ("b", "0,0,70,14"),
    ("c", "40,0,260,20"),
  ] {
    assert_eq!(rects[id], want, "{id}\n{text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn boxes_beside_floats_take_their_auto_margins_and_alignment_in_the_room_beside_them_like_chrome() {
  // A box that avoids floats centers with auto margins, and a box in a right-to-left block goes to the right, in the
  // room beside the floats and not in the whole line. A right-to-left box that is too wide keeps its right edge. Numbers from Chrome on the same page.
  let page = "<body style='margin:8px;font:14px/20px Helvetica'><style>.w{width:300px;margin-bottom:4px;display:flow-root}\
       .fl{float:left;width:40px;height:20px}.fr{float:right;width:30px;height:20px}\
       .s{display:inline-block;vertical-align:top}</style>\
       <div class=w><div class=fl></div><canvas id=d width=50 height=10 style='display:block;margin:0 auto'></canvas></div>\
       <div class=w><div class=fr></div><canvas id=e width=50 height=10 style='display:block;margin:0 auto'></canvas></div>\
       <div class=w><div class=fl></div><div id=f style='overflow:hidden;width:60px;margin:0 auto'>f</div></div>\
       <div class=w dir=rtl><div class=fl></div><select id=g style='display:block'><option>Option one</option>\
       </select></div>\
       <div class=w dir=rtl><div class=fr></div><canvas id=h width=50 height=10 style='display:block'></canvas></div>\
       <div class=w dir=rtl><div class=fl></div><input id=i style='display:block'></div>\
       <div class=w dir=rtl><div class=fl style='height:0'></div><div style='clear:both'></div>\
       <select id=j style='display:block;margin:0 auto'><option>Option</option></select></div>\
       <div class=w dir=rtl><div class=fl></div><div id=k style='width:400px;height:10px;overflow:hidden'></div></div>\
       </body>";
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('page.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[("page.html", page)],
  );
  let rects = rects(&text);
  let chrome = [
    ("d", "145,0,50,10"),
    ("e", "110,0,50,10"),
    ("f", "140,0,60,20"),
    ("g", "216.5,0,83.5,19"),
    ("h", "220,0,50,10"),
    ("i", "153,0,147,21.5"),
    ("j", "121.25,0,57.5,19"),
    ("k", "-100,20,400,10"),
  ];
  for (id, want) in chrome {
    assert_eq!(rects[id], want, "{id}\n{text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn svg_boxes_keep_their_sizes_from_zero_to_past_the_raster_limit_like_chrome() {
  // An empty sprite sheet takes no room, and drawings sized by their size or ratio keep it past the raster limit.
  // Numbers from Chrome on the same page.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('page.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "page.html",
      "<body style='margin:0'><style>.w{width:300px}svg{display:block}</style>\
       <div class=w><svg id=a width=0 height=0></svg></div>\
       <div class=w><svg id=b width=5000 height=10></svg></div>\
       <div class=w><svg id=c style='width:6000px;height:10px'></svg></div>\
       <div class=w style='width:6000px'><svg id=d viewBox='0 0 10 1'></svg></div>\
       <div class=w><svg id=e viewBox='0 0 1 10' style='width:500px'></svg></div></body>",
    )],
  );
  let rects = rects(&text);
  for (id, want) in [
    ("a", "0,0,0,0"),
    ("b", "0,0,5000,10"),
    ("c", "0,0,6000,10"),
    ("d", "0,0,6000,600"),
    ("e", "0,0,500,5000"),
  ] {
    assert_eq!(rects[id], want, "{id}\n{text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_keyword_widths_keep_their_flex_controls_and_percentages_like_chrome() {
  // A max-content flex item shrinks, a fit-content one fits the row, a textarea and an svg keep their natural widths, percentages inside a
  // fit-content box resolve against its width, a multi-column fit-content box fits the room, a fieldset keeps its
  // height, a display: contents fieldset has no rendered legend, and a box with a column width is one column wide.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('keywords.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            console.log('HEIGHT ' + await run(`getComputedStyle(document.getElementById('g')).height`));
            "#
    ),
    &[(
      "keywords.html",
      "<body style='margin:0;font:16px/20px Helvetica'><style>.w{width:300px}.k{width:fit-content}</style>\
           <div class=w style='display:flex;width:200px'><div id=a style='width:max-content'>a long text that is wider \
           than the row</div></div>\
           <div class=w style='display:flex;width:200px'><div id=a2 style='width:fit-content;flex-shrink:0'>a long text \
           that is wider than the row</div></div>\
           <div class=w><textarea id=b style='width:max-content'>area</textarea></div>\
           <div class=w><svg id=c width=70 height=20 style='width:fit-content'></svg></div>\
           <div class=w><div class=k id=d style='border:1px solid'><div id=d1 style='margin-top:10%'>margin top</div>\
           </div></div>\
           <div class=w><div class=k><div id=e1 style='padding-left:10%;box-sizing:content-box;width:60px'>pad</div>\
           <div>some wider text here</div></div></div>\
           <div class=w><div id=f style='width:fit-content;columns:2'>multi column text that flows into two columns</div>\
           </div>\
           <div class=w><fieldset id=g style='height:100px;margin:0'><legend>legend</legend></fieldset></div>\
           <div class=w><fieldset style='display:contents'><legend id=h>contents</legend></fieldset></div>\
           <div class=w><div class=k id=i><div style='column-width:80px;column-gap:10px'>alpha beta gamma delta \
           epsilon zeta eta theta</div></div></div></body>",
    )],
  );
  let rects = rects(&text);
  // Chrome's numbers, which are in 64ths of a pixel.
  let chrome = [
    "0,0,200,40",
    "0,0,200,40",
    "0,0,183,37",
    "0,0,70,20",
    "0,0,77.59,29.55",
    "1,8.55,75.59,20",
    "0,0,74.84,20",
    "0,0,300,40",
    "0,0,300,20",
    "0,0,80,120",
  ];
  let numbers = |rect: &str| {
    rect
      .split(',')
      .map(|v| v.parse::<f32>().unwrap())
      .collect::<Vec<_>>()
  };
  for (id, want) in ["a", "a2", "b", "c", "d", "d1", "e1", "f", "h", "i"]
    .into_iter()
    .zip(chrome)
  {
    let near = (numbers(&rects[id]).iter().zip(numbers(want))).all(|(a, b)| (a - b).abs() < 0.02);
    assert!(near, "{id}: {} {want}\n{text}", rects[id]);
  }
  assert!(text.contains("HEIGHT 100px"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn fieldsets_put_their_first_legend_on_the_border_like_chrome() {
  // The first legend of a grid fieldset is no item, also after an item, and its top margin doesn't count. The band of
  // the legend takes room from a content height, an RTL legend goes to the right, and a fieldset is no subgrid.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('fieldset.html');
            await win.webContents.capturePage();
            console.log('TRACKS ' + await run("['f', 's'].map(id => getComputedStyle(document.getElementById(id)).gridTemplateColumns).join('|')"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "fieldset.html",
      "<body style='margin:0;font:16px/20px Helvetica'><style>fieldset{margin:0;padding:4px 10px;border:2px solid}\
           legend{width:60px}i{display:block;height:10px}</style>\
           <div class=w><fieldset id=f style='display:grid;grid-template-columns:100px 1fr;width:300px'><i id=a></i>\
           <legend id=l style='margin:10px 0 6px'>Legend</legend><i id=b></i></fieldset></div>\
           <div class=w><fieldset style='height:100px'><legend id=m>Tall</legend><i id=c style='height:50%'></i></fieldset></div>\
           <div class=w><fieldset dir=rtl style='display:grid;width:300px'><legend id=n>Right</legend><i id=d></i></fieldset></div>\
           <div class=w style='display:grid;grid-template-columns:50px 70px'>\
           <fieldset id=s style='display:grid;grid-column:span 2;grid-template-columns:subgrid'><i id=e></i><i id=h></i></fieldset></div></body>",
    )],
  );
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  assert_eq!(line("TRACKS "), Some("100px 1fr|subgrid"), "{text}");
  let rects = rects(&text);
  assert_eq!(
    ["a", "l", "b", "m", "c", "n", "d", "e", "h"].map(|id| rects[id].clone()),
    [
      "12,30,100,10",
      "12,0,64,20",
      "112,30,200,10",
      "12,0,64,20",
      "12,24,376,41",
      "248,0,64,20",
      "12,24,300,10",
      "12,6,96,10",
      "12,16,96,10"
    ]
    .map(String::from),
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn fieldsets_hold_their_content_in_a_box_below_the_legend_like_chrome() {
  // The anonymous content box starts below the legend: it scrolls without the legend, its scroll size has no band,
  // and it is the containing block of absolute boxes. Numbers from Chrome on the same page.
  let probe = "const R = (el, f) => { const r = el.getBoundingClientRect(), q = f.getBoundingClientRect(); return [r.x - q.x, r.y - q.y, r.width, r.height].map(v => Math.round(v * 100) / 100).join() }; \
    const {b, bl, a, a1, d, d2, g, g1} = Object.fromEntries([...document.querySelectorAll('[id]')].map(el => [el.id, el])); \
    b.scrollTop = 1000; \
    [[b.clientHeight, b.offsetHeight, b.scrollHeight, b.scrollTop].join(), R(bl, b).split(',').slice(0, 2), R(a1, a), R(d2, d), R(g1, g)].join(' ')";
  let text = run_hidden(
    &format!(
      r#"
            await load('fieldset.html');
            await win.webContents.capturePage();
            console.log('FIELDSETS ' + await win.webContents.executeJavaScript({probe:?}));
            const [x, y, inner] = JSON.parse(await run("(r => JSON.stringify([r.x, r.y, innerWidth]))(document.getElementById('p').getBoundingClientRect())"));
            const image = await win.webContents.capturePage(), scale = image.getSize().width / inner, bitmap = image.toBitmap();
            const pixel = top => {{ const at = 4 * (Math.round((y + top) * scale) * image.getSize().width + Math.round((x + 150) * scale)); return [bitmap[at + 2], bitmap[at + 1], bitmap[at]].join(); }};
            console.log('PAINT ' + [pixel(6), pixel(10), pixel(14)].join(' '));
            "#
    ),
    &[(
      "fieldset.html",
      "<body style='margin:8px;font:16px/20px Helvetica'><style>fieldset{width:200px;margin:0 0 6px;border:2px solid;\
           display:inline-block;vertical-align:top}i{display:block;position:absolute;width:20px;height:10px}</style>\
           <fieldset id=p style='border:4px solid rgb(0,0,255);background:rgb(255,0,0) padding-box'><legend>pb</legend></fieldset>\
           <fieldset id=b style='overflow:auto;height:60px'><legend id=bl>auto</legend><div style='height:200px'></div></fieldset>\
           <fieldset id=a style='position:relative;height:80px;border-width:4px;padding:6px 10px'><legend>top</legend>\
           <i id=a1 style='top:0;left:0'></i></fieldset>\
           <fieldset id=d style='position:relative;height:80px;border:0;padding:6px 10px'><legend>b0</legend>\
           <i id=d2 style='height:50%;bottom:0'></i></fieldset>\
           <fieldset id=g style='display:grid;min-height:120px;align-content:end'><legend>min</legend>\
           <div id=g1>1</div></fieldset></body>",
    )],
  );
  let line = (text.lines()).find_map(|line| line.strip_prefix("FIELDSETS "));
  assert_eq!(
    line,
    Some("76,80,216,158 14,0 4,20,20,10 10,56,20,36 14,25.59,200,20"),
    "{text}"
  );
  // Like Chrome, the border and the background start at the middle of the legend.
  let paint = (text.lines()).find_map(|line| line.strip_prefix("PAINT "));
  assert_eq!(paint, Some("255,255,255 0,0,255 255,0,0"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn sticky_boxes_in_scrolled_fieldsets_stick_below_the_legend_like_chrome() {
  // The anonymous box below the legend scrolls, so a sticky box sticks at its padding edge, also at the bottom, and a
  // sticky legend doesn't move. Numbers from Chrome on the same page.
  let text = run_hidden(
    r#"
            win.setContentSize(800, 600);
            await new Promise(resolve => setTimeout(resolve, 100));
            await load('fieldset.html');
            await run("for (const id of ['b', 'c', 'e']) document.getElementById(id).scrollTop = 50");
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('STICKY ' + await run("['b', 'c', 'd', 'e'].map(id => document.getElementById(id + '1').getBoundingClientRect().y - document.getElementById(id).getBoundingClientRect().y).join()"));
            "#,
    &[(
      "fieldset.html",
      "<!doctype html><body style='margin:8px;font:14px/20px Helvetica'><style>fieldset{width:200px;height:100px;\
           padding:10px;border:4px solid;overflow:auto;margin:0 8px 8px 0;display:inline-block;vertical-align:top}\
           legend{font:14px/30px Helvetica;padding:0 4px}.k{position:sticky;top:0;height:20px}\
           .kb{position:sticky;bottom:0;height:20px}.t{height:60px}</style>\
           <fieldset id=b><legend>legend</legend><div class=k id=b1></div><div class=t></div><div class=t></div>\
           <div class=t></div></fieldset>\
           <fieldset id=c style='padding:0'><legend>legend</legend><div class=k id=c1></div><div class=t></div>\
           <div class=t></div><div class=t></div></fieldset>\
           <fieldset id=d><legend>bottom</legend><div class=t></div><div class=t></div><div class=t></div>\
           <div class=kb id=d1></div><div class=t></div></fieldset>\
           <fieldset id=e><legend class=k id=e1>sticky legend</legend><div class=t></div><div class=t></div>\
           <div class=t></div></fieldset></body>",
    )],
  );
  let line = (text.lines()).find_map(|line| line.strip_prefix("STICKY "));
  assert_eq!(line, Some("40,30,94,0"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn sticky_legends_stay_in_their_fieldset_when_the_page_scrolls_like_chrome() {
  // A rendered legend doesn't scroll with its fieldset, but the page scrolls it, and the fieldset is its containing
  // block: a `top: 0` legend stops at the bottom of the fieldset, and a `bottom: 0` legend below the window stays at the
  // top of its fieldset. Numbers from Chrome on the same page.
  let text = run_hidden(
    r#"
            win.setContentSize(800, 600);
            await new Promise(resolve => setTimeout(resolve, 100));
            await load('fieldset.html');
            const place = "['a', 'c'].map(id => document.getElementById(id + 'l').getBoundingClientRect().top - document.getElementById(id).getBoundingClientRect().top).join()";
            await win.webContents.capturePage();
            const first = await run(place);
            await run('window.scrollTo(0, 400)');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('STICKY ' + first + ' ' + await run(place));
            "#,
    &[(
      "fieldset.html",
      "<!doctype html><body style='margin:8px;font:14px/20px Helvetica'><style>fieldset{border:4px solid;\
           padding:10px;margin:0 0 6px;width:150px}</style>\
           <fieldset id=a><legend id=al style='position:sticky;top:0'>sticky top</legend><div style='height:100px'>\
           </div></fieldset><div style='height:1300px'></div>\
           <fieldset id=c><legend id=cl style='position:sticky;bottom:0'>sticky bottom</legend>\
           <div style='height:100px'></div></fieldset></body>",
    )],
  );
  let line = (text.lines()).find_map(|line| line.strip_prefix("STICKY "));
  assert_eq!(line, Some("0,0 110,0"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn sticky_boxes_stick_inside_the_padding_of_their_scroller_like_chrome() {
  // Chrome takes the view of a sticky box inside the padding of its scroller, also for a box deeper in it and for the
  // legend of a fieldset in a scrolled fieldset.
  let text = run_hidden(
    r#"
            win.setContentSize(800, 600);
            await new Promise(resolve => setTimeout(resolve, 100));
            await load('sticky.html');
            await run("for (const id of ['a', 'b', 'c', 'd']) document.getElementById(id).scrollTop = 40");
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('STICKY ' + await run("['a', 'b', 'c', 'd'].map(id => Math.round(document.getElementById(id + '1').getBoundingClientRect().top - document.getElementById(id).getBoundingClientRect().top)).join()"));
            "#,
    &[(
      "sticky.html",
      "<!doctype html><body style='margin:8px;font:14px/20px Helvetica'><style>.s{height:100px;overflow:auto;\
           padding:10px;border:4px solid;width:150px;margin-bottom:6px}.t{height:300px}\
           .k{position:sticky;top:0;height:20px}.kb{position:sticky;bottom:0;height:20px}\
           fieldset{border:4px solid;padding:10px;margin:0;width:150px}</style>\
           <div class=s id=a><div class=k id=a1></div><div class=t></div></div>\
           <div class=s id=b><div><div class=k id=b1></div><div class=t></div></div></div>\
           <div class=s id=c><div><div class=t></div><div class=kb id=c1></div></div><div class=t></div></div>\
           <fieldset id=d style='height:100px;overflow:auto'><legend>outer</legend><fieldset style='height:200px'>\
           <legend class=k id=d1>inner</legend><div class=t></div></fieldset><div class=t></div></fieldset></body>",
    )],
  );
  let line = (text.lines()).find_map(|line| line.strip_prefix("STICKY "));
  assert_eq!(line, Some("14,14,94,30"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn sticky_boxes_take_the_percent_padding_of_their_scroller_from_its_containing_block_like_chrome() {
  let text = run_hidden(
    r#"
            win.setContentSize(800, 600);
            await new Promise(resolve => setTimeout(resolve, 100));
            await load('sticky.html');
            await run("document.getElementById('s').scrollTop = 100");
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('STICKY ' + await run("['a', 'b'].map(id => (document.getElementById(id).getBoundingClientRect().top - document.getElementById('s').getBoundingClientRect().top).toFixed(1)).join()"));
            "#,
    &[(
      "sticky.html",
      "<!doctype html><body style='margin:8px'><div id=s style='overflow:auto;height:200px;width:220px;padding:10%'>\
           <div id=a style='position:sticky;top:0;height:20px'></div><div style='width:50%'>\
           <div id=b style='position:sticky;top:0;height:20px'></div><div style='height:1200px'></div></div></div></body>",
    )],
  );
  let line = (text.lines()).find_map(|line| line.strip_prefix("STICKY "));
  assert_eq!(line, Some("78.4,78.4"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn sticky_boxes_in_padded_scrollers_at_fractional_places_stay_where_chrome_puts_them() {
  // A stuck box sits at the exact padding edge, and a box that is not stuck doesn't move.
  let text = run_hidden(
    r#"
            win.setContentSize(800, 600);
            await new Promise(resolve => setTimeout(resolve, 100));
            await load('sticky.html');
            await run("for (const box of document.querySelectorAll('.sc')) box.scrollTop = 30");
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('STICKY ' + await run("(a => a.top.toFixed(3) + ',' + a.left.toFixed(3))(document.getElementById('b').getBoundingClientRect()) + ',' + document.getElementById('c').getBoundingClientRect().left.toFixed(3)"));
            "#,
    &[(
      "sticky.html",
      "<!doctype html><body style='margin:8px'><style>.sc{overflow:auto;height:150px;width:200px;padding:10px}\
           .s{position:sticky;top:0;height:20px}</style><div style='height:10.4px'></div>\
           <div class=sc style='padding:10.25px'><div class=s id=b></div><div style='height:800px'></div></div>\
           <div class=sc style='margin-left:0.4px'><div class=s id=c style='left:0;width:30px'></div><div style='height:800px'></div></div></body>",
    )],
  );
  let line = (text.lines()).find_map(|line| line.strip_prefix("STICKY "));
  assert_eq!(line, Some("28.648,18.250,18.398"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn focus_and_scroll_into_view_keep_the_scroll_of_a_fieldset_for_its_legend_like_chrome() {
  // A fieldset doesn't scroll its rendered legend, so a button in the legend that takes the focus and a legend that
  // scrolls into view leave the scroll offset of the fieldset as it is.
  let text = run_hidden(
    r#"
            await load('fieldset.html');
            await run("for (const id of ['a', 'b']) document.getElementById(id).scrollTop = 50");
            await win.webContents.capturePage();
            console.log('SCROLL ' + await run("document.getElementById('a1').focus(); document.getElementById('b1').scrollIntoView(); document.getElementById('a').scrollTop + ',' + document.getElementById('b').scrollTop"));
            "#,
    &[(
      "fieldset.html",
      "<!doctype html><body style='margin:8px;font:14px/20px Helvetica'><style>fieldset{width:150px;height:100px;\
           overflow:auto}.t{height:300px}</style>\
           <fieldset id=a><legend><button id=a1>button</button></legend><div class=t></div></fieldset>\
           <fieldset id=b><legend id=b1 style='position:sticky;bottom:0;top:auto'>legend</legend><div class=t></div>\
           </fieldset></body>",
    )],
  );
  let line = (text.lines()).find_map(|line| line.strip_prefix("SCROLL "));
  assert_eq!(line, Some("50,50"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn turned_fieldsets_keep_the_band_of_the_legend_in_their_scroll_height_like_chrome() {
  // A turned fieldset has no anonymous box below the legend, so its scroll height is its client height, as in Chrome
  // (171 and 171). A fieldset in the page loses the band (96 in Chrome).
  let text = run_hidden(
    r#"
            await load('fieldset.html');
            await win.webContents.capturePage();
            console.log('SIZES ' + await run("['a', 'b'].map(id => { const el = document.getElementById(id); return el.scrollHeight + ',' + el.clientHeight; }).join(' ')"));
            "#,
    &[(
      "fieldset.html",
      "<!doctype html><body style='margin:8px;font:14px/20px Helvetica'><style>fieldset{margin:0 8px 8px 0;\
           display:inline-block;vertical-align:top}</style>\
           <fieldset id=a style='writing-mode:vertical-lr;height:150px'><legend>vertical</legend><i>1</i></fieldset>\
           <fieldset id=b style='height:100px'><legend>plain</legend>x</fieldset></body>",
    )],
  );
  let line = (text.lines()).find_map(|line| line.strip_prefix("SIZES "));
  let [a, b] = [0, 1].map(|at| {
    line
      .unwrap_or_else(|| panic!("{text}"))
      .split(' ')
      .nth(at)
      .unwrap()
  });
  let (scroll, client) = a.split_once(',').unwrap();
  assert_eq!(scroll, client, "{text}");
  assert_eq!(b, "96,114", "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn absolute_boxes_in_fieldsets_take_the_box_below_the_legend_like_chrome() {
  // Anchor functions, `position-area`, `anchor-size()`, percent insets and sizes, position fallbacks and the offsets
  // of absolute boxes count from the anonymous content box below the legend. Numbers from Chrome on the same page.
  let probe = "[...document.querySelectorAll('i')].map(el => { const r = el.getBoundingClientRect(), \
    f = el.closest('fieldset').getBoundingClientRect(); return [el.offsetLeft, el.offsetTop, r.x - f.x, r.y - f.y, \
    r.width, r.height].map(v => Math.round(v * 100) / 100).join(); }).join(' ')";
  let text = run_hidden(
    &format!(
      r#"
            win.setContentSize(800, 600);
            await new Promise(resolve => setTimeout(resolve, 100));
            await load('fieldset.html');
            await run("document.getElementById('g').scrollTop = 20");
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('BOXES ' + await win.webContents.executeJavaScript({probe:?}));
            "#
    ),
    &[(
      "fieldset.html",
      "<!doctype html><body style='margin:8px;font:14px/20px Helvetica'><style>fieldset{width:200px;height:100px;margin:0 0 6px;\
           padding:10px;border:4px solid;position:relative;display:inline-block;vertical-align:top}\
           legend{font:14px/30px Helvetica;padding:0}.an{width:40px;height:20px;margin-left:50px}\
           i{display:block;position:absolute;width:30px;height:20px}</style>\
           <fieldset><legend>a</legend><div class=an style='anchor-name:--a'></div>\
           <i style='position-anchor:--a;top:anchor(bottom);left:anchor(left)'></i></fieldset>\
           <fieldset><legend>b</legend><div class=an style='anchor-name:--b'></div>\
           <i style='position-anchor:--b;position-area:bottom right'></i></fieldset>\
           <fieldset><legend>c</legend><div class=an style='anchor-name:--c'></div><i style='position-anchor:--c;\
           top:anchor(bottom);left:0;width:anchor-size(width);height:anchor-size(height)'></i></fieldset>\
           <fieldset><legend>d</legend><i style='top:10%;left:10%;width:50%;height:50%'></i></fieldset>\
           <fieldset><legend>e</legend><div class=an style='anchor-name:--e;margin-top:40px'></div><i style='\
           position-anchor:--e;top:anchor(bottom);left:anchor(left);height:30px;position-try-fallbacks:flip-block'>\
           </i></fieldset>\
           <fieldset id=g style='overflow:auto'><legend>g</legend><div class=an style='anchor-name:--g;\
           margin-top:30px'></div><div style='height:200px'></div><i style='position-anchor:--g;top:anchor(bottom);\
           left:anchor(left)'></i></fieldset>\
           <fieldset><legend>h</legend><div style='padding:6px'><i style='top:0;left:0'></i></div></fieldset></body>",
    )],
  );
  let line = (text.lines()).find_map(|line| line.strip_prefix("BOXES "));
  assert_eq!(
    line,
    Some(
      "56,26,64,60,30,20 96,26,104,60,30,20 -4,26,4,60,40,20 18,5,26,39.4,110,47 56,16,64,50,30,30 \
       56,56,64,70,30,20 -4,-4,4,30,30,20"
    ),
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn subgrids_share_tracks_with_nested_tables_like_chrome() {
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('grid.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('TRACKS ' + await run("getComputedStyle(document.getElementById('k')).gridTemplateColumns"));
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "grid.html",
      "<body style='margin:0;font:16px/20px Helvetica'><style>.g{display:grid}i{display:block;height:10px}</style>\
           <div class=w><div class=g id=p style='width:510px;grid-template-columns:auto auto auto'>\
           <div class=g id=s style='grid-column:1/-1;grid-template-columns:subgrid'><i id=a style='width:40px'></i>\
           <div id=t style='display:table'><i style='width:30px'></i></div><i id=b style='width:20px'></i></div>\
           <i id=x style='width:10px'></i></div></div>\
           <div class=w><div class=g id=q style='width:500px;grid-template-columns:auto 1fr 80px'><i id=c style='width:20px'></i>\
           <div class=g id=o style='grid-template-columns:auto auto'><div id=ot style='display:table'><i style='width:30px'></i></div>\
           <i id=oi style='width:50px'></i></div><i id=d></i></div></div>\
           <div class=w><div class=g id=r style='width:300px;grid-template-columns:100px 100px 100px'>\
           <div class=g id=m style='grid-column:1/4;max-width:120px;justify-self:start;grid-template-columns:subgrid'><i id=m1></i></div>\
           <div class=g id=k style='grid-column:1/-1;container-type:inline-size;grid-template-columns:subgrid'><i id=k1></i><i id=k2></i></div>\
           </div></div></body>",
    )],
  );
  let rects = rects(&text);
  let line = |prefix: &str| (text.lines()).find_map(|line| line.strip_prefix(prefix));
  assert_eq!(line("TRACKS "), Some("none"), "{text}");
  assert_eq!(
    [
      "a", "t", "b", "x", "o", "ot", "oi", "d", "m", "m1", "k1", "k2"
    ]
    .map(|id| rects[id].clone()),
    [
      "0,0,40,10",
      "180,0,170,10",
      "350,0,20,10",
      "0,10,10,10",
      "20,0,400,10",
      "20,0,190,10",
      "210,0,50,10",
      "420,0,80,10",
      "0,0,300,10",
      "0,0,100,10",
      "0,10,300,10",
      "0,20,300,10"
    ]
    .map(String::from),
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn boxes_in_grid_items_take_the_area_for_tables_flex_items_and_far_items_like_chrome() {
  // Tables and `display: table` boxes take 50% of the area, a flex item adds 10% of the area to its content, a
  // stretched table counts as `auto` for the tracks, and an item far below the window takes its area too, though
  // the box in it was far when the area came.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('grid.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "grid.html",
      "<body style='margin:0;font:16px/20px Helvetica'><style>.w{display:grid;width:600px;grid-template-columns:100px 1fr}\
           td{padding:0}table{border-spacing:0}i{display:block;width:20px;height:5px}</style>\
           <div class=w><div></div><div><table id=a style='width:50%'><tr><td>a</td></tr></table></div></div>\
           <div class=w><div></div><div><div id=b style='display:table;width:50%'>a</div></div></div>\
           <div class=w><div></div><div><div style='display:flex'><div id=c style='padding-left:10%'><i></i></div></div></div></div>\
           <div class=w style='grid-template-columns:repeat(3,1fr)'><div><table id=e style='width:stretch'><tr><td><i></i></td></tr></table></div><div></div><div></div></div>\
           <div style='height:3000px'></div>\
           <div class=w><div></div><div><pre id=d style='width:50%;margin:0;padding-left:5%'>p</pre></div></div></body>",
    )],
  );
  let rects = rects(&text);
  assert_eq!(
    ["a", "b", "c", "d", "e"].map(|id| &*rects[id]),
    [
      "100,0,250,20",
      "100,0,250,20",
      "100,0,70,5",
      "100,0,275,20",
      "0,0,200,5"
    ],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn an_early_forced_layout_leaves_empty_padded_inline_boxes_like_chrome() {
  // A page script reads geometry before the first frame. Like Chrome, the paragraph with an empty padded span is
  // one line tall after the frames.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('p.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "p.html",
      "<body style='margin:0;font:16px/20px Helvetica'><div class=w style='width:400px'>\
           <p id=p style='margin:0'><span style='padding:3px;border:1px solid'></span></p></div>\
           <script>document.querySelector('span').getBoundingClientRect()</script></body>",
    )],
  );
  assert_eq!(&*rects(&text)["p"], "0,0,400,20", "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn line_breaks_join_the_text_item_around_them_in_grid_and_flex_boxes_like_chrome() {
  // Like Chrome, a `<br>` and the text around it are one anonymous item, whatever `display` the `<br>` has. A `<br>`
  // between elements is an item of its own.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('br.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "br.html",
      "<body style='margin:0;font:16px/20px Helvetica'><style>.g{display:grid;width:300px}\
           .f{display:flex;width:300px;align-items:start}i{display:block;width:10px;height:10px}</style>\
           <div class='w g'>g<br>h<i id=a></i></div>\
           <div class='w f'>g<br>h<i id=b></i></div>\
           <div class='w g'><br>h<i id=c></i></div>\
           <div class='w g'><i></i><br><i id=d></i></div>\
           <div class='w g'>g<br style='display:block'>h<i id=e></i></div>\
           <div class='w g'>g<br><br>h<i id=f></i></div>\
           </body>",
    )],
  );
  let rects = rects(&text);
  assert_eq!(
    ["a", "b", "c", "d", "e", "f"].map(|id| &*rects[id]),
    [
      "0,40,10,10",
      "8.9,0,10,10",
      "0,40,10,10",
      "0,30,10,10",
      "0,40,10,10",
      "0,60,10,10"
    ],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn replaced_boxes_with_percent_widths_give_no_min_content_width_like_chrome() {
  // Like Chrome, an image with a percent width or max-width adds 0 to the min-content width of the box around it.
  // As a flex item, its automatic minimum is the smallest of its width, its maximum and its natural width.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('pct.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "pct.html",
      "<body style='margin:0;font:16px/20px Helvetica'><style>.g{display:grid;width:400px}\
           .f{display:flex}span{display:block;flex-shrink:0}</style><div class=w>\
           <div class=g style='grid-template-columns:1fr 1fr;width:600px'><div class=f>\
           <img id=a width=200 height=10 style='width:50%'><span style='width:250px'>x</span></div></div>\
           <div class=g style='grid-template-columns:min-content 1fr'><div class=f>\
           <img id=b width=200 height=10 style='max-width:50%'><span style='width:50px'>x</span></div><div>b</div></div>\
           <div class=g style='grid-template-columns:1fr 1fr'><div class=f>\
           <img id=c width=200 height=10 style='width:calc(50% + 10px)'><span style='width:250px'>x</span></div></div>\
           <div class=g style='grid-template-columns:min-content 1fr'><img id=d width=200 height=10 style='width:50%'>\
           <div>b</div></div>\
           <div style='float:left'><div class=f><img id=e width=200 height=10 style='width:50%'>\
           <span style='width:50px'>x</span></div></div></div>\
           </body>",
    )],
  );
  let rects = rects(&text);
  assert_eq!(
    ["a", "b", "c", "d", "e"].map(|id| &*rects[id]),
    [
      "0,0,150,10",
      "0,20,25,10",
      "0,40,135,10",
      "0,60,0,10",
      "0,80,125,10"
    ],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn runs_of_line_breaks_are_one_item_of_grid_and_flex_boxes_like_chrome() {
  // Like Chrome, `<br>` elements with no text between them make one anonymous item, also across a comment.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('br.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "br.html",
      "<body style='margin:0;font:16px/20px Helvetica'><style>.g{display:grid;grid-template-columns:100px 100px;width:300px}\
           .f{display:flex;width:300px}i{display:block;width:10px;height:10px}</style>\
           <div class='w g'><br><br><i id=a></i></div>\
           <div class='w f'><br><br><i id=b></i></div>\
           <div class='w f' style='flex-direction:column;gap:5px'><br><br><br><i id=c></i></div>\
           <div class='w g'><br><!-- x --><br><br><i id=d></i></div>\
           </body>",
    )],
  );
  let rects = rects(&text);
  assert_eq!(
    ["a", "b", "c", "d"].map(|id| &*rects[id]),
    ["100,0,10,10", "0,0,10,10", "0,65,10,10", "100,0,10,10"],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn stretched_grid_items_in_auto_rows_give_percent_heights_like_chrome() {
  // A 60px sibling sizes the auto row. Like Chrome, the stretched item is definite, so the percent heights of the
  // flex and grid boxes in it resolve against the row, and so do `min-height` and `stretch`.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('grid.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "grid.html",
      "<body style='margin:0;font:16px sans-serif'><style>.w{width:300px;display:grid;grid-template-columns:100px 100px}\
           .t{height:60px}.x{width:20px;height:50%}</style>\
           <div class=w><div><div class=x id=a style='display:flex'>x</div></div><div class=t></div></div>\
           <div class=w><div><div class=x id=b style='display:grid'>x</div></div><div class=t></div></div>\
           <div class=w><div><div class=x id=c style='display:flex;height:auto;min-height:50%'>x</div></div><div class=t></div></div>\
           <div class=w><div><div class=x id=d style='height:stretch'>x</div></div><div class=t></div></div>\
           <div class=w><div><span class=x id=e style='display:inline-block'>x</span></div><div class=t></div></div>\
           <div class=w style='font:16px/20px Helvetica'><div><span class=x id=f style='display:inline-block;height:200%'>x</span> y</div></div>\
           </body>",
    )],
  );
  let rects = rects(&text);
  assert_eq!(
    ["a", "b", "c", "d", "e", "f"].map(|id| &*rects[id]),
    [
      "0,0,20,30",
      "0,0,20,30",
      "0,0,20,30",
      "0,0,20,60",
      "0,0,20,30",
      "0,0,20,40"
    ],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn boxes_in_grid_items_take_percentages_of_the_laid_out_area_like_chrome() {
  // Lines from the end, line names, areas and column flow place the items, and `auto` columns size by content. The
  // boxes in an item take percentages, keyword sizes and container sizes of the area that layout gives the item,
  // also after the grid width changes.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('grid.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            await run("for (const grid of document.querySelectorAll('.w')) grid.style.width = '500px'");
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('NARROW ' + await rects());
            "#
    ),
    &[(
      "grid.html",
      "<body style='margin:0'><style>.w{width:600px;display:grid}.w i{display:block;height:5px}</style>\
             <div class=w style='grid-template-columns:100px 100px 300px'><div style='grid-column:1/-1'><i id=a style='margin-left:50%'></i></div></div>\
             <div class=w style='grid-template-columns:[a] 100px [b] 400px [c]'><div style='grid-column:b/c'><i id=b style='margin-left:50%'></i></div></div>\
             <div class=w style='grid-template-columns:100px 400px;grid-template-areas:\"x y\"'><div style='grid-area:y'><i id=c style='margin-left:50%'></i></div></div>\
             <div class=w style='grid-auto-flow:column;grid-template-rows:5px 5px;grid-template-columns:100px 400px'><i></i><i></i><div><i id=d style='margin-left:50%'></i></div></div>\
             <div class=w style='grid-template-columns:auto 1fr'><i style='width:100px'></i><div><i id=e style='width:fit-content;padding-left:10%'><i style='width:20px'></i></i>\
             <i id=f style='margin-left:20%'></i></div></div>\
             <div class=w style='grid-template-columns:auto 1fr'><i style='width:100px'></i><div style='container-type:inline-size'><i id=g style='width:50cqw'></i></div></div>\
             </body>",
    )],
  );
  let line = |prefix: &str| -> std::collections::HashMap<String, String> {
    let line = (text.lines()).find_map(|line| line.strip_prefix(prefix));
    serde_json::from_str(line.unwrap_or_else(|| panic!("{text}"))).unwrap()
  };
  for (prefix, expected) in [
    (
      "RECTS ",
      [
        "250,0,250,5",
        "300,0,200,5",
        "300,0,200,5",
        "300,0,200,5",
        "100,0,70,5",
        "200,5,400,5",
        "100,0,250,5",
      ],
    ),
    (
      "NARROW ",
      [
        "250,0,250,5",
        "300,0,200,5",
        "300,0,200,5",
        "300,0,200,5",
        "100,0,60,5",
        "180,5,320,5",
        "100,0,200,5",
      ],
    ),
  ] {
    let rects = line(prefix);
    let got = ["a", "b", "c", "d", "e", "f", "g"].map(|id| rects[id].clone());
    assert_eq!(got, expected, "{prefix}{text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn grid_items_measure_their_content_like_layout() {
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('grid.html');
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "grid.html",
      "<body style='margin:0;font:13px/1.45 sans-serif'><style>.w{width:300px}.g{display:grid;place-items:center;height:240px}\
             .c{display:flex;flex-direction:column;gap:12px;width:272px}.r{display:flex;align-items:baseline;margin:0}\
             .big{font:30px/1 serif}strong{font:26px/1 serif;font-variant-numeric:tabular-nums}\
             .t{display:inline-flex;align-items:center;gap:4px;font-size:13px;line-height:22px}\
             .h{display:inline-flex;align-items:center;gap:6px}.h>i{width:14px;height:14px}.h strong{font:inherit;font-variant-numeric:tabular-nums}</style>\
             <div class='w g'><div class=c id=a><i style='height:20px'></i><p class=r><span>Extras</span><span class=big>$35</span></p></div></div>\
             <div class=w><div class=c id=b><i style='height:20px'></i><p class=r><span>Extras</span><span class=big>$35</span></p></div></div>\
             <div class='w g'><div class=c id=c><p><strong>371</strong> stays</p></div></div>\
             <div class=w><div class=c id=d><p><strong>371</strong> stays</p></div></div>\
             <div class='w g'><div id=e style='font:14px/1.75 sans-serif;width:240px'>Compare <span class=t><svg width=14 height=14></svg>Long Fog</span> with \
             <span class=t><svg width=14 height=14></svg>Thaw</span> Why <span class=t><svg width=14 height=14></svg>Lightning Rods</span></div></div>\
             <div class=w><div id=f style='font:14px/1.75 sans-serif;width:240px'>Compare <span class=t><svg width=14 height=14></svg>Long Fog</span> with \
             <span class=t><svg width=14 height=14></svg>Thaw</span> Why <span class=t><svg width=14 height=14></svg>Lightning Rods</span></div></div>\
             <div class='w g' style='font:12.5px sans-serif'><div class=h><i id=i></i><span id=s>Wake up at<!-- --> <strong>12<!-- -->:<!-- -->30<!-- --> <!-- -->AM</strong></span></div></div>\
             </body>",
    )],
  );
  let rects = rects(&text);
  let field =
    |id: &str, index: usize| -> f32 { rects[id].split(',').nth(index).unwrap().parse().unwrap() };
  // The content height of a grid item is the height that layout gives its content, as in a block.
  assert_eq!(
    field("a", 3),
    field("b", 3),
    "baseline-aligned row: {rects:?}"
  );
  assert_eq!(
    field("c", 3),
    field("d", 3),
    "text with font features: {rects:?}"
  );
  // Layout snaps each baseline to a device pixel, which the measure can miss by a fraction.
  assert!(
    (field("e", 3) - field("f", 3)).abs() < 1. && field("f", 3) > 40.,
    "inline-flex boxes on the lines: {rects:?}"
  );
  // An inline-flex box sized by its content fits its text on one line.
  assert_eq!(field("i", 2), 14., "{rects:?}");
  assert!(field("s", 3) < 20., "{rects:?}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn margins_never_collapse_through_replaced_elements() {
  let cases = [
    ("canvas", "width=40 height=20", "</canvas>", "40,20"),
    ("canvas", "width=40 height=0", "</canvas>", "40,0"),
    ("video", "", "</video>", "300,150"),
    ("iframe", "style='border:0'", "</iframe>", "300,150"),
    (
      "svg",
      "width=40 height=20 style='overflow:visible'",
      "</svg>",
      "40,20",
    ),
    ("input", "style='padding:0;border:0'", "", ""),
    ("select", "style='padding:0;border:0'", "</select>", ""),
    (
      "canvas",
      "width=40 height=20",
      "<p style='margin:30px 0'>fallback</p></canvas>",
      "40,20",
    ),
  ];
  let mut page = String::from(
    "<body style='margin:0'><style>.w{display:flow-root;width:400px}.w *{display:block}\
         .n{margin-top:10px;height:5px}</style>",
  );
  for (index, (tag, attrs, close, _)) in cases.iter().enumerate() {
    page.push_str(&format!(
            "<div class=w><div><div><{tag} id=e{index} {attrs}>{close}<div class=n id=n{index}></div></div></div></div>"
        ));
  }
  page.push_str("</body>");
  let text = run_hidden(
    &format!("{RECTS} await load('margins.html'); console.log('RECTS ' + await rects());"),
    &[("margins.html", &page)],
  );
  let rects = rects(&text);
  for (index, (tag, _, _, size)) in cases.iter().enumerate() {
    let rect: Vec<f32> = rects[&format!("e{index}")]
      .split(',')
      .map(|value| value.parse().unwrap())
      .collect();
    let next: f32 = rects[&format!("n{index}")]
      .split(',')
      .nth(1)
      .unwrap()
      .parse()
      .unwrap();
    assert_eq!(rect[1], 0., "{tag} {index} stays at the top: {text}");
    assert_eq!(
      next,
      rect[3] + 10.,
      "{tag} {index} keeps the next margin below it: {text}"
    );
    if !size.is_empty() {
      assert_eq!(
        format!("{},{}", rect[2], rect[3]),
        *size,
        "{tag} {index}: {text}"
      );
    }
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn positioned_boxes_change_without_moving_the_grid_around_them() {
  let page = r#"<style>
        body { margin: 0; font: 16px monospace; }
        #g { display: grid; grid-template-columns: auto 1fr; width: 300px; }
        #a { position: relative; }
        #abs { position: absolute; left: 0; top: 0; width: 10px; height: 10px; background: red; }
        #row { position: relative; height: 20px; --p: 0; }
        #row::after { content: ""; position: absolute; left: 0; top: 0; height: 20px; width: calc(200px * var(--p)); background: rgb(0, 0, 255); }
        </style>
        <div id="g"><div id="a"><span id="abs"></span>XX</div><div id="b">Y</div></div>
        <div id="row"></div>"#;
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            await load('grid.html');
            const left = () => run("document.getElementById('b').getBoundingClientRect().left");
            const start = await left();
            await step('positioned', () => run("document.getElementById('abs').style.width = '120px'"));
            console.log('POSITIONED ' + (await left() === start));
            await step('both', () => run("document.getElementById('abs').style.width = '60px'; document.getElementById('a').lastChild.data = 'XXXXXX'"));
            console.log('GROWN ' + (await left() > start));
            const y = await run("Math.round(document.getElementById('row').getBoundingClientRect().top) + 10");
            await step('half', () => run("document.getElementById('row').style.setProperty('--p', '0.5')"));
            console.log('HALF ' + await pixel(50, y) + ' ' + await pixel(150, y));
            await step('full', () => run("document.getElementById('row').style.setProperty('--p', '1')"));
            console.log('FULL ' + await pixel(150, y));
            "#
    ),
    &[("grid.html", page)],
  );
  let line = |name: &str| {
    let prefix = format!("{name} ");
    text
      .lines()
      .find_map(|line| line.strip_prefix(&prefix))
      .unwrap_or_else(|| panic!("{text}"))
      .to_owned()
  };
  assert_eq!(
    line("POSITIONED"),
    "true",
    "an absolutely positioned box leaves the grid"
  );
  assert_eq!(
    line("GROWN"),
    "true",
    "a grid item that grows moves the next column"
  );
  // Bitmaps are BGRA.
  assert_eq!(
    line("HALF"),
    "255,0,0 255,255,255",
    "the pseudo-element is half as wide"
  );
  assert_eq!(
    line("FULL"),
    "255,0,0",
    "the pseudo-element grows with its property"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn fixed_floats_lay_out_their_content_alone() {
  run_hidden(
    r#"
        const expect = async (step, code, value) => {
            const got = await run(code);
            if (got !== value) fail(step + ': ' + got + ' instead of ' + value);
        };
        const rect = id => `(r => [r.x, r.y, r.width, r.height].map(Math.round).join())(document.getElementById('${id}').getBoundingClientRect())`;
        await load('floats.html');
        await win.webContents.capturePage();
        await expect('first', rect('i') + " + ' ' + " + rect('x'), '0,0,20,10 135,0,20,20');
        await run("document.getElementById('i').style.width = '60px'");
        await win.webContents.capturePage();
        await expect('inside', rect('i') + " + ' ' + " + rect('x'), '0,0,60,10 135,0,20,20');
        await run("document.getElementById('t').textContent = 'a much longer text'");
        await win.webContents.capturePage();
        await expect('text', rect('x'), '135,0,20,20');
        await run("document.getElementById('f').style.width = '200px'");
        await win.webContents.capturePage();
        await expect('outside', rect('x'), '235,0,20,20');
        "#,
    &[(
      "floats.html",
      "<body style='margin:0;font:16px/20px Helvetica;width:300px'>\
             <div id=f style='float:left;width:100px;height:40px;overflow:hidden'><div id=i style='width:20px;height:10px'></div>\
             <span id=t>text</span></div><div id=n>next <span id=x style='display:inline-block;width:20px;height:20px'></span></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn mixed_baselines_size_wrapped_and_single_flex_lines_like_chrome() {
  let cells = "<i style='align-self:last baseline'>a<br>b</i><b style='align-self:last baseline'>C</b><u></u><i style='align-self:first baseline'>q<br>r</i><b style='align-self:baseline'>C</b>";
  let (text, rects) = picture_rects(
    "baselines.html",
    &format!(
      "<style>body{{margin:0;font:13px/1.3 Helvetica}}.w{{display:grid}}.row{{display:flex;border:1px solid}}i{{display:block;min-height:14px}}b{{display:block;font-size:24px;font-weight:400}}u{{display:block;height:40px;width:20px}}</style>\
        <div class=w><div class=row id=a style='width:250px'>{cells}</div></div><div class=w><div class=row id=b style='flex-wrap:wrap;width:52px'>{cells}</div></div>"
    ),
  );
  assert_eq!(rects["a"], "0,0,252,46.8", "{text}");
  assert_eq!(rects["b"], "0,0,54,73.2", "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn percent_sized_images_keep_their_natural_size_out_of_scroll_extents() {
  let text = run_hidden(
    r#"
      await load('image.html');
      console.log('EXTENTS ' + await run(`[240, 160].map(width => {
        const img = document.querySelector('img');
        img.parentElement.style.width = width + 'px';
        const rect = img.getBoundingClientRect();
        return [rect.width, rect.height, document.documentElement.scrollHeight].join('/');
      }).join(',')`));
    "#,
    &[(
      "image.html",
      "<body style='margin:0'><div style='height:310px'></div><div style='display:flex;width:240px'>\
       <img width=200 height=100 style='width:50%;height:auto'><div style='flex:1'>x</div></div>",
    )],
  );
  assert!(text.contains("EXTENTS 120/60/370,80/40/350"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn calc_size_image_widths_follow_their_units_on_resize() {
  let text = run_hidden(
    r#"
      await load('images.html');
      for (const [width, height] of [[800, 600], [400, 300]]) {
        win.setContentSize(width, height);
        while (await run('innerWidth') !== width) await win.webContents.capturePage();
        await win.webContents.capturePage();
        console.log('WIDTHS ' + width + ' ' + await run("Array.from(document.images, image => image.getBoundingClientRect().width).join()"));
      }
    "#,
    &[(
      "images.html",
      "<!doctype html><body style='margin:0'><div style='width:200px'>\
       <img width=40 height=20 style='width:calc-size(auto,size * 2)'>\
       <img width=40 height=20 style='width:calc-size(auto,size + 10cqw + 10cqh)'>\
       <img width=40 height=20 style='width:calc-size(auto,size + 10vw)'></div>",
    )],
  );
  assert!(text.contains("WIDTHS 800 80,180,120"), "{text}");
  assert!(text.contains("WIDTHS 400 80,110,80"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn image_width_keywords_use_the_natural_size_and_definite_height_like_chrome() {
  let (text, rects) = picture_rects(
    "images.html",
    "<body style='margin:0'><style>.w{width:320px;line-height:0}</style>\
     <div class=w><img id=a width=40 height=20 style='width:calc-size(auto,size * 2)'><img id=b width=40 height=20 style='max-width:min-content'></div>\
     <div class=w><img id=c src='PICTURE' height=20 style='width:calc-size(auto,size * 2)'><img id=d src='PICTURE' style='height:20px;width:10px;min-width:max-content'></div>\
     <div class=w><img id=e width=40 height=20 style='zoom:2;width:100px;max-width:min-content'></div></body>",
  );
  for (id, size) in [
    ("a", "80,20"),
    ("b", "40,20"),
    ("c", "50,20"),
    ("d", "25,20"),
    ("e", "80,40"),
  ] {
    assert!(rects[id].ends_with(&format!(",{size}")), "{id}: {text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn replaced_elements_and_controls_keep_their_natural_size_as_blocks() {
  let (text, rects) = picture_rects(
    "blocks.html",
    "<body style='margin:0'><style>.w{display:flow-root;width:300px}.w>*{display:block}</style>\
         <div class=w><img id=i0></div><div class=w><img id=i1 height=40></div>\
         <div class=w><img id=i2 src='PICTURE' style='height:20px;padding:5px'></div>\
         <div class=w><button id=b0></button></div><div class=w><object id=o0></object></div>\
         <div class=w><object id=o1 style='padding:5px'></object></div><div class=w><iframe id=f0></iframe></div>\
         <div class=w><video id=v0 style='height:50px'></video></div>\
         <div class=w><canvas id=c0 width=200 height=100 style='height:50px;padding:10px'></canvas></div>\
         <div class=w><canvas id=c1 width=200 height=100 style='height:50px;padding:10px;box-sizing:border-box'></canvas></div>\
         <div class=w><canvas id=c2 width=200 height=100 style='height:50px;padding:5px;border:5px solid'></canvas></div>\
         <div class=w><input id=k0 type=checkbox></div><div class=w><audio id=a0 controls></audio></div>\
         <div class=w><audio id=a1></audio></div><div class=w><embed id=e0></div>\
         <div class=w dir=rtl><canvas id=r0 width=40 height=20></canvas></div>\
         <div class=w><canvas id=m0 width=40 height=20 style='margin:0 auto'></canvas></div>\
         <div class=w><img id=t0 src='missing.png' width=800 height=600 style='max-width:100%;height:auto'></div></body>",
  );
  for (id, rect) in [
    ("i0", "0,0,0,0"),
    ("i1", "0,0,0,40"),
    ("i2", "0,0,35,30"),
    ("b0", "0,0,16,6"),
    ("o0", "0,0,300,150"),
    ("o1", "0,0,310,160"),
    ("f0", "0,0,304,154"),
    ("v0", "0,0,300,50"),
    ("c0", "0,0,120,70"),
    ("c1", "0,0,80,50"),
    ("c2", "0,0,120,70"),
    ("k0", "4,3,13,13"),
    ("a0", "0,0,300,54"),
    ("r0", "260,0,40,20"),
    ("m0", "130,0,40,20"),
    ("t0", "0,0,300,225"),
  ] {
    assert_eq!(rects[id], rect, "{id}, as in Chrome: {text}");
  }
  for id in ["a1", "e0"] {
    assert!(rects[id].ends_with(",0,0"), "{id} has no box: {text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn negative_empty_and_container_margins_collapse_like_chrome() {
  let (text, rects) = picture_rects(
    "collapse.html",
    "<body style='margin:0;font:16px/20px Helvetica'><style>.w{width:600px}</style>\
         <div class=w><div id=a style='overflow:hidden'><div style='height:20px;margin-bottom:20px'></div>\
         <div style='margin:-30px 0 5px'></div></div></div>\
         <div class=w><div id=b style='overflow:hidden'><div style='height:20px'></div>\
         <div style='margin:10px 0;height:0'></div><div id=b2 style='margin:10px 0;min-height:1px'></div></div></div>\
         <div class=w><div style='height:20px'></div><div id=c style='container-type:inline-size;width:400px'>\
         <div id=c2 style='height:10px;margin-top:2cqi'></div></div></div></body>",
  );
  for (id, [y, height]) in [
    ("a", [0., 10.]),
    ("b", [0., 41.]),
    ("b2", [30., 1.]),
    ("c", [20., 18.]),
    ("c2", [28., 10.]),
  ] {
    let at: Vec<f32> = rects[id].split(',').map(|v| v.parse().unwrap()).collect();
    assert!(
      at[1] == y && at[3] == height,
      "{id} at y {y} with height {height}, as in Chrome: {text}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn margins_follow_contents_slots_and_overflow_like_chrome() {
  run_hidden(
    r#"
      await load('parents.html');
      const check = async (change, read, expected) => {
        const immediate = await run(change + ';' + read);
        await win.webContents.capturePage();
        const painted = await run(read);
        if (immediate !== expected || painted !== expected) fail(change + ' gave ' + [immediate, painted]);
      };
      const flattened = "document.querySelector('section').offsetHeight";
      for (const display of ['block', 'contents', 'block']) {
        await check("wrapper.style.display = '" + display + "'", flattened, 60);
      }
      const slotted = "[para.getBoundingClientRect().top - item.getBoundingClientRect().top, item.offsetHeight].join()";
      for (const [slot, expected] of [['normal', '0,20'], ['flex', '16,52'], ['grid', '16,52'], ['normal', '0,20']]) {
        await check("item.slot = '" + slot + "'", slotted, expected);
      }
      for (const [overflow, height] of [['visible', 20], ['clip', 20], ['hidden', 52]]) {
        await check("document.querySelector('article').style.overflow = '" + overflow + "'", "document.querySelector('article').offsetHeight", height);
      }
    "#,
    &[(
      "parents.html",
      r#"<!doctype html><style>body{margin:0}section{display:flow-root}header,footer{height:4px}p{height:20px;margin:16px 0}</style>
        <section><header></header><article><div id=w><p></p></div></article><footer></footer></section>
        <div id=host><article slot=normal><p></p></article></div>
        <script>
        globalThis.wrapper=document.getElementById('w');
        const host=document.getElementById('host');
        globalThis.item=host.firstElementChild;
        globalThis.para=item.firstElementChild;
        host.attachShadow({mode:'open'}).innerHTML='<div><slot name="normal"></slot></div><div style="display:flex"><slot name="flex"></slot></div><div style="display:grid"><slot name="grid"></slot></div>';
        </script>"#,
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_sized_max_heights_pass_the_last_margin_unless_they_cut_like_chrome() {
  let boxes = [
    "max-height:calc-size(max-content, size)",
    "max-height:calc-size(fit-content, size * 2)",
    "max-height:calc-size(calc-size(max-content, size), size)",
    "max-height:calc-size(max-content, size - 5px)",
    "max-height:calc-size(max-content, 5px)",
    "max-height:max-content",
  ];
  let page = boxes
    .iter()
    .enumerate()
    .map(|(n, style)| {
      format!("<div class=w><div id=a{n} style='{style}'><i></i></div><b id=b{n}></b></div>")
    })
    .collect::<String>();
  let (text, rects) = picture_rects(
    "max.html",
    &format!(
      "<body style='margin:0'><style>.w{{display:flow-root}}i{{display:block;height:20px;margin-bottom:12px}}\
             b{{display:block;height:2px}}</style>{page}</body>"
    ),
  );
  for (n, [height, gap]) in [
    [20., 12.],
    [20., 12.],
    [20., 12.],
    [15., 0.],
    [5., 0.],
    [20., 12.],
  ]
  .into_iter()
  .enumerate()
  {
    let [a, b] = [format!("a{n}"), format!("b{n}")].map(|id| {
      rects[&id]
        .split(',')
        .map(|v| v.parse::<f32>().unwrap())
        .collect::<Vec<_>>()
    });
    assert!(
      a[3] == height && b[1] - a[1] - a[3] == gap,
      "{} has height {height} and the margin {gap} below it, as in Chrome: {text}",
      boxes[n]
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn bounded_heights_pass_the_last_margin_only_at_the_content_height_like_chrome() {
  let boxes = [
    ("max-height:10px", 10., 0.),
    ("max-height:calc-size(100px, size)", 20., 12.),
    ("max-height:calc-size(any, 50px)", 20., 12.),
    ("max-height:20px", 20., 12.),
    ("min-height:5px", 20., 12.),
    ("min-height:30px", 30., 0.),
    ("max-height:30px;min-height:28px", 28., 0.),
    ("height:5px;min-height:max-content", 20., 0.),
    ("height:60px;max-height:max-content", 20., 0.),
  ];
  let page = boxes
    .iter()
    .enumerate()
    .map(|(n, (style, ..))| {
      format!("<div class=w><div id=a{n} style='{style}'><i></i></div><b id=b{n}></b></div>")
    })
    .collect::<String>();
  let (text, rects) = picture_rects(
    "bounded.html",
    &format!(
      "<body style='margin:0'><style>.w{{display:flow-root}}i{{display:block;height:20px;margin-bottom:12px}}\
             b{{display:block;height:2px}}</style>{page}</body>"
    ),
  );
  for (n, (style, height, gap)) in boxes.into_iter().enumerate() {
    let [a, b] = [format!("a{n}"), format!("b{n}")].map(|id| {
      rects[&id]
        .split(',')
        .map(|v| v.parse::<f32>().unwrap())
        .collect::<Vec<_>>()
    });
    assert!(
      a[3] == height && b[1] - a[1] - a[3] == gap,
      "{style} has height {height} and the margin {gap} below it, as in Chrome: {text}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn a_bounded_end_that_moves_a_scroll_bar_settles_like_chrome() {
  let text = "x".repeat(100);
  run_hidden(
    r#"
        await load('page.html');
        const expected = '40,' + await run('innerHeight') + ',300';
        const state = "[document.getElementById('x').getBoundingClientRect().height, document.documentElement.scrollHeight, document.documentElement.clientWidth].join()";
        for (let i = 0; i < 6; i++) {
          await win.webContents.capturePage();
          const actual = await run(state);
          if (actual !== expected) fail('capture ' + i + ': ' + actual + ' instead of ' + expected);
        }
        "#,
    &[(
      "page.html",
      &format!(
        "<!doctype html><style>::-webkit-scrollbar{{width:100px}}body{{margin:0;font:13px/20px monospace}}#x{{max-height:40px}}</style>\
                 <div style='height:200px'></div><div id=x><div style='margin-bottom:100px;word-break:break-all'>{text}</div></div>"
      ),
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn empty_border_boxes_leave_the_scroll_range_unchanged_like_chrome() {
  run_hidden(
    r#"await load('empty.html');
       const sizes = await run(`(() => {
         const pane = document.querySelector('section'), child = pane.firstElementChild;
         return ['0px', '5px'].flatMap(width => ['0px', '5px'].map(height => {
           Object.assign(child.style, {width, height});
           return [pane.scrollWidth, pane.scrollHeight];
         }));
       })()`);
       if (JSON.stringify(sizes) !== '[[100,100],[100,100],[100,100],[185,185]]') fail(JSON.stringify(sizes));"#,
    &[(
      "empty.html",
      "<!doctype html><style>section{overflow:auto;width:100px;height:100px}i{display:block;position:relative;left:180px;top:180px}</style><section><i></i></section>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn hidden_table_rows_and_cells_leave_the_width_of_their_rows() {
  let text = run_hidden(
    r#"await load('rows.html');
        await win.webContents.capturePage();
        const widths = "[...document.querySelectorAll('tbody, tr')].map(e => e.getBoundingClientRect().width).join()";
        const now = await run("document.getElementById('w').hidden = true; document.getElementById('c').style.display = 'none';\
          document.querySelector('tbody').append(document.querySelector('tr').cloneNode(true)); " + widths);
        await win.webContents.capturePage();
        console.log('WIDTHS ' + now + ' ' + await run(widths));
        "#,
    &[(
      "rows.html",
      "<body style='margin:0'><style>table{border-spacing:0}td{padding:0;width:20px;height:10px}</style>\
             <table><tbody><tr><td></td><td></td></tr><tr id=w><td></td><td style='width:100px'></td></tr>\
             <tr><td></td><td></td></tr></tbody></table>\
             <table><tbody><tr><td></td><td id=c style='width:100px'></td></tr><tr><td></td><td></td></tr></tbody></table></body>",
    )],
  );
  let widths = "40,40,0,40,40,40,40,40";
  assert!(
    text.contains(&format!("WIDTHS {widths} {widths}")),
    "like Chrome, rows and groups span only the cells that show: {text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn top_and_bottom_boxes_and_hanging_spaces_align_like_chrome() {
  let (text, rects) = picture_rects(
    "edges.html",
    "<body style='margin:0;font:16px/18px sans-serif'><style>.w{width:300px}.ib{display:inline-block}\
         .x{display:inline-block;width:20px;height:5px}.t{vertical-align:top}.b{vertical-align:bottom}</style>\
         <div class=w><span id=m0 class='x t' style='height:6px'></span><small>small</small><span class=x style='height:30px'></span></div>\
         <div class=w>text <span id=m1 class='x b' style='height:40px'></span> more <span id=m2 class=x></span></div>\
         <div class=w><span class='x b' style='height:40px'></span><span id=f0 class=x></span></div>\
         <div class=w><span class='x t' style='height:30px'></span><span class='x b' style='height:40px'></span><span id=f1 class=x></span></div>\
         <div class=w><span class='x b' style='height:40px'></span><span class='x t' style='height:50px'></span><span id=f2 class=x></span></div>\
         <div class=w style='width:60px'><span class=x style='width:50px'></span> <span class='x b' style='height:40px'></span> <span id=f3 class=x></span></div>\
         <div class=w style='width:110px;text-align:center'><span id=h0 class=ib style='width:100px'>x</span> <span class=ib>b</span></div>\
         <div class=w style='width:110px;text-align:right'><span id=h1 class=ib style='width:100px'>x</span> <span class=ib>b</span></div></body>",
  );
  for (id, [x, y]) in [
    ("m0", [0., 0.]),
    ("m1", [30.23, 0.]),
    ("m2", [95.58, 31.5]),
    ("f0", [20., 31.5]),
    ("f1", [40., 31.5]),
    ("f2", [40., 9.5]),
    ("f3", [24.45, 49.5]),
    ("h0", [5., 0.]),
    ("h1", [10., 0.]),
  ] {
    let at: Vec<f32> = rects[id].split(',').map(|v| v.parse().unwrap()).collect();
    assert!(
      (at[0] - x).abs() < 0.05 && at[1] == y,
      "{id} at {x},{y}, as in Chrome: {text}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn root_percent_heights_take_the_viewport_like_chrome() {
  let text = run_hidden(
    r#"await load('page.html');
        const sizes = () => run("(([m, f], page) => [m.height, f.y, page.scrollHeight].map(value => value - innerHeight).join())(['m', 'f'].map(id => document.getElementById(id).getBoundingClientRect()), document.documentElement)");
        console.log('SHELL ' + await sizes());
        const before = await run('innerHeight');
        win.setContentSize(400, 200);
        while (await run('innerHeight') === before) await win.webContents.capturePage();
        await win.webContents.capturePage();
        console.log('SMALL ' + await sizes());
        await run("document.documentElement.style.height = 'calc(50% + 20px)'");
        await win.webContents.capturePage();
        console.log('CALC ' + await run("document.body.getBoundingClientRect().height - innerHeight / 2"));"#,
    &[(
      "page.html",
      "<!doctype html><style>html,body{height:100%}body{margin:0;display:flex;flex-direction:column}\
             #m{flex:1;overflow:auto}#f{height:40px}</style><body><div id=m><div style='height:900px'></div></div><div id=f></div></body>",
    )],
  );
  for line in ["SHELL -40,-40,0", "SMALL -40,-40,0", "CALC 20"] {
    assert!(text.contains(line), "{line}, as in Chrome: {text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn relative_percent_offsets_need_a_definite_height_like_chrome() {
  let (text, rects) = picture_rects(
    "relative.html",
    "<!doctype html><body style='margin:0;font:12px/20px Helvetica'><div class=w style='width:400px'>\
         <div id=auto style='padding:1px;position:relative;top:10%'>a</div>\
         <div style='height:200px'><div id=fixed style='position:relative;top:10%;height:10px'></div></div>\
         <div><div id=bottom style='position:relative;bottom:10%;height:10px'></div></div>\
         <div style='display:flex;height:100px'><div id=item style='position:relative;top:10%'>e</div></div>\
         <div style='display:flex'><div id=row style='position:relative;top:calc(10% + 3px)'>f</div><div style='height:100px;width:5px'></div></div></div></body>",
  );
  for (id, rect) in [
    ("auto", "0,0,400,22"),
    ("fixed", "0,42,400,10"),
    ("bottom", "0,222,400,10"),
    ("item", "0,242,6.68,100"),
    ("row", "0,332,3.34,100"),
  ] {
    assert_eq!(rects[id], rect, "{id}, as in Chrome: {text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn controls_take_percent_widths_and_list_rows_like_chrome() {
  let (text, rects) = picture_rects(
    "controls.html",
    "<body style='margin:0;font:14px/1.45 Helvetica'><style>.w{width:200px}</style>\
         <div class=w><input id=p0 style='width:100%;box-sizing:border-box'></div>\
         <div class=w><input id=p1 style='width:calc(100% - 20px);box-sizing:border-box'></div>\
         <div class=w><select id=p2 style='width:100%'><option>x</option></select></div>\
         <div class=w><button id=p3 style='width:50%'>b</button></div>\
         <fieldset class=w><input id=p4 style='width:100%;box-sizing:border-box'></fieldset>\
         <div class=w><select id=l0 size=2 style='font:inherit;padding:0;border:1px solid'><option id=o0>a</option><option>b</option></select></div></body>",
  );
  let at = |id: &str, index: usize| {
    rects[id]
      .split(',')
      .nth(index)
      .unwrap()
      .parse::<f32>()
      .unwrap()
  };
  for (id, width) in [
    ("p0", 200.),
    ("p1", 180.),
    ("p2", 200.),
    ("p3", 100.),
    ("p4", 200.),
  ] {
    assert_eq!(at(id, 2), width, "{id}, as in Chrome: {text}");
  }
  assert!(
    (at("o0", 3) - 17.8).abs() < 0.05,
    "options keep line-height: normal: {text}"
  );
  assert!(
    (at("l0", 3) - 37.59).abs() < 0.05,
    "two rows of options: {text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn grids_align_a_lone_pseudo_element_item_like_chrome() {
  let text = run_hidden(
    r#"await load('page.html');
        await win.webContents.capturePage();
        const image = await win.webContents.capturePage({ x: 0, y: 0, width: 32, height: 32 });
        const size = image.getSize(), bitmap = image.toBitmap(), scale = size.width / 32;
        const at = (x, y) => (Math.round(y * scale) * size.width + Math.round(x * scale)) * 4;
        const red = (x, y) => bitmap[at(x, y) + 2] > 200 && bitmap[at(x, y) + 1] < 50;
        console.log('DOTS ' + [red(15, 15), red(2, 2)].join());"#,
    &[(
      "page.html",
      "<body style='margin:0'><style>span{display:grid;place-items:center;width:30px;height:30px}\
             span::after{content:'';width:10px;height:10px;background:#f00}</style><span></span></body>",
    )],
  );
  assert!(text.contains("DOTS true,false"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn first_scripts_and_offsets_read_layout_like_chrome() {
  run_hidden(
    r#"
        await load('a.html');
        const early = await run('JSON.stringify(early)');
        if (early !== '[100,"100px","95px","rgb(1, 0, 0)"]') fail('first script: ' + early);
        const late = await run(`JSON.stringify((() => {
            const t = document.getElementById('t'), k = document.getElementById('k');
            return [t.offsetWidth, t.offsetHeight, t.clientWidth, t.offsetLeft, t.offsetTop, k.offsetLeft, k.offsetTop, document.elementsFromPoint(390, 200).at(-1)?.localName, visualViewport.width === innerWidth];
        })())`);
        if (late !== '[60,30,60,10,60,0,30,"html",true]') fail('offsets: ' + late);
        "#,
    &[(
      "a.html",
      "<style>.q{container-type:inline-size;width:300px} @container (min-width: 200px) { #c { color: rgb(1, 0, 0) } }</style>\
             <body style='margin:0'><div id=o style='overflow:auto;width:100px;height:50px;position:relative'><div style='height:200px;padding-top:30px'><div id=k style='height:10px'></div></div></div>\
             <div id=t style='width:60px;height:30px;margin:10px;transform:rotate(30deg) scale(2)'></div>\
             <div style='width:200px;position:relative'><div id=a style='position:absolute;width:50%;right:5px'></div></div><div class=q><i id=c>c</i></div>\
             <script>const a = document.getElementById('a'); globalThis.early = [a.getBoundingClientRect().width, getComputedStyle(a).width, getComputedStyle(a).left, getComputedStyle(document.getElementById('c')).color]; document.getElementById('o').scrollTop = 20;</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn style_queries_follow_custom_properties_like_chrome() {
  run_hidden(
    r#"
        await load('a.html');
        const read = () => run(`JSON.stringify([getComputedStyle(document.getElementById('l')).backgroundColor, getComputedStyle(document.getElementById('p'), '::before').color])`);
        const first = await read();
        if (first !== '["rgba(0, 0, 0, 0)","rgb(0, 128, 0)"]') fail('first: ' + first);
        await run(`document.getElementById('pl').style.setProperty('--late', 'on'); document.getElementById('p').style.setProperty('--p', '2')`);
        await win.webContents.capturePage(); await win.webContents.capturePage();
        const after = await read();
        if (after !== '["rgb(255, 0, 0)","rgb(0, 0, 0)"]') fail('after: ' + after);
        "#,
    &[(
      "a.html",
      "<style>@container style(--late: on) { #l { background: rgb(255, 0, 0) } } #p { --p: 1 } #p::before { content: 'x' } @container style(--p: 1) { #p::before { color: rgb(0, 128, 0) } }</style>\
             <body style='margin:0'><div id=pl><div id=l>l</div></div><div id=p>p</div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn container_units_follow_the_container_axes_like_chrome() {
  run_hidden(
    r#"
        await load('a.html');
        // Block-axis units of an inline-size container use the viewport, which is 10vh here.
        const out = await run(`JSON.stringify(['u1', 'u2'].map(id => { const u = document.getElementById(id), s = getComputedStyle(u), r = u.getBoundingClientRect(); return [Math.round(r.width), Math.round(r.height), s.marginLeft, s.marginTop, s.paddingLeft, s.paddingRight].join(' '); }).concat(String(innerHeight / 10)))`);
        const [u1, u2, h] = JSON.parse(out), min = Math.min(30, h), max = Math.max(30, h);
        if (u1 !== [Math.round(30 + min + max), Math.round(h), '30px', h + 'px', min + 'px', max + 'px'].join(' ') || u2 !== '50 10 20px 10px 10px 20px') fail('container units: ' + out);
        "#,
    &[(
      "a.html",
      "<style>.u{width:10cqw;height:10cqh;margin-left:10cqi;margin-top:10cqb;padding-left:10cqmin;padding-right:10cqmax}</style>\
             <body style='margin:0'><div style='container-type:inline-size;width:300px;height:50px'><div class=u id=u1></div></div>\
             <div style='container-type:size;width:200px;height:100px'><div class=u id=u2></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn pseudo_elements_size_and_place_like_chrome() {
  let (text, rects) = picture_rects(
    "pseudo.html",
    "<body style='margin:0;font:16px Helvetica'><style>.w{width:200px}.f{display:flex;height:20px}\
         #a::before{content:'12';flex:none;width:36px;padding-right:14px}\
         #b::before{content:'12';flex:none;width:5ch;padding-right:2ch}\
         #c::before{content:'12';display:inline-block;width:36px;padding-right:14px}\
         #d::before{content:'';flex:1}#e::before{content:'x';margin-left:auto}#f::before{content:'x';order:2}\
         #g{display:grid;place-items:center;width:40px;height:40px}\
         #g::after{content:'';width:10px;height:10px;background:rgb(0,128,0)}\
         #h::before{content:'x';display:block;width:50px}\
         #i::before{content:'';display:inline-block;width:10px;height:10px;vertical-align:-4px}</style>\
         <div class='w f' id=a><span id=a1>a</span></div>\
         <div class='w f' style='font:12px Menlo' id=b><span id=b1>b</span></div>\
         <div class=w id=c><span id=c1>c</span></div>\
         <div class='w f' id=d><span id=d1>d</span></div><div class='w f' id=e><span id=e1>e</span></div>\
         <div class='w f' id=f><span id=f1>f</span></div><div class=w><div id=g></div></div>\
         <div class=w id=h><span id=h1>h</span></div>\
         <div class=w id=i style='line-height:20px'><span id=i1>i</span></div></body>",
  );
  let at = |id: &str, index: usize| {
    rects[id]
      .split(',')
      .nth(index)
      .unwrap()
      .parse::<f32>()
      .unwrap()
  };
  for (id, x, why) in [
    ("a1", 50., "padding adds to a content-box width"),
    (
      "b1",
      50.56,
      "`ch` is the advance of `0` in the pseudo-element's font",
    ),
    ("c1", 50., "an inline-block takes its padding too"),
    ("d1", 191.1, "`flex: 1` grows"),
    ("e1", 191.1, "an auto margin takes the free space"),
    ("f1", 0., "`order` moves the pseudo-element after the span"),
  ] {
    assert!(
      (at(id, 0) - x).abs() < 0.3,
      "{id}: {why}, as in Chrome: {text}"
    );
  }
  assert_eq!(at("h1", 1), 18.5, "a block takes its own line: {text}");
  assert_eq!(
    [at("i1", 1), at("i1", 3)],
    [0.5, 18.5],
    "a lowered box keeps the line of 20px: {text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn lone_pseudo_elements_take_the_grid_alignment_like_chrome() {
  run_hidden(
    r#"
        const pixel = async (x, y) => [...(await win.webContents.capturePage({ x, y, width: 1, height: 1 })).toBitmap().subarray(0, 3)].reverse().join();
        await load('dot.html');
        const [center, corner] = [await pixel(20, 20), await pixel(2, 2)];
        if (center !== '0,128,0' || corner !== '255,255,255') fail('dot: ' + center + ' ' + corner);
        "#,
    &[(
      "dot.html",
      "<body style='margin:0;background:white'><style>\
             #g{display:grid;place-items:center;width:40px;height:40px}\
             #g::after{content:'';width:10px;height:10px;background:rgb(0,128,0)}</style><div id=g></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn grid_rows_collapse_the_margins_of_block_content_like_chrome() {
  let (text, rects) = picture_rects(
    "margins.html",
    "<body style='margin:0'><style>.w{display:grid;grid-template-columns:100px 100px 100px;align-items:start}\
         .h{height:10px}</style><div class=w>\
         <div id=m0><div class=h style='margin:20px 0'></div><div class=h style='margin:30px 0'></div><div class=h style='margin-top:-10px'></div></div>\
         <div id=m1><div style='margin-top:20px'><div class=h style='margin-top:30px'></div></div><div style='margin:10px 0'></div><div class=h style='margin:15px 0'></div></div>\
         <div id=m2><div style='padding:1px'><div class=h style='margin:20px 0'></div></div></div></div></body>",
  );
  assert_eq!(rects["m0"], "0,0,100,100", "{text}");
  assert_eq!(rects["m1"], "100,0,100,80", "{text}");
  assert_eq!(rects["m2"], "200,0,100,52", "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn css_tables_block_tables_and_table_attributes_lay_out_like_chrome() {
  let text = run_hidden(
    r#"
        await load('t.html');
        console.log('BOXES ' + await run("JSON.stringify(['a','a1','a2','f','f1','f2','s1','s2','s3','k','h1','h3','h4','y','n','m'].map(id => (r => [r.x, r.y, r.width, r.height])(document.getElementById(id).getBoundingClientRect())))"));
        console.log('MORE ' + await run("document.getElementById('k').scrollWidth + ' ' + ['a','a1','k','s'].map(id => getComputedStyle(document.getElementById(id)).display).join()"));
        "#,
    &[(
      "t.html",
      "<body style='margin:0;font:12px Helvetica'><style>i{display:block;width:30px;height:10px}\
             b{display:block;width:60px;height:10px}.c{display:table-cell;padding:2px}</style>\
             <div id=a style='display:table;border-spacing:4px'><div style='display:table-row'><div class=c id=a1><i></i></div>\
             <div class=c id=a2 style='vertical-align:bottom'><b></b><b></b></div></div></div>\
             <div id=f style='display:table;width:200px;table-layout:fixed'><div class=c id=f1><i></i></div><div class=c id=f2><i></i></div></div>\
             <table id=s><tr><td id=s1><i></i></td></tr><tr><td id=s2><i></i></td><td id=s3><b></b></td></tr></table>\
             <div style='width:50px'><table id=k style='display:block;max-width:100%;overflow:auto'><tr><td><b></b></td><td><b></b></td></tr></table></div>\
             <table id=h cellpadding=5 cellspacing=0 width=150><tr><td id=h1 width=40 valign=bottom height=30><i id=h3></i></td>\
             <td id=h2 align=right><i id=h4 style='display:inline-block'></i></td></tr></table>\
             <style>.p td{padding:2px 6px;border:1px solid}</style><table class=p style='width:300px;table-layout:fixed'>\
             <tr><td style='width:50px'>50</td><td>a</td><td>b long long long</td></tr><tr><td>x</td><td id=y style='width:200px'>y</td>\
             <td>z</td></tr></table><div style='width:300px'><table class=p style='width:100%;table-layout:fixed;border-collapse:collapse'>\
             <tr><td id=n style='white-space:nowrap;overflow:hidden'>A long file name that gets truncated.txt</td><td id=m>12 KB</td></tr>\
             </table></div></body>",
    )],
  );
  let line = |name: &str| {
    text
      .lines()
      .find_map(|line| line.strip_prefix(name))
      .unwrap_or_else(|| panic!("{text}"))
      .trim()
      .to_owned()
  };
  let boxes: Vec<[f32; 4]> = serde_json::from_str(&line("BOXES")).unwrap();
  // Chrome's boxes: `display: table` boxes size like tables, rows with fewer cells start a new row, a `<table>`
  // box clips its wider table, `cellpadding`, `width`, `height`, `valign` and `align` are hints, and with
  // `table-layout: fixed` a cell takes its column's width, whatever its own width or content.
  let chrome: [[f32; 4]; 16] = [
    [0., 0., 110., 32.],
    [4., 4., 34., 24.],
    [42., 4., 64., 24.],
    [0., 32., 200., 14.],
    [0., 32., 100., 14.],
    [100., 32., 100., 14.],
    [2., 48., 32., 12.],
    [2., 62., 32., 12.],
    [36., 62., 62., 12.],
    [0., 76., 50., 16.],
    [0., 92., 50., 40.],
    [5., 117., 30., 10.],
    [115., 106., 30., 10.],
    [68., 156., 114., 20.],
    [0.5, 178.5, 149.5, 19.],
    [150., 178.5, 149.5, 19.],
  ];
  for (found, chrome) in boxes.iter().zip(chrome) {
    assert!(
      found.iter().zip(chrome).all(|(a, b)| (a - b).abs() < 0.6),
      "{found:?} is not {chrome:?}: {boxes:?}"
    );
  }
  assert_eq!(line("MORE"), "130 table,table-cell,block,table");
}

#[test]
#[ignore = "requires the macOS window server"]
fn empty_items_clearfix_tables_and_row_boxes_like_chrome() {
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            await load('t.html');
            console.log('BOXES ' + await run("JSON.stringify(['u','e','t','r1','r2','c'].map(id => (r => [r.x, r.y, r.width, r.height])(document.getElementById(id).getBoundingClientRect())))"));
            console.log('EMPTY ' + await inside('h1'));
            "#
    ),
    &[(
      "t.html",
      "<body style='margin:0;font:12px/20px Helvetica;background:#fff'><style>i{display:block;width:30px;height:10px}\
             .cf::before,.cf::after{content:' ';display:table}</style><ul id=u style='margin:0'><li>a</li><li id=e></li><li>b</li></ul>\
             <div id=g style='display:grid;grid-template-columns:200px'><table id=t><tr id=r1><td rowspan=2><i></i></td><td><i></i></td></tr>\
             <tr id=r2><td><i></i></td></tr></table></div><div id=c class=cf><i></i></div>\
             <table id=h style='empty-cells:hide;border-spacing:0'><tr><td id=h1 style='background:rgb(255,0,0);width:20px;height:20px'></td>\
             <td><i></i></td></tr></table></body>",
    )],
  );
  let line = |name: &str| {
    text
      .lines()
      .find_map(|line| line.strip_prefix(name))
      .unwrap_or_else(|| panic!("{text}"))
      .trim()
      .to_owned()
  };
  let boxes: Vec<[f32; 4]> = serde_json::from_str(&line("BOXES")).unwrap();
  // Chrome's boxes in a 400px window: an empty item keeps the line of its marker, a table in a grid stretches, rows span all
  // columns and end with their own cells, and a clearfix of blank `display: table` pseudo-elements adds no line.
  let chrome: [[f32; 4]; 6] = [
    [0., 0., 400., 60.],
    [40., 20., 360., 20.],
    [0., 60., 200., 30.],
    [2., 62., 196., 12.],
    [2., 76., 196., 12.],
    [0., 90., 400., 10.],
  ];
  for (found, chrome) in boxes.iter().zip(chrome) {
    assert!(
      found.iter().zip(chrome).all(|(a, b)| (a - b).abs() < 0.6),
      "{found:?} is not {chrome:?}: {boxes:?}"
    );
  }
  assert_eq!(
    line("EMPTY"),
    "255,255,255",
    "an empty cell hides its background: {text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn switching_between_grid_and_table_restores_inline_children() {
  let text = run_hidden(
    r#"
      await load('table.html');
      console.log('FLOW ' + await run(`(() => {
        const box = document.querySelector('div');
        const [a, b] = box.children;
        return ['flex', 'grid', 'table', 'grid', 'table'].map(display => {
          box.style.display = display;
          const r = box.getBoundingClientRect();
          const p = a.getBoundingClientRect();
          const q = b.getBoundingClientRect();
          const gap = q.y === p.y ? Math.round(q.x - p.right) : 'next';
          return [getComputedStyle(a).display, r.height, gap,
            document.elementFromPoint(q.x + q.width / 2, q.y + q.height / 2) === b,
            getComputedStyle(b).fontWeight].join('/');
        }).join(',');
      })()`));
    "#,
    &[(
      "table.html",
      "<body style='margin:0;font:12px/16px Helvetica'><div style='position:absolute;gap:3px;font-weight:bold'>\
       <i>a</i><i style='position:relative;left:1px'>b</i></div>",
    )],
  );
  let flex = "block/16/4/true/700";
  let grid = "block/35/next/true/700";
  let table = "inline/16/1/true/700";
  assert!(
    text.contains(&format!("FLOW {flex},{grid},{table},{grid},{table}")),
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn blocks_without_a_table_cell_share_an_anonymous_cell() {
  let (text, rects) = picture_rects(
    "table.html",
    "<body class=w style='margin:0;font:16px/24px Helvetica'><style>.t{display:inline-table;min-height:2px}</style>\
     <div>before<div class=t id=empty><div id=e></div><div></div></div>after</div>\
     <div>before<div class=t id=filled><div id=a style='width:20px;height:11px'></div>\
     <div id=b style='width:30px;height:7px'></div></div>after</div>",
  );
  assert_eq!(
    ["empty", "e", "filled", "a", "b"].map(|id| &*rects[id]),
    [
      "45.37,17.5,0,2",
      "45.37,17.5,0,0",
      "45.37,24,30,18",
      "45.37,24,20,11",
      "45.37,35,30,7",
    ],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn table_parts_without_a_table_get_an_anonymous_table_like_chrome() {
  let text = run_hidden(
    r#"
        await load('t.html');
        console.log('BOXES ' + await run("JSON.stringify(['p','a','b','q','r1','c1','c2','g','h','f','x','e'].map(id => (r => [r.x, r.y, r.width, r.height])(document.getElementById(id).getBoundingClientRect())))"));
        console.log('DISPLAY ' + await run("['p','d','r1'].map(id => getComputedStyle(document.getElementById(id)).display).join()"));
        "#,
    &[(
      "t.html",
      "<body style='margin:0;font:12px Helvetica'><style>i{display:block;width:30px;height:10px}\
             b{display:block;width:60px;height:20px}.c{display:table-cell;padding:2px}.r{display:table-row}</style>\
             <div id=p><div class=c id=a><i></i></div><div class=c id=b style='vertical-align:middle'><b></b></div></div>\
             <div id=q dir=rtl><div class=r id=r1><div class=c id=c1><i></i></div><div class=c><i></i></div></div>\
             <div class=r><div class=c id=c2><b></b></div></div></div><div><div style='display:table-row-group'>\
             <div class=c id=g><i></i></div></div><div style='display:table-header-group'><div class=c id=h><i></i></div></div></div>\
             <div style='display:table;width:200px'><div class=c id=f style='width:100%'><i></i></div>\
             <div class=c id=x style='width:1%'><i></i></div></div><div id=d style='display:inline-block;width:100px'>\
             <div class=c id=e style='width:50%'><i></i></div><div class=c><b></b></div></div></body>",
    )],
  );
  let line = |name: &str| {
    text
      .lines()
      .find_map(|line| line.strip_prefix(name))
      .unwrap_or_else(|| panic!("{text}"))
      .trim()
      .to_owned()
  };
  let boxes: Vec<[f32; 4]> = serde_json::from_str(&line("BOXES")).unwrap();
  // Chrome's boxes in a 400px window: sibling cells sit side by side in an anonymous table as wide as its content,
  // rows share their columns and in RTL the table is at the right, a header group goes first, a 100% column takes
  // the space that the other columns don't need, and a 50% column makes room for its share.
  let chrome: [[f32; 4]; 12] = [
    [0., 0., 400., 24.],
    [0., 0., 34., 24.],
    [34., 0., 64., 24.],
    [0., 24., 400., 38.],
    [302., 24., 98., 14.],
    [336., 24., 64., 14.],
    [336., 38., 64., 24.],
    [0., 76., 34., 14.],
    [0., 62., 34., 14.],
    [0., 90., 166., 14.],
    [166., 90., 34., 14.],
    [0., 104., 36., 24.],
  ];
  for (found, chrome) in boxes.iter().zip(chrome) {
    assert!(
      found.iter().zip(chrome).all(|(a, b)| (a - b).abs() < 0.6),
      "{found:?} is not {chrome:?}: {boxes:?}"
    );
  }
  assert_eq!(line("DISPLAY"), "block,inline-block,table-row");
}

#[test]
#[ignore = "requires the macOS window server"]
fn buttons_center_their_content_in_a_set_height() {
  let text = run_hidden(
    r#"
        await load('t.html');
        console.log('TOPS ' + await run("JSON.stringify([...document.querySelectorAll('button')].map(button => button.firstElementChild.getBoundingClientRect().y - button.getBoundingClientRect().y))"));
        "#,
    &[(
      "t.html",
      "<body style='margin:0'><style>button{height:44px;padding:0;border:0;font:10px/12px Helvetica}\
             i,b{display:block;height:12px}u{display:inline-block;width:10px;height:12px;vertical-align:top}</style>\
             <button><i></i></button><button style='display:block'><u></u></button>\
             <button style='display:block'><i></i><b></b></button><button style='display:flex'><i></i></button>\
             <button style='display:grid'><i></i></button><button style='display:block;height:auto'><i></i></button></body>",
    )],
  );
  let tops = text
    .lines()
    .find_map(|line| line.strip_prefix("TOPS "))
    .unwrap_or_else(|| panic!("{text}"));
  // Chrome's values: a flex or grid button aligns its content like other flex and grid boxes.
  assert_eq!(tops, "[16,16,10,0,0,0]");
}

#[test]
#[ignore = "requires the macOS window server"]
fn flex_items_behind_contents_boxes_size_like_chrome() {
  let text = run_hidden(
    r#"
        await load('t.html');
        const boxes = "[...document.querySelectorAll('[id]')].map(e => { const r = e.getBoundingClientRect(); return e.id + ':' + r.x + '+' + r.width }).join(' ')";
        const out = [await run(boxes)];
        for (const change of ["w.insertAdjacentHTML('beforeend', '<div id=e class=g><i></i></div>')", "w.style.display = 'block'", "w.style.display = ''"]) {
            await run("{ const w = document.getElementById('w'); " + change + " }");
            await win.webContents.capturePage();
            out.push(await run(boxes));
        }
        console.log('BOXES ' + out.join(' | '));
        "#,
    &[(
      "t.html",
      "<body style='margin:0'><style>.c{display:contents}.g{display:grid}.g>i{display:block;width:72px;height:10px}.f{display:flex}</style>\
             <div class=f><div class=c><div class=c><div id=a><div class=g><i></i></div></div></div></div><div id=b style='width:50px;height:10px'></div></div>\
             <div class=f><div class=c id=w><div id=c class=g><i></i></div></div><div id=d style='width:50px;height:10px'></div></div></body>",
    )],
  );
  let boxes = text
    .lines()
    .find_map(|line| line.strip_prefix("BOXES "))
    .unwrap_or_else(|| panic!("{text}"));
  // Chrome's values: a flex item sizes by its content whether or not a contents box wraps it.
  assert_eq!(
    boxes,
    "a:0+72 b:72+50 w:0+0 c:0+72 d:72+50 | a:0+72 b:72+50 w:0+0 c:0+72 e:72+72 d:144+50 | \
         a:0+72 b:72+50 w:0+72 c:0+72 e:0+72 d:72+50 | a:0+72 b:72+50 w:0+0 c:0+72 e:72+72 d:144+50"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn grid_items_with_content_heights_keep_their_alignment() {
  let heights = [
    "min-content",
    "max-content",
    "fit-content",
    "auto",
    "stretch",
    "50%",
    "min-content;align-self:end",
    "fit-content;align-self:center",
    "min-content;align-self:stretch",
    "max-content;margin:4px",
    "auto;max-height:25px",
    "max-content;min-height:30px",
    "30px;max-height:fit-content",
  ];
  let items: String = heights
    .iter()
    .map(|height| format!("<i style='height:{height}'><b></b></i>"))
    .collect();
  let page = format!(
    "<style>*{{box-sizing:border-box}}body{{margin:0}}main{{display:grid;grid-template-columns:repeat(13,30px);grid-template-rows:60px}}i{{display:block;border:1px solid;padding:2px}}b{{display:block;height:12px}}</style><body><main>{items}</main>"
  );
  run_hidden(
    r#"
      await load('grid.html');
      const boxes = await run("[...document.querySelectorAll('i')].map(i => {const r = i.getBoundingClientRect(); return r.y + ',' + r.height}).join(' ')");
      if (boxes !== '0,18 0,18 0,18 0,60 0,60 0,30 42,18 21,18 0,18 4,18 0,25 0,30 0,18') fail(boxes);
    "#,
    &[("grid.html", &page)],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn grids_with_content_sized_heights_fit_their_rows_like_chrome() {
  let text = run_hidden(
    r#"
        await load('t.html');
        const boxes = "[...document.querySelectorAll('[id]')].map(e => { const r = e.getBoundingClientRect(); return e.id + ':' + [r.y, r.width, r.height].join(',') }).join(' ')";
        const out = [await run(boxes)];
        await run("document.getElementById('a').append(document.createElement('i'))");
        await win.webContents.capturePage();
        out.push(await run(boxes));
        console.log('BOXES ' + out.join(' | '));
        "#,
    &[(
      "t.html",
      "<body style='margin:0'><style>.g{display:grid}i{display:block;width:40px;height:30px}</style>\
             <div id=a class=g style='height:fit-content'><i></i></div>\
             <div id=b class=g style='height:max-content;grid-template-columns:auto auto;gap:5px 7px;padding:3px 4px'><i></i><i></i><i></i></div>\
             <div id=c class=g style='height:min-content;width:max-content;gap:4px'><i></i><i></i></div>\
             <div id=d class=g style='height:fit-content;width:fit-content;padding:2px'><i></i></div>\
             <div id=e class=g style='height:max-content;width:min-content;grid-template-columns:auto auto;gap:3px'><i></i><i></i></div></body>",
    )],
  );
  let boxes = text
    .lines()
    .find_map(|line| line.strip_prefix("BOXES "))
    .unwrap_or_else(|| panic!("{text}"));
  // Chrome's values: these heights size a grid like `auto`.
  assert_eq!(
    boxes,
    "a:0,400,30 b:30,400,71 c:101,40,64 d:165,44,34 e:199,83,30 | \
         a:0,400,60 b:60,400,71 c:131,40,64 d:195,44,34 e:229,83,30"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn offsets_leave_out_transforms_like_chrome() {
  let text = run_hidden(
    r#"
        await load('t.html');
        console.log('OFFSETS ' + await run("[...'abcde'].map(id => { const e = document.getElementById(id); return [e.offsetLeft, e.offsetTop] }).join(' ') + ' ' + document.getElementById('f').scrollWidth"));
        "#,
    &[(
      "t.html",
      "<body style='margin:0;font:10px/12px Helvetica'><div style='position:relative;padding:3px'>\
             <b id=a style='display:block;translate:24px 0'>x</b><b id=b style='display:block;transform:translate(10px,7px)'>x</b>\
             <b id=c style='display:block;width:20px;scale:2;translate:0 5px'>x</b>\
             <b id=d style='display:block;width:20px;rotate:180deg;translate:4px 4px'>x</b>\
             <div style='display:flex;translate:5px 6px'><b id=e style='margin-left:7px'>x</b></div>\
             <div id=f style='width:100px;translate:3px 0'><i style='display:block;width:500px;height:1px'></i></div></div></body>",
    )],
  );
  let offsets = text
    .lines()
    .find_map(|line| line.strip_prefix("OFFSETS "))
    .unwrap_or_else(|| panic!("{text}"));
  // Chrome's values: offsets are layout positions, and a translated box still reaches its children.
  assert_eq!(offsets, "3,3 3,15 3,27 3,39 7,0 500");
}

#[test]
#[ignore = "requires the macOS window server"]
fn offsets_leave_out_animated_transforms_like_chrome() {
  let text = run_hidden(
    r#"
        await load('t.html');
        await run("window.runs = [document.getElementById('a').animate([{ translate: '0 50px' }, { translate: '0 0' }], { duration: 4000 }), document.getElementById('b').animate([{ transform: 'translate(30px, 40px) rotate(10deg)' }, { transform: 'none' }], { duration: 4000 })]; 1");
        const out = [];
        for (let i = 0; i < 4; i++) {
            await win.webContents.capturePage({ x: 0, y: 0, width: 8, height: 8 });
            await new Promise(done => setTimeout(done, 40));
            out.push(await run("[...'ab'].map(id => { const e = document.getElementById(id); return [e.offsetLeft, e.offsetTop, Math.round(e.getBoundingClientRect().top) > e.offsetTop] }).join(' ')"));
        }
        console.log('OFFSETS ' + [...new Set(out)].join(' | '));
        "#,
    &[(
      "t.html",
      "<body style='margin:0;font:10px/12px Helvetica'><div style='position:relative;padding:3px'>\
             <b id=a style='display:block;height:20px'>x</b><b id=b style='display:block;height:20px'>x</b></div></body>",
    )],
  );
  let offsets = text
    .lines()
    .find_map(|line| line.strip_prefix("OFFSETS "))
    .unwrap_or_else(|| panic!("{text}"));
  // Chrome's values: the boxes are drawn lower while they animate, and their offsets stay their layout places.
  assert_eq!(offsets, "3,3,true 3,23,true");
}

#[test]
#[ignore = "requires the macOS window server"]
fn positioned_boxes_fill_aspect_ratio_and_padding_boxes_like_chrome() {
  let text = run_hidden(
    r#"
        await load('t.html');
        console.log('SIZES ' + await run("[...'abcdefg'].map(id => { const r = document.getElementById(id).getBoundingClientRect(); return r.width + 'x' + r.height }).join(' ')"));
        "#,
    &[(
      "t.html",
      "<body style='margin:0'><style>.r{position:relative}.a{position:absolute;inset:0;display:grid}.a>i{display:block;height:22px}</style>\
             <div class=r style='width:100px;aspect-ratio:1/1'><div id=a class=a><i></i></div></div>\
             <div class=r style='width:200px;aspect-ratio:2;padding:5px;border:3px solid;box-sizing:border-box'><div id=b class=a style='bottom:10px'><i></i></div></div>\
             <div class=r style='width:100px;aspect-ratio:1/2;max-height:150px'><div id=c class=a></div></div>\
             <div class=r style='width:100px;aspect-ratio:1/1'><div id=d style='height:50%'></div></div>\
             <div class=r style='width:200px;height:60px;padding:10px 20px'><div id=e style='position:absolute;width:50%;height:50%'></div><div id=f class=a></div></div>\
             <div style='width:152px'><div class=r style='aspect-ratio:1/1'><div id=g class=a style='box-sizing:border-box;padding:16px'><b style='display:none'></b></div></div></div></body>",
    )],
  );
  let sizes = text
    .lines()
    .find_map(|line| line.strip_prefix("SIZES "))
    .unwrap_or_else(|| panic!("{text}"));
  // Chrome's values: an aspect ratio gives a height, positioned children fill the padding box, and a grid
  // without rows keeps the height of its insets.
  assert_eq!(sizes, "100x100 194x84 100x150 100x50 120x40 240x80 152x152");
}

#[test]
#[ignore = "requires the macOS window server"]
fn pseudo_elements_are_grid_and_flex_items_like_chrome() {
  let text = run_hidden(
    r#"
        await load('t.html');
        const colors = async points => {
            const out = [];
            for (const [x, y] of points) {
                const bytes = (await win.webContents.capturePage({ x, y, width: 1, height: 1 })).toBitmap();
                out.push([bytes[2], bytes[1], bytes[0]].map(value => value > 200 ? 'f' : value < 60 ? '0' : '?').join(''));
            }
            return out.join(' ');
        };
        const before = await colors([[20, 20], [70, 10], [70, 30], [120, 10], [120, 35], [155, 20], [185, 20], [205, 5], [235, 5], [235, 35], [205, 35], [15, 55], [15, 75], [105, 70], [115, 70], [125, 70], [135, 70], [155, 70]]);
        const toggled = [];
        for (const change of ["remove('n')", "add('n')"]) {
            await run("document.getElementById('t').classList." + change);
            await win.webContents.capturePage();
            toggled.push(await colors([[70, 55], [70, 85]]));
        }
        console.log('COLORS ' + before + ' | ' + toggled.join(' | '));
        "#,
    &[(
      "t.html",
      "<body style='margin:0;background:#fff;font:10px/12px Helvetica'><style>.g{display:grid;width:40px;height:40px;float:left;margin:0 10px 10px 0;background:#eee}\
             .g::before{content:'';background:#f00}.g>i,.f>i{display:block;background:#00f}.h{grid-template-rows:1fr 1fr}\
             .d::before{grid-row:1/3;grid-column:1}.d>i{grid-row:1;grid-column:1;margin:5px;height:10px;z-index:1;background:#ff0}.d>b{grid-row:2;grid-column:1;display:block;height:10px}\
             .c{grid-template-columns:1fr 1fr}.o::before{order:1}.e::before{grid-column:2;grid-row:2}.e::after{content:'';background:#0c0;grid-area:1/1}.n::before{content:none}\
             .ig{display:inline-grid;float:left;margin:0 20px 10px 0}.ig::before{content:'';width:30px;height:20px;background:#f00}.ig>i{display:block;width:30px;height:10px;background:#00f}\
             .f{display:flex;width:40px;height:40px;float:left;margin:0 10px 10px 0;background:#eee}.f::before{content:'';background:#f00;width:10px;order:1}\
             .f::after{content:'';background:#0c0;width:10px;order:-1}.f>i{width:10px}</style>\
             <div class=g></div><div class='g h'><i></i></div><div class='g d'><i></i><b></b></div><div class='g c o'><i></i></div><div class='g c h e'><i></i></div>\
             <div style='clear:both'></div><span class=ig><i></i></span><div id=t class='g h n'><i></i></div><div class=f><i></i></div><div class='g c'>x</div></body>",
    )],
  );
  let colors = text
    .lines()
    .find_map(|line| line.strip_prefix("COLORS "))
    .unwrap_or_else(|| panic!("{text}"));
  // Chrome's colors: `::before` and `::after` are the first and last items, and take the grid and flex
  // properties. A grid with only a pseudo-element fills its cell with it.
  assert_eq!(
    colors,
    "f00 f00 00f ff0 f00 00f f00 0f0 00f f00 fff f00 00f 0f0 00f f00 fff f00 | f00 00f | 00f fff"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn grids_stretch_in_flex_rows_like_chrome() {
  let text = run_hidden(
    r#"
        await load('t.html');
        console.log('BOXES ' + await run("[...'abcde'].map(id => { const r = document.getElementById(id).getBoundingClientRect(); return r.y + '+' + r.height }).join(' ')"));
        "#,
    &[(
      "t.html",
      "<body style='margin:0'><style>i{display:block;height:10px}</style>\
             <div style='display:flex;height:100px'><div id=a style='display:grid'><i></i></div>\
             <div id=b style='display:inline-grid;grid-template-rows:1fr 1fr'><i></i><i id=c></i></div>\
             <div id=d style='display:grid;align-self:center'><i></i></div></div>\
             <div style='display:flex'><div id=e style='display:grid'><i></i></div><div style='height:40px;width:5px'></div></div></body>",
    )],
  );
  let boxes = text
    .lines()
    .find_map(|line| line.strip_prefix("BOXES "))
    .unwrap_or_else(|| panic!("{text}"));
  // Chrome's values: `align-items: normal` stretches a grid to its line, and its rows fill it.
  assert_eq!(boxes, "0+100 0+100 50+10 45+10 100+40");
}

#[test]
#[ignore = "requires the macOS window server"]
fn grids_take_their_height_from_aspect_ratio_like_chrome() {
  let text = run_hidden(
    r#"
        await load('t.html');
        console.log('BOXES ' + await run("[...'abcde'].map(id => { const r = document.getElementById(id).getBoundingClientRect(); return r.y + ':' + r.width + 'x' + r.height }).join(' ')"));
        "#,
    &[(
      "t.html",
      "<body style='margin:0'><style>i{display:block;height:10px}</style><div style='width:300px'>\
             <div id=a style='display:grid;aspect-ratio:2.5/1'><i></i></div><div id=b style='display:grid;aspect-ratio:2/1;padding:10px'><i></i></div>\
             <div id=c style='display:grid;aspect-ratio:3/1;grid-template-rows:1fr 1fr'><i></i><i id=d></i></div>\
             <div id=e style='display:grid;aspect-ratio:4/1;width:100px'><i style='height:40px'></i></div></div></body>",
    )],
  );
  let boxes = text
    .lines()
    .find_map(|line| line.strip_prefix("BOXES "))
    .unwrap_or_else(|| panic!("{text}"));
  // Chrome's values: the width gives the height of the content box, and taller rows make the box taller.
  assert_eq!(
    boxes,
    "0:300x120 120:300x160 280:300x100 330:300x10 380:100x40"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn observing_a_target_again_reports_nothing_new_like_chrome() {
  let text = run_hidden(
    r#"
        await load('t.html');
        await run(`globalThis.counts = [0, 0];
            const el = document.getElementById('a');
            const resize = new ResizeObserver(() => { counts[0]++; resize.observe(el); });
            const seen = new IntersectionObserver(() => { counts[1]++; seen.observe(el); });
            resize.observe(el); seen.observe(el); 1`);
        for (let n = 0; n < 8; n++) await win.webContents.capturePage();
        console.log('COUNTS ' + await run("counts.join(',')"));
        "#,
    &[(
      "t.html",
      "<body style='margin:0'><div id=a style='width:50px;height:50px'></div></body>",
    )],
  );
  let counts = text
    .lines()
    .find_map(|line| line.strip_prefix("COUNTS "))
    .unwrap_or_else(|| panic!("{text}"));
  // Chrome's counts: one first report each, as the targets are already observed when the callbacks observe them.
  assert_eq!(counts, "1,1");
}

#[test]
#[ignore = "requires the macOS window server"]
fn observers_run_after_the_layout_of_their_frame_like_chrome() {
  run_hidden(
    r#"
        await load('t.html');
        const frames = async n => { for (let i = 0; i < n; i++) await win.webContents.capturePage(); };
        await frames(3);
        // Chrome's orders: each entry has the animation frames since the change, so the scroll events of the next frame,
        // which run before its callbacks, count 0.
        for (const [step, want] of [
            ["go('', () => $('a').style.width = '150px')", '0:raf,0:ro a 150'],
            ["go('down', () => $('p').style.width = '110px')", '0:raf,0:ro p 110,0:ro c 60'],
            ["go('up', () => $('c').style.width = '70px')", '0:raf,0:ro c 70,0:error ResizeObserver loop completed with undelivered notifications.,1:ro p 130'],
            ["go('', () => $('s').scrollTop = 400)", '0:raf,0:io true,0:scroll'],
            ["go('', () => new ResizeObserver(e => L('new ' + e[0].contentRect.width)).observe($('a')))", '0:raf,0:new 150'],
        ]) {
            await run('log.length = 0; ' + step);
            await frames(4);
            const got = await run('log.join()');
            if (got !== want) fail(step + ': ' + got + ' instead of ' + want);
        }
        "#,
    &[(
      "t.html",
      "<body style='margin:0'><style>#a{width:100px;height:50px} #p{width:100px} #c{width:50px;height:10px} #s{height:100px;overflow:auto} #s>div{height:400px} #t{height:10px}</style>\
             <div id=a></div><div id=p><div id=c></div></div><div id=s><div></div><div id=t></div></div><script>\
             let F = 0, F0 = 0, mode = ''; globalThis.log = []; globalThis.$ = id => document.getElementById(id); globalThis.L = text => log.push((F - F0) + ':' + text);\
             (function loop() { F++; requestAnimationFrame(loop); })();\
             addEventListener('error', e => { L('error ' + e.message); e.preventDefault(); });\
             new ResizeObserver(e => L('ro a ' + e[0].contentRect.width)).observe($('a'));\
             new ResizeObserver(e => { L('ro p ' + e[0].contentRect.width); if (mode === 'down') $('c').style.width = '60px'; }).observe($('p'));\
             new ResizeObserver(e => { L('ro c ' + e[0].contentRect.width); if (mode === 'up') { mode = ''; $('p').style.width = '130px'; } }).observe($('c'));\
             new IntersectionObserver(e => L('io ' + e[0].isIntersecting)).observe($('t'));\
             $('s').addEventListener('scroll', () => L('scroll'));\
             globalThis.go = (next, change) => { mode = next; requestAnimationFrame(() => { F0 = F; L('raf'); change(); }); };</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn transform_animations_draw_content_that_moves_far_into_view() {
  // The animated belt is 1000px left of its place, so the box at 1050px shows at 50px.
  run_hidden(
    r#"
        await load('t.html');
        for (let n = 0; n < 3; n++) await win.webContents.capturePage();
        for (const [id, y] of [['run', 30], ['stop', 130]]) {
            const shade = async x => (await win.webContents.capturePage({ x, y, width: 1, height: 1 })).toBitmap()[1];
            const [box, beside] = [await shade(100), await shade(250)];
            if (box > 64 || beside < 192) fail(id + ' ' + box + ' ' + beside);
        }
        "#,
    &[(
      "t.html",
      "<body style='margin:0;background:#fff'><style>@keyframes f{to{transform:translateX(-2000px)}}\
             .w{overflow:hidden;height:60px;margin-bottom:40px}.b{width:3000px;height:60px;position:relative;animation:f 1000s linear -500s}\
             .b>i{position:absolute;left:1050px;top:0;width:100px;height:60px;background:#000}</style>\
             <div class=w><div class=b><i></i></div></div>\
             <div class=w><div class=b style='animation-play-state:paused'><i></i></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_visibility_skips_contents_like_chrome() {
  let page = "<body style='margin:8px;font:14px/18px Helvetica'><style>\
        .box{background:#cde;border:3px solid;padding:5px;width:120px}.cv{content-visibility:hidden}\
        .inner{height:50px}.ib{display:inline-block;width:auto}\
        .item{content-visibility:auto;contain-intrinsic-size:auto 200px;height:auto}.item div{height:120px}</style>\
        <div id=a class='box cv'><div id=a1 class=inner>hidden text</div><button id=btn>b</button></div>\
        <div id=b class='box cv' style='contain-intrinsic-size:80px 40px'><div class=inner></div></div>\
        <div id=c class='box ib cv' style='contain-intrinsic-width:60px'><div class=inner></div></div>\
        <div id=d class='box cv' style='contain-intrinsic-size:auto 20px'><div class=inner></div></div>\
        <div id=h class=box hidden=until-found><p id=t>found</p></div>\
        <div id=list></div></body>";
  // Captures draw frames in the hidden window.
  let text = run_hidden(
        "await load('cv.html');
        const frames = async () => { for (let n = 0; n < 3; n++) await win.webContents.capturePage(); };
        await run(`globalThis.out = {}; globalThis.states = [];
            globalThis.height = id => document.getElementById(id).getBoundingClientRect().height;
            document.addEventListener('contentvisibilityautostatechange', e => states.push(e.target.id + ':' + e.skipped));
            for (let n = 0; n < 8; n++) document.getElementById('list').insertAdjacentHTML('beforeend', '<div class=item id=s' + n + '><div></div></div>');`);
        await frames();
        await run(`out.sizes = ['a', 'b', 'c', 'h'].map(height).join();
            out.width = document.getElementById('c').getBoundingClientRect().width;
            out.inner = Object.values(document.getElementById('a1').getBoundingClientRect().toJSON()).slice(0, 4).join();
            out.hit = document.elementFromPoint(20, 12)?.id;
            document.getElementById('btn').focus();
            out.focus = document.activeElement.localName;
            out.text = document.getElementById('a').innerText;
            out.visible = document.getElementById('a1').checkVisibility();
            out.items = [0, 1, 2, 3, 4, 5, 6, 7].map(n => height('s' + n)).join();
            document.getElementById('d').classList.remove('cv');`);
        await frames();
        await run(`document.getElementById('d').classList.add('cv'); location.hash = '#t';`);
        await frames();
        await new Promise(resolve => setTimeout(resolve, 50));
        const result = await run(`out.states = states.join(' ');
            out.remembered = height('d');
            out.found = [document.getElementById('h').hidden, height('h')].join();
            JSON.stringify(out)`);
        console.log('CV ' + result);",
        &[("cv.html", page)],
    );
  let line = text
    .lines()
    .find_map(|line| line.strip_prefix("CV "))
    .expect(&text);
  let out: serde_json::Value = serde_json::from_str(line).unwrap();
  // The values of Chrome for the same page.
  assert_eq!(out["sizes"], "16,56,16,16", "{text}");
  assert_eq!(out["width"], 76, "{text}");
  assert_eq!(out["inner"], "16,16,120,50", "{text}");
  assert_eq!(out["hit"], "a", "{text}");
  assert_eq!(out["focus"], "body", "{text}");
  assert_eq!(out["text"], "", "{text}");
  assert_eq!(out["visible"], false, "{text}");
  assert_eq!(out["remembered"], 66, "{text}");
  assert_eq!(out["found"], "false,62", "{text}");
  assert_eq!(out["items"], "120,120,120,120,120,200,200,200", "{text}");
  let states = "s0:true s1:true s2:true s3:true s4:true s5:true s6:true s7:true s0:false s1:false s2:false s3:false s4:false";
  assert!(
    out["states"].as_str().unwrap().starts_with(states),
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn auto_margins_of_a_box_wider_than_its_container_start_at_zero_like_chrome() {
  let (text, rects) = picture_rects(
    "margins.html",
    "<body style='margin:0'><style>.w{width:300px}.o{width:100%;padding:0 28px;height:10px}\
         .f{display:flex;flex-direction:column}.r{display:flex;height:40px}</style>\
         <div class=w><div id=a0 class=o style='margin:0 auto'></div></div>\
         <div class=w><div id=a1 class=o style='margin-left:auto'></div></div>\
         <div class='w f'><div id=a2 class=o style='margin:0 auto'></div></div>\
         <div class=w dir=rtl><div id=a3 class=o style='margin:0 auto'></div></div>\
         <div class=w dir=rtl><div id=a4 class=o style='margin-right:auto'></div></div>\
         <div class=w dir=rtl><div id=a5 class=o></div></div>\
         <div class='w f' dir=rtl><div id=a6 class=o style='margin:0 auto'></div></div>\
         <div class='w r'><div id=a7 style='width:20px;height:60px;margin:auto 0'></div></div></body>",
  );
  for (id, x) in [
    ("a0", 0),
    ("a1", 0),
    ("a2", 0),
    ("a3", -56),
    ("a4", -56),
    ("a5", -56),
    ("a6", -56),
  ] {
    assert!(
      rects[id].starts_with(&format!("{x},0,")),
      "{id} at {x}, as in Chrome: {text}"
    );
  }
  assert_eq!(rects["a7"], "0,0,20,60", "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn align_content_centers_nowrap_buttons_and_blocks_like_chrome() {
  let (text, rects) = picture_rects(
    "align.html",
    "<body style='margin:0;font:14px/20px Menlo'><style>.w{width:300px}\
         button{height:40px;padding:0;border:0;font:inherit;white-space:nowrap}</style>\
         <div class=w><button><span id=b0>ab</span> cd</button></div>\
         <div class=w><div style='height:40px;align-content:center'><span id=c0>ab</span></div></div>\
         <div class=w><div style='height:40px;align-content:end;white-space:nowrap'><span id=c1>ab</span></div></div>\
         <div class=w><div style='height:40px;align-content:center;padding-top:6px'><div id=c2 style='height:10px'></div></div></div>\
         <div class=w style='position:relative;height:40px'><div style='position:absolute;inset-block:0;align-content:center'><span id=c3>ab</span></div></div>\
         <div class=w><div style='height:40px;align-content:space-between'><span id=c4>ab</span></div></div>\
         <div class=w><div style='height:40px;align-content:center'><div id=o1 style='height:80px'></div></div></div>\
         <div class=w><div style='height:40px;align-content:unsafe center'><div id=o2 style='height:80px'></div></div></div>\
         <div class=w><button style='display:inline;height:50px'><span id=i1>ab</span></button></div>\
         <div class=w><div style='height:40px;align-content:end;display:flow-root'><div id=k5 style='height:10px;float:left;width:10px'></div></div></div>\
         <div class=w><div style='height:40px;align-content:center'><div id=m2 style='height:10px;margin-top:10px'></div></div></div></body>",
  );
  let y = |id: &str| rects[id].split(',').nth(1).unwrap().parse::<f32>().unwrap();
  for (id, top) in [
    ("b0", 12.),
    ("c0", 12.),
    ("c1", 22.),
    ("c2", 21.),
    ("c3", 12.),
    ("c4", 2.),
    // Overflowing content starts at the top unless `unsafe`, an inline button still centers, and the block
    // is a formatting context of its own that holds its floats and margins.
    ("o1", 0.),
    ("o2", -20.),
    ("i1", 17.),
    ("k5", 30.),
    ("m2", 20.),
  ] {
    assert!(
      (y(id) - top).abs() < 0.6,
      "{id} at {top}, as in Chrome: {text}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn min_max_and_clamp_with_percentages_resolve_at_layout_like_chrome() {
  let (text, rects) = picture_rects(
    "bounds.html",
    "<body style='margin:0'><style>.w{width:600px;display:flex}.w>i{width:100px;flex:none}.w>div{flex:1}\
         div>div{height:2px}#m4::before{content:'';flex:none;width:max(10%,3px)}</style>\
         <div class=w><i></i><div><div id=m0 style='width:max(10%,3px)'></div>\
         <div id=m1 style='width:min(80%,450px)'></div><div id=m2 style='width:clamp(10px,50%,300px)'></div>\
         <div id=m3 style='width:max(1%,30px)'></div><div id=m4 style='display:flex'><span id=m6></span></div>\
         <div id=m5 style='width:min(calc(100% - 20px),max(10%,700px));padding:0 5px'></div>\
         <div id=m7 style='width:calc(min(10%,80px) + 5px)'></div><div id=m8 style='width:min(10% * 2,300px)'></div>\
         <div style='text-align:center'><s id=m9 style='display:inline-block;height:2px;width:min(50%,300px)'></s></div>\
         </div></div></body>",
  );
  let width = |id: &str| rects[id].split(',').nth(2).unwrap().parse::<f32>().unwrap();
  for (id, expected) in [
    ("m0", 50.),
    ("m1", 400.),
    ("m2", 250.),
    ("m3", 30.),
    ("m5", 490.),
    ("m7", 55.),
    ("m8", 100.),
    ("m9", 250.),
  ] {
    assert_eq!(width(id), expected, "{id}, as in Chrome: {text}");
  }
  assert!(
    rects["m6"].starts_with("150,"),
    "a pseudo-element too: {text}"
  );
  assert!(
    rects["m9"].starts_with("225,"),
    "an inline-block alone in its line: {text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn rtl_pseudo_elements_keep_their_right_edge_when_wider_than_the_box() {
  run_hidden(
    r#"
        await load('rtl.html');
        const at = x => run(`document.elementFromPoint(${x}, 2)?.id ?? ''`);
        const [outside, inside] = [await at(330), await at(250)];
        if (outside === 'p' || inside !== 'p') fail('the pseudo-element is at ' + [outside, inside]);
        "#,
    &[(
      "rtl.html",
      "<body style='margin:0'><style>#p::before{content:'';display:block;width:360px;height:5px;margin:0 auto}</style>\
             <div dir=rtl style='width:300px'><div id=p></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn static_places_of_out_of_flow_boxes_follow_chrome() {
  let text = run_hidden(
    r#"
        await load('static.html');
        const step = async (name, code) => console.log('STATIC ' + name + ' ' + await run(code));
        await step('end', "const d = document.documentElement; [d.scrollHeight, at(line), at(end)].join()");
        await step('scrolled', "scrollTo(0, 100); list.scrollTop = 30; [at(fixed), at(inline), at(menu), at(after), list.scrollHeight].join()");
        await win.webContents.capturePage();
        await step('frame', "[at(fixed), at(inline), at(menu)].join()");
        await step('moved', "first.style.height = '70px'; [at(fixed), at(inline), at(menu), d.scrollHeight].join()");
        await step('placed', "fixed.style.top = '5px'; const top = at(fixed); fixed.style.top = ''; [top, at(fixed)].join()");
        await load('lines.html');
        await step('line', "x() >= 0 && x() < 10");
        await win.webContents.capturePage();
        await step('row', "document.body.append(document.createElement('pre')); x() >= 0 && x() < 10");
        "#,
    &[
      (
        "static.html",
        "<body style='margin:0'><style>body{line-height:20px}.f{position:fixed}.a{position:absolute}.f,.a{width:10px;height:50px}</style>\
             <div id=first style='height:50px'></div><div class=f id=fixed></div><div>text <span class=f id=inline></span></div>\
             <div id=list style='overflow:auto;height:60px'><div style='height:40px'></div><div class=a id=menu></div><div style='height:80px'></div></div>\
             <div id=after style='height:800px'></div><div>a <span class=a id=line></span></div><div class=a id=end style='margin-top:30px'></div><script>\
             for (const id of ['first', 'fixed', 'inline', 'list', 'menu', 'after', 'line', 'end']) globalThis[id] = document.getElementById(id);\
             globalThis.at = box => Math.round(box.getBoundingClientRect().top);</script></body>",
      ),
      (
        "lines.html",
        "<body style='margin:0'><a id=a>text</a> <span id=box style='position:absolute;top:50px'>box</span><script>\
             globalThis.box = document.getElementById('box');\
             globalThis.x = () => box.getBoundingClientRect().left - document.getElementById('a').getBoundingClientRect().right;</script></body>",
      ),
    ],
  );
  for line in [
    "end 1030,930,980",
    "scrolled 50,50,10,30,120",
    "frame 50,50,10",
    "moved 70,70,10,1050",
    "placed 5,70",
    "line true",
    "row true",
  ] {
    assert!(text.contains(&format!("STATIC {line}\n")), "{line}: {text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn static_places_in_lines_follow_chrome() {
  let text = run_hidden(
    r#"
        await load('lines.html');
        const step = async (name, code) => console.log('STATIC ' + name + ' ' + await run(code));
        for (const id of ['end', 'br', 'block', 'center', 'wrap', 'mixed', 'tall', 'odd', 'lead', 'even']) await step(id, `at('${id}')`);
        for (const position of ['static', 'absolute', 'static', 'absolute']) {
            await step('table', `cell.style.position = '${position}'; first.offsetHeight`);
            await win.webContents.capturePage();
        }
        await step('range', "[auto.scrollHeight, deep.scrollHeight, deep.scrollWidth, out.scrollHeight].join()");
        "#,
    &[(
      "lines.html",
      "<meta charset=utf-8><body style='margin:0'><style>body{font:16px/20px Helvetica}.s,.f{position:absolute;width:10px;height:10px}.f{position:fixed}\
             .sc{overflow:auto;width:100px;height:50px;scrollbar-width:none}.l{width:100px}table{border-spacing:0}td{padding:0}</style>\
             <div class=l>one <span class=s id=end></span> </div><div class=l>one <span class=s id=br></span><br>two</div>\
             <div class=l>one <b>two <div class=s id=block></div></b> x</div>\
             <div class=l style='text-align:center'>one <div class=s id=center></div> x</div>\
             <div class=l>one two three <div class=s id=wrap></div>four</div>\
             <div class=l>one <b>x <div class=s id=mixed></div></b><p style='margin:0'>block</p></div>\
             <div class=l><u style='display:inline-block;width:20px;height:40px'></u> x<div class=s id=tall></div></div>\
             <div class=l>אבג <span class=s id=odd></span>דהו abc</div><div class=l><span class=s id=lead></span>אבג abc</div>\
             <div class=l dir=rtl>abc <span class=s id=even></span>def</div>\
             <table id=first><tr><td>a<td>b <div class=s id=cell style='height:60px'></div></table>\
             <div class=sc id=auto style='transform:translate(1px)'><p style='margin:0;height:45px'></p><div class=f></div></div>\
             <div class=sc id=deep style='transform:translate(1px)'><div style='position:relative'><div class=f style='top:150px;left:190px'></div></div></div>\
             <div class=sc id=out><div class=f style='top:150px'></div></div><script>\
             for (const id of ['first', 'cell', 'auto', 'deep', 'out']) globalThis[id] = document.getElementById(id);\
             globalThis.at = id => { const box = document.getElementById(id), line = box.closest('.l').getBoundingClientRect(), r = box.getBoundingClientRect();\
             return Math.round(r.x - line.x) + ',' + Math.round(r.y - line.y); };</script></body>",
    )],
  );
  for line in [
    "end 27,0",
    "br 27,0",
    "block 0,20",
    "center 0,20",
    "wrap 0,20",
    "mixed 0,20",
    "tall 0,45",
    "odd 15,0",
    "lead 0,0",
    "even 78,0",
    "range 55,160,200,50",
  ] {
    assert!(text.contains(&format!("STATIC {line}\n")), "{line}: {text}");
  }
  let heights: Vec<_> = text
    .lines()
    .filter_map(|line| line.strip_prefix("STATIC table "))
    .collect();
  assert_eq!(heights, ["80", "20", "80", "20"], "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn keyword_sizes_baselines_shapes_and_turned_boxes_lay_out_like_chrome() {
  run_hidden(
    r#"
        await load('page.html');
        const box = id => run(`(r => [r.left, r.top, r.width, r.height].map(Math.round).join())(document.getElementById('${id}').getBoundingClientRect())`);
        const is = async (id, want) => { const got = await box(id); if (got !== want) fail(id + ': ' + got + ', not ' + want); };
        await is('keyword', '0,0,40,40');
        await is('calc', '0,40,100,40');
        await is('stretch', '5,85,390,30');
        await is('trim', '0,120,400,20');
        await is('first', '0,140,20,20');
        await is('last', '20,140,20,40');
        await is('turned', '0,180,30,40');
        await is('after', '0,220,400,20');
        await is('bottom', '0,280,100,20');
        await is('framed', '0,300,50,40');
        await is('below', '0,340,400,10');
        await is('wide', '0,350,40,40');
        await is('self', '0,390,60,50');
        await is('rows', '0,440,400,50');
        const dates = await run(`['0001-01-01', '0000-01-01', '2026-02-30'].map(value => { const e = document.createElement('input'); e.type = 'date'; e.value = value; return e.value + e.valueAsNumber; }).concat([['week', '2025-W53'], ['week', '2026-W53'], ['datetime-local', '2026-10-31 10:20']].map(([type, value]) => { const e = document.createElement('input'); e.type = type; e.value = value; return e.value; })).join()`);
        if (dates !== '0001-01-01-62135596800000,NaN,NaN,,2026-W53,2026-10-31T10:20') fail('dates: ' + dates);
        const sides = await run(`(e => (e.style.cssText = 'writing-mode:vertical-rl;margin-inline:1px 2px;border-start-start-radius:3px', (s => [s.marginTop, s.marginInlineStart, s.marginBottom, s.borderTopRightRadius, s.borderStartStartRadius].join())(getComputedStyle(e))))(document.getElementById('last'))`);
        if (sides !== '1px,1px,2px,3px,3px') fail('logical sides: ' + sides);
        const closed = await run(`(e => (e.style.height = 'auto', e.offsetHeight, e.getAnimations().length))(document.getElementById('open'))`);
        if (closed !== 1) fail('a height that opens to auto: ' + closed);
        "#,
    &[(
      "page.html",
      "<head><style>body{margin:0;width:400px} i{display:block} #open{height:0;overflow:hidden;transition:height 1s;interpolate-size:allow-keywords}</style></head><body>\
             <div id=keyword style='width:fit-content;max-width:min-content;height:100px;max-height:max-content'><i style='width:40px;height:20px'></i><i style='width:40px;height:20px'></i></div>\
             <div id=calc style='width:calc-size(max-content,size*2);height:calc-size(auto,size + 10px)'><i style='width:50px;height:30px'></i></div>\
             <div style='height:40px;overflow:hidden'><div id=stretch style='height:stretch;width:stretch;margin:5px'></div></div>\
             <div id=trim style='margin-trim:block'><i style='margin:9px 0;height:20px'></i></div>\
             <div style='display:flex;align-items:last baseline;height:40px'><i id=first style='width:20px;height:20px;align-self:flex-start'></i><i id=last style='width:20px;height:40px'></i></div>\
             <div id=turned style='writing-mode:vertical-rl;padding:10px 5px'><i style='width:20px;height:20px'></i></div>\
             <div id=after style='height:20px'></div>\
             <table cellspacing=0 cellpadding=0 style='width:100px'><caption id=bottom style='caption-side:bottom;height:20px'></caption><tr><td height=40></table>\
             <div style='display:flex'><table id=framed cellspacing=0 cellpadding=0 style='width:50px'><caption style='height:20px'></caption><tr><td height=20></table></div>\
             <div id=below style='height:10px'></div>\
             <table id=wide cellspacing=0 cellpadding=0><tr><td width=20 height=20><td width=20><tr><td colspan=100 height=20></table>\
             <div id=self style='width:60px;height:calc-size(auto, size);display:grid;grid-template-columns:1fr'><i style='height:20px'></i><i style='height:30px'></i></div>\
             <div id=rows style='height:calc-size(fit-content, size + 10px)'><i style='height:40px'></i></div>\
             <div id=open><i style='height:50px'></i></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn children_of_inputs_and_images_have_no_boxes() {
  let (text, rects) = picture_rects(
    "kids.html",
    "<body class=w style='margin:0'><input type=radio id=r><input type=checkbox id=c style='display:grid'><input id=t><img id=m><script>\
         for (const id of ['r', 'c', 't', 'm']) { const el = document.getElementById(id); document.body.offsetWidth; el.append(document.createElement('form')); document.body.offsetWidth; el.firstChild.append(document.createElement('fieldset')); el.firstChild.firstChild.id = 'kid-' + id; }\
         </script></body>",
  );
  for id in ["r", "c", "t", "m"] {
    assert!(rects.contains_key(id), "{text}");
    assert!(
      rects
        .get(&format!("kid-{id}"))
        .is_none_or(|rect| rect.ends_with(",0,0")),
      "{text}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_heights_take_floats_canvases_margins_and_percentages_like_chrome() {
  run_hidden(
    r#"
        await load('page.html');
        const box = id => run(`(r => [r.top, r.height].map(Math.round).join())(document.getElementById('${id}').getBoundingClientRect())`);
        const is = async (id, want) => { const got = await box(id); if (got !== want) fail(id + ': ' + got + ', not ' + want); };
        await is('canvas', '0,40');
        await is('passes', '60,20');
        await is('after', '110,5');
        await is('grows', '125,26');
        await is('next', '151,5');
        await is('percent', '156,20');
        await is('ratio', '176,60');
        await is('half', '236,35');
        await is('open', '316,40');
        await is('mixed', '356,50');
        await is('least', '406,50');
        await is('stale', '456,50');
        await run(`document.getElementById('tall').style.height = '200px'`);
        await is('stale', '456,190');
        await run(`document.getElementById('tall').style.height = '40px'`);
        await is('stale', '456,30');
        for (const style of ['height:calc-size(auto, size + 1px)', 'overflow:hidden;height:calc-size(auto, size + 1px)']) {
          const time = await run(`(() => {
            let html = 'word word';
            for (let i = 0; i < 20; i++) html = '<div style="${style}"><div style="float:left;width:9px;height:9px"></div>' + html + '</div>';
            const host = document.createElement('div');
            document.body.append(host);
            const start = performance.now();
            host.innerHTML = html;
            const height = host.offsetHeight;
            host.remove();
            return height > 20 ? performance.now() - start : -1;
          })()`);
          if (time < 0 || time > 1000) fail('nested floats: ' + time);
        }
        const style = await run(`(e => (e.style.setProperty('-internal-lines', 'vertical-rl'), ['-internal-lines' in e.style, e.style.length, CSS.supports('-internal-lines', 'vertical-rl'), CSS.supports('flex', '1 1 calc-size(auto, size)')].join()))(document.getElementById('next'))`);
        if (style !== 'false,1,false,false') fail('internal properties: ' + style);
        "#,
    &[(
      "page.html",
      "<head><style>body{margin:0;width:400px} i{display:block}</style></head><body>\
             <div style='display:flex;height:calc-size(auto, size)'><canvas id=canvas width=50 height=40></canvas></div>\
             <div id=passes style='height:max-content;margin-top:20px'><i style='height:20px;margin-bottom:30px'></i></div>\
             <div id=after style='height:5px'></div>\
             <div id=grows style='height:calc-size(auto, size + 6px);margin-top:10px'><i style='height:20px;margin-bottom:30px'></i></div>\
             <div id=next style='height:5px'></div>\
             <div id=percent style='height:calc-size(auto, size + 10%)'><i style='height:20px'></i></div>\
             <div id=ratio style='width:100px;aspect-ratio:2;height:calc-size(auto, size + 10px)'></div>\
             <div style='height:80px'><div style='height:calc-size(stretch, size - 10px)'><i id=half style='height:50%'></i></div></div>\
             <div id=open style='min-height:max-content'><i style='height:50%'><i style='height:20px'></i></i><i style='height:20px'></i></div>\
             <div id=mixed style='height:60px;max-height:max-content'><i style='height:50%'></i><i style='height:20px'></i></div>\
             <div id=least style='height:20px;min-height:calc-size(max-content, size + 10px)'><i style='height:50%'></i><i style='height:30px'></i></div>\
             <div id=tall style='height:60px'><div style='height:100%'><div id=stale style='height:calc-size(stretch, size - 10px)'></div></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn floats_give_their_block_no_baseline_after_new_content() {
  run_hidden(
    r#"
        await load('float.html');
        await win.webContents.capturePage();
        await run("document.getElementById('f').insertAdjacentHTML('afterbegin', '<ul><li>a<li>b</ul>')");
        await win.webContents.capturePage();
        // Like Chrome, an inline-block with only a float sits on its bottom edge.
        const y = await run("document.getElementById('x').getBoundingClientRect().y");
        if (y !== 51.5) fail('the text after the inline-block is at ' + y + ' instead of 51.5');
        "#,
    &[(
      "float.html",
      "<body style='margin:0'><div id=f style='float:left;width:40px;height:30px'></div>\
             <div style='clear:both;font:20px/20px Helvetica'><span style='display:inline-block;width:50px;height:40px'>\
             <div style='float:left'>a</div></span><b id=x>x</b></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn floats_follow_an_earlier_float_outside_their_block() {
  run_hidden(
    r#"
        await load('float.html');
        await win.webContents.capturePage();
        await run("document.getElementById('a').style.height = '26px'");
        await win.webContents.capturePage();
        // A float is never higher than the top of an earlier float, also in another block.
        const y = await run("document.getElementById('r').getBoundingClientRect().y");
        if (y !== 26) fail('the right float is at ' + y + ' instead of 26');
        "#,
    &[(
      "float.html",
      "<body style='margin:0'><div style='height:20px'><div id=a style='height:22px'></div>\
             <div style='height:0'><div style='float:left;width:40px;height:30px'></div></div></div>\
             <div style='height:10px'><div id=r style='float:right;width:60px;height:50px'></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn lines_beside_a_float_move_when_it_changes_sides() {
  run_hidden(
    r#"
        await load('float.html');
        await win.webContents.capturePage();
        await run("document.getElementById('f').style.float = 'right'");
        await win.webContents.capturePage();
        const x = await run("document.getElementById('i').getBoundingClientRect().x");
        if (x !== 0) fail('the image is at ' + x + ' instead of 0');
        "#,
    &[(
      "float.html",
      "<body style='margin:0'><div id=f style='float:left;width:68px;height:42px'></div>\
             <div><img id=i width=10 height=10><div></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn nested_column_boxes_lay_out_the_same_each_time() {
  run_hidden(
    r#"
        await load('cols.html');
        await win.webContents.capturePage();
        await run("const h = document.getElementById('h'); let s = 'word word'; for (let i = 0; i < 6; i++) s = '<div style=\"border:1px solid;columns:2;height:calc-size(auto, size)\">' + s + '</div>'; h.innerHTML = s; h.offsetHeight; 0");
        await win.webContents.capturePage();
        "#,
    &[("cols.html", "<div id=h></div>")],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn zoom_scales_layout_and_reads_like_chrome() {
  let page = "<head><style>body{margin:0;font:16px Helvetica}\
         #a{zoom:2;width:100px;height:20px;padding:5px;border:3px solid red;margin:4px;font-size:10px}\
         #c{zoom:1.5;width:2rem;height:10px}#d{zoom:2;width:50px;height:30px;overflow:scroll}#e{height:100px;width:200px}</style></head>\
         <body><div id=a><div id=c></div></div><div id=d><div id=e></div></div><div id=g style='display:grid;width:200px;zoom:.8;grid-template-columns:30px 1fr 2fr;gap:4px'><i></i><i></i><i></i></div><script>\
         for (const el of document.querySelectorAll('[id]')) globalThis[el.id] = el;\
         globalThis.at = el => { const r = el.getBoundingClientRect(); return [r.x, r.y, r.width, r.height].join(' '); };\
         </script></body>";
  let text = run_hidden(
    r#"
        await load('zoom.html');
        const step = async (name, code) => console.log('ZOOM ' + name + ' ' + await run(code));
        await step('rect', "at(a)");
        await step('offset', "[a.offsetLeft, a.offsetTop, a.offsetWidth, a.clientWidth].join()");
        await step('style', "const s = getComputedStyle(a); [s.width, s.padding, s.fontSize, s.zoom].join()");
        await step('nested', "[at(c), getComputedStyle(c).width, getComputedStyle(c).height].join()");
        await step('scroll', "d.scrollTop = 20; [d.scrollTop, d.scrollHeight, d.clientHeight, at(e)].join()");
        await step('tracks', "getComputedStyle(g).gridTemplateColumns.split(' ').every((v,i) => Math.abs(parseFloat(v) - g.children[i].getBoundingClientRect().width / .8) < .001)");
        await step('dynamic', "a.style.zoom = '1'; at(a)");
        "#,
    &[("zoom.html", page)],
  );
  for line in [
    "rect 8 8 232 72",
    "offset 4,4,116,110",
    "style 100px,5px,10px,2",
    "nested 24 24 96 30,32px,10px",
    "scroll 20,100,30,0 48 400 200",
    "tracks true",
    "dynamic 4 4 116 36",
  ] {
    assert!(text.contains(&format!("ZOOM {line}\n")), "{line}: {text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn animations_follow_first_frames_seeks_shorthands_and_shadow_trees() {
  run_hidden(
    r#"
        await load('page.html');
        const transition = await run(`[Math.round(document.getElementById('t').getBoundingClientRect().width), document.getElementById('t').getAnimations().length].join()`);
        if (transition !== '70,1') fail('a change in the first animation frame starts a transition: ' + transition);
        const seek = await run(`(() => { const a = document.getElementById('a'), animation = a.getAnimations()[0], width = () => a.getBoundingClientRect().width;
          animation.pause(); animation.currentTime = 5000; const half = width(); animation.currentTime = 2000;
          return [half, width(), getComputedStyle(a).width].join(); })()`);
        if (seek !== '60,30,30px') fail('a seek lays out at the next read: ' + seek);
        const lists = await run(`(() => { const root = document.getElementById('h').shadowRoot;
          return [document.getAnimations().length, root.getAnimations().length, document.getElementById('h').getAnimations({ subtree: true }).length].join(); })()`);
        if (lists !== '2,1,0') fail('each tree lists its own animations: ' + lists);
        const longhands = await run(`(() => { const s = document.createElement('div').style; s.animation = 'k 2s ease-in 1s 3 alternate both paused';
          const one = [s.animationName, s.animationDuration, s.animationDelay, s.animationIterationCount, s.animationTimeline];
          s.animationDuration = '5s'; s.animation = 'z 7s'; s.transition = 'width 3s linear';
          return [...one, s.animationDuration, s.animationName, s.transitionProperty, s.transitionDuration, s.transitionDelay].join(); })()`);
        if (longhands !== 'k,2s,1s,3,auto,7s,z,width,3s,0s') fail('shorthands give their longhands: ' + longhands);
        for (const top of [40, 80, 20, 0]) { await run(`document.getElementById('s').scrollTop = ${top}`); await win.webContents.capturePage(); }
        "#,
    &[(
      "page.html",
      "<head><style>body{margin:0} #t{width:20px;height:10px;transition:width 100s linear -50s}\
             #a{height:10px;animation:k 10s linear} @keyframes k{from{width:10px}to{width:110px}}\
             #s{width:100px;height:60px;overflow:auto}</style></head><body><div id=t></div><div id=a></div>\
             <div id=s><div style='height:40px'></div><div id=h></div><div style='height:200px'></div></div>\
             <script>const t = document.getElementById('t'); requestAnimationFrame(() => { t.style.width = '120px'; });\
             document.getElementById('h').attachShadow({ mode: 'open' }).innerHTML = '<style>@keyframes k{from{opacity:.2}to{opacity:1}}\
             i{display:block;height:20px;background:blue;animation:k 1s linear infinite}</style><i></i>';</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn column_items_clamped_by_max_height_keep_the_column_and_line_heights_like_chrome() {
  // Debug builds lay out again from scratch and panic when the kept line has another height.
  run_hidden(
    r#"
        await load('page.html');
        const read = () => run(`['b', 'n', 'c'].map(id => document.getElementById(id).getBoundingClientRect().height).concat(document.body.getBoundingClientRect().height).join()`);
        const before = await read();
        await run("document.getElementById('n').style.height = '20px'");
        await win.webContents.capturePage();
        const after = await read();
        if (before !== '0,0,0,36.390625' || after !== before) fail('heights: ' + before + ' ' + after);
        "#,
    &[(
      "page.html",
      "<body style='margin:0;font:13px/1.4 Helvetica'><div id=b style='display:inline-flex;flex-direction:column;width:260px'>\
             <div id=n style='max-height:0;overflow:hidden'>one two three four five six seven eight nine ten</div></div>\
             <div id=c style='display:flex;flex-direction:column;width:200px'><div style='max-height:0;overflow:hidden'>a<br>b</div></div><i>x</i></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn tables_lay_out_in_the_renderer_like_chrome() {
  // Percent columns over 100%, a fixed table that its first row widens, the free height of a table with a caption,
  // a cell height and margins, a table beside a float, a row span cut at its group, two header and footer groups,
  // percent math, and a row span that centers its content. The numbers are Chrome's.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('table.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "table.html",
      "<body style='margin:0;font:16px/20px Helvetica'><style>td{padding:1px}</style><div class=w><table style=\"width:300px\"><tr><td id=p1 style=\"width:70%\">a</td><td id=p2 style=\"width:70%\">b</td></tr></table></div><div class=w><table id=f style=\"table-layout:fixed;width:100px\"><tr><td style=\"width:80px\">a</td><td style=\"width:80px\">b</td></tr></table></div><div class=w><table id=h style=\"height:120px\"><caption>cap</caption><tr><td id=h1>a</td></tr><tr style=\"height:50px\"><td id=h2>b</td></tr></table></div><div class=w><table><tr><td id=c style=\"height:5px;padding:10px;margin:10px\">c</td></tr></table></div><div class=w style=\"width:300px\"><div style=\"float:left;width:80px;height:40px\"></div><table id=b><tr><td>beside</td></tr></table></div><div class=w><table><tbody><tr><td rowspan=3 id=r1>cut</td><td>x</td></tr></tbody><tbody><tr><td id=r2>y</td><td id=r3>z</td></tr></tbody></table></div><div class=w><table><tfoot><tr><td id=s1>f1</td></tr></tfoot><tfoot><tr><td id=s2>f2</td></tr></tfoot><tbody><tr><td id=s3>b</td></tr></tbody><thead><tr><td id=s4>h1</td></tr></thead><thead><tr><td id=s5>h2</td></tr></thead></table></div><div class=w><table style=\"width:400px\"><tr><td id=m1 style=\"width:min(50%,60%)\">a</td><td id=m2 style=\"width:max(0px,50%)\">b</td><td id=m3>c</td></tr></table></div><div class=w><table><tr><td rowspan=2><span id=v>mid</span></td><td>x<br>x</td></tr><tr><td>y<br>y</td></tr></table></div></body>",
    )],
  );
  let rects = rects(&text);
  let expected = [
    ("p1", "2,2,205.8,22"),
    ("p2", "209.8,2,88.2,22"),
    ("f", "0,0,170,26"),
    ("h", "0,0,25.8,140"),
    ("h1", "2,22,21.8,64"),
    ("h2", "2,88,21.8,50"),
    ("c", "2,2,28,40"),
    ("b", "80,0,53.15,26"),
    ("r1", "82,2,23.34,22"),
    ("r2", "82,26,23.34,22"),
    ("r3", "107.34,26,10,22"),
    ("s1", "2,98,19.8,22"),
    ("s2", "2,26,19.8,22"),
    ("s3", "2,50,19.8,22"),
    ("s4", "2,2,19.8,22"),
    ("s5", "2,74,19.8,22"),
    ("m1", "2,2,196,22"),
    ("m2", "200,2,102.21,22"),
    ("m3", "304.21,2,93.79,22"),
    ("v", "3,35.5,25.78,18.5"),
  ];
  for (id, rect) in expected {
    assert_eq!(rects[id], rect, "{id}: {text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn tables_beside_floats_with_heights_and_insets_lay_out_like_chrome() {
  // A table that doesn't fit beside a float goes below it. The height of a table is a least height that its rows
  // can pass, and a flex line or a grid area doesn't stretch it. An absolute table with both insets and a table of
  // percent width in a box that shrinks to fit take the width of their content. The numbers are Chrome's.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('table.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "table.html",
      "<body style='margin:8px;font:14px/1.4 Helvetica'><style>table{margin:0;border-spacing:4px}td,caption{padding:2px}.w{height:150px;width:300px;position:relative;overflow:hidden}</style>\
       <div class=w><div style='float:left;width:200px;height:50px'></div><table id=a><tr><td>wordwordwordword</td><td>abc</td></tr></table></div>\
       <div class=w style='display:flex;height:140px'><table id=f style='height:60px'><tr><td>a</td></tr></table></div>\
       <div class=w><table id=b style='height:100px;max-height:30px'><tr><td>a</td></tr></table></div>\
       <div class=w style='display:flex;height:140px'><table id=c style='height:60px'><caption>c</caption><tr><td>a</td></tr></table></div>\
       <div class=w style='display:grid;grid-template-rows:140px;width:500px'><table id=g style='height:60px'><caption>c</caption><tr><td>a</td></tr></table></div>\
       <div class=w><table id=h style='position:absolute;left:0;right:0'><tr><td>abs both</td></tr></table></div>\
       <div class=w><div style='display:inline-block'><table id=p style='width:100%'><tr><td style='width:50%'>in shrink box</td><td>b b</td></tr></table></div></div></body>",
    )],
  );
  let rects = rects(&text);
  let expected = [
    ("a", "0,50,163.96,31.59"),
    ("f", "0,0,19.79,60"),
    ("b", "0,0,19.79,31.59"),
    ("c", "0,0,19.79,83.59"),
    ("g", "0,0,500,83.59"),
    ("h", "0,0,65.71,31.59"),
    ("p", "0,0,177.19,31.59"),
  ];
  for (id, rect) in expected {
    assert_eq!(rects[id], rect, "{id}: {text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn table_cells_on_a_baseline_move_their_content_like_chrome() {
  // A cell on the baseline of its row keeps filling the row and moves its content down to the baseline, also in a
  // rowspan cell. A cell without a line gives the bottom of its content. The rows grow by the content below the
  // baseline, and a row without cells on a baseline gives an inline table the bottom of a cell's content.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('table.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "table.html",
      "<body style='margin:0;font:14px/1.4 Helvetica'><style>table{border-spacing:4px}td{padding:2px;vertical-align:baseline}</style>\
       <div class=w><table><tr><td id=a style='font-size:30px'>Big</td><td style='padding-top:20px'><span id=b>pad</span></td>\
       <td style='vertical-align:middle;height:80px'>m</td><td><span id=c>s</span></td></tr><tr><td id=d rowspan=2><span id=e>s</span></td>\
       <td id=f style='font-size:30px'>Big<br>Big</td><td style='height:60px'><div id=g style='height:20px'></div></td><td><span id=h>s</span></td></tr>\
       <tr><td>y</td></tr></table>a<table id=i style='display:inline-table'><tr><td style='vertical-align:middle;height:40px'>x</td></tr></table>\
       <span id=j>b</span></div></body>",
    )],
  );
  let rects = rects(&text);
  // Chrome's tops and heights.
  let expected = [
    ("a", 4., 84.),
    ("b", 25.5, 16.),
    ("c", 25.5, 16.),
    ("d", 92., 115.59),
    ("e", 112., 16.),
    ("f", 92., 88.),
    ("g", 105., 20.),
    ("h", 112., 16.),
    ("i", 211.59, 52.),
    ("j", 244.59, 16.),
  ];
  for (id, top, height) in expected {
    let rect: Vec<f32> = rects[id].split(',').map(|v| v.parse().unwrap()).collect();
    assert!(
      (rect[1] - top).abs() < 0.2 && (rect[3] - height).abs() < 0.2,
      "{id}: {rect:?} {text}"
    );
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn tables_that_fill_a_shrink_to_fit_box_keep_its_width() {
  // The columns that fill the width of a table can add up to a bit more than it, which must not widen the table.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('table.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "table.html",
      "<body style='margin:8px;font:14px/1.4 Helvetica'><style>table{border-spacing:3px}td{padding:2px}</style>\
       <div class=w style='width:334px'><div style='width:70%'><div style='display:inline-block'><table id=t><tr>\
       <td>inline-block table with some words that may wrap</td><td>x</td></tr></table></div></div></div></body>",
    )],
  );
  // Chrome's width.
  assert_eq!(rects(&text)["t"].split(',').nth(2), Some("233.8"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn tables_and_grids_with_calc_size_widths_apply_the_function_once() {
  // `calc-size(fit-content, size + 40px)` adds 40px to the content width once, in a block, in a right to left box,
  // which lays out its children in flexbox, and on a grid.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('table.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "table.html",
      "<body style='margin:8px;font:14px/1.4 Helvetica'><style>table{border-spacing:3px}td{padding:2px}</style>\
       <div class=w style='width:500px'><table id=a style='width:calc-size(fit-content, size + 40px)'><tr>\
       <td>calc-size table</td><td>x</td></tr></table><div dir=rtl><table id=b style='width:calc-size(fit-content, size + 40px)'>\
       <tr><td>calc-size table</td><td>x</td></tr></table></div><div id=c style='display:grid;grid-template-columns:auto auto;\
       width:calc-size(fit-content, size + 40px)'><span>calc-size grid</span><span>x</span></div></div></body>",
    )],
  );
  let rects = rects(&text);
  // Chrome's numbers.
  assert_eq!(
    ["a", "b", "c"].map(|id| &*rects[id]),
    [
      "0,0,152.7,29.59",
      "347.3,29.59,152.7,29.59",
      "0,59.19,128.7,19.59"
    ],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn cells_ignore_min_and_max_heights_and_spanning_cell_heights_leave_the_free_height_to_rows() {
  // Like Chrome, `min-height` and `max-height` of a cell don't apply, and a cell with a height that spans rows keeps
  // its first row in the free height of the table.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('table.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "table.html",
      "<body style='margin:8px;font:14px/1.4 Helvetica'><style>table{border-spacing:3px}td{padding:2px}</style>\
       <div class=w><table style='height:200px'><tr><td id=f rowspan=2 style='height:100px'>f</td><td id=g>g</td></tr>\
       <tr><td id=h>h</td></tr><tr><td id=i>i</td></tr></table><table style='height:150px'><tr><td id=n \
       style='min-height:10px'>n</td></tr><tr><td id=o>o</td></tr></table><table><tr><td id=a style='min-height:50px'>\
       a</td></tr></table><table><tr><td id=b style='height:50px;max-height:20px'>b</td></tr></table></div></body>",
    )],
  );
  let rects = rects(&text);
  let height = |id: &str| rects[id].split(',').nth(3).unwrap().parse::<f32>().unwrap();
  // Chrome's heights.
  for (id, chrome) in [
    ("f", 155.39),
    ("g", 76.2),
    ("h", 76.2),
    ("i", 35.61),
    ("n", 70.5),
    ("o", 70.5),
    ("a", 23.59),
    ("b", 54.),
  ] {
    assert!((height(id) - chrome).abs() < 0.05, "{id}: {text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn tables_without_columns_have_no_border_spacing() {
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('table.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "table.html",
      "<body style='margin:8px;font:14px/1.4 Helvetica'><style>table{border-spacing:3px 5px}</style><div class=w>\
       <table id=a></table><table id=b style='padding:4px;border:2px solid'><tr style='height:20px'></tr>\
       <tr id=r style='height:10px'></tr></table></div></body>",
    )],
  );
  let rects = rects(&text);
  // Chrome's numbers.
  assert_eq!(
    ["a", "b", "r"].map(|id| &*rects[id]),
    ["0,0,0,0", "0,0,12,42", "6,26,0,10"],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn inline_blocks_take_no_last_line_from_a_table() {
  // Like Chrome, an inline-block whose last child is a table has its baseline at its bottom, or at a line before it.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('table.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "table.html",
      "<body style='margin:8px;font:14px/1.4 Helvetica'><style>table{margin:0;border-spacing:4px}td{padding:2px}\
       .w{height:110px;width:400px}</style><div class=w>a<span style='display:inline-block'><table><tr>\
       <td style='font-size:30px'>Big</td></tr></table></span><span id=a>b</span></div><div class=w>a<span \
       style='display:inline-block'>x<table><tr><td style='font-size:30px'>Big</td></tr></table></span><span id=b>b</span>\
       </div></body>",
    )],
  );
  let rects = rects(&text);
  // Chrome's numbers.
  assert_eq!(
    ["a", "b"].map(|id| &*rects[id]),
    ["63.15,41,7.79,16", "63.15,1.5,7.79,16"],
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn the_free_height_of_a_table_skips_rows_with_a_height_of_a_cell() {
  // Like a row with a height of its own, a row whose cell has a height takes no part of the free height of a table.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('table.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "table.html",
      "<body style='margin:8px;font:14px/1.4 Helvetica'><style>table{border-spacing:4px}td{padding:2px}</style>\
       <div class=w><table style='height:80px'><tr><td id=a>a</td></tr><tr><td id=b style='height:30px'>b</td></tr></table>\
       <table style='height:100px'><tr style='height:20px'><td id=c>c</td></tr><tr><td id=d style='height:10px'>d</td></tr>\
       <tr><td id=e>e</td></tr></table></div></body>",
    )],
  );
  let rects = rects(&text);
  // Chrome's numbers.
  assert_eq!(
    ["a", "b", "c", "d", "e"].map(|id| &*rects[id]),
    [
      "4,4,11.79,34",
      "4,42,11.79,34",
      "4,84,11.79,23.59",
      "4,111.59,11.79,23.59",
      "4,139.19,11.79,36.81"
    ],
    "{text}"
  );
}

// Chrome rounds to 1/64 px, so values within a tenth of a pixel are the same.
fn near(rects: &std::collections::HashMap<String, String>, expected: &[(&str, [f32; 4])]) -> bool {
  expected.iter().all(|(id, want)| {
    let got: Vec<f32> = rects[*id].split(',').map(|v| v.parse().unwrap()).collect();
    got
      .iter()
      .zip(want)
      .all(|(got, want)| (got - want).abs() < 0.1)
  })
}

#[test]
#[ignore = "requires the macOS window server"]
fn ratios_of_content_boxes_add_padding_and_borders_like_chrome() {
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('ratio.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "ratio.html",
      "<body style='margin:0;font:13px/1.3 Helvetica'><style>.r{aspect-ratio:2;padding:10px;border:5px solid}</style><div class=w>\
         <div class=r id=a style='width:300px'></div>\
         <div style='display:flex;align-items:flex-start'><div class=r id=b style='height:40px'></div></div>\
         <div style='display:grid;grid-template-columns:200px;align-items:start'><div class=r id=c></div></div>\
         <div class=r id=d style='display:grid;width:300px;grid-template-columns:1fr'><div></div></div>\
         <span class=r id=e style='display:inline-block;width:80px'></span>\
         <div style='display:grid;grid-template-columns:200px;align-items:start'>\
         <div class=r id=f style='box-sizing:border-box;width:100px'>text taller than ratio</div></div></div></body>",
    )],
  );
  let rects = rects(&text);
  let expected = [
    ("a", [0., 0., 330., 180.]),
    ("b", [0., 180., 110., 70.]),
    ("c", [0., 250., 200., 115.]),
    ("d", [0., 365., 330., 180.]),
    ("e", [0., 545., 110., 70.]),
    ("f", [0., 619.4, 100., 63.8]),
  ];
  assert!(near(&rects, &expected), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn grid_items_add_percent_padding_to_sizes_of_their_content_box_like_chrome() {
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('grid.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "grid.html",
      "<body style='margin:0'><div class=w>\
         <div style='display:grid;width:400px;grid-template-columns:auto 1fr'>\
         <div id=a style='width:100px;padding:0 10%'></div><div id=b></div>\
         <div id=c style='height:40px;padding-top:10%'></div><div></div>\
         <div id=d style='max-width:50px;padding-left:20%;min-height:10px'></div></div>\
         <div style='display:grid;width:400px;grid-template-columns:1fr 1fr'>\
         <div style='display:contents'><div id=e style='width:50px;height:20px;padding:5%'></div></div></div></div></body>",
    )],
  );
  let rects = rects(&text);
  let expected = [
    ("a", [0., 0., 120., 0.]),
    ("b", [100., 0., 300., 0.]),
    ("c", [0., 0., 100., 50.]),
    ("d", [0., 50., 70., 10.]),
    ("e", [0., 60., 70., 40.]),
  ];
  assert!(near(&rects, &expected), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn turned_items_of_grids_and_tables_size_their_tracks_like_chrome() {
  // A turned item stretches in its area, and its content sizes its track, also from a stretched box in it.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('turned.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "turned.html",
      "<body style='margin:0;font:13px/1.3 Helvetica'><style>.r{writing-mode:vertical-rl}</style><div class=w>\
         <div style='display:grid;width:400px;grid-template-columns:1fr 1fr;align-items:start'>\
         <div class=r id=a style='height:80px'>vertical text one</div>\
         <div class=r id=b style='height:80px;justify-self:start'>vertical text one</div></div>\
         <div style='display:grid;width:400px;grid-template-columns:auto 1fr'><div class=r id=c>auto column</div>\
         <div style='display:flex;flex-direction:column'><div class=r id=d>stretched in a column</div></div></div>\
         <table style='border-spacing:0'><tr><th class=r id=e>head</th><td id=f>cell</td></tr></table></div></body>",
    )],
  );
  let rects = rects(&text);
  let expected = [
    ("a", [0., 0., 200., 80.]),
    ("b", [200., 0., 33.8, 80.]),
    ("c", [0., 80., 16.9, 123.57]),
    ("d", [16.9, 80., 383.1, 123.57]),
    ("e", [0., 203.57, 18.9, 32.34]),
    ("f", [18.9, 203.57, 21.51, 32.34]),
  ];
  assert!(near(&rects, &expected), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn ratios_of_content_boxes_take_sizes_from_stretched_and_own_heights_like_chrome() {
  // A flex item takes its width from its stretched height, and a grid item with a height keeps it. A cell with
  // percent padding gives its column only its width, and a turned grid gives its used tracks.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('ratio.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            console.log('TRACKS ' + await run("['gridTemplateColumns', 'gridTemplateRows'].map(name => getComputedStyle(document.getElementById('g'))[name]).join(' / ')"));
            "#
    ),
    &[(
      "ratio.html",
      "<body style='margin:0;font:14px/1.4 Helvetica'><style>.r{aspect-ratio:2;padding:10px;border:5px solid}</style><div class=w>\
         <div style='display:flex;height:80px'><div class=r id=a></div><div class=r id=b style='width:60px'></div></div>\
         <div style='display:grid;grid-template-columns:200px;align-items:start'>\
         <div class=r id=c style='height:30px;justify-self:start;padding:4px 20px'></div></div>\
         <table style='width:300px'><tr><td id=d style='width:60px;padding:0 10%'>cell</td><td id=e>c2</td></tr></table>\
         <div id=g style='display:grid;height:150px;width:300px;writing-mode:vertical-rl;grid-template-columns:1fr 1fr;\
         grid-template-rows:50px 1fr'><div>a</div><div>b</div></div></div></body>",
    )],
  );
  let rects = rects(&text);
  let expected = [
    ("a", [0., 0., 130., 80.]),
    ("b", [130., 0., 90., 80.]),
    ("c", [0., 80., 110., 48.]),
    ("d", [2., 130., 60., 21.59]),
    ("e", [64., 130., 234., 21.59]),
  ];
  assert!(near(&rects, &expected), "{text}");
  assert!(text.contains("TRACKS 75px 75px / 50px 250px"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn a_box_with_a_ratio_takes_its_new_content_height_after_a_padding_change() {
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('ratio.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            await run("for (const el of document.querySelectorAll('.r')) el.style.padding = '4px 20px'");
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "ratio.html",
      "<body style='margin:0;font:14px/1.4 Helvetica'><style>.r{aspect-ratio:2;padding:10px;border:5px solid}</style><div class=w>\
         <div style='display:grid;grid-template-columns:200px;align-items:start'>\
         <div class=r id=a style='box-sizing:border-box;width:100px'>text taller than ratio</div></div>\
         <div class=r id=b style='width:100px'>text that is taller than ratio</div></div></body>",
    )],
  );
  let rects = rects(&text);
  let expected = [("a", [0., 0., 100., 96.38]), ("b", [0., 96.38, 150., 68.])];
  assert!(near(&rects, &expected), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn turned_grid_items_cells_controls_and_absolute_boxes_take_their_sizes_like_chrome() {
  // A turned item shrinks to a fixed area, a cell has no ratio, a control adds its padding once, and an absolute
  // box takes its width from its insets' height, or the height of its ratio from its insets' width.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('boxes.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "boxes.html",
      "<body style='margin:0;font:14px/1.4 Helvetica'><style>.r{aspect-ratio:2;padding:10px;border:5px solid}</style><div class=w>\
         <div style='display:grid;grid-template-columns:60px 60px;grid-template-rows:50px'>\
         <div id=a style='writing-mode:vertical-rl'>a long vertical text that does not fit</div></div>\
         <table style='border-spacing:0'><tr><td class=r id=b style='width:100px'>b</td>\
         <td id=c style='aspect-ratio:2;width:100px'>c</td></tr></table>\
         <input class=r id=d><textarea class=r id=e style='width:100px'></textarea>\
         <div style='position:relative;height:120px;width:600px'><div class=r id=f style='position:absolute;left:0;top:0;bottom:0'></div>\
         <div class=r id=g style='position:absolute;left:300px;right:0;top:0;bottom:0'></div></div></div></body>",
    )],
  );
  let rects = rects(&text);
  let expected = [
    ("a", [0., 0., 60., 50.]),
    ("b", [0., 50., 130., 49.59]),
    ("c", [130., 50., 102., 49.59]),
    ("d", [0., 125.59, 169., 99.5]),
    ("e", [169., 99.59, 130., 80.]),
    ("f", [0., 225.09, 210., 120.]),
    ("g", [300., 225.09, 300., 165.]),
  ];
  assert!(near(&rects, &expected), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn border_boxes_with_a_ratio_grow_to_their_content_and_collapsed_cells_share_borders_like_chrome() {
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('ratio.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "ratio.html",
      "<body style='margin:0;font:14px/1.4 Helvetica'><style>.q{aspect-ratio:3;width:90px;box-sizing:border-box;\
         padding:5px 12px;border:2px solid}</style><div class=w>\
         <div class=q id=a>text that is much taller than the ratio of this box</div>\
         <div class=q id=b style='overflow:hidden'>text that is much taller than the ratio of this box</div>\
         <div style='display:flex;align-items:flex-start'><div class=q id=c>text that is much taller than the ratio</div></div>\
         <table style='border-collapse:collapse'><tr><td id=d style='width:60px;padding:5px 12px;border:2px solid'>x</td>\
         <td id=e style='width:40px;padding:6px 10%;border:3px solid'>y</td></tr></table></div></body>",
    )],
  );
  let rects = rects(&text);
  // A collapsed cell gives its column half of the borders it shares, and no percent padding.
  let expected = [
    ("a", [0., 0., 90., 131.56]),
    ("b", [0., 131.56, 90., 30.]),
    ("c", [0., 161.56, 90., 92.38]),
    ("d", [1., 255.44, 86.5, 34.59]),
    ("e", [87.5, 255.44, 43., 34.59]),
  ];
  assert!(near(&rects, &expected), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn turned_boxes_take_the_sizes_that_layout_gives_their_frame_like_chrome() {
  // Layout lays out the box in the frame with the axes swapped: a stretched item keeps its max size, and a size of
  // its own wins over its area.
  let text = run_hidden(
    &format!(
      r#"{RECTS}
            await load('turned.html');
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            "#
    ),
    &[(
      "turned.html",
      "<body style='margin:0;font:14px/1.4 Helvetica'><style>.r{writing-mode:vertical-rl}</style><div class=w>\
         <div style='display:grid;width:400px;grid-template-columns:repeat(3,auto)'>\
         <div class=r id=a style='height:60px'>long vertical text that wraps</div><div id=b>h</div>\
         <div class=r id=c style='max-height:40px'>max h vertical words</div></div>\
         <div class=r id=d style='height:100px'>v <div id=e style='writing-mode:horizontal-tb'>horiz in</div></div>\
         <div style='display:grid;grid-template-columns:200px;grid-template-rows:150px'>\
         <div class=r id=f style='height:90px'>own height wins</div></div>\
         <div style='display:flex;align-items:flex-start'><div class=r id=g>flex item text</div>\
         <div class=r id=h style='width:50px'>wide</div></div></div></body>",
    )],
  );
  let rects = rects(&text);
  let expected = [
    ("a", [0., 0., 163.39, 60.]),
    ("c", [256.2, 0., 143.8, 40.]),
    ("d", [0., 60., 64.73, 100.]),
    ("f", [0., 160., 200., 90.]),
    ("g", [0., 310., 19.59, 78.59]),
    ("h", [19.59, 310., 50., 28.8]),
  ];
  assert!(near(&rects, &expected), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn content_width_limits_follow_changes_to_grid_tracks_like_chrome() {
  let text = run_hidden(
    r#"await load('limits.html');
       const widths = () => run("['direct','flex','pad','tail'].map(id=>document.getElementById(id).getBoundingClientRect().width).join(',')");
       console.log('BEFORE ' + await widths());
       await run("document.querySelectorAll('.grid').forEach(e=>e.style.gridTemplateColumns='112px 88px')");
       console.log('AFTER ' + await widths());"#,
    &[(
      "limits.html",
      r#"<!doctype html><style>
      body{margin:0;width:140px}.grid{display:grid;grid-template-columns:81px 59px;gap:7px}
      </style><div id=direct class=grid style="width:50px;min-width:max-content"></div>
      <div style="display:flex;width:250px"><div id=flex style="flex:0 1 230px;max-width:max-content">
      <div class=grid></div></div><div id=tail style="flex:1"></div></div>
      <div id=pad style="width:10px;min-width:calc-size(max-content,size + 13px);padding:0 5px"><div class=grid></div></div>"#,
    )],
  );
  assert!(text.contains("BEFORE 147,147,170,103"), "{text}");
  assert!(text.contains("AFTER 207,207,230,43"), "{text}");
}
