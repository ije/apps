# Architecture

`@pierre/apps` is a Rust desktop runtime with Electron-compatible APIs. It ships JavaScriptCore and implements its own DOM, CSS, layout, and GPU renderer. Rust and JavaScript modules provide the Web and Node APIs.

`BrowserWindow` uses this custom renderer. `WebContentsView`, `<webview>`, and `<iframe>` use the system web view. These are separate paths with different capabilities. [COMPATIBILITY.md](COMPATIBILITY.md) describes the supported APIs and their limits.

## Source layout

| Path | Responsibility |
|---|---|
| [src](../src) | The public `pierre-apps` crate for Rust apps |
| [crates/cli](../crates/cli) | The `apps` command, module bundler, development loop, app packages, and AOT compiler integration |
| [crates/runtime](../crates/runtime) | App lifecycle, JavaScriptCore, Electron and Node APIs, DOM, CSS, and page rendering |
| [crates/renderer](../crates/renderer) | Native windows, input, retained box trees, layout, text, atlases, and GPU backends |
| [crates/webview](../crates/webview) | System web views and their native bridge |
| [crates/webgpu](../crates/webgpu) | The optional WebGPU API through wgpu |
| [crates/media](../crates/media) | The audio and video player through FFmpeg and cpal. The optional media library has FFmpeg, and the runtime compiles the same source without it for WAV files |
| [crates/terminal](../crates/terminal) | The optional terminal for `<terminal>`: libghostty-vt, the PTY of the program, and the program status records |
| [crates/devtools](../crates/devtools) | The development tools library: the devtools panel page, the devtools server, and the FPS HUD |
| [packages](../packages) | npm launcher, TypeScript declarations, and packages for each platform and architecture |
| [scripts](../scripts) | JavaScriptCore, FFmpeg, libghostty-vt, and npm package builds |

The runtime separates JavaScript API objects from native state. [js](../crates/runtime/js) contains the API implementations and event loop. [src/jsc](../crates/runtime/src/jsc) binds JavaScriptCore. [src/host](../crates/runtime/src/host) connects contexts to Rust, checks access by context role, and owns page documents, native resources, and commands. [bundle.rs](../crates/runtime/src/bundle.rs) describes the app package.

## Build and startup

```mermaid
flowchart LR
    Source[App source and package.json] --> Bundler[CLI bundler]
    Bundler --> Dev[Development bundle over a pipe]
    Bundler --> Package[Executable, app.bundle, and libraries]
    Dev --> Runtime[apps-runtime or Rust app binary]
    Package --> Runtime
    Runtime --> Main[Main script or Rust setup]
    Main --> Windows[BrowserWindow pages]
    Windows --> DOM[DOM and CSS]
    DOM --> Renderer[Layout and GPU renderer]
```

The [bundler](../crates/cli/src/bundler/mod.rs) uses Oxc to parse, transform, and minify JavaScript, TypeScript, and JSX. It resolves dependencies separately for main, preload, and page code. It also processes HTML, CSS, assets, workers, native addons, and custom loaders.

