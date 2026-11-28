// The frames of this script have the URL node:https, as in Node.js. Proxy agents look for it in the stack to tell https requests.
globalThis.__appsHTTPS = (request, secure) => {
  const secureRequest = (input, options, callback) => {
    if (typeof options === 'function') { callback = options; options = undefined; }
    return typeof input === 'string' || input instanceof URL ? request(input, { _defaultAgent: secure.globalAgent, ...options }, callback) : request({ _defaultAgent: secure.globalAgent, ...input }, options, callback);
  };
  return { request: secureRequest, get: (...args) => { const req = secureRequest(...args); req.end(); return req; } };
};
