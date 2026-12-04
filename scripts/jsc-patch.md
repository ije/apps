# JavaScriptCore patch guide

The [build script](build-jsc.sh) pins Bun’s WebKit fork. The numbers below identify the first upstream line of each hunk in [jsc.patch](jsc.patch), the number after `@@ -`. Paths start at `Source/JavaScriptCore/` unless stated otherwise.

When you reuse an engine checkout with an older Apps patch, reverse that version of the patch before you run the build script.

## Native callbacks and C API locks

A JavaScript call already holds its VM lock when it enters a native function. Apps keeps that lock across the callback. Native code can call JavaScript in another VM on the same thread. The thread must use the atom table of the active VM for property lookup. A C API call from outside JavaScript still needs to acquire the lock.

| File | Upstream line | Reason |
|---|---|---|
| `API/APICallbackFunction.h` | 65 | Keep the outer lock while the native function runs. This saves a release and acquisition for every callback. |
| `runtime/JSLock.cpp` | 53 | Skip the inner lock only if this thread holds the lock and already uses the VM’s atom table. Otherwise acquire the lock and restore the previous table on return. |
| `runtime/JSLock.h` | 68 | Store the previous atom table in the lock holder for nested calls across VMs. |

These C API entry points acquire a `JSLockHolder`. The rule above makes the common callback path cheap. The line numbers and function names in each row have the same order.

| File | Upstream lines | Entry points |
|---|---|---|
| `API/JSBase.cpp` | 99, 133, 146, 161, 172, 201 | `JSCheckScriptSyntax`, `JSGarbageCollect`, `JSReportExtraMemoryCost`, `JSSynchronousGarbageCollectForDebugging`, `JSSynchronousEdenCollectForDebugging`, `JSGetMemoryUsageStatistics`. |
| `API/JSContextRef.cpp` | 166, 177, 192, 214, 227, 243, 283 | `JSGlobalContextRetain`, `JSGlobalContextRelease`, `JSContextGetGlobalObject`, `JSContextGetGlobalContext`, `JSGlobalContextCopyName`, `JSGlobalContextSetName`, `JSGlobalContextSetUnhandledRejectionCallback`. |
| `API/JSTypedArray.cpp` | 137, 154, 172, 193, 220, 241 | `JSValueGetTypedArrayType`, `JSObjectMakeTypedArray`, `JSObjectMakeTypedArrayWithBytesNoCopy`, `JSObjectMakeTypedArrayWithArrayBuffer`, `JSObjectMakeTypedArrayWithArrayBufferAndOffset`, `JSObjectGetTypedArrayBytesPtr`. |
| `API/JSTypedArray.cpp` | 256, 266, 276, 288, 306, 324, 349 | `JSObjectGetTypedArrayLength`, `JSObjectGetTypedArrayByteLength`, `JSObjectGetTypedArrayByteOffset`, `JSObjectGetTypedArrayBuffer`, `JSObjectMakeArrayBufferWithBytesNoCopy`, `JSObjectGetArrayBufferBytesPtr`, `JSObjectGetArrayBufferByteLength`. |

## Host API and task delivery

The [Rust host](../crates/runtime/src/jsc/mod.rs) loads the C API. The ordinary engine and the AOT engine share the host interfaces. Inspector code requires an engine with the inspector feature.

