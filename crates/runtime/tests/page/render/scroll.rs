use super::*;

#[test]
#[ignore = "requires the macOS window server"]
fn absolute_boxes_keep_their_static_place_in_the_line_and_out_of_the_scroll_range() {
  run_hidden(
    r#"
        await load('page.html');
        const box = await run(`(r => [r.left, r.top].map(Math.round).join())(document.getElementById('i').getBoundingClientRect())`);
        const end = await run(`Math.round((g => (g.selectNodeContents(document.getElementById('p').firstChild), g.getClientRects()[1].right))(document.createRange()))`);
        if (box !== end + ',20') fail('the box at the top of the second line, after its text: ' + box + ' text end ' + end);
        const height = await run(`document.getElementById('p').getBoundingClientRect().height`);
        if (height !== 40) fail('the paragraph stays two lines: ' + height);
        const left = await run(`parseFloat(getComputedStyle(document.getElementById('q'), '::after').left)`);
        if (!(left > 15 && left < 40)) fail('an ::after after its text: ' + left);
        const width = await run(`document.documentElement.scrollWidth`);
        if (width !== 400) fail('a box placed in another block scrolls from where it is: ' + width);
        "#,
    &[(
      "page.html",
      "<head><style>body{margin:0;font:16px Helvetica} #p{width:120px;line-height:20px} #p i{position:absolute;width:10px;height:10px}\
             #q{position:relative;width:200px} #q::after{content:'';position:absolute;top:0;width:10px;height:10px}\
             #w{margin-left:100px} #w>u{position:absolute;left:300px;width:30px;height:30px}</style></head>\
             <body><div id=p>one two three four<i id=i></i> five</div><div id=q>abc</div><div id=w><u></u>x</div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn scroll_anchors_keep_the_content_in_view() {
  run_hidden(
    r#"
        await load('page.html');
        const step = async code => { const out = await run(code); await win.webContents.capturePage(); return out; };
        const read = () => run(`[...'abcde'].map(id => document.getElementById(id).scrollTop).join()`);
        await step(`for (const id of 'abcd') document.getElementById(id).scrollTop = 60`);
        const sync = await step(`for (const id of 'abcde') document.getElementById(id + '1').style.height = '30px';
            document.getElementById('c3').style.position = 'relative'; document.getElementById('a').offsetTop;
            document.getElementById('a').scrollTop`);
        if (sync !== 70) fail('a layout for a script: ' + sync);
        const grown = await read();
        if (grown !== '70,60,60,70,0') fail('grown: ' + grown);
        await step(`for (const id of 'abcd') document.getElementById(id + '2').style.height = '0'`);
        const shrunk = await read();
        if (shrunk !== '50,60,60,50,0') fail('shrunk: ' + shrunk);
        await step(`document.getElementById('a').scrollTop = 0; document.getElementById('a3').style.height = '50px'`);
        const top = await read();
        if (top !== '0,60,60,50,0') fail('at the top: ' + top);
        await step('scrollTo(0, 300)');
        const page = await step(`document.getElementById('p1').style.height = '30px'; scrollY`);
        if (page !== 310) fail('the page: ' + page);
        // As in Chrome, a move for an anchor fires a scroll event, at the start of the next frame.
        await win.webContents.capturePage({ x: 0, y: 0, width: 1, height: 1 });
        const events = await run(`events.join()`);
        if (!events.startsWith('a60,a70,') || !events.endsWith(',p300,p310')) fail('scroll events: ' + events);
        "#,
    &[(
      "page.html",
      "<head><style>.s{display:inline-block;width:60px;height:100px;overflow:auto}\
             .s>div,#p>div{height:20px}</style></head><body style='margin:0'>\
             <div id=a class=s></div><div id=b class=s style='overflow-anchor:none'></div><div id=c class=s></div>\
             <div id=d class=s></div><div id=e class=s></div><div id=p></div>\
             <script>for (const id of 'abcdep') { const box = document.getElementById(id);\
             for (let i = 0; i < 40; i++) box.append(Object.assign(document.createElement('div'), { id: id + i, textContent: i })); }\
             document.getElementById('d3').style.overflowAnchor = 'none';\
             globalThis.events = []; document.getElementById('a').addEventListener('scroll', e => events.push('a' + e.target.scrollTop));\
             addEventListener('scroll', () => events.push('p' + scrollY));</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn a_layout_that_clamps_the_offset_keeps_the_scroll_anchor_where_it_shows_like_chrome() {
  run_hidden(
    r#"
        await load('page.html');
        const step = async code => { const out = await run(code); for (let i = 0; i < 4; i++) await win.webContents.capturePage(); return out; };
        await step(`document.getElementById('s').scrollTop = 100; scrollTo(0, 1000)`);
        await step(`document.getElementById('c').style.height = '200px'; document.getElementById('p').style.height = '600px'`);
        const clamped = await run(`[document.getElementById('s').scrollTop, scrollY].join()`);
        const end = await run(`document.documentElement.scrollHeight - innerHeight`);
        if (clamped !== '80,' + end) fail('clamped: ' + clamped + ', the end of the page at ' + end);
        await step(`for (const box of [document.getElementById('s'), document.body]) box.append(Object.assign(document.createElement('div'), { style: 'height:60px' }))`);
        const grown = await run(`[document.getElementById('s').scrollTop, scrollY].join()`);
        if (grown !== clamped) fail('content added below: ' + grown + ' instead of ' + clamped);
        const events = await run(`events.toSorted().join()`);
        if (events !== `p1000,p${end},s100,s80`) fail('scroll events: ' + events);
        "#,
    &[(
      "page.html",
      "<body style='margin:0'><div id=s style='width:200px;height:120px;overflow:auto'><div id=c style='height:2000px'></div></div>\
             <div id=p style='height:3000px'></div><script>globalThis.events = []; const s = document.getElementById('s');\
             s.addEventListener('scroll', () => events.push('s' + s.scrollTop)); addEventListener('scroll', () => events.push('p' + scrollY));</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn layouts_before_a_frame_do_not_clamp_the_offset_for_good_like_chrome() {
  // An absolute box turns static and back at the end of the page. The read of the static box clamps the offset for
  // the shorter page (the span), and the first pass after the box turns absolute again doesn't have its static
  // place yet (the div). As in Chrome, the offset that a later pass before the frame can take again comes back.
  run_hidden(
    r#"
        await load('page.html');
        const got = await run(`(async () => {
            const out = [];
            for (const tag of ['div', 'span']) {
              await new Promise(resolve => setTimeout(resolve, 0));
              document.body.innerHTML = "<div style='height:700px'></div><div id=p style='height:30px'></div><table><tr>"
                + "<td>cell<td>two <" + tag + " id=t class=s style='width:50px;height:45px'></" + tag + "></table>";
              scrollTo(0, 0);
              const t = document.getElementById('t'), D = document.documentElement;
              const read = () => [t.getBoundingClientRect().y, D.scrollWidth, D.scrollHeight, scrollY];
              read(); scrollTo(0, 150); read();
              document.getElementById('p').style.height = '90px'; read();
              scrollTo(0, 9999); read();
              t.style.position = 'static'; t.getBoundingClientRect(); t.style.position = '';
              const [y, , height, offset] = read();
              out.push([height, offset + innerHeight, y + offset].join());
            }
            return out.join(' ');
          })()`);
        if (got !== '866,866,821 846,846,801') fail('the scroll height, the end of the view and the box: ' + got);
        "#,
    &[(
      "page.html",
      "<style>body{margin:8px;font:16px/20px Helvetica}.s{position:absolute}</style><body></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn pages_scroll_sideways_from_their_start() {
  run_hidden(
    r#"
        await load('wide.html');
        const read = () => run(`[scrollX, document.scrollingElement.scrollWidth - innerWidth, document.body.scrollWidth].join()`);
        const step = async code => { await run(code); await win.webContents.capturePage(); return read(); };
        const ltr = [await read(), await step('scrollTo(9999, 0)'), await step('scrollTo(-9999, 0)')].join(' ');
        const m = 1500 - (await run('innerWidth'));
        if (ltr !== `0,${m},1500 ${m},${m},1500 0,${m},1500`) fail('ltr: ' + ltr);
        const rtl = [
            await step("document.documentElement.dir = 'rtl'"),
            await step('scrollTo(-9999, 0)'),
            await step('scrollTo(9999, 0)'),
            await step("document.getElementById('w').scrollIntoView({ inline: 'end' })"),
        ].join(' ');
        if (rtl !== `0,${m},1500 -${m},${m},1500 0,${m},1500 -${m},${m},1500`) fail('rtl: ' + rtl);
        "#,
    &[(
      "wide.html",
      "<body style='margin:0'><div id=w style='width:1500px;height:40px'></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn blocks_far_from_the_view_move_with_a_sideways_scroll() {
  run_hidden(
    r#"
        await load('page.html');
        const read = () => run(`[0, 15, 20, 39].map(i => Math.round(document.getElementById('r' + i).getBoundingClientRect().left)).join()`);
        const got = [await read()];
        for (const [key, value] of [['scrollLeft', 100], ['scrollLeft', 30], ['scrollTop', 300]]) {
            await run(`document.getElementById('b')['${key}'] = ${value}`);
            got.push(await read());
            await win.webContents.capturePage();
            got.push(await read());
        }
        const want = '9,9,9,9 -91,-91,-91,-91 -91,-91,-91,-91 -21,-21,-21,-21 -21,-21,-21,-21 -21,-21,-21,-21 -21,-21,-21,-21';
        if (got.join(' ') !== want) fail(got.join(' '));
        "#,
    &[(
      "page.html",
      "<body style='margin:0'><div id=b style='width:150px;height:200px;overflow:auto;border:1px solid;margin:8px'>\
             <div style='width:600px;height:20px'></div></div>\
             <script type=module>const b = document.getElementById('b');\
             for (let i = 0; i < 40; i++) b.append(Object.assign(document.createElement('div'), { id: 'r' + i, style: 'height:40px' }));</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn right_to_left_and_reversed_boxes_scroll_from_their_end() {
  run_hidden(
    r#"
        await load('page.html');
        const read = id => run(`(s => (r => [s.scrollWidth, s.scrollLeft, s.scrollTop, Math.round(r.x), Math.round(r.y)].join())(s.firstElementChild.getBoundingClientRect()))(document.getElementById('${id}'))`);
        const set = (id, key, value) => run(`document.getElementById('${id}').${key} = ${value}`);
        for (const [id, key, ...want] of [
            ['r', 'scrollLeft', '500,0,0,-300,0', '500,-300,0,0,0', '500,-50,0,-250,0', '500,0,0,-300,0'],
            ['f', 'scrollLeft', '500,0,0,-300,40', '500,-300,0,0,40', '500,-50,0,-250,40', '500,0,0,-300,40'],
            ['c', 'scrollTop', '200,0,0,0,0', '200,0,-80,0,80', '200,0,-50,0,50', '200,0,0,0,0'],
            ['l', 'scrollLeft', '400,0,0,-100,200', '400,0,0,-100,200', '400,0,0,-100,200', '400,200,0,-300,200'],
            ['k', 'scrollLeft', '500,0,0,-300,280', '500,-300,0,0,280', '500,-50,0,-250,280', '500,0,0,-300,280'],
        ]) {
            const got = [await read(id)];
            for (const value of [-9999, -50, 9999]) {
                await set(id, key, value);
                await win.webContents.capturePage();
                got.push(await read(id));
            }
            if (got.join(' ') !== want.join(' ')) fail(id + ': ' + got.join(' '));
        }
        const text = (await read('t')).split(',').map(Number);
        await set('t', 'scrollLeft', -9999);
        await win.webContents.capturePage();
        const end = (await read('t')).split(',').map(Number);
        if (!(text[0] > 300 && Math.abs(end[1] + text[0] - 200) <= 0.5 && Math.abs(end[3] + end[1]) <= 0.5)) fail('text that overflows to the left: ' + text + ' ' + end);
        "#,
    &[(
      "page.html",
      "<head><style>body{margin:0} div>div{flex:none;width:500px;height:20px} .s{width:200px;height:40px;overflow:auto}</style></head>\
             <body><div id=r class=s dir=rtl><div></div></div>\
             <div id=f class=s style='display:flex;flex-direction:row-reverse'><div></div></div>\
             <div id=c class=s style='display:flex;flex-direction:column-reverse;height:120px'><div style='width:100px;height:200px'></div></div>\
             <div id=l class=s><div style='margin-left:-100px'></div></div>\
             <div id=t class=s dir=rtl><div style='width:auto;white-space:nowrap'>A line of text that is much wider than its box</div></div>\
             <div id=k class=s dir=rtl style='display:flex;flex-direction:column'><div></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn positioned_boxes_follow_their_containing_block_and_scroller() {
  run_hidden(
    r#"
        const rect = id => `(r => [r.x, r.y, r.height].join())(document.getElementById('${id}').getBoundingClientRect())`;
        const expect = async (step, code, value) => {
            const got = await run(code);
            if (got !== value) fail(step + ': ' + got + ' instead of ' + value);
        };
        await load('position.html');
        await expect('static', rect('a'), '0,0,10');
        await expect('grid', rect('p'), '0,150,150');
        await expect('relative', "g.style.position = 'relative';" + rect('a'), '100,50,10');
        await expect('static again', "g.style.position = '';" + rect('a'), '0,0,10');
        await expect('translate', "g.style.translate = '5px 0';" + rect('a'), '105,50,10');
        await load('sticky.html');
        await expect('stuck', "s.scrollTop = 40;" + rect('t'), '0,200,10');
        await expect('scrolled', "s.scrollTop", 40);
        await expect('unscrolled', "s.style.overflow = 'visible'; s.scrollTop", 0);
        await expect('page', "scrollTo(0, 250);" + rect('t'), '0,0,10');
        await load('escape.html');
        const hit = (x, y) => `(e => e.id || e.localName)(document.elementFromPoint(${x}, ${y}))`;
        await expect('absolute menu', hit(170, 20), 'menu');
        await expect('fixed overlay', hit(250, 220), 'overlay');
        await expect('clipped by its block', hit(160, 130), 'html');
        await expect('fixed in a transform', "s.style.transform = 'translateX(0px)';" + hit(250, 220), 'html');
        await run("s.style.transform = ''; document.getElementById('host').attachShadow({mode: 'open'}).innerHTML = `<i style='position:absolute;left:250px;top:0;width:20px;height:20px'></i>`");
        await win.webContents.capturePage();
        await expect('shadow host', hit(260, 10), 'host');
        await expect('shadow hits', "const root = document.getElementById('host').shadowRoot; [root.elementFromPoint(260, 10).localName, document.elementsFromPoint(260, 10).filter(e => e.id === 'host').length, root.elementsFromPoint(260, 10)[0].localName].join()", 'i,1,i');
        await load('nested-escape.html');
        await expect('fixed in absolute', hit(305, 5), 'f');
        await load('outer-block.html');
        await expect('outer scroll', "A.scrollTop = 30;" + rect('abs'), '152,2,50');
        await win.webContents.capturePage();
        await expect('outer scroll hit', hit(170, 25), 'abs');
        await expect('inner scroll', "B.scrollTop = 20;" + rect('abs'), '152,2,50');
        await win.webContents.capturePage();
        await expect('inner scroll hit', hit(170, 25), 'abs');
        await load('chain.html');
        const chain = "['x3', 'x4', 'x6', 'st6'].map(id => (r => [r.x, r.y].map(Math.round).join())(document.getElementById(id).getBoundingClientRect())).join(' ')";
        await expect('chain', chain, '112,22 266,12 112,166 112,166');
        await run("for (const id of ['A3', 'A4', 'A6']) document.getElementById(id).scrollTop = 30");
        await win.webContents.capturePage();
        await expect('chain outer scroll', chain, '112,-8 266,-18 112,136 112,156');
        await run("for (const id of ['B3', 'B4', 'B6', 'C3']) document.getElementById(id).scrollTop = 15");
        await win.webContents.capturePage();
        await expect('chain inner scroll', chain, '112,-8 266,-18 112,136 112,156');
        await expect('sticky hit', hit(120, 160), 'st6');
        const sticky = (await win.webContents.capturePage({ x: 120, y: 160, width: 1, height: 1 })).toBitmap();
        if (sticky[2] < 200 || sticky[1] > 50) fail('sticky not drawn: ' + [...sticky].join());
        // A kept sticky box finds its scroller again when a box of its containing block chain changes.
        await load('restick.html');
        const stuck = "['x6', 'st6'].map(id => Math.round(document.getElementById(id).getBoundingClientRect().y)).join()";
        for (const [step, code, value] of [
            ['rest', '', '122,122'],
            ['scroll A', "A6.scrollTop = 30", '92,112'],
            ['A visible', "A6.style.overflow = 'visible'", '122,122'],
            ['scroll root', "document.scrollingElement.scrollTop = 200", '-78,0'],
        ]) {
            await run(code);
            await win.webContents.capturePage();
            await expect(step, stuck, value);
        }
        "#,
    &[
      (
        "position.html",
        "<body style='margin:0'>\
                 <div id=g style='margin:50px 0 0 100px;width:200px;height:100px'><div>\
                 <i id=a style='position:absolute;left:0;top:0;width:10px;height:10px'></i></div></div>\
                 <div style='display:grid;position:relative;min-height:300px;width:300px'><div>\
                 <i id=p style='position:absolute;top:0;width:10px;height:50%'></i></div></div>\
                 <script>globalThis.g = document.getElementById('g')</script></body>",
      ),
      (
        "sticky.html",
        "<body style='margin:0'><div style='height:200px'></div>\
                 <div id=s style='height:100px;overflow:auto'><div style='height:300px'>\
                 <b id=t style='position:sticky;top:0;display:block;height:10px'></b></div></div>\
                 <div style='height:2000px'></div>\
                 <script>globalThis.s = document.getElementById('s')</script></body>",
      ),
      (
        "escape.html",
        "<body style='margin:0'><div id=s style='width:100px;height:100px;overflow:hidden'>\
                 <div id=menu style='position:absolute;left:150px;top:0;width:50px;height:50px'></div>\
                 <div id=overlay style='position:fixed;left:0;top:200px;width:300px;height:50px'></div>\
                 <div style='position:relative;height:100px'>\
                 <i id=clipped style='position:absolute;left:150px;top:120px;width:20px;height:20px'></i></div>\
                 <div><div id=host></div></div></div>\
                 <script>globalThis.s = document.getElementById('s')</script></body>",
      ),
      (
        "outer-block.html",
        "<body style='margin:0'><style>.s{overflow:auto;border:2px solid}.r{height:40px}</style>\
                 <div class=s id=A style='position:relative;width:200px;height:150px;margin:20px'><div class=r></div>\
                 <div class=s id=B style='width:120px;height:80px'><div class=r></div>\
                 <div id=abs style='position:absolute;left:130px;top:10px;width:50px;height:50px'></div>\
                 <div class=r></div><div class=r></div></div><div class=r></div><div class=r></div><div class=r></div></div>\
                 <script>globalThis.A = document.getElementById('A'); globalThis.B = document.getElementById('B')</script></body>",
      ),
      (
        "chain.html",
        "<body style='margin:0'><style>.s{overflow:auto;border:2px solid}.r{height:40px}.x{position:absolute;width:20px;height:20px}</style><div style='display:flex'><div class=s id=A3 style='position:relative;width:150px;height:150px'><div class=r></div><div class=s id=B3 style='width:120px;height:100px'><div class=r></div><div class=s id=C3 style='width:90px;height:60px'><div class=r></div><i class=x id=x3 style='left:110px;top:20px'></i><div class=r></div><div class=r></div></div><div class=r></div><div class=r></div><div class=r></div></div><div class=r></div><div class=r></div><div class=r></div><div class=r></div></div>\
                 <div class=s id=A4 style='transform:translateZ(0);width:150px;height:150px'><div class=r></div><div class=s id=B4 style='width:100px;height:80px'><div class=r></div><i id=x4 style='position:fixed;left:110px;top:10px;width:20px;height:20px'></i><div class=r></div><div class=r></div><div class=r></div></div><div class=r></div><div class=r></div><div class=r></div><div class=r></div></div></div>\
                 <div class=s id=A6 style='position:relative;width:150px;height:120px'><div class=r></div><div class=s id=B6 style='width:100px;height:60px'><div class=r></div><div id=x6 style='position:absolute;left:110px;top:10px;width:30px;height:200px'><b id=st6 style='position:sticky;top:0;display:block;height:20px;background:#f00'></b></div><div class=r></div><div class=r></div><div class=r></div></div><div class=r></div><div class=r></div><div class=r></div><div class=r></div></div></body>",
      ),
      (
        "restick.html",
        "<body style='margin:0;height:2000px'><style>.s{overflow:auto;border:2px solid}.r{height:40px}</style>\
                 <div style='height:100px'></div><div class=s id=A6 style='position:relative;width:150px;height:120px;margin:10px'>\
                 <div class=r></div><div class=s id=B6 style='width:100px;height:60px'><div class=r></div>\
                 <div id=x6 style='position:absolute;left:110px;top:10px;width:30px;height:400px'>\
                 <b id=st6 style='position:sticky;top:0;display:block;height:20px'></b></div>\
                 <div class=r></div><div class=r></div><div class=r></div></div>\
                 <div class=r></div><div class=r></div><div class=r></div><div class=r></div></div>\
                 <script>globalThis.A6 = document.getElementById('A6')</script></body>",
      ),
      (
        "nested-escape.html",
        "<body style='margin:0'><p>Text</p>\
                 <div style='position:absolute;left:10px;top:40px;width:40px;height:40px;background:#ccc'>\
                 <div id=f style='position:fixed;left:300px;top:0;width:10px;height:10px;background:red'></div></div></body>",
      ),
    ],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn drawable_elements_nest_scroll_and_go_to_workers_and_textures() {
  run_hidden(
    r#"
        await load('page.html');
        const frames = async (done, what) => {
            for (let n = 0; n < 60; n++) { await win.webContents.capturePage(); if (await run(done)) return; }
            fail(what + ': ' + JSON.stringify(await run('state()')));
        };
        // A drawable element inside another one draws by itself, and the outer one draws without it.
        await frames('pixel(20, 58) === "255,0,0,255" && pixel(105, 55) === "0,0,255,255"', 'nested elements');
        await frames('at(20, 60) === "outer" && at(110, 55) === "inner"', 'the pointer on nested elements');
        // The elements move with the canvas, which needs no new drawing.
        const paints = (await run('state()')).paints;
        await run('scrollTo(0, 40)');
        await frames('at(20, 20) === "outer" && at(110, 15) === "inner"', 'the pointer after a scroll');
        for (let n = 0; n < 3; n++) await win.webContents.capturePage();
        if ((await run('state()')).paints !== paints) fail('a scroll painted the canvas');
        await run('scrollTo(0, 0)');
        // An OffscreenCanvas of the page places its elements in a microtask and tells the canvas.
        await frames('updated === "para" && at(50, 120) === "para"', 'the geometry of an OffscreenCanvas');
        if (await run('d.getElementTransform(para).e') !== 40) fail('the transform of an OffscreenCanvas');
        // A worker draws a captured element, and the page has no use of the image after the transfer.
        const worked = await run(`new Promise(resolve => {
            const code = 'onmessage = event => { const context = new OffscreenCanvas(8, 8).getContext("2d"); context.drawElementImage(event.data, 0, 0); postMessage(context.getImageData(1, 1, 1, 1).data.join()); }';
            const worker = new Worker(URL.createObjectURL(new Blob([code]))), image = c.captureElementImage(outer);
            worker.onmessage = event => { let closed = ''; try { ctx.drawElementImage(image, 0, 0); } catch (error) { closed = error.name; } resolve(event.data + ' ' + closed); };
            worker.postMessage(image, [image]);
        })`);
        if (worked !== '255,0,0,255 InvalidStateError') fail('the worker drew ' + worked);
        const texel = await run(`(async () => {
            const device = await (await navigator.gpu.requestAdapter()).requestDevice();
            const texture = device.createTexture({ size: [4, 4], format: 'rgba8unorm', usage: GPUTextureUsage.COPY_SRC | GPUTextureUsage.COPY_DST | GPUTextureUsage.RENDER_ATTACHMENT });
            device.queue.drawElementImageToTexture({ source: para }, { texture, size: [4, 4] });
            const buffer = device.createBuffer({ size: 1024, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ }), encoder = device.createCommandEncoder();
            encoder.copyTextureToBuffer({ texture }, { buffer, bytesPerRow: 256 }, [4, 4]);
            device.queue.submit([encoder.finish()]);
            await buffer.mapAsync(GPUMapMode.READ);
            return new Uint8Array(buffer.getMappedRange()).slice(0, 4).join();
        })()`);
        if (texel !== '0,128,0,255') fail('the texture holds ' + texel);
        // An animation inside a drawable element paints the canvas frame by frame.
        await frames('alphas.size > 3', 'an animation did not paint');
        "#,
    &[
      (
        "page.html",
        "<body style='margin:0;background:white;height:2000px'>\
                 <canvas id=c width=200 height=100 content=drawable style='display:block;width:200px;height:100px'>\
                 <div id=outer drawable style='width:60px;height:40px;background:rgb(255,0,0)'>\
                 <span id=inner drawable style='width:20px;height:10px;margin:5px;background:rgb(0,0,255)'></span></div></canvas>\
                 <canvas id=d width=100 height=50 content=drawable style='display:block;width:100px;height:50px'>\
                 <p id=para drawable style='margin:0;width:30px;height:20px;background:rgb(0,128,0)'></p></canvas>\
                 <style>@keyframes fade { to { opacity: 0 } }</style>\
                 <canvas id=e width=20 height=20 content=drawable style='display:block;width:20px;height:20px'><div id=pulse drawable>\
                 <div style='width:20px;height:20px;background:black;animation:fade 1s linear infinite alternate'></div></div></canvas>\
                 <script>\
                 var c = document.getElementById('c'), d = document.getElementById('d'), ctx = c.getContext('2d'), paints = 0, updated = '';\
                 var [outer, inner, para] = ['outer', 'inner', 'para'].map(id => document.getElementById(id));\
                 var pixel = (x, y) => ctx.getImageData(x, y, 1, 1).data.join();\
                 var at = (x, y) => document.elementFromPoint(x, y).id;\
                 var state = () => ({ paints, updated, alphas: [...alphas].join(), rect: JSON.stringify(inner.getBoundingClientRect()) });\
                 c.onpaint = () => { paints++; ctx.reset(); ctx.drawElementImage(outer, 10, 50); ctx.drawElementImage(inner, 100, 50); };\
                 var offscreen = d.transferControlToOffscreen().getContext('2d');\
                 d.onpaint = () => { offscreen.reset(); offscreen.drawElementImage(para, 40, 10); };\
                 d.onelementgeometryupdate = event => { updated = event.elements.map(element => element.id).join(); };\
                 var e = document.getElementById('e'), faded = e.getContext('2d'), alphas = new Set();\
                 e.onpaint = () => { faded.reset(); faded.drawElementImage(document.getElementById('pulse'), 0, 0); alphas.add(faded.getImageData(5, 5, 1, 1).data[3]); };\
                 </script></body>",
      ),
      ("package.json", r#"{"features":["webgpu","jsExecute"]}"#),
    ],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn text_of_mixed_fonts_moves_with_a_scroll() {
  run_hidden(
    &format!(
      r#"{INPUT}
        await load('page.html');
        const ink = async () => (await win.webContents.capturePage({{ x: 0, y: 0, width: 200, height: 30 }})).toBitmap().filter((value, index) => index % 4 === 0 && value < 128).length;
        const before = await ink();
        await input({{ action: 'scroll', x: 50, y: 15, delta_x: 0, delta_y: 60 }});
        await frames(300);
        const after = await ink();
        // Each row has the same text, so the top row has as much ink after the scroll. A release build drew text of
        // mixed fonts, which prepaint shapes, at its place before the scroll.
        if (await run("document.getElementById('list').scrollTop") !== 60 || !(after > before * 0.8)) fail('ink: ' + before + ' ' + after);
        "#
    ),
    &[(
      "page.html",
      "<body style='margin:0;background:#fff'><style>#list{height:100px;overflow:auto;font:16px sans-serif;color:#000}\
             #list>div{display:grid;grid-template-columns:16px 1fr auto;align-items:center;height:30px}\
             .e{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-weight:600}</style><div id=list></div>\
             <script>for (let i = 0; i < 20; i++) document.getElementById('list').insertAdjacentHTML('beforeend', '<div><i></i><span class=e><span style=\"font-weight:400\">Part</span> two</span><b>81</b></div>');</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn boxes_that_stop_scrolling_report_their_content_extent() {
  run_hidden(
    r#"
        await load('page.html');
        const heights = () => run("['a','b'].map(id => document.getElementById(id).scrollHeight).join()");
        const first = await heights();
        await run("document.getElementById('a').scrollTop = 0; document.getElementById('b').style.overflow = 'visible'");
        await win.webContents.capturePage();
        await win.webContents.capturePage();
        const second = await heights();
        if (first !== '500,500' || second !== '500,500') fail('scroll extents: ' + first + ' then ' + second);
        "#,
    &[(
      "page.html",
      "<body style='margin:0'><div id=a style='height:50px'><div style='height:500px'></div></div>\
             <div id=b style='height:50px;overflow:hidden'><div style='height:500px'></div></div></body>",
    )],
  );
}

// Debug builds check each copied paint against a fresh paint, so these frames fail when a copy is wrong.
#[test]
#[ignore = "requires the macOS window server"]
fn nested_scrolls_copy_their_content_when_an_outer_scroll_moves_them() {
  run_hidden(
    r#"
        await load('scroll.html');
        for (const code of ["o.scrollTop = 10", "i.scrollTop = 30", "o.scrollBy(0, 10)", "scrollTo(0, 50)", "o.scrollTop = 0", "scrollTo(0, 120)", "i.scrollTop = 0", "p.scrollTop = 20"]) {
            await run("(() => { const [o, i, p] = ['o', 'i', 'p'].map(id => document.getElementById(id)); " + code + " })()");
            await win.webContents.capturePage();
            await win.webContents.capturePage();
        }
        "#,
    &[(
      "scroll.html",
      "<body style='margin:8px;height:2000px'><style>\
             .s{width:200px;height:100px;overflow:auto;background:#eee}\
             .g{height:400px;background:repeating-linear-gradient(#9cf 0 20px,#fc9 20px 40px)}\
             </style><div class=s id=o><div style='height:150px'></div>\
             <div class=s id=i style='width:150px;height:60px'><div class=g style='height:120px'>text</div></div>\
             <div class=g></div></div>\
             <div style='opacity:.8'><div class=s id=p style='position:relative'><div class=g></div></div><div class=g></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn long_lists_keep_their_rows_while_they_scroll() {
  let text = run_hidden(
    &format!(
      r#"{STEPS}{LIST}
            await load('list.html');
            await run("globalThis.s = document.getElementById('s'); globalThis.o = document.getElementById('o'); 1");
            await win.webContents.capturePage();
            await step('idle', () => run("o.textContent = 'y'"));
            await look('idle');
            for (let index = 1; index <= 30; index++) {{
                await step('slow' + index, () => run(`s.scrollTop = ${{index * 40}}`));
                await look('slow' + index);
            }}
            await step('fast', () => run("s.scrollTop = 30000"));
            await look('fast');
            await step('still', () => win.webContents.capturePage());
            await step('back', () => run("s.scrollTop = 0"));
            await look('back');
            await step('focus', () => run("document.getElementById('r1500').focus({{ preventScroll: true }})"));
            await step('shown', () => run("s.scrollTop = 29900"));
            await look('shown');
            "#
    ),
    &[("list.html", &long_list(true))],
  );
  check_looks(&text, 0.);
  let rows = |built: &[&str]| built.iter().filter(|id| id.starts_with('r')).count();
  let idle = built(&text, "idle");
  assert!(
    idle.iter().all(|id| ["o", "body"].contains(id)),
    "an unrelated change keeps the list: {idle:?}"
  );
  let slow: Vec<Vec<&str>> = (1..=30)
    .map(|index| built(&text, &format!("slow{index}")))
    .collect();
  let planned = slow.iter().filter(|built| built.contains(&"list")).count();
  assert!(
    (1..10).contains(&planned),
    "a slow scroll culls again only now and then: {planned} {slow:?}"
  );
  assert!(
    slow.iter().map(|built| rows(built)).sum::<usize>() < 100,
    "rows build once as they come near the view: {slow:?}"
  );
  for step in ["fast", "back"] {
    let built = built(&text, step);
    assert!(
      built.contains(&"list") && rows(&built) < 60,
      "a fast scroll builds only the rows that come into view: {step} {built:?}"
    );
  }
  assert_eq!(built(&text, "still"), [""; 0]);
  assert!(
    built(&text, "focus").contains(&"r1500"),
    "a focused box is never culled: {text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn scroll_anchors_hold_when_spacers_in_view_build_again() {
  // As in Chrome, the box at the top of the view stays there when a new window width gives the rows other heights,
  // in a list of blocks and in a grid of cards, where the rows above are spacers. In the grid, the first card of the
  // row is the anchor.
  let words =
    "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor ".repeat(3);
  let rows: String = (0..300)
    .map(|index| {
      format!(
        "<p id=r{index}>{} {index}</p>",
        &words[..(index % 5 + 1) * 40]
      )
    })
    .collect();
  let cards: String = (0..300)
    .map(|index| {
      format!(
        "<div class=c id=r{index}><b>{index}</b><p>{}</p></div>",
        &words[..(index % 7 + 1) * 12]
      )
    })
    .collect();
  let style = "<style>body{margin:0;font:14px sans-serif}p{margin:0}#g{display:grid;\
     grid-template-columns:repeat(auto-fill,minmax(200px,1fr));gap:8px}.c{padding:4px}</style>";
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            for (const [name, id] of [['list.html', 'r250'], ['grid.html', 'r249']]) {{
                const top = () => run(`Math.round(document.getElementById('${{id}}').getBoundingClientRect().top)`);
                win.setContentSize(800, 300);
                await wait(100);
                await load(name);
                await run("document.getElementById('r250').scrollIntoView()");
                for (let n = 0; n < 3; n++) await win.webContents.capturePage();
                const tops = [await top()];
                for (const width of [500, 800]) {{
                    win.setContentSize(width, 300);
                    await wait(100);
                    for (let n = 0; n < 3; n++) await win.webContents.capturePage();
                    tops.push(await top());
                }}
                console.log('TOPS ' + name + ' ' + tops.join());
            }}
            "#
    ),
    &[
      ("list.html", &format!("{style}<body>{rows}</body>")),
      (
        "grid.html",
        &format!("{style}<body><main id=g>{cards}</main></body>"),
      ),
    ],
  );
  for name in ["list.html", "grid.html"] {
    let line = (text.lines()).find_map(|line| line.strip_prefix(&format!("TOPS {name} ") as &str));
    assert_eq!(line, Some("0,0,0"), "{text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn long_pages_keep_their_rows_while_they_scroll() {
  let text = run_hidden(
    &format!(
      r#"{STEPS}{LIST}
            await load('page.html');
            await run("globalThis.o = document.getElementById('o'); 1");
            await win.webContents.capturePage();
            await step('idle', () => run("o.textContent = 'y'"));
            await look('idle');
            for (let index = 1; index <= 12; index++) {{
                await step('slow' + index, () => run(`scrollTo(0, ${{index * 60}})`));
                await look('slow' + index);
            }}
            await step('fast', () => run("scrollTo(0, 20000)"));
            await look('fast');
            await step('still', () => win.webContents.capturePage());
            "#
    ),
    &[("page.html", &long_list(false))],
  );
  check_looks(&text, 20.);
  let idle = built(&text, "idle");
  assert!(
    idle.iter().all(|id| ["o", "body"].contains(id)),
    "an unrelated change keeps the list: {idle:?}"
  );
  let fast = built(&text, "fast");
  assert!(
    fast.iter().filter(|id| id.starts_with('r')).count() < 60,
    "{fast:?}"
  );
  assert_eq!(built(&text, "still"), [""; 0]);
}

#[test]
#[ignore = "requires the macOS window server"]
fn scroll_sizes_count_overflowing_content_like_chrome() {
  let text = run_hidden(
    r#"await load('page.html');
        console.log('SIZES ' + await run(`(() => {
            const box = style => '<div style="' + style + '"><div style="height:24px;padding-bottom:10px"></div></div>';
            const cases = ['overflow:hidden;height:0', 'overflow:hidden;height:0;padding:4px', 'height:0', 'display:inline'];
            document.body.innerHTML = cases.map(box).join('') + '<div id=chat style="overflow:auto;height:50px"><p style="height:40px;margin:0"></p></div>';
            const sizes = [...document.body.children].slice(0, cases.length).map(node => node.scrollHeight);
            const chat = document.getElementById('chat');
            sizes.push(chat.scrollHeight);
            chat.insertAdjacentHTML('beforeend', '<p style="height:40px;margin:0"></p>');
            sizes.push(chat.scrollHeight);
            return sizes.join(',');
        })()`));"#,
    &[("page.html", "<!doctype html><body style='margin:0'></body>")],
  );
  assert!(text.contains("SIZES 34,42,34,0,50,80"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn inline_pseudos_empty_boxes_grid_offsets_and_scroll_transforms_lay_out_like_chrome() {
  let text = run_hidden(
    &format!(
      "{RECTS} await load('page.html');
            await win.webContents.capturePage();
            console.log('RECTS ' + await rects());
            console.log('SCROLL ' + await run(\"document.getElementById('scroll').scrollWidth\"));"
    ),
    &[(
      "page.html",
      "<!doctype html><body style='margin:0;font:16px/20px Helvetica'><div class=w style='width:400px'>\
             <style>.b::before{content:'*'}.g{display:grid;grid-template-columns:100px 100px;grid-template-rows:100px;position:relative}\
             .f{float:left;width:40px;height:30px}.s{width:150px;height:60px;overflow:auto}</style>\
             <ul style='margin:0'><li class=b id=li>text<ul><li>y</li></ul></li></ul>\
             <p style='margin:16px 0'><span id=pad style='padding:3px;border:1px solid'></span></p>\
             <p style='margin:16px 0'><span></span></p><div id=after>a</div>\
             <div class=g><div id=rel style='position:relative;top:20%;height:10px'></div>\
             <div id=abs style='position:absolute;width:20px;height:20px;justify-self:center;align-self:end'></div></div>\
             <div style='height:100px'><i id=ib style='display:inline-block;width:20px;height:50%'></i></div>\
             <details open style='height:60px'><summary>s</summary><div id=det style='height:50%'>t</div></details>\
             <div style='display:grid'><div id=floats><div class=f></div><div class=f style='clear:left'></div></div></div>\
             <div class=s id=scroll><div style='width:150px;height:20px;transform:translateX(50px)'></div></div>\
             <video id=video width=100 height=50 style='width:auto;height:auto'></video>\
             <div><p>y</p><p id=trail><span></span></p></div>\
             <div style='margin:10px 0' id=vpad><span style='padding-top:5px'></span></div>\
             <div><div style='margin-bottom:10px'>a</div><div id=etop style='margin:20px 0 35px'></div></div>\
             <div style='display:grid'><div id=clr><div class=f></div><div class=f style='clear:right'></div></div></div>\
             <div style='display:flex;height:100px'><div><img id=fimg style='height:30%;width:10px'></div></div></div></body>",
    )],
  );
  let rects = rects(&text);
  for (id, rect) in [
    ("li", "40,0,360,40"),
    ("pad", "0,52.5,8,26.5"),
    ("after", "0,92,400,20"),
    ("rel", "0,132,100,10"),
    ("abs", "190,192,20,20"),
    ("ib", "0,212,20,50"),
    ("det", "0,332,400,20"),
    ("floats", "0,372,400,60"),
    ("scroll", "0,432,150,60"),
    ("video", "0,492,400,200"),
    ("trail", "0,748.5,400,0"),
    ("vpad", "0,748.5,400,0"),
    ("etop", "0,788.5,400,0"),
    ("clr", "0,803.5,400,30"),
    ("fimg", "0,833.5,10,30"),
  ] {
    assert_eq!(rects[id], rect, "{id}, as in Chrome: {text}");
  }
  assert!(text.contains("SCROLL 200"), "as in Chrome: {text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn scroll_boxes_reach_content_below_fixed_height_boxes_like_chrome() {
  let text = run_hidden(
    r#"await load('page.html');
        const sizes = () => run("(box => [document.documentElement.scrollHeight, scrollY, box.scrollHeight, box.scrollTop].join())(document.getElementById('box'))");
        console.log('START ' + await sizes());
        await run("scrollTo(0, 700); document.getElementById('box').scrollTop = 200");
        await win.webContents.capturePage();
        console.log('MOVED ' + await sizes());
        await run("document.getElementById('deep').style.height = '80px'");
        await win.webContents.capturePage();
        await win.webContents.capturePage();
        console.log('SHORT ' + await sizes());"#,
    &[(
      "page.html",
      "<!doctype html><style>html,body{height:100%}body{margin:0}</style><body>\
             <div id=box style='height:100px;overflow:auto'><div style='height:50px'><div id=deep style='height:500px'></div></div></div>\
             <div style='height:1500px'></div></body>",
    )],
  );
  for line in [
    "START 1600,0,500,0",
    "MOVED 1600,700,500,200",
    "SHORT 1600,700,100,0",
  ] {
    assert!(text.contains(line), "{line}, as in Chrome: {text}");
  }
}

#[test]
#[ignore = "requires the macOS window server"]
fn scroll_bounds_include_empty_wrappers_with_visible_children() {
  run_hidden(
    r#"
      await load('empty.html');
      const sizes = await run(`(() => {
        const view = document.getElementById('view'), wrapper = view.firstElementChild;
        const inner = wrapper.firstElementChild, result = [];
        for (const [width, height, offset, css] of [
          [0, 0, -160, 'overflow:visible'],
          [0, 0, -160, 'overflow:hidden'],
          [90, 0, 5, 'overflow:visible'],
          [0, 90, -160, 'overflow-x:clip;overflow-y:visible;transform:rotate(30deg)']
        ]) {
          wrapper.style.cssText = css;
          wrapper.style.width = width + 'px';
          wrapper.style.height = height + 'px';
          inner.style.left = inner.style.top = offset + 'px';
          result.push([view.scrollWidth, view.scrollHeight].join('x'));
        }
        return result.join();
      })()`);
      if (sizes !== '180x180,100x100,270x203,260x258') fail(sizes);
    "#,
    &[(
      "empty.html",
      "<!doctype html><style>*{margin:0;scrollbar-width:none}#view{width:100px;height:100px;overflow:auto}\
       #wrapper{position:relative;left:180px;top:180px;transform-origin:0 0}#inner{position:relative;width:0;height:0}\
       #leaf{width:20px;height:18px}</style><div id=view><div id=wrapper><div id=inner><div id=leaf></div></div></div></div>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn scroll_ranges_reach_overflowing_descendants_like_chrome() {
  let text = run_hidden(
    r#"await load('page.html');
        console.log('SIZES ' + await run(`[...document.querySelectorAll('.s')].map(s => s.scrollWidth + 'x' + s.scrollHeight).join()`));"#,
    &[(
      "page.html",
      "<body style='margin:0;font:10px/12px Menlo'><style>.s{width:100px;height:40px;overflow:auto;border:2px solid;padding:5px}\
             .w{width:150px;height:10px;flex:none}</style>\
             <div class=s><div class=w style='margin:3px 20px 30px 7px'></div></div>\
             <div class=s><div style='display:flex;gap:10px'><div class=w></div><div class=w></div></div></div>\
             <div class=s style='white-space:nowrap'>aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa</div>\
             <div class=s><div style='width:50px;height:10px'><div class=w style='height:80px'></div></div></div>\
             <div class=s style='overflow:hidden'><div style='overflow:hidden;width:50px'><div class=w></div></div></div></body>",
    )],
  );
  // Chrome: end padding follows children and lines, not the overflow of boxes inside them.
  assert!(
    text.contains("SIZES 187x53,315x50,191x50,155x85,110x50"),
    "{text}"
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn scroll_ranges_snap_to_device_pixels_like_chrome() {
  let overflow = "<style>*{margin:0}main{width:1600.6px;height:1200.6px}</style><main></main>";
  run_hidden(
    r#"
        await load('scroll.html');
        const ends = await run("[...document.querySelectorAll('.s')].map(s => (s.scrollTop = 1e5, s.scrollTop)).join()");
        // Chrome snaps both sizes to device pixels.
        const dpr = await run('devicePixelRatio');
        const want = { 1: '48,101,100', 2: '48.5,100.5,100' }[dpr];
        if (ends !== want) fail('scroll ends at ' + dpr + 'x: ' + ends);
        for (const [file, size] of [['standards.html', dpr === 2 ? '1600,1200' : '1601,1201'], ['quirks.html', '1601,1201']]) {
          await load(file);
          const dimensions = await run("[document.documentElement.scrollWidth, document.documentElement.scrollHeight].join()");
          if (dimensions !== size) fail(file + ' at ' + dpr + 'x: ' + dimensions);
          const smaller = await run("document.querySelector('main').style.cssText = 'width:1600.3px;height:1200.3px'; [document.documentElement.scrollWidth, document.documentElement.scrollHeight].join()");
          if (smaller !== '1600,1200') fail(file + ' at ' + dpr + 'x: ' + smaller);
        }
        "#,
    &[
      ("standards.html", &format!("<!doctype html>{overflow}")),
      ("quirks.html", overflow),
      (
        "scroll.html",
        "<body style='margin:0'><style>.s{overflow:auto;width:100px}</style>\
             <div class=s style='height:100.5px;margin-top:10.3px'><div style='height:148.75px'></div></div>\
             <div class=s style='height:100px'><div style='height:200.5px'></div></div>\
             <div class=s style='height:100.25px;padding:3.3px'><div style='height:200.6px'></div></div></body>",
      ),
    ],
  );
}

// The elements are those of Chrome.
#[test]
#[ignore = "requires the macOS window server"]
fn hits_follow_clips_in_transforms_and_containment_like_chrome() {
  run_hidden(
    r#"
        const expect = async (step, code, value) => {
            const got = await run(code);
            if (got !== value) fail(step + ': ' + got + ' instead of ' + value);
        };
        const hits = points => `${JSON.stringify(points)}.map(([x, y]) => (e => e.id || e.localName)(document.elementFromPoint(x, y))).join()`;
        await load('hits.html');
        await expect('contained', hits([[105, 40], [140, 40], [280, 40], [340, 40], [130, 160]]), 'a,sib,div,html,html');
        await expect('scaled', hits([[205, 135], [212, 142], [255, 160], [261, 155]]), 'sc,btn,btn,sc');
        await expect('layer', hits([[15, 240], [40, 265], [65, 240], [75, 265]]), 'in,in,in,html');
        await expect('margin', hits([[155, 264], [195, 264], [211, 264], [155, 265], [195, 265]]), 'out,out,html,html,html');
        "#,
    &[(
      "hits.html",
      "<body style='margin:0'><style>.c{position:absolute;contain:paint;width:100px;height:100px}.c>a{position:absolute;\
             left:80px;top:20px;width:100px;height:40px}</style>\
             <div class=c style='left:10px;top:10px'><a id=a></a></div><div class=c id=sib style='left:130px;top:10px;contain:none'></div>\
             <div class=c style='left:230px;top:10px;contain:strict'><a style='position:fixed'></a></div>\
             <div class=c style='left:10px;top:130px;contain:content;overflow:auto'><a></a></div>\
             <div style='position:absolute;left:200px;top:130px;transform:scale(.5);transform-origin:0 0'>\
             <div style='width:100px;height:100px;border:20px solid;overflow:auto' id=sc>\
             <button id=btn style='width:100px;height:60px;display:block'>x</button></div></div>\
             <div style='position:absolute;left:10px;top:235px;width:40px;height:40px;border:10px solid;overflow:hidden'>\
             <b id=in style='display:block;width:100px;height:100px;margin:-20px'></b></div>\
             <div style='position:absolute;left:160px;top:235px'><div style='width:40px;height:40px;overflow:clip;overflow-clip-margin:10px'>\
             <b id=out style='display:block;width:100px;height:100px;margin:-20px'></b></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn kept_boxes_follow_their_containing_blocks_scrollers_and_transforms() {
  run_hidden(
    r#"
        await load('page.html');
        const off = (id, block) => run(`(([a, c]) => [c.right - a.right, c.bottom - a.bottom].map(Math.round).join())(['${id}', '${block}'].map(id => document.getElementById(id).getBoundingClientRect()))`);
        const turned = () => run(`(([b, t]) => [b.left - t.left, b.top - t.top].map(value => value.toFixed(1)).join())(['b', 't'].map(id => document.getElementById(id).getBoundingClientRect()))`);
        const check = async name => {
            for (const [id, block] of [['a', 'c'], ['a2', 'c2'], ['f', 'fc']]) {
                const gap = await off(id, block);
                if (gap !== '0,0') fail(name + ': ' + id + ' is not at the end of ' + block + ': ' + gap);
            }
        };
        const start = await turned();
        const steps = [
            "scrollTo(0, 40)",
            "scrollTo(0, 80); document.getElementById('a').getBoundingClientRect()",
            "document.getElementById('c').style.height = '250px'",
            "scrollTo(0, 100)",
            "document.getElementById('s').scrollTop = 30",
            "scrollTo(0, 140)",
            "document.getElementById('c2').style.width = '120px'",
            "scrollTo(0, 150); document.getElementById('s').scrollTop = 50",
            "document.getElementById('fc').style.height = '40px'",
            "scrollTo(0, 20)",
            "document.getElementById('c').style.width = '260px'",
            "scrollTo(0, 0)",
        ];
        for (const code of steps) {
            await run("(() => { " + code + " })()");
            await win.webContents.capturePage();
            await check(code);
            await win.webContents.capturePage();
            await win.webContents.capturePage();
            await check(code + ', later');
            const now = await turned();
            if (now !== start) fail(code + ': the box in the turned box moved: ' + start + ' ' + now);
        }
        const bar = await run("document.getElementById('s').scrollTop");
        if (bar !== 50) fail('the inner scroll keeps its offset: ' + bar);
        "#,
    &[(
      "page.html",
      "<body style='margin:0;height:3000px'><style>\
             .c{position:relative;width:200px;height:200px;margin:20px;background:#eee}\
             .w{padding:10px} .a{position:absolute;right:0;bottom:0;width:10px;height:10px;background:red}\
             .sr{position:absolute;width:1px;height:1px;overflow:hidden}\
             .s{width:150px;height:60px;overflow:auto} .t{transform:rotate(10deg);width:50px;height:50px}\
             </style><h1 class=sr>title</h1>\
             <div class=c id=c><div class=w><div class=w><span class=a id=a></span><input class=sr>text</div></div>\
             <div class=s id=s><div style='height:300px'><div class=c id=c2 style='margin:0;width:100px;height:40px'>\
             <div class=w><i class=a id=a2></i></div></div></div></div>\
             <div class=t id=t><b id=b>x</b></div></div>\
             <div style='position:fixed;top:0;right:0;width:100px;height:60px'>\
             <div class=c id=fc style='margin:0;width:80px;height:30px'><div class=w><u class=a id=f></u></div></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn absolute_boxes_in_kept_boxes_stay_with_their_block_outside_the_scroller() {
  // As in Chrome, the box takes its place from the block around the scroller, so a scroll doesn't move it.
  run_hidden(
    r#"
        await load('page.html');
        const read = () => run(`[(r => [r.left, r.top].map(Math.round).join())(document.getElementById('a').getBoundingClientRect()), document.elementFromPoint(305, 105).id].join()`);
        const start = await read();
        if (start !== '300,100,a') fail('start: ' + start);
        for (let top = 10; top <= 120; top += 10) {
            // A change beside the box around it prepaints their parent while that box skips.
            await run(`document.getElementById('q').style.color = 'rgb(${top}, 0, 0)'`);
            for (let i = 0; i < 3; i++) await win.webContents.capturePage();
            await run(`document.getElementById('s').scrollTop = ${top}`);
            for (let i = 0; i < 3; i++) await win.webContents.capturePage();
            const now = await read();
            if (now !== start) fail('scrolled to ' + top + ': ' + now);
        }
        "#,
    &[(
      "page.html",
      "<body style='margin:0'><div style='position:relative;width:400px;height:300px'>\
             <div id=s style='width:200px;height:200px;overflow:auto'><div id=p style='height:1000px'><p id=q>beside</p><div id=b><p>text</p>\
             <i id=a style='position:absolute;left:300px;top:100px;width:20px;height:20px;background:red'></i></div></div></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn scroll_timelines_follow_the_offset_in_the_same_frame() {
  run_hidden(
    r#"
        await load('page.html');
        const step = async code => { await run(code); await win.webContents.capturePage(); };
        const read = () => run(`['a', 'b', 'c'].map(id => getComputedStyle(document.getElementById(id)).opacity).join()`);
        await step(`document.getElementById('s').scrollTop = 100; document.getElementById('v').scrollTop = 300`);
        const half = await read();
        if (half !== '0.5,0.5,1') fail('half way: ' + half);
        await step(`document.getElementById('s').scrollTop = 200`);
        const end = await read();
        if (end !== '1,0.5,1') fail('at the end, in the same frame: ' + end);
        await step(`document.getElementById('s').style.overflow = 'visible'`);
        const gone = await read();
        if (gone !== '0,0.5,1') fail('the page takes over from a box that stops scrolling: ' + gone);
        const time = await run(`String(document.getElementById('b').getAnimations()[0].timeline.currentTime)`);
        if (time !== '50%') fail('the view timeline: ' + time);
        "#,
    &[(
      "page.html",
      "<head><style>.s{width:100px;height:100px;overflow:auto} .c{height:300px}\
             i{display:block;width:20px;height:20px;animation:f linear both}\
             @keyframes f{from{opacity:0}to{opacity:1}}</style></head><body style='margin:0'>\
             <div class=s id=s><div class=c><i id=a style='animation-timeline:scroll()'></i></div></div>\
             <div class=s id=v><div class=c></div><i id=b style='height:100px;animation-timeline:view()'></i><div class=c></div></div>\
             <div class=s id=n><div class=c><i id=c style='animation-timeline:--none'></i></div></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn vertical_scroll_boxes_scroll_on_their_block_axis_like_chrome() {
  run_hidden(
    r#"
        await load('page.html');
        const read = id => run(`(e => { const out = [e.scrollWidth, e.scrollHeight]; for (const left of [-30, 30, -1000, 1000]) { e.scrollLeft = left; out.push(e.scrollLeft); } return out.join(); })(document.getElementById('${id}'))`);
        const rl = await read('rl'), lr = await read('lr');
        if (rl !== '160,100,-30,0,-60,0') fail('vertical-rl scrolls to its left with negative offsets: ' + rl);
        if (lr !== '160,100,0,30,0,60') fail('vertical-lr scrolls to its right: ' + lr);
        await run(`document.getElementById('rl').scrollLeft = -40`);
        await win.webContents.capturePage();
        const last = await run(`Math.round(document.getElementById('end').getBoundingClientRect().left)`);
        if (last !== -20) fail('the last line moves with the offset: ' + last);
        "#,
    &[(
      "page.html",
      "<head><style>body{margin:0;font:16px/20px Helvetica} p{margin:0}\
             div{width:100px;height:100px;overflow:auto;scrollbar-width:none}</style></head><body>\
             <div id=rl style='writing-mode:vertical-rl'><p>1</p><p>2</p><p>3</p><p>4</p><p>5</p><p>6</p><p>7</p><p id=end>8</p></div>\
             <div id=lr style='writing-mode:vertical-lr'><p>1</p><p>2</p><p>3</p><p>4</p><p>5</p><p>6</p><p>7</p><p>8</p></div></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn scroll_listeners_draw_in_the_frame_of_their_scroll() {
  run_hidden(
    r#"
        await load('page.html');
        const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
        const pixel = async (x, y) => [...(await win.webContents.capturePage({ x, y, width: 1, height: 1 })).toBitmap()].slice(0, 3).join();
        const send = body => fetch(MCP + '/input', { method: 'POST', body: JSON.stringify({ window: win.id, ...body }) }).then(response => response.text());
        const red = await pixel(5, 1), blue = await pixel(155, 1), green = await pixel(35, 1);
        // As in Chrome, the scroll events of a frame run before its animation frames, and the frame draws what they change.
        const check = async (step, x, y, color) => {
            const got = await pixel(x, y);
            if (got !== color) fail(step + ': the frame draws the box where the listener put it before: ' + got + ' ' + await run('log.join()'));
        };
        await wait(50);
        await run(`document.getElementById('s').scrollTop = 100`);
        await check('script', 5, 1, red);
        await wait(50);
        await run(`document.getElementById('s').scrollTo({ top: 400, behavior: 'smooth' })`);
        for (let i = 0; i < 100 && await run(`document.getElementById('s').scrollTop`) !== 400; i++) await check('smooth ' + i, 5, 1, red);
        await wait(50);
        const sent = await send({ action: 'scroll', x: 50, y: 20, delta_x: 0, delta_y: -50 });
        if (!sent.startsWith('Sent')) fail('input: ' + sent);
        await check('wheel', 5, 1, red);
        if (await run(`document.getElementById('s').scrollTop`) !== 350) fail('wheel offset');
        // A callback that a listener requests runs in the same frame, also when no other callback runs.
        await run('stop = true');
        await pixel(0, 0);
        await wait(50);
        await run(`document.getElementById('s').scrollTop = 200`);
        await check('callback', 35, 1, green);
        await wait(50);
        await run(`scrollTo(0, 50)`);
        await check('page', 155, 1, blue);
        const log = await run('log.join()');
        if (log.split(',').some(entry => entry.startsWith('raf') && entry.split(':')[1] !== entry.split(':')[2])) fail('order: ' + log);
        "#,
    &[(
      "page.html",
      "<head><style>body{margin:0;height:2000px;background:#fff}#s{position:relative;width:100px;height:100px;overflow:auto}\
             #m{position:absolute;left:0;top:0;width:20px;height:3px;background:red}#h{position:absolute;left:150px;top:0;width:20px;height:3px;background:blue}\
             #n{position:absolute;left:30px;top:0;width:20px;height:3px;background:lime}</style></head>\
             <body><div id=s><div id=m></div><div id=n></div><div style='height:1000px'></div></div><div id=h></div>\
             <script>const s = document.getElementById('s'), m = document.getElementById('m'), h = document.getElementById('h');\
             globalThis.log = []; globalThis.stop = false; let seen = ''; const n = document.getElementById('n');\
             s.addEventListener('scroll', () => { log.push('scroll:' + Math.round(s.scrollTop)); m.style.top = s.scrollTop + 'px'; requestAnimationFrame(() => n.style.top = s.scrollTop + 'px'); });\
             addEventListener('scroll', () => { h.style.top = scrollY + 'px'; });\
             const frame = () => { const now = Math.round(s.scrollTop) + ':' + Math.round(parseFloat(m.style.top || 0)); if (now !== seen) { seen = now; log.push('raf:' + now); } if (!stop) requestAnimationFrame(frame); };\
             requestAnimationFrame(frame);</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn wheel_events_of_a_gesture_go_to_the_node_where_it_began() {
  run_hidden(
    &format!(
      r#"{INPUT}
        await load('page.html');
        const at = (y, delta_y, phase) => input({{ action: 'scroll', x: 20, y, delta_y, phase }});
        await at(20, 10, 'began');
        await at(80, 10, 'changed');
        await at(80, 0, 'ended');
        await at(80, 10, 'momentum');
        await at(80, 0, 'momentum_ended');
        await at(80, 10, 'began');
        await at(20, 0, 'ended');
        await at(20, 10);
        await at(20, 10, 'began');
        await run('a.remove()');
        await frames(5);
        await at(20, 10, 'changed');
        const got = await run('log.join()');
        if (got !== 'a,a,a,a,a,b,b,a,a,b') fail('targets: ' + got);
        "#
    ),
    &[(
      "page.html",
      "<body style='margin:0'><div id=a style='height:50px'></div><div id=b style='height:50px'></div>\
             <script>globalThis.log = []; globalThis.a = document.getElementById('a');\
             addEventListener('wheel', event => { log.push(event.target.id); document.body.dataset.n = log.length; });</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn scrollend_fires_when_each_kind_of_scroll_ends() {
  run_hidden(
    &format!(
      r#"{INPUT}
        await load('page.html');
        const take = () => run('log.splice(0).join()');
        const step = async (name, want) => {{ const got = await take(); if (got !== want) fail(name + ': ' + got + ' instead of ' + want); }};
        const at = {{ x: 60, y: 60 }};
        await run('s.scrollTop = 100; s.scrollTop = 100');
        await frames(50);
        await step('a script scroll ends in its frame', 's100,end100');
        await run('s.scrollTop = 100; s.scrollTo(0, 100)');
        await frames(50);
        await step('a scroll to the same place', '');
        await run("c.style.height = '200px'");
        await frames(100);
        await step('a layout that clamps the offset', 's80,end80');
        await run("c.style.height = '2000px'; s.scrollHeight; s.scrollTo({{ top: 300, behavior: 'smooth' }})");
        await frames(900);
        const smooth = (await take()).split(',');
        if (smooth.slice(-2).join() !== 's300,end300' || smooth.filter(event => event.startsWith('end')).length !== 1) fail('a smooth scroll ends with its last step: ' + smooth);
        await input({{ action: 'scroll', ...at, delta_y: 40 }});
        await frames(150);
        await step('a wheel without phases waits for more ticks', 's340');
        await frames(500);
        await step('and then ends', 'end340');
        await input({{ action: 'scroll', ...at, delta_y: 20, phase: 'began' }});
        await input({{ action: 'scroll', ...at, delta_y: 20, phase: 'changed' }});
        await input({{ action: 'scroll', ...at, delta_y: 0, phase: 'ended' }});
        await input({{ action: 'scroll', ...at, delta_y: 20, phase: 'momentum' }});
        await input({{ action: 'scroll', ...at, delta_y: 0, phase: 'momentum_ended' }});
        await frames(200);
        const fling = (await take()).split(',');
        if (fling.at(-1) !== 'end' + fling.at(-2).slice(1) || fling.filter(event => event.startsWith('end')).length !== 1) fail('a gesture ends after its momentum: ' + fling);
        await input({{ action: 'scroll', ...at, delta_y: 20, phase: 'began' }});
        await input({{ action: 'scroll', ...at, delta_y: 0, phase: 'ended' }});
        const held = await take();
        await frames(200);
        const ended = await take();
        if (held.includes('end') || !/^end\d+$/.test(ended)) fail('a gesture without momentum ends after a wait for it: ' + held + ' then ' + ended);
        await run('s.scrollTop = 0');
        await frames(50);
        await take();
        await input({{ action: 'scroll', ...at, delta_y: -40 }});
        await input({{ action: 'scroll', ...at, delta_y: -20, phase: 'began' }});
        await input({{ action: 'scroll', ...at, delta_y: 0, phase: 'ended' }});
        await frames(700);
        await step('scrolls that move nothing', '');
        "#
    ),
    &[(
      "page.html",
      "<body style='margin:0'><div id=s style='width:200px;height:120px;overflow:auto'><div id=c style='height:2000px'></div></div>\
             <script>globalThis.s = document.getElementById('s'); globalThis.c = document.getElementById('c'); globalThis.log = [];\
             s.addEventListener('scroll', () => log.push('s' + s.scrollTop)); s.addEventListener('scrollend', () => log.push('end' + s.scrollTop));</script></body>",
    )],
  );
}

#[test]
#[ignore = "requires the macOS window server"]
fn a_scroll_and_a_new_width_of_the_page_in_one_task_move_no_scroll_anchor() {
  // As in Chrome, the style change of the root between the anchor and the view suppresses the adjustment of that
  // frame, also when the spacers above build again in a later pass of the frame, whose layout is not the place to
  // choose an anchor from.
  let rows: String = (0..300)
    .map(|index| {
      let words = vec!["lorem ipsum dolor"; index % 5 + 1].join(" ");
      format!("<p class=r id=r{index}>{words} row {index}</p>")
    })
    .collect();
  let page = format!(
    "<style>body{{margin:0;font:14px Helvetica}}p{{margin:0}}.r{{border-bottom:1px solid #ccc}}</style><body><div>{rows}</div></body>"
  );
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            win.setContentSize(800, 300);
            await wait(100);
            await load('rows.html');
            await run("scrollTo(0, document.getElementById('r250').offsetTop)");
            for (let n = 0; n < 3; n++) await win.webContents.capturePage();
            await run("{{scrollTo(0, document.getElementById('r250').offsetTop); document.documentElement.style.width = '400px'; requestAnimationFrame(() => {{ globalThis.read = scrollY + ' ' + document.getElementById('r250').getBoundingClientRect().top; }})}}");
            for (let n = 0; n < 3; n++) await win.webContents.capturePage();
            console.log('READ ' + await run('globalThis.read'));
            "#
    ),
    &[("rows.html", &page)],
  );
  // Chrome's numbers.
  let read = text.lines().find_map(|line| line.strip_prefix("READ "));
  assert_eq!(read, Some("4250 1600"), "{text}");
}

#[test]
#[ignore = "requires the macOS window server"]
fn a_scroll_and_a_change_above_in_one_task_keep_the_scroll_anchor_where_spacers_were() {
  // As in Chrome, a task that scrolls and changes the content above takes the anchor from the places of the last
  // layout: a box that it built, or a box that a spacer stood for there, in a list and in a grid of cards.
  let lines: String = (0..300)
    .map(|index| format!("<p id=l{index}>line {index}</p>"))
    .collect();
  let words = "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor ";
  let cards: String = (0..300)
    .map(|index| {
      format!(
        "<div class=c id=c{index}><b>{index}</b><p>{}</p></div>",
        &words[..((index % 7 + 1) * 12).min(words.len())]
      )
    })
    .collect();
  let style = "<style>body{margin:0;font:14px Helvetica}p{margin:0}#g{display:grid;\
     grid-template-columns:repeat(auto-fill,minmax(200px,1fr));gap:8px}.c{padding:4px}</style>";
  let insert = |id: &str| {
    format!(
      "const d = document.createElement('div'); d.style.height = '300px'; document.getElementById('{id}').before(d);"
    )
  };
  let text = run_hidden(
    &format!(
      r#"{STEPS}
            const read = async (name, page, codes) => {{
                await load(page);
                const ys = [];
                for (const code of codes) {{
                    ys.push(await run(`{{${{code}}; Math.round(scrollY)}}`));
                    for (let n = 0; n < 2; n++) await win.webContents.capturePage();
                    ys.push(await run('Math.round(scrollY)'));
                }}
                console.log('READ ' + name + ' ' + ys.join());
            }};
            win.setContentSize(800, 300);
            await wait(100);
            const near = "scrollTo(0, 2400); document.getElementById('l10').style.height = '500px'";
            await read('near', 'list.html', ['scrollTo(0, 2000)', near, "document.getElementById('l20').remove()"]);
            await read('far', 'list.html', ['scrollTo(0, 2000)', "document.getElementById('l250').scrollIntoView(); {}"]);
            await read('grid', 'grid.html', ['scrollTo(0, 2000)', "document.getElementById('c280').scrollIntoView(); {}"]);
            "#,
      insert("l10"),
      insert("c10")
    ),
    &[
      ("list.html", &format!("{style}<body>{lines}</body>")),
      (
        "grid.html",
        &format!("{style}<body><main id=g>{cards}</main></body>"),
      ),
    ],
  );
  // Chrome's numbers.
  for (name, ys) in [
    ("near", "2000,2000,2884,2884,2868,2868"),
    ("far", "2000,2000,4300,4300"),
    ("grid", "2000,2000,5972,5972"),
  ] {
    let line = (text.lines()).find_map(|line| line.strip_prefix(&format!("READ {name} ") as &str));
    assert_eq!(line, Some(ys), "{text}");
  }
}