[Electron platform rules](../crates/runtime/electron_platform.rs) select JavaScript overrides and native operations for the Cargo target at build time. The host checks access and validates arguments before it reports an unavailable operation. The same rules generate the [platform matrix](COMPATIBILITY_ELECTRON.md#platform-support). Run `APPS_UPDATE_ELECTRON_DOCS=1 cargo test -p apps-runtime --test desktop compatibility_matrix` to update it.

The bundler maps `electron` and `@pierre/apps` imports to runtime APIs. Literal `import.meta.resolve()` calls identify pages or script chunks. A `new Worker()` or `fork()` call with a path that the bundler can read from the code makes that file a script chunk. So does `webPreferences.preload` in an object literal of main code, as a chunk for the preload realm. Literal `loadFile()` calls in main code also include the target HTML and its dependencies in the bundle. A CSS file that a page script or an alternate `<link>` names becomes a style sheet of the bundle, named by its app path, which a `<link>` element loads when a script sets its `href`. The sheets of the stylesheet links in a page are in that page, and get a file of their own only when a page script names them: the runtime keeps them by URL when the page loads, for links that a script sets back to them.

Package `exports` and `imports` match the conditions `browser` in page code or `node`, `module-sync` and `node-addons` in other code, `import` or `require`, `module`, `development` or `production` by the build mode, and `default`. The order of the package decides. In page code, the object form of the `browser` field of the nearest `package.json`, also the one of the app, replaces files and modules. `false` gives an empty CommonJS module, so its named imports are `undefined`, as in esbuild. A value resolves without the maps, so they can't loop.

App code takes `paths`, `baseUrl`, `jsx`, `jsxFactory`, `jsxFragmentFactory`, `jsxImportSource`, `experimentalDecorators`, `emitDecoratorMetadata` and `useDefineForClassFields` from its nearest `tsconfig.json`, also through `extends` of files, packages and arrays. As in tsc and esbuild, a `target` before ES2022 without `useDefineForClassFields` assigns class fields in the constructor and drops fields that have no value, so such a config changes the class fields of existing code. A `tsconfig.json` that can't be read or parsed, and an `extends` that is missing or loops, only give a warning. The bundler doesn't lower standard decorators, and JavaScriptCore can't parse them, so only `experimentalDecorators` works.

`import.meta.env` has `MODE`, `DEV`, `PROD`, `SSR`, `BASE_URL`, the `env` object of `package.json`, and the variables whose names start with `PUBLIC_` or `VITE_`, from the `.env`, `.env.local`, `.env.[mode]` and `.env.[mode].local` files beside `package.json` and from the environment of the build. A later file wins, and the environment wins over the files. No other variable goes into a bundle, so secrets in these files stay out of the app. `apps run` starts the app with all variables of the files in its environment, where the real environment wins, so main code, its workers and child processes read them in `process.env`. A built app reads the environment of the machine that runs it. The files are read as dotenv 17 reads them, without `${NAME}` expansion.

JavaScript apps use `apps-runtime` as their executable and `app.js` as their main entry. Apps with `"type": "rust"` use a Cargo binary linked to `pierre-apps`, which exposes the `apps-runtime` app API. Their entry calls `app::run()`, creates windows, and registers native handlers through the [Rust app API](../crates/runtime/src/desktop/app.rs).

### Module execution

Development bundles use module factories, namespace objects, and export getters. Production bundles use plain functions and shared export slots for eligible modules. The bundler resolves re-exports to their source bindings. Mutable exports retain accessors when necessary.

Modules with cycles, CommonJS, top-level await, or other incompatible constructs retain the general module loader. [modules.js](../crates/runtime/js/modules.js) executes the bundle and loads script chunks.

`import defer` and `import.defer()` give a proxy of the module namespace. The module runs when code first reads one of its exports. A module with top-level await can't run inside a read, so such modules of a deferred graph run before the module that defers them.

### App bundle

[bundle.rs](../crates/runtime/src/bundle.rs) defines `app.bundle`. It starts with an eight-byte header: `APP\0` and a format version. Postcard data follows the header:

- Files: main code, script chunks, style sheets for `<link>` elements, package metadata, asset maps, and native addons.
- Pages: one packed block for each page, with its parsed HTML document, stylesheets, and inline style declarations.
- Optional bytecode: an index followed by blocks at eight-byte aligned offsets.

Asset files remain beside the bundle. The runtime maps `app.bundle` into memory and retains the main script, script chunks, and pages as slices of that mapping. The main script is stored together with its module loader, in the form that runs. JavaScriptCore reads ASCII sources and bytecode in place, so the app makes no copy of them. A window unpacks its page when it loads the page. New builds replace the bundle file because an active app can still hold its mapping.

On macOS, the package uses `Contents/MacOS`, `Contents/Resources`, and `Contents/Frameworks`. Windows and Linux packages keep the executable, bundle, and required libraries in the output directory. [packaging.rs](../crates/cli/src/packaging.rs) selects the libraries from the app features and build mode.

### JavaScriptCore build modes

The runtime loads its own JavaScriptCore library from Bun's WebKit fork. [build-jsc.sh](../scripts/build-jsc.sh) builds it with [jsc.patch](../scripts/jsc.patch) and the generic event loop. The [patch guide](../scripts/jsc-patch.md) lists the purpose of each hunk. The runtime supplies timers, task queues, native operations, and microtask checkpoints.

| Mode | Execution |
|---|---|
| Default | A build for this machine stores bytecode for runtime scripts, main code, and eligible chunks in `app.bundle`. A build for another target has no bytecode. |
| `--no-bytecode` | JavaScriptCore compiles source at runtime. Runtime scripts share a bytecode cache across VMs. |
| `--bytecode` | Like the default, but the build fails when this machine can't make the bytecode. |
| `--aot` | The build compiles app code and runtime scripts into `app.dylib` on macOS or `app.so` on Linux, paired with `libJavaScriptCoreAOT`. |

AOT requires a native build: macOS arm64, Linux x64, or Linux arm64. It needs a JavaScript or TypeScript main entry. The CLI rejects `--aot` and `--bytecode` together. If `jsExecute` or `httpImport` is enabled, the CLI warns and uses the default build mode.

On Linux the image is an ELF shared library. Its header, machine code, and constants are three page-aligned `PT_LOAD` segments, read-only, then executable, then read-only. That is the layout Bun writes into an ELF executable. JavaScriptCore checks those protections with `dl_iterate_phdr`.

The [AOT path](../crates/cli/src/aot.rs) uses Bun's Rust frontend and the JavaScriptCore compiler library. The CLI checks that both come from the same Bun revision. Build identifiers and a hash of runtime scripts connect the compiled image to the correct runtime.

The AOT JavaScriptCore has no JIT, so code outside the image runs in the interpreter: classic page scripts, `eval()` in main code, `executeJavaScript()`, and Wasm that is not an asset or an `atob()` literal. The build prints the scripts that it does not compile. The front end has no built-in sources of Bun, and these hold the helper for its `using` declarations. So the CLI turns `using` into `try` and `finally` blocks before it compiles. Bun's frontend assumes that `process`, `Bun` and the CommonJS names like `require` always exist. Apps have no global `Bun`, and a page has none of these names. So compiled code reads these names from the global object of its realm, and a name that is missing reads as `undefined`.

## Threads and ownership

Each desktop `BrowserWindow` has its own render thread. The main thread runs the main script and handles native commands.

| Thread | Work |
|---|---|
| Main | Main script or Rust setup callback, menus, system web views, and native windows on macOS and Windows |
| Per-window render | Page and preload contexts, their JavaScriptCore VM, timers, DOM, layout, and GPU frames |
| Rust handler pool | `ipcRenderer.invoke()` handlers registered with `App::handle()`, on up to four threads |
| Shared blocking pool | Async file, DNS lookup, crypto, zlib, and Node-API work, on up to four threads, or as many as `UV_THREADPOOL_SIZE` says |
| Network | A shared Tokio runtime for HTTP, WebSocket, TCP, and server I/O. The OS root certificates load on a thread of their own, so the first TLS handshake doesn't stop other I/O |
| JavaScript workers | One thread and JavaScriptCore VM per worker. A shared worker is one thread for all pages that connect to it, and each connection has its own port |
| Standard input | One thread per context that reads `process.stdin`, from its first read |
| Child processes | On macOS and Linux the network thread reads the output pipes of children and sees their exits through a kqueue or a pidfd. On Windows one thread reads each output pipe and one waits for each exit. An input pipe gets a thread from its first write |
| Terminal programs | Three threads per program of a terminal session: one reads its output into the terminal, one writes its input, and one waits for its exit |

On Windows, the Win32 message thread owns the native windows. The DWM pacing thread posts ticks to each render thread, which owns its D3D11 device and swap chain. On Linux, one display thread reads Wayland or X11 events and owns native surfaces and the clipboard. Linux windows share a GPU device and compiled pipelines. Each render thread owns its swap chain, buffers, and atlas. Wayland uses compositor frame callbacks. X11 uses a timer on the render thread.

A page and its preload have separate globals but share a VM and host. That VM belongs to their render thread. Main and render threads exchange commands and payloads through [host/link.rs](../crates/runtime/src/host/link.rs). JavaScript objects do not cross these queues. The runtime uses threads within one process, so a native crash can end the whole app.

### Events and communication

[bootstrap.js](../crates/runtime/js/bootstrap.js) manages timers and task phases. Native completion events wake the thread that owns the context. JavaScriptCore has no run loop here, so a patch function tells the runtime when its deferred work is due: `FinalizationRegistry` callbacks and async WebAssembly results. It wakes the thread, and the next tick runs the work. Errors from deferred work go to `reportError()`, and work still to come, like an async WebAssembly compile, keeps a headless script or a worker alive. For `Atomics.waitAsync()`, each VM tracks its finite deadlines. The host sleeps until the earliest deadline or a native wake. Notification removes the deadline and uses the same deferred-work queue. JavaScriptCore also reports each first handler of a rejected promise, also from `await`, for `rejectionhandled`. The desktop loop arms the next timer and requests a frame only when the page needs one. Each task has a microtask checkpoint. A tick runs due tasks for at most 8 ms, and on a render thread it returns as soon as a frame, input or a command waits, so these come between the tasks of a long queue. Loops without frames, like `--check`, tick again until no due task is left. A frame first moves the running scrolls by a step. Then the page runs the scroll events and the animation frame callbacks, and the frame lays out the page. Resize observers run after this layout and before the paint. A callback that changes the page lays it out again, and then only boxes deeper than the shallowest box with an entry get theirs in this frame, as in Chrome. The others wait for the next frame, with an `error` event. Intersection observers then take the last layout, and their callbacks run in a task after the frame. So, as in Chrome, the frame that shows a new scroll offset or size also shows what the listeners and observers changed. A scroll fires `scrollend` when it comes to rest: a script scroll at once, a smooth scroll or a snap with its last step, and a scroll of the user when the user can't go on with it.

[bridge.js](../crates/runtime/js/bridge.js) implements IPC and `contextBridge`. The context bridge also supports function and promise proxies between page and preload contexts. Rust handlers accept JSON values. `AppHandle` lets Rust threads send events to pages or request app exit.

IPC, `contextBridge`, workers and `structuredClone()` use one structured clone, in [worker.js](../crates/runtime/js/web/worker.js). A value crosses as JSON text, and each side parses it once. Rust carries the text as a string and never parses it, so it keeps lone surrogates. Data that JSON keeps exact, like objects, arrays, strings and finite numbers without shared objects, goes as plain JSON. Other values use a graph form that keeps types, shared objects and cycles. The context bridge adds nodes for functions, promises and terminal sessions. A bridge message is its target, kind, call ID, one extra word (channel, function or name), the text and the buffers, so Rust reads only the small words. Binary buffers travel beside the text. In a worker message, a transferred `ArrayBuffer` moves its memory to the other VM without a copy, a `SharedArrayBuffer` or a shared `WebAssembly.Memory` shares it, and other buffers are copied once. A `WebAssembly.Module` shares its compiled code. Functions of [jsc.patch](../scripts/jsc.patch) take these contents out of one VM and make the object again in the other.

A `BroadcastChannel` and the `storage` event use lists of subscribers for the whole process. A post or a `localStorage` write queues the change for each other subscriber, sets a flag of that context and wakes its thread. The next tick of the context sees the flag and reads the queue, so tasks without such a wake make no extra host call. Pages and native contexts have separate channel lists, and a window is in the storage list only while it has a `storage` listener, so other windows don't wake.

Synchronous page calls, such as `ipcRenderer.sendSync()` and `window.open()`, can wait for main. On macOS, native input and IME queries wait at most 100 ms for a page. Live resize waits at most 8 ms for a frame. Main continues native work during these waits.

Window commands execute on main. While main listens for `will-navigate`, a page that goes to another page asks main first: main emits the event and then loads the page. A reload, and a page without such a listener, load at once. A nested loop of main defers the event like other events. Close and quit requests interrupt page JavaScript so a hung page script cannot prevent shutdown. Native calls and addons still execute on the thread that calls them.

Main dispatch uses common run loop modes, so native work continues inside modal dialogs and menus. A nested loop defers events that require re-entry into main JavaScript. `before-input-event` also skips main JavaScript during such a loop.

## Context roles and feature flags

The runtime defines three [roles](../crates/runtime/src/jsc/mod.rs): main, preload, and renderer. Rust derives Node API access and web TLS trust from the role. The bundler checks module access, and the native bridge checks each operation again.

- Main code can use desktop APIs and the supported Node APIs.
- Preloads can use the supported Node APIs and a limited Electron API. Their `document` proxy accesses the page through the context bridge.
- Page code gets Web APIs and APIs that its preload explicitly exposes. It has no direct Node or native bridge access.
- A worker gets the access of the context that creates it. Workers of main and preload code get the Node APIs, and the bundler builds their chunks for main. Page workers get Web APIs only, and the native bridge rejects a page's request for more.

Rust calls JavaScript functions for native events, frames and IPC, like `__appsDispatch` and `__appsTick`. These functions are properties of an internal object of each context, which the runtime scripts share. In main and preload contexts this object is the global object. A page or page worker gets a separate object without a prototype, which only the runtime scripts and Rust keep, so page code can't see these functions, call them to fake trusted input, or replace them. Rust finds each function by name on its first call and keeps the protected function until the context closes. The runtime scripts of pages are strict, so a page function can't read them through `caller`. Debug builds of tests put the functions on the global object with `expose_hooks()` or `APPS_EXPOSE_HOOKS=1`.

Preloads run only for bundled pages and files inside the app directory. HTML strings and external files receive no preload. A window with `webPreferences.preload` runs its chunk in the preload context after the preload scripts of the page. Package, HTML and window preloads share a module registry for the life of that document. A page reaches its preload through the context bridge, and the preload reaches main through IPC.

The `features` array in `package.json` controls optional behavior. Each entry of `Feature` in [bundle.rs](../crates/runtime/src/bundle.rs) is off unless `package.json` turns it on.

| Feature | Effect |
|---|---|
| `jsExecute` | Permits page code generation, such as `eval()` and `new Function()`, imports and workers from `data:` or `blob:` URLs, and `ShadowRealm` |
| `httpImport` | Permits remote JavaScript and CSS imports |
| `localNetwork` | Permits page access to private network addresses |
| `webgpu` | Enables the WebGPU API |
| `media` | Enables `<video>`, and the audio formats of FFmpeg for `<audio>`. Without it, `<audio>` plays only WAV files |
| `reactCompiler` | Enables the Oxc React compiler for app page modules |
| `terminal` | Enables the `<terminal>` element and its sessions, which let preload scripts run programs |

Main, headless Node and Node-enabled workers also trust `NODE_EXTRA_CA_CERTS` for fetch and WebSocket. Pages, page workers and preloads use system roots for these web APIs. Explicit Node TLS calls in a preload use Node trust settings.

Without `localNetwork`, page fetch and WebSocket connections reject private addresses except loopback ports that the app itself serves. System web views use their own engine and security model.

## Page rendering

The custom page pipeline has four stages:

1. [DOM](../crates/runtime/src/dom) stores nodes, attributes, text, state, and revision counters. JavaScript wrappers in [js/dom](../crates/runtime/js/dom) expose these nodes to page code. The [runtime build script](../crates/runtime/build.rs) joins the files in initialization order and packs them as one `apps:dom` script.
2. [Style](../crates/runtime/src/style) matches selectors and computes the cascade, inheritance, custom properties, animations, and Tailwind utilities.
3. [Render](../crates/runtime/src/render) converts styled DOM nodes into renderer nodes, text, controls, images, and effects.
4. [Renderer](../crates/renderer/src) retains the box tree, lays out boxes, shapes text, and submits GPU commands.

The runtime owns HTML and CSS behavior. The renderer owns windows and the lower-level box, text, and graphics APIs.

Block layout resolves the vertical margins of the generated boxes. The box tree includes assigned slot content and omits `display: contents` wrappers. Each set of adjoining margins keeps its largest positive value and its most negative value. The renderer adds these values when it places the next box. Empty blocks can pass the set to the next sibling. The used height determines whether the last margin passes to the parent.

The runtime converts grid and table styles to a `GridStyle` for the container and a `GridCell` for each item. The renderer measures the item boxes, sizes the tracks, and places the items. It keeps the placement until the template, items, or cell positions change. `Tree::tracks()` returns the used tracks. [Grid layout](../crates/renderer/src/app/window/tree/grid.rs)

A grid area supplies the percentage base for its item. Plain blocks in an item can resolve percentage padding, side margins, and positioned insets during layout. In a box with a content keyword width, flex items also resolve percentage edges during layout. A flex row supplies its inner width for these measurements. For a content-box size, layout adds the padding and borders.

For an auto-height grid, percentage rows and row gaps count as `auto` during intrinsic measurement. Their final sizes use the grid height.

The renderer caches intrinsic widths until the content changes, or until a new parent size changes a percentage edge. It uses these widths for content keyword sizes and width limits. Layout resolves the minimum width of a replaced flex item from its natural size when its width is a percentage.

Some build inputs still depend on the containing block. Examples include sticky insets and percentages in `round()`. The runtime marks these boxes and their ancestors with `READS_BLOCK`. The first build of a grid item uses the grid content box. Later builds use the area from the last layout. A child of a box with a content keyword width uses the same rule for its parent's content box.

Prepaint records the tracks and item areas for CSSOM. If an area that a box read changes by more than half a pixel, the runtime rebuilds that box in the same frame. Its ancestors and descendants keep their boxes until then. Items that take all their percentages from layout can keep their boxes when their areas change. A cyclic percentage such as `text-indent` can still use the previous area where Chrome uses zero.

A subgrid supplies its item contributions during the parent's track calculation. Its outside tracks include its margins, padding, and borders. Its inside tracks account for half the difference between the grid gaps. The parent supplies the used tracks, gap, line names, area names, and row baselines for the subgrid's span. A change to that data invalidates the subgrid layout.

A table supplies its column widths, row heights, and requested height to the same algorithm. Row groups and rows use `display: contents`. Each cell supplies its row, row group, spans, and preferred width. Cells take the first free columns in their row, and row spans stop at their group boundary. The renderer joins columns where no cell starts.

A table fits its columns to the available width, with its min-content width as a minimum. A specified table height sets a floor for the rows. Rows without a specified height take the free space. Captions sit outside the border box. An absolute frame paints the table background and borders inside the captions.

A fieldset with a rendered legend holds its grid in an anonymous content box. That box owns the padding, overflow, positioned descendants, and their containing block. The legend sits on the top border. Its band uses fieldset padding and leaves an opening in the painted border. A turned fieldset uses its turned frame.

For orthogonal text, `Style::turn` swaps the axes of the frame and its inner box. The frame takes its line length from its style, its flex line or grid area, or the available height. An indefinite containing block supplies the viewport height for this calculation. The inner box supplies the other dimension and the used tracks of a turned grid.

For a content-box aspect ratio, layout applies the ratio to the content and adds padding and borders. An explicit size takes precedence. An auto-height box can grow beyond its ratio height to fit its content. Table parts, replaced boxes, and text fields have their own size rules. An absolute box with a definite width can use its ratio to set its height.

### Incremental work

DOM revisions and selector dependencies limit style updates to affected nodes. Computed styles use chunks with copy-on-write storage. Nodes that share a style also share its display, position, and overflow values. The cascade stores those keywords as enums for layout and keeps the property text for CSSOM and inheritance. A viewport change can require a full style pass.

A selector match records the node data that it read: tag and attributes, classes, state, children, or the place among siblings. A change marks only the nodes with a match that read this data. For example, a new last child gives a new style to the old last child, not to all its siblings. The result of each `:has()` is kept for its node and checked again when something changes below that node. The nodes that depend on the result get a new style only when it changes.

After layout, prepaint collects the new sizes of query containers. The runtime checks the queries once for the page. A changed query result or a change to a container that supplies CSS units triggers another pass.

A new rule or Tailwind class marks the nodes that can match it, and the other nodes keep their styles. A deleted rule marks the nodes that matched it, so a `<style>` with new text restyles only the nodes of its old and new rules. A rule that any node can match uses a full style pass. A new `@property` or `CSS.registerProperty()` restyles only the nodes that hold or read the name, and a resized container only the nodes inside it.

List items and counters number again only from the nearest list or `counter-reset` element around a change of their inputs: `display`, the counter properties, generated content, `start`, `reversed`, `value` and the children. The pass keeps the counters before and after each such element. When the counters after it changed, the numbering goes on through its next siblings until a list or `counter-reset` element after which the counters are the old ones, or else through its whole tree. A node that joins or leaves counts again only when it is a list item or uses counters, and a page that never counted does no numbering work. The frame builds again the boxes whose counter texts changed, as their style values stay.

The document keeps a short log of the nodes that changed. A tree change patches the list of nodes in document order, and reports the nodes that moved, joined or left. The style, visibility and culling passes then visit only these nodes and the nodes with a new style. A change to most of the tree uses the full passes, and so do the style lists of a page with shadow trees. Debug builds compare each patched result with a full pass.

Each render subtree records its inputs: styles, dimensions, ancestor data, scroll state, and resource sizes. If those inputs match, `Child::Kept` reuses the previous subtree. Some boxes read other boxes at build without a record of the read. A list item, a `summary` or `legend`, and a table part read only their parent or their table, so in a layout for a script read they build again only when a node in that parent or table changed since their last build. Other such boxes, like `q`, `dialog` and boxes with counters, build again in each such layout. Changed boxes invalidate their layout caches and the caches of their ancestors. Debug builds compare incremental results with fresh results.

A new window size builds again only the boxes that read the viewport: viewport units, vertical writing modes, boxes that their parent turns and emphasis marks. Outside grid areas it also builds the boxes that read the width of their containing block (`READS_BLOCK`, `READS_EDGES`), and layout gives the other boxes their new sizes. A node that joins or leaves the top layer builds again with its subtree and the boxes around it. A font load changes only the boxes whose style, or the style of one of their pseudo-elements, names a family with a new face, as if they were new boxes. Only a new pixel ratio or text direction builds the whole page again.

Paint leaves out a box whose reach, where it and the boxes in it draw, is outside the window. A 2D transform moves the reach of its box, and a filter, a composited transform or a 3D rendering context makes it unknown, so the boxes around such a box always paint. Prepaint and paint also visit only the boxes on the path of a change. A box is calm when it and all boxes in it stay where they were, or all move together with a scroll offset. A calm box that stays, with only safe hooks and the same clip, skips its prepaint: it copies its hit regions from the last prepaint, and its hooks give their ancestors what they gave before. An out-of-flow box takes the clip and the place of its containing block. So a box can skip only when the containing blocks of the out-of-flow boxes in it are inside it too, or when the pass kept these blocks and moved their content as it moved the box. An out-of-flow box checks in each pass that goes through it that its containing block is where its last prepaint found it. Paint keeps a chunk for each box: the instances, layers, cursors, listeners and paint marks that it added. A calm box that stays copies its chunk when the window state around it (clip, offset, opacity and scale) is the same. A calm box that moves by whole device pixels copies its chunk moved, with the clip of its new place, when the chunk has no layers, all its instances are inside the clip, and its paint left nothing out because of the clip. Hooks that read state outside the tree, like canvases, video, text with a selection and native controls, keep no chunk. A box skips together with the scroll containers in it while their offsets rest and their scroll bars are hidden, and a field without focus doesn't make the boxes around it prepaint again. A pass that doesn't go through a box, because a box around it skips, keeps the box calm, so a prepaint without a paint, like the one for a script that reads geometry, doesn't make the next paint draw the box again.

The content of a scroll container paints in an interest area around its viewport. The area stays at its place in the content until the viewport comes near its edge, and the scene clips the content to the viewport after paint. So a calm box in the content whose clip moved with it copies its chunk moved, even where the area cut its paint. Out-of-flow and z-indexed boxes whose containing block or stacking context is outside the scroll take the viewport clip themselves.

Each renderer slot records its last placement, the prepaint passes through which its subtree stayed reusable, and any move its descendants still need to apply. A build or layout change invalidates the placement. Hit regions refer to their source prepaint, including a prepaint forced by a layout read. Paint spans refer to the last committed scene. Before copying regions, prepaint checks every hook on the box. Once the copy succeeds it updates the nested scrolls, hit order and listed boxes together. If paint cannot replay a moved subtree, the next prepaint follows the paths to boxes with deferred moves.

In prepaint, a calm box that a scroll moved, with no keyed transform, volatile box or spacer in it, shifts: its hit regions and hit transforms are copied moved, the regions in a scroll container in it take the moved viewport of that container, and its hooks move what they gave the page, like the layout mirror of its DOM nodes, in one pass. The boxes in it keep their old places until a prepaint goes through them again. The identity of a hit transform holds in the space of the scrolled content, so the boxes under a transform that a scroll moved stay kept. Paint must then copy the box, so a paint that can't starts the frame again without shifts. The runtime asks for a full paint when an image decodes or the selection changes, and so does the atlas when it removes a tile that the last paint can still draw. Atlas sweeps keep the tiles of the last paint, since copied chunks read them. Metal reuses retired space after its last command buffer completes. D3D11 and wgpu order atlas writes after earlier draws on the same queue. Debug builds paint each box that could copy its chunk, and check that the paint draws the same.

A scroll container keeps a scroll anchor, as in Chrome. Each scroll drops the anchor, also each step of a smooth scroll. When the content of a scrolled container lays out again, the layout first chooses a new anchor from the places of the last layout: the first box in tree order that the viewport shows. After the layout, prepaint moves the offset by the move of the anchor, unless a change of style moved or sized a box between the anchor and the container. A spacer keeps the top and height of each box that it stands for, and its key comes from its first box, so it keeps its place of the last layout also when a change before it adds or removes spacers. In a spacer that the view shows, the anchor is the first of its boxes that the view shows, at its place in the spacer, and it moves with the spacer until the box builds, then with the box. A build in a frame with a change keeps the spacers where the last layout had them, also when a scroll moved the view onto them, so they are there to choose from, and the spacers in the new view build in the next pass. A view that shows a box whose boxes the last layout didn't place has no anchor in that layout, and a later layout chooses one. A later pass of a frame chooses no anchor either, as the layout before it placed boxes that the pass builds again, so the next frame chooses. Frames that only scroll choose no anchor. The cull zone of the next build takes the offsets that the last prepaint used, so it also has the moves of the anchors.

Margins collapse when the page builds its boxes. As in Chrome, the last margin in a box whose `min-height` or `max-height` can change its height passes out of the box only when the box has the height of its content. Layout finds this, and when it differs from what the build used, the box builds and lays out again in the same frame.

An inline atom is a box in a line of text, such as an inline-block, an image, or a control. The paragraph measures each atom as a child box. Its width determines where the line breaks. Its height and baseline determine the height of the line.

The renderer uses the same child boxes to measure intrinsic widths. A replaced atom with a percentage width or maximum width contributes zero to the minimum width of the line. The renderer measures its maximum width separately.

Each line gives the position of its text and atoms. A float can change the width of a line from its position in the source. When an inline element spans several fragments, the layout mirror stores their rectangles in source order. Hit tests use these rectangles.

Page scripts read geometry from the layout mirror, a buffer that the page shares with Rust. It has the border box of each node, the scroll offsets, a count of layouts and a count of style changes. A read after a DOM change or a scroll lays out the page first, unless a layout, like the one of a frame, came after the change. A scroll offset needs no layout. Resize observers measure a content box only when its inputs changed: its border box, the width of its parent, its scroll range, the styles or an animation that lays out. A scroll of a box that was no scroll box in the last layout lays out the page first, so a box that can't scroll stays at 0.

Eligible blocks and grid items far outside the viewport become spacers with the same dimensions. A box that the frame built or changed, outside a layout for a script read, becomes a spacer only from the next frame, as the later passes of its frame can ask its boxes other questions. They return when they approach the visible area, when the width of their parent changes, when a grid gives a spacer item another size, or when layout asks them a question that their boxes didn't answer in their last layout. Layout keeps the min-content and max-content widths of each plain block that is not a table part, its width in the last definite room that it measured in, and its heights at the last three widths that it measured at (`Style::spaced`, `Tree::contents()`), until a change in the block. A layout that asked a spacer such a question, or the height of blocks in another room, keeps no sizes for the boxes around it. A spacer is a `StandIn` leaf that answers with these sizes of its blocks as they are, so a grid or flex item around it sizes as with the blocks, and the runtime keeps them for the next build while the blocks are not in the tree, also over the trim of an idle page. A question without an answer takes the old size of the spacer for this layout, and the spacer wakes in prepaint: its boxes, and the boxes in them, build again in the same frame, also when a later pass of the frame gave it a new size, as a spacer that wakes for a new size asks for one more pass, and they become a spacer again only when their layout answered that question. The boxes that a new size woke stay boxes until a scroll of half a view more than a second after the last new size of the window, so a window that changes its size again, also with scrolls between, lays them out as kept boxes. The first new width after such a scroll builds the far items of grids whose cells change width again, as their heights at the new width need their boxes. A far item of a renderer grid becomes a spacer with its cell, edges, sizes, overflow and alignment, so the grid places it, sizes the tracks with its content sizes and the rows with its heights. Items of subgrids, subgrid items, items of a grid with baseline alignment, items with a ratio, content keyword sizes or flags of their cell, and items with boxes that read their area at build stay boxes. A run of far rows of a table is one spacer item that spans its rows and columns. It keeps what the last layout of the table kept of each cell: its min-content and max-content widths, the width of its area and the width that its `width` asks for, and the height of its row there. So the table sizes the columns with these widths and the rows with these heights, and areas of another width are a question without an answer. A table taller than two views builds again after a layout that gave its cells their first notes, so its far rows stand in also on a page that only scrolls. A note holds only for the cell that the last layout placed in that row and column. A change to an enclosing block can keep the rows as spacers when the columns keep their widths. A table that distributes extra height to its rows needs the cells to decide which rows receive it. Rows that woke because their columns changed width stay boxes until a scroll of half a view, as a table whose columns keep changing would build them again in each frame. Rows of a table with spans, collapsed borders or a fixed layout, the first and last rows with cells, which give the baselines of the table, rows with cells of a percent or min width or a scroll, and rows that moved since the last layout stay boxes. A scroll container that shows a spacer takes one of its boxes as the scroll anchor. Transformed, absolute and floated boxes paint outside their boxes, so no box around them becomes a spacer, unless a positioned box between clips its content on both axes: such a box confines what they paint. Fixed, sticky and anchored boxes, replaced elements, size containers and the focus keep all boxes around them. A box that confines comes back for one build when a box in it changes, and so does a box around a grid that a flex layout gave another size, so the boxes in it keep exact places. Images, canvas pixels, and video frames can change at paint time without a new box tree.

The renderer caches text layout, glyphs, images, and intermediate surfaces. It paints boxes in CSS order and uses separate layers for effects. Eligible opacity and transform animations use composited layers. On macOS, Core Animation can run these animations and blink an unobstructed text caret without new page frames.

### Anchor positioning

After prepaint, [anchor.rs](../crates/runtime/src/render/frame/anchor.rs) finds the anchors of each box that uses them in the layout mirror, and resolves its insets, sizes and position area to pixels. The cascade puts these values over the own style of the box, so a box whose values changed takes another pass in the same frame. A box that overflows its room tries its position options in further passes. Where alignment needs the size of the box, the renderer places it after layout (`Style.anchored`). A scroll between the anchor and the containing block only moves or hides the box in prepaint. An update ends at once when no layout, style or scroll changed, and skips the boxes whose anchors stayed where they were. Which nodes can be anchors of a box is kept until a node on their paths moves or changes its styles there. Pages without such boxes do none of this.

### View transitions

[transition.rs](../crates/runtime/src/render/transition.rs) and [view-transition.js](../crates/runtime/js/dom/view-transition.js) run same-document view transitions. The pseudo-elements are nodes under the root that the DOM tree doesn't link, so page APIs don't find them. The `::view-transition` node is in the top layer. Each node takes the rules that its kind matched on the root, and the styles of the transition, like its size and the start of its group animation, from attributes named like the properties, as hints. The frame after `startViewTransition()` reads the old state: the page and each named element paint into layers that the window shows and that are read back, and the layer of the page leaves out the named elements. Frames draw nothing while the update callback runs. Then the page and its named elements draw only into such layers, which are read back when they change, and the image pseudo-elements show them as images. Pages without a transition skip all of this.

### Floats, columns and text masks

Floats are boxes of their block column. The renderer places them as in CSS 2, in a list for the block formatting context. A block without a formatting context of its own lays out in the context of its parent, so floats reach the blocks after them and inside them. Lines of text beside floats are shorter, and a line where no word fits moves below a float. A box with its own formatting context goes beside the floats or below them. As in Chrome, replaced elements and form controls, also `output`, have one, but `progress` and `meter` don't. Such a box takes its auto margins and its right-to-left place in the room beside the floats. Boxes beside floats skip the layout cache, and floats paint after the blocks of their formatting context.

A multi-column box gives the renderer one column set for each run of content between `column-span: all` boxes. The renderer lays out the flow of a set as one column, finds the break chances in that layout (between blocks, between lines of text, and in the empty space of a box), balances the column height, and moves each box into its column. A box that spans columns paints one part in each column. The page uses these parts for bounds and pointer events.

With `background-clip: text`, a box paints its background in its own layer. The renderer also draws the glyphs of the box into a mask layer and composites the background through that mask.

### Platform backends

| Platform | Windows | GPU | Text |
|---|---|---|---|
| macOS | AppKit | Metal and Core Animation | CoreText |
| Windows | Win32 | Direct3D 11 and DirectComposition | DirectWrite |
| Linux | X11 or Wayland | wgpu with Vulkan or OpenGL | cosmic-text |

The backend implementations live in [renderer/src/platform](../crates/renderer/src/platform). On macOS, display links deliver frame requests directly to render threads. On all three platforms, ordinary page frames can continue while main JavaScript runs.

Metal and Direct3D keep the last four scene changes per window. When a buffer returns, the renderer repairs the pixels that changed since that buffer's last frame. Direct3D reports every rectangle it writes to `Present1`. On Linux, wgpu restores the surface from a saved texture. After a partial redraw, it copies only the changed pixels back to that texture. A scroll shift requires a full save.

A display link stays on for 30 ticks after the last frame, because a start takes several milliseconds. A trackpad scroll delta reaches the scroll offset spread over the time between two events, so a 60 Hz scroll moves on each frame of a 120 Hz display. Draws that wait more than 3 ms for a drawable twice in a row skip one tick, which drains the queue of frames and its delay. A skipped tick shows as a dropped frame, so one queued frame, whose waits are shorter, stays.

### Native content

System web views sit above the GPU page. Their engines are WKWebView on macOS, WebView2 on Windows, and WebKitGTK on Linux. The Windows and Linux implementations use Wry. On Linux they are in their own library, `libapps_webview.so`, which the runtime loads for the first web view, so other apps don't load GTK, WebKitGTK and GStreamer. WebKitGTK can only embed in X11 windows, so on Linux an app whose code outside `node_modules` names `WebContentsView`, `<webview>` or `<iframe>` uses X11 or XWayland when it is available, and Wayland otherwise. GTK runs on the main thread only when the runtime polls its views. After each poll, a thread waits on the descriptors and the timeout of GLib's main context, and wakes the runtime when GTK has work, so an idle web view costs no CPU. CSS effects from the custom renderer cannot clip or blend these views.

The runtime tracks `<webview>` and `<iframe>` bounds and routes view events back to their DOM elements. On macOS a render thread waits for main only to create a view: it posts its other view calls, so a busy main script does not stall its frames. `webContents.debugger` supports only commands with an equivalent in the system web view.

On macOS, inputs with `appearance: system` use AppKit controls and Liquid Glass uses `NSGlassEffectView`. The render thread sends bounds and state to main. Main retains only the latest queued updates. Glass frames need a main-thread presentation transaction, and `capturePage()` cannot capture native glass.

## Canvas, WebGPU, and media

[Canvas 2D](../crates/runtime/src/render/raster/canvas/mod.rs) uses tiny-skia pixel buffers and the platform text system. The page renderer uploads these images. SVG uses usvg and the runtime's rasterizer.

`OffscreenCanvas` and `ImageBitmap` store pixels in detached canvas nodes. Page workers have a hidden document for these resources. A transferred canvas sends its latest frame to the page through a single slot, so a slow page does not accumulate frames.

A canvas with `content="drawable"` builds its children in a box that takes no room, and the window does not show them. Each child with the `drawable` attribute paints into a layer of its own. After a frame, the renderer compares a hash of each such layer with the hash of the last frame. It reads the layers that changed back from the GPU, and the page gets a `paint` event. `drawElementImage()` then draws these pixels like an image. The place where a canvas drew an element goes back to the renderer as a hit transform. So the element takes the pointer there, and the layout mirror has its bounds there.

The runtime and both native plugins use the C ABI types and version constants from [apps-abi](../crates/abi). The terminal build generates the Ghostty C frame declarations from the same Rust records.

[WebGPU](../crates/runtime/src/render/media/gpu.rs) uses `apps-webgpu`. macOS and Windows load it as an optional shared library. Linux links it into the runtime because the page renderer already uses wgpu. WebGPU canvas frames reach the page renderer through CPU readback.

[Media](../crates/runtime/src/render/media/player.rs) uses the optional `apps-media` shared library. The library uses FFmpeg for media decode and cpal for audio output. [build-ffmpeg.sh](../scripts/build-ffmpeg.sh) produces a shared FFmpeg library without GPL or nonfree components. FFmpeg decodes video with VideoToolbox, D3D11 or VA-API where the hardware can. On Linux the library loads libva when a video opens, so it also works without libva. With Vulkan, a decoded 8-bit frame stays in GPU memory: the renderer imports its planes as dma-bufs and draws them as RGB into the atlas, and a canvas that reads the frame copies it. The GPU has read a frame before its decoder surface is free again. Other frames are copied to the CPU, and a video changes to software decoding when these copies are too slow. App packages include that library and `FFmpeg.LICENSE` when the `media` feature is enabled.

The runtime also compiles the source of `apps-media` into itself, without FFmpeg. A WAV decoder takes the place of the FFmpeg functions, so the player and the mixer are the same. This built-in player plays `<audio>` when the `media` feature is disabled, and the app package then has no media library and no FFmpeg.

## Terminal

A `<terminal>` element shows a terminal session: a terminal and the program that runs in it. [terminal.rs](../crates/runtime/src/render/media/terminal.rs) loads the optional `libGhostty` shared library of [crates/terminal](../crates/terminal) for the `terminal` feature. The library links [libghostty-vt](https://github.com/ghostty-org/ghostty), which reads the escape sequences and keeps the screen, the scrollback and the selection. [build-ghostty.sh](../scripts/build-ghostty.sh) builds it as a static library with Zig. App packages include `Ghostty.LICENSE` with the library.

A preload script creates a session with `terminal.Session` of `@pierre/apps`, and the page sets it on an element. The runtime keeps the sessions of a page by ID, and the session that each element shows. The page and its preload script each have their own object for a session, and the [bridge](../crates/runtime/js/bridge.js) sends a session between them as its ID. The native side rejects a new session and a new program from page code. Each of the two contexts polls the events of its sessions after a task. When an element leaves the document, the next poll ends its session.

The library starts the program in a PTY: [unix.rs](../crates/terminal/src/unix.rs) on macOS and Linux, and a pseudoconsole (ConPTY) in [windows.rs](../crates/terminal/src/windows.rs) on Windows. A thread reads the output of the program and writes it to the terminal, so a program with much output does not stop the page. This thread lets the page take the lock of the terminal first, and it wakes the page one time until the page polls. The page then requests a frame.

The element draws through a [paint hook](../crates/runtime/src/render/paint/terminal.rs), like `<canvas>`, so new output needs no style or layout work. The hook reads only the rows that changed since the last frame. For each of these rows, it shapes the text word by word and keeps the glyphs and the background spans. Each frame draws all rows from this data as rectangles and atlas glyphs. A cell is `1ch` wide and `1lh` tall, so the CSS box of the element sets the columns and rows. The hook gives a new size to the terminal and to the PTY in the frame that has it. An element without a session draws nothing. The scroll bar of the element is the one of other boxes. Each frame gives it the place of the screen in the scrollback, and a drag of its knob scrolls the terminal to a row.

libghostty-vt also keeps the images of the Kitty graphics protocol. It decodes PNG data with the PNG decoder of the runtime, which the library gets as a callback. Each frame lists the images on the screen. The hook copies the pixels of an image out of the terminal one time, when the image is new or its pixels changed, and draws the images below or above the text as the program asks. An animated image on the screen sets a timer for its next picture.

Keys, pasted text, the pointer and the wheel go from the event code of the page to libghostty-vt, which encodes them for the program by the modes that the program set. Without mouse tracking, the pointer selects text and the wheel moves through the scrollback. The text that an input method composes draws at the cursor.

libghostty-vt reads the reports of the [program status protocol](https://www.superlogical.com/rex/docs/build/program-status) (OSC 7501) and answers its feature detection. The library keeps the records as the protocol says: a report replaces its record, a clear removes a record and its children, and a new shell prompt or the exit of the program removes the `working` and `blocked` records. The `done` and `error` records stay until the user presses a key in the terminal.

## Memory and idle work

The runtime reuses data across frames and releases temporary resources after activity stops.

- Runtime JavaScript sources inflate once from compressed build data. VMs share those sources and cached bytecode.
- Detached DOM nodes remain alive while JavaScript wrappers retain them. The runtime releases unreferenced nodes during event loop cleanup.
- Each VM schedules heap cleanup after quiet periods because JavaScriptCore's generic event loop does not drive its GC timers. A thread arms one timer for the time when cleanup can be due, so an idle app doesn't wake each second. Cleanup also discards compiled code, so the next run of a function compiles it again.
- macOS startup sets `MallocSpaceEfficient=1`. `Info.plist` (`LSEnvironment`), `apps run` and `child_process` set it for the runtime. Without it, as in a start from a shell, the runtime starts once more with it, which costs about 8 ms. A global allocator caches small blocks per thread and returns them during idle cleanup.
- After about one second without frames, a window releases spare GPU resources. Its last frame remains visible.
- An inline SVG rasters at the size that its transforms show, and keeps its raster while that size stays within half of it, so an animated transform doesn't raster it in each frame. Boxes with the same mask inputs and size share one mask image.
- An SVG more than two window sizes outside the window drops its raster, by its place in the layout mirror, so also in layers that paint without the clips around them. It rasters again within one window size.
- A CSS background gradient has no raster. Its stops become a ramp: a texel of color for each device pixel along the gradient, or four near hard stops, in rows of up to 1024 texels in the atlas. The shader finds the place of each pixel in its tile and on the gradient, mixes two texels of the ramp, and dithers like Chrome. Gradients in masks and border images still raster.
- The box tree keeps the paint chunks of its boxes in one shared list and rarely used fields in a box of their own, so a box takes about 1 KB.

The allocator belongs to `apps-runtime`, so a Rust app cannot define another global allocator. Memory policy lives in [malloc.rs](../crates/runtime/src/malloc.rs), [jsc/mod.rs](../crates/runtime/src/jsc/mod.rs), and the platform renderer.

## Development and distribution

`apps run` compiles a development bundle and sends it to the app as a JSON line on its own pipe, an inherited descriptor or Windows handle that `--bundle-fd` names. The runtime closes it for the app's children. The app gets the terminal on stdin, as a built app does. The first run also writes the bytecode of the runtime scripts to a file in the user's cache folder, named by the hash of these scripts and the build ID of the JavaScriptCore library (`LC_UUID` on macOS, the GNU build ID on Linux). The file header holds both, and a CRC of the rest. The CLI gives the path to the runtime in `APPS_BYTECODE`, and dev runs and their child processes map the file instead of compiling these scripts, which saves about 25 ms and 70 ms of CPU per start. JavaScriptCore doesn't check bytecode, so the CLI and the runtime check the header and the CRC first, the runtime against the library it loads, and the CLI writes a damaged file again. Files not used for 30 days go, and the oldest go while all take more than 256 MB. A library without a build ID gets no cache.
The app runs in a process group of its own, or a job object on Windows, and takes the terminal while it runs, so Ctrl+C goes to the app. A restart and the end of `apps run` send SIGTERM to the group and SIGKILL after 1 second, so the processes that the app started end with it.
With `--watch`, changes to main code, shared chunks, and other bundle files restart the app. Rust source, Cargo manifest, or lockfile changes also rebuild the executable. A change of page code sends one more line with only the changed parts. For each changed file it holds the length of the text that stays at the start and at the end, the new text between them, and the length of the old text, so a change of one module in a page chunk of many megabytes sends that module. The line also names the pages whose files changed: the page HTML and the script chunks that it loads. Only windows that show such a page update. When the only differences are the text of `<style>` elements, the sheets of `<link>` elements and CSS modules, the page swaps the text of these sheets and keeps its DOM and JavaScript state. Development builds give each CSS module the code `$appsImport.style([file, text])`, a function that the module loader gets only in development pages, so the CLI finds the changed sheets by line in the chunk. Only the `<style>` and `<link>` elements that the parser made and that are still in the document swap. When one is gone, the page reloads. A change of a style sheet that a page script names, a `sheet-` file of the bundle, swaps in every page: each `<link>` that shows that URL takes the new text, and so does a link that a script sets to it later. A `<link>` of the page HTML swaps the same way, by the URL of its first `href`. So does a change of a CSS module whose text an importer reads, like `import text from './a.css'`. Other changes reload the page too. The app applies a line to copies of its files. When a file has another length than the line expects, the app exits with code 75, and the CLI starts it again with the whole bundle. A rebuild for a page change checks main code in JavaScriptCore only when main changed. Children that run a chunk with `ELECTRON_RUN_AS_NODE`, like the ones of `fork()` in a preload, read it from a file. It holds main and the chunks built for main, which development builds list in `processes.json`, and it is written again when one of them changes.

`apps build --sourcemap` writes a source map for each script of the app, like `app.js.map` and `script-3.js.map`, to the output folder beside the app package, which doesn't hold them. They map the places in the stacks of the built app, like `app.js:3:88` or `script-1.js:2:93`, to the lines of the source files: stacks of page, preload and worker scripts name their bundled file. `--sourcemap` can't be combined with `--aot`, whose stacks name its compiled entry files.

With `APPS_TRACE_FCP=1`, the first frame with text or images prints its time. [fcp.mjs](../scripts/fcp.mjs) starts a built app several times and prints the median time from process start to that frame.

`ELECTRON_RUN_AS_NODE=1` selects the [headless script runner](../crates/runtime/src/script.rs). It runs JavaScript with the supported Node APIs and no desktop windows. This also lets an app launch a bundled server chunk as a child process. `child_process.fork()` and `utilityProcess.fork()` start such a child with a JSON message channel on an extra descriptor.

The runtime implements Node compatibility through [JavaScript modules](../crates/runtime/js/node) and [Rust services](../crates/runtime/src/node). As in Node.js, the `http` client is JavaScript on `net` and `tls` sockets, while `fetch()` uses hyper. Node-API addons and `node:ffi` call native code in the same process. There is no Node.js or libuv runtime.

`--devtools` opens the [developer tools](../crates/runtime/src/desktop/panel.rs): a panel at the left side of the window with a tree of layers and a console. The panel is a system web view beside the page view, so the page gets the rest of the window. Its styles are Tailwind classes that the runtime's own Tailwind compiler turns into CSS when the panel opens. A script in the page reads the DOM and the logged values for the panel, and the renderer draws the box of the selected node. The panel page and this script are in the devtools library, which the runtime loads when the tools first open. On Windows and Linux the panel has a separate window. The shortcuts are those of Chrome, and a button in the panel shows the FPS HUD.

`--enable-devtools-mcp` starts the HTTP/MCP server of the same library for inspection, screenshots, input, and CPU profiles. The runtime binds the port, also port 0, and prints a URL with a random token, which each request must have. `apps run` gives the runtime a file in a private folder (0700 on macOS and Linux, the temp folder of the user on Windows) where it keeps the port and the token, so they stay the same after a `--watch` restart. A request without the token gets 403 before its body is read, and its connection closes. A connection counts against the limit of 16 only after it showed the token. Until then its request head must come within 3 seconds of the accept and in 64 KB, and at most 64 such connections wait: a new one pushes out the oldest, which gets 503. A connection with the token closes after 60 seconds without a request. The runtime writes the file once, with the time of the first start. Console numbers count 1000 for each millisecond since then, so the numbers of a new start come after the old ones. The panel asks the agent in the page for changes only when the document revision changed, so an open panel on an idle page wakes nothing. The FPS HUD is in this library too. Production packages omit the library and reject developer tools.

The `@pierre/apps` npm package contains the launcher and types. An optional package for the host platform supplies the native CLI, runtime, and libraries. On macOS and Linux, the install script links the launcher directly to the CLI. [build-npm.sh](../scripts/build-npm.sh) prepares these packages, and the [release workflow](../.github/workflows/release.yml) publishes them.