| File | Upstream lines | Reason |
|---|---|---|
| `API/JSAPIGlobalObject.cpp` | 27, 44 | Include the module and promise types, then install the four C API module hooks. |
| `API/JSAPIGlobalObject.cpp` | 64 | Resolve module URLs, fetch source through the host, and construct import metadata. Connect the AOT module host, report deferred exceptions, and deliver late rejection handlers to JavaScript. |
| `API/JSAPIGlobalObject.h` | 52 | Declare the hooks and retain the JavaScript loader through a GC write barrier. |
| `API/JSBase.cpp` | 29, 36, 91 | Include the bytecode and file types. The bundle builder compiles Latin-1 source and copies out the bytecode. Evaluation borrows persistent source and cached bytes. |
| `API/JSContextRef.cpp` | 29, 39 | Include the deferred timer, exception scope, inspector channel, and debugger types for the host entry points. |
| `API/JSContextRef.cpp` | 85 | Create Apps groups with async waits and expose the next waiter deadline in milliseconds. Let Rust shrink the heap, drain microtasks, and install a module loader. |
| `API/JSContextRef.cpp` | 105 | Let another thread request termination while the VM thread holds the lock. Register a wake callback and service due waits and deferred work on the VM thread. Return whether imminent work can keep a worker or script alive. |
| `API/JSContextRef.cpp` | 274 | Route local inspector messages to devtools. Let the debugger use the host pause callback. |
| `API/JSContextRefPrivate.h` | 69 | Declare the host ABI for lifecycle, modules, inspector messages, strings, byte buffers, and transfer of contents. Rust uses these signatures through the dynamic loader. |
| `API/JSTypedArray.cpp` | 26, 368 | Include the VM lock and Wasm types. Borrow byte spans for immediate use, allocate output arrays, and retain or transfer backing stores and compiled modules across VMs. The receiver must release the native handle. |
| `API/JSValueRef.cpp` | 25, 37, 816 | Include the C API declarations and SIMD UTF converter. The Rust string bridge reads Latin-1 or UTF-16 directly and converts to UTF-8 on demand. |
| `inspector/InspectorAgentRegistry.cpp` | 39 | Destroy agents in reverse order so an agent can still refer to an earlier agent during teardown. |
| `runtime/DeferredWorkTimer.cpp` | 25, 95 | Include the waiter queue definition and destroy the owned queue with the timer. |
| `runtime/DeferredWorkTimer.cpp` | 106 | A watchdog stop ends this pass. Wake the host for remaining work so the next pass can continue. |
| `runtime/DeferredWorkTimer.cpp` | 253, 296, 338, 346 | Wake the host when a task arrives, a realm cancels work, a VM cancels work, or a script owner resumes. Each path can make work due on an idle thread. |
| `runtime/DeferredWorkTimer.h` | 43, 117 | Declare the waiter queue. Store it on the deferred timer for Apps groups. Protect the host wake callback with the task lock. |
| `runtime/AtomicsObject.cpp` | 25, 92 | Read the group’s opt-in flag. Expose `waitAsync` to default VMs and to C API groups with a host deadline source. |
| `runtime/WaiterListManager.h` | 25, 38 | Declare the ordered timer map. Each entry retains a waiter and its address until notification, timeout or teardown. |
| `runtime/WaiterListManager.h` | 95, 124, 217 | Keep the deadline iterator on the waiter. Count it as a timer during buffer cleanup. Erase it under the queue lock and let the owner call the native timeout path. |
| `runtime/WaiterListManager.cpp` | 46, 65, 206 | Allocate a queue on first async suspension. Read the earliest deadline and expire due waiters on the owner thread. A new earliest deadline wakes the host. Infinite waits have no timer entry. |
| `runtime/VM.cpp` | 746 | Unregister this group’s waiters before VM teardown, then release deadlines for buffers that already left the waiter lists. |
| `runtime/JSFinalizationRegistry.cpp` | 29, 180 | Use the exception scope to report a cleanup callback error and continue with the other callbacks. Preserve termination exceptions. |
| `runtime/JSMicrotask.cpp` | 712 | Supply Bun’s microtask error hook in standalone and Apps AOT runtime builds. Send errors to the global object’s event-loop error handler. |

## AOT images and build modes

The [AOT build](build-jsc.sh) uses separate compiler and runtime libraries. The image must work with the runtime’s object layout and with an app in its own shared library.

| File | Upstream lines | Reason |
|---|---|---|
| `CMakeLists.txt` | 2157 | Compile AOT program sources and the Apps module host when required. Link Objective-C and compression on Apple platforms where the selected sources need them. |
| `CMakeLists.txt` | 2402 | Apply the private-header dependency for Visual Studio. Other generators can build the headers without a dependency cycle. |
| `aot/AOT.cmake` | 36 | Include the generated builtin table for the Apps AOT runtime, including its static archive build. |
| `aot/image/AOTFaultTable.cpp` | 51, 741 | Include dynamic loader support on Linux. Identify code in the engine’s shared library for the fault handler on Linux and Darwin. |
| `aot/image/AOTFunctionSources.cpp` | 156, 374 | Omit closure source for runtime modules that have no source text. Limit quoted diagnostic source to 1,024 code units to bound image size. |
| `aot/image/AOTImageLoading.cpp` | 29, 373, 387 | Include Darwin’s loader API. Find the segment that owns the image address in the loaded ELF object on Linux or the Mach-O object on Darwin. |
| `aot/image/AOTImageLoading.cpp` | 462, 705 | Open the Linux shared object that contains the mapped image and verify its header bytes. Use it as the file source when the executable does not contain the image. |
| `aot/runtime/AOTBuiltinCells.cpp` | 370 | Preserve the missing-host function path if the compiler table contains an overload, including kinds outside the compiled and inline pair. |
| `aot/runtime/AOTModuleInstances.cpp` | 874, 1036 | Convert the star-export bit to a Boolean for mock lookup and variable resolution. Aggregate initialization requires the correct type. |
| `aot/runtime/AOTModules.cpp` | 11674 | Use the same Boolean conversion when export resolution follows a re-export. |
| `aot/runtime/AOTRemovableFeature.h` | 96, 124, 183 | Mark JIT as removed in the AOT runtime. Omit address lookup and definition records for removable features in that build. |
| `aot/runtime/AOTRemovableFeature.h` | 276, 325 | Select the removed-JIT result at compile time for removable calls and function bodies. The linker can discard the JIT code. |
| `runtime/JSGlobalObject.h` | 547 | Reserve two pointer slots in the inspector-free AOT runtime so its later fields have the compiler’s offsets. |
| `runtime/Options.cpp` | 809, 1155 | Enable AOT for the runtime and apply environment overrides to typed option storage. |
| `runtime/Options.h` | 137, 145 | Make JIT options constant false and compiled-image mode constant true in the AOT runtime. Preserve option storage layout for the compiler. |
| `runtime/TypedArrayController.h` | 41 | Keep the abstract controller methods internal. Consumers call the concrete controller through its virtual interface. |
| `../cmake/OptionsJSCOnly.cmake` | 41, 127 | Export the C API from the Windows DLL. Keep position-independent code in the Apps AOT archive that becomes a shared library. |
