'use strict';
(() => {
  if (typeof WebAssembly === 'undefined') return;
  const { compile, instantiate } = WebAssembly;
  const responseBytes = async source => {
    const response = await source;
    if (!(response instanceof Response)) throw new TypeError('Expected a Response');
    if (!/^[\t ]*application\/wasm[\t ]*$/i.test(response.headers.get('content-type'))) throw new TypeError('Expected application/wasm');
    if (!response.ok || !['default', 'basic', 'cors'].includes(response.type)) throw new TypeError('Invalid WebAssembly response');
    return response.arrayBuffer();
  };
  // JSC has no streaming APIs without a host, so these read the whole response first.
  Object.assign(WebAssembly, {
    async compileStreaming(source, options = undefined) { return compile(await responseBytes(source), options); },
    async instantiateStreaming(source, imports = undefined, options = undefined) { return instantiate(await responseBytes(source), imports, options); },
  });
})();
