globalThis.__appsHTTP = (serve, stream, EventEmitter, net) => {
  const STATUS_CODES={100:'Continue',101:'Switching Protocols',102:'Processing',103:'Early Hints',200:'OK',201:'Created',202:'Accepted',203:'Non-Authoritative Information',204:'No Content',205:'Reset Content',206:'Partial Content',207:'Multi-Status',208:'Already Reported',226:'IM Used',300:'Multiple Choices',301:'Moved Permanently',302:'Found',303:'See Other',304:'Not Modified',305:'Use Proxy',307:'Temporary Redirect',308:'Permanent Redirect',400:'Bad Request',401:'Unauthorized',402:'Payment Required',403:'Forbidden',404:'Not Found',405:'Method Not Allowed',406:'Not Acceptable',407:'Proxy Authentication Required',408:'Request Timeout',409:'Conflict',410:'Gone',411:'Length Required',412:'Precondition Failed',413:'Payload Too Large',414:'URI Too Long',415:'Unsupported Media Type',416:'Range Not Satisfiable',417:'Expectation Failed',418:"I'm a Teapot",421:'Misdirected Request',422:'Unprocessable Entity',423:'Locked',424:'Failed Dependency',425:'Too Early',426:'Upgrade Required',428:'Precondition Required',429:'Too Many Requests',431:'Request Header Fields Too Large',451:'Unavailable For Legal Reasons',500:'Internal Server Error',501:'Not Implemented',502:'Bad Gateway',503:'Service Unavailable',504:'Gateway Timeout',505:'HTTP Version Not Supported',506:'Variant Also Negotiates',507:'Insufficient Storage',508:'Loop Detected',509:'Bandwidth Limit Exceeded',510:'Not Extended',511:'Network Authentication Required'};
  const METHODS=['ACL','BIND','CHECKOUT','CONNECT','COPY','DELETE','GET','HEAD','LINK','LOCK','M-SEARCH','MERGE','MKACTIVITY','MKCALENDAR','MKCOL','MOVE','NOTIFY','OPTIONS','PATCH','POST','PROPFIND','PROPPATCH','PURGE','PUT','QUERY','REBIND','REPORT','SEARCH','SOURCE','SUBSCRIBE','TRACE','UNBIND','UNLINK','UNLOCK','UNSUBSCRIBE'];
  const fail=(Type,code,message)=>Object.assign(new Type(message),{code});
  const validateHeaderName=(name,label='Header name')=>{if(typeof name!=='string'||!/^[\^_`a-zA-Z\-0-9!#$%&'*+.|~]+$/.test(name))throw fail(TypeError,'ERR_INVALID_HTTP_TOKEN',`${label} must be a valid HTTP token ["${name}"]`);};
  const validateHeaderValue=(name,value)=>{if(value===undefined)throw fail(TypeError,'ERR_HTTP_INVALID_HEADER_VALUE',`Invalid value "${value}" for header "${name}"`);if((Array.isArray(value)?value:[value]).some(part=>/[^\t\x20-\x7e\x80-\xff]/.test(String(part))))throw fail(TypeError,'ERR_INVALID_CHAR',`Invalid character in header content ["${name}"]`);};
  const single=new Set(['age','authorization','content-length','content-type','etag','expires','from','host','if-modified-since','if-unmodified-since','last-modified','location','max-forwards','proxy-authorization','referer','retry-after','server','user-agent']);
  const headersOf=raw=>{const headers={};for(let i=0;i<raw.length;i+=2){const name=raw[i].toLowerCase(),value=raw[i+1];if(name==='set-cookie')(headers[name]??=[]).push(value);else if(!(name in headers))headers[name]=value;else if(!single.has(name))headers[name]+=(name==='cookie'?'; ':', ')+value;}return headers;};
  const kHeaders=Symbol('kOutHeaders'),maxHeaderSize=16384,token=/^[\^_`a-zA-Z\-0-9!#$%&'*+.|~]+$/;
  class RequestSocket extends EventEmitter {
    constructor(peer,local){super();Object.assign(this,{remoteAddress:peer?.address,remotePort:peer?.port,remoteFamily:peer?.family,localAddress:local?.address,localPort:local?.port,encrypted:false,readable:true,writable:true,destroyed:false});}
    destroy(error){if(this.destroyed)return this;this.destroyed=true;this.readable=this.writable=false;clearTimeout(this._timer);if(error)this.emit('error',error);this.emit('close',!!error);return this;}
    end(){return this.destroy();}
    setTimeout(ms,callback){this._timeout=ms;if(callback)this.once('timeout',callback);this._touch();return this;}
    _touch(){clearTimeout(this._timer);if(this._timeout>0&&!this.destroyed)this._timer=setTimeout(()=>this.emit('timeout'),this._timeout);}
    setNoDelay(){return this;}setKeepAlive(){return this;}ref(){return this;}unref(){return this;}
    address(){return this.localAddress?{address:this.localAddress,family:this.localAddress.includes(':')?'IPv6':'IPv4',port:this.localPort}:{};}
  }
  class IncomingMessage extends stream.Readable {
    constructor(socket){super();Object.assign(this,{socket,httpVersionMajor:1,httpVersionMinor:1,httpVersion:'1.1',complete:false,headers:{},rawHeaders:[],trailers:{},rawTrailers:[],upgrade:false,url:'',method:null,statusCode:null,statusMessage:null,_body:null,_reader:null});}
    get connection(){return this.socket;}
    setTimeout(ms,callback){this.socket?.setTimeout(ms,callback);return this;}
    _read(){if(this._resume)return this._resume();if(!this._body){this.complete=true;this.push(null);return;}this._reader??=this._body.getReader();this._reader.read().then(({value,done})=>{this.socket?._touch?.();if(done){this.complete=true;this.push(null);}else this.push(value);},error=>this.destroy(error?.message==='Request ended'?undefined:error));}
    _destroy(error,callback){this._reader?.cancel(error).catch(()=>{});this._abort?.();callback(error);}
  }
  class OutgoingMessage extends stream.Writable {
    constructor(options){super(options);Object.assign(this,{[kHeaders]:null,headersSent:false,sendDate:false,socket:null});}
    get connection(){return this.socket;}
    setHeader(name,value){if(this.headersSent)throw fail(Error,'ERR_HTTP_HEADERS_SENT','Cannot set headers after they are sent to the client');validateHeaderName(name);validateHeaderValue(name,value);(this[kHeaders]??={__proto__:null})[name.toLowerCase()]=[name,value];return this;}
    appendHeader(name,value){const previous=this.getHeader(name);return this.setHeader(name,previous===undefined?value:[...[previous].flat(),...[value].flat()]);}
    getHeader(name){return this[kHeaders]?.[String(name).toLowerCase()]?.[1];}
    getHeaders(){const headers={__proto__:null};for(const key in this[kHeaders])headers[key]=this[kHeaders][key][1];return headers;}
    getHeaderNames(){return Object.keys(this[kHeaders]??{});}
    getRawHeaderNames(){return Object.values(this[kHeaders]??{}).map(([name])=>name);}
    hasHeader(name){return !!this[kHeaders]?.[String(name).toLowerCase()];}
    removeHeader(name){if(this.headersSent)throw fail(Error,'ERR_HTTP_HEADERS_SENT','Cannot remove headers after they are sent to the client');if(this[kHeaders])delete this[kHeaders][String(name).toLowerCase()];}
    setTimeout(ms,callback){this.socket?.setTimeout(ms,callback);return this;}
    _webHeaders(){const headers=new Headers();for(const key in this[kHeaders]){const[name,value]=this[kHeaders][key];for(const part of Array.isArray(value)?value:[value])headers.append(name,String(part));}return headers;}
  }
  class ServerResponse extends OutgoingMessage {
    constructor(req){super();Object.assign(this,{req,socket:req?.socket??null,statusCode:200,statusMessage:undefined,sendDate:true,_started:false,_body:undefined,_controller:null,_drain:null,_resolve:null});}
    writeHead(statusCode,statusMessage,headers){
      if(this.headersSent)throw fail(Error,'ERR_HTTP_HEADERS_SENT','Cannot write headers after they are sent to the client');
      if(typeof statusMessage!=='string'){headers??=statusMessage;statusMessage=undefined;}
      statusCode|=0;if(statusCode<100||statusCode>999)throw fail(RangeError,'ERR_HTTP_INVALID_STATUS_CODE',`Invalid status code: ${statusCode}`);
      this.statusCode=statusCode;if(statusMessage!==undefined)this.statusMessage=statusMessage;
      if(Array.isArray(headers)){if(Array.isArray(headers[0]))for(const[name,value]of headers)this.appendHeader(name,value);else for(let i=0;i+1<headers.length;i+=2)this.appendHeader(headers[i],headers[i+1]);}
      else if(headers)for(const name of Object.keys(headers))this.setHeader(name,headers[name]);
      this.headersSent=true;return this;
    }
    flushHeaders(){this._stream();}
    _empty(){return this.req?.method==='HEAD'||this.statusCode===204||this.statusCode===304;}
    _respond(body){if(this._started)return;this._started=this.headersSent=true;this._resolve?.(new Response(this._empty()?null:body,{status:this.statusCode,statusText:this.statusMessage??STATUS_CODES[this.statusCode]??'',headers:this._webHeaders()}));}
    _stream(){if(this._started)return;this._respond(this._empty()?null:new ReadableStream({start:controller=>{this._controller=controller;},pull:()=>{const next=this._drain;this._drain=null;next?.();},cancel:()=>{this._controller=null;this.destroy();}}));}
    end(chunk,encoding,callback){
      if(typeof chunk==='function'){callback=chunk;chunk=null;}else if(typeof encoding==='function'){callback=encoding;encoding=null;}
      if(chunk!=null&&!this._started&&!this.writableLength&&!this.writableEnded){this._body=typeof chunk==='string'?Buffer.from(chunk,encoding||'utf8'):chunk;chunk=null;}
      super.end(chunk,encoding,callback);this.headersSent=true;return this;
    }
    _write(chunk,_encoding,done){try{this.socket?._touch();this._stream();if(!this._controller)return done();this._controller.enqueue(new Uint8Array(chunk.buffer,chunk.byteOffset,chunk.byteLength));if(this._controller.desiredSize>0)done();else this._drain=done;}catch(error){done(error);}}
    _final(done){try{if(this._started)this._controller?.close();else this._respond(this._body??null);done();}catch(error){done(error);}}
    _destroy(error,done){try{this._controller?.error(error);}catch{}if(!this._started){this._started=true;this._resolve?.(new Response(null,{status:500}));}this.socket?.destroy();done(error);}
  }
  class Server extends net.api.Server {
    constructor(options,listener){super();if(typeof options==='function'){listener=options;options={};}Object.assign(this,{timeout:0,keepAliveTimeout:5000,headersTimeout:60000,requestTimeout:300000,maxHeadersCount:null,maxRequestsPerSocket:0,_active:new Set()});if(listener)this.on('request',listener);}
    listen(...args){
      if(this.listening)throw fail(Error,'ERR_SERVER_ALREADY_LISTEN','Listen method has been called more than once without closing.');
      const[options,callback]=net.normalize(args);
      if(options.path!==undefined)throw fail(Error,'ERR_INVALID_ARG_VALUE','HTTP servers can only listen on a TCP port');
      const port=options.port==null?0:net.port(options.port,'options.port'),hostname=options.host||'0.0.0.0';
      if(callback)this.once('listening',callback);
      try{this._server=serve({port,hostname,fetch:(request,server)=>this._handle(request,server),connect:(request,tunnel)=>this._connect(request,tunnel)});}
      catch(error){queueMicrotask(()=>this.emit('error',net.failure({code:error.code??'EIO',syscall:'listen',description:error.message.replace(/ \(os error \d+\)$/,'').replace(/^./,c=>c.toLowerCase()),address:hostname,port})));return this;}
      if(!this._referenced)this._server.unref();this.listening=true;queueMicrotask(()=>this.emit('listening'));return this;
    }
    _handle(request,server){return new Promise(resolve=>{
      const socket=new RequestSocket(server.requestIP(request),this.address()),req=new IncomingMessage(socket),url=new URL(request.url);
      const raw=[...request.headers].flat();Object.assign(req,{headers:headersOf(raw),rawHeaders:raw,method:request.method,url:url.pathname+url.search,_body:request.body});
      const res=new ServerResponse(req);res._resolve=resolve;
      this._active.add(socket);socket.once('close',()=>this._active.delete(socket));res.once('close',()=>socket.destroy());
      if(this.timeout)socket.setTimeout(this.timeout,()=>{if(!this.emit('timeout',socket))socket.destroy();});
      socket._upgrade=options=>{const ws=server.upgrade(request,options);res._started=true;resolve(undefined);return ws;};
      if(request.headers.get('upgrade')?.toLowerCase()==='websocket'&&this.listenerCount('upgrade')){req.upgrade=true;this.emit('upgrade',req,socket,Buffer.alloc(0));}else this.emit('request',req,res);
    });}
    // The listener answers on the socket, as in Node.js. The head of that answer goes out through the HTTP server, and the socket takes the connection after it.
    _connect({authority,headers,peer},tunnel){
      if(!this.listenerCount('connect'))return tunnel({status:405,headers:[['connection','close']],body:[]});
      const socket=Object.assign(new net.api.Socket(),{remoteAddress:peer.address,remotePort:peer.port,remoteFamily:peer.family}),raw=headers.flat(),req=Object.assign(new IncomingMessage(socket),{headers:headersOf(raw),rawHeaders:raw,method:'CONNECT',url:authority,upgrade:true}),write=socket._write,local=this.address();
      let head=Buffer.alloc(0);
      socket._write=(chunk,encoding,callback)=>{
        head=Buffer.concat([head,chunk]);const end=head.indexOf('\r\n\r\n');if(end<0)return callback();
        const[line,...fields]=head.toString('latin1',0,end).split('\r\n'),[,status,statusText]=/^HTTP\/1\.[01] (\d{3}) ?(.*)$/.exec(line)??[],rest=head.subarray(end+4),open=status>=200&&status<300;
        head=null;socket._write=write;
        let id;try{id=tunnel({status:+status||500,statusText,headers:fields.map(field=>{const at=field.indexOf(':');return[field.slice(0,at),field.slice(at+1).trim()];}),body:open?[]:rest},{localAddress:local.address,localPort:local.port,remoteAddress:peer.address,remotePort:peer.port,remoteFamily:peer.family});}catch(error){return callback(error);}
        if(id==null){callback();socket.destroy();return;}
        net.adopt(socket,id);if(rest.length)write(rest,encoding,callback);else callback();
      };
      socket.once('close',()=>{if(head)try{tunnel({status:500,headers:[['connection','close']],body:[]});}catch{}});
      this.emit('connect',req,socket,Buffer.alloc(0));
    }
    address(){return this.listening?{address:this._server.hostname,family:this._server.hostname.includes(':')?'IPv6':'IPv4',port:this._server.port}:null;}
    close(callback){if(!this.listening){if(callback)queueMicrotask(()=>callback(fail(Error,'ERR_SERVER_NOT_RUNNING','Server is not running.')));return this;}this.listening=false;this._server.stop().then(()=>{this.emit('close');callback?.();});return this;}
    closeAllConnections(){for(const socket of this._active)socket.destroy();}
    closeIdleConnections(){}
    setTimeout(ms,callback){this.timeout=ms;if(callback)this.on('timeout',callback);return this;}
    ref(){this._referenced=true;this._server?.ref();return this;}
    unref(){this._referenced=false;this._server?.unref();return this;}
  }
  const noBody=new Set(['GET','HEAD','DELETE','OPTIONS','TRACE','CONNECT']);
  const remove=(lists,name,item)=>{const at=lists[name]?.indexOf(item)??-1;if(at>=0){lists[name].splice(at,1);if(!lists[name].length)delete lists[name];}};
  const shift=(lists,name)=>{const item=lists[name]?.shift();if(lists[name]&&!lists[name].length)delete lists[name];return item;};
  class Agent extends EventEmitter {
    constructor(options={}){super();Object.assign(this,{options:{__proto__:null,...options,path:null},keepAlive:!!options.keepAlive,keepAliveMsecs:options.keepAliveMsecs??1000,maxSockets:options.maxSockets??Infinity,maxFreeSockets:options.maxFreeSockets??256,maxTotalSockets:options.maxTotalSockets??Infinity,scheduling:options.scheduling??'lifo',defaultPort:80,protocol:'http:',requests:{__proto__:null},sockets:{__proto__:null},freeSockets:{__proto__:null}});
      this.on('free',(socket,options)=>{
        const name=this.getName(options);remove(this.sockets,name,socket);
        if(socket.destroyed||!socket.writable)return socket.destroy();
        const next=shift(this.requests,name);
        if(next){(this.sockets[name]??=[]).push(socket);next.onSocket(socket);}
        else if(this.keepAlive&&(this.freeSockets[name]?.length??0)<this.maxFreeSockets&&this.keepSocketAlive(socket))(this.freeSockets[name]??=[]).push(socket);
        else socket.destroy();
      });
    }
    createConnection(options,callback){return net.api.createConnection(options,callback);}
    getName(options={}){let name=`${options.host||'localhost'}:${options.port||''}:${options.localAddress||''}`;if(options.family===4||options.family===6)name+=':'+options.family;if(options.socketPath)name+=':'+options.socketPath;return name;}
    addRequest(req,options){
      options={__proto__:null,...options,...this.options};
      const name=this.getName(options),free=this.freeSockets[name];
      while(free?.length){const socket=this.scheduling==='fifo'?free.shift():free.pop();if(!free.length)delete this.freeSockets[name];if(!socket.writable||socket.readableLength){socket.destroy();continue;}(this.sockets[name]??=[]).push(socket);this.reuseSocket(socket,req);req.onSocket(socket);return;}
      let total=0;if(this.maxTotalSockets!==Infinity)for(const lists of [this.sockets,this.freeSockets])for(const key in lists)total+=lists[key].length;
      if((this.sockets[name]?.length??0)<this.maxSockets&&total<this.maxTotalSockets)this.createSocket(req,options,(error,socket)=>req.onSocket(socket,error));else(this.requests[name]??=[]).push(req);
    }
    createSocket(req,options,callback){
      options={__proto__:null,...options,...this.options};
      if(options.socketPath)options.path=options.socketPath;else delete options.path;
      const name=this.getName(options);let created=false;
      const done=(error,socket)=>{
        if(created)return;created=true;if(error)return callback(error);
        (this.sockets[name]??=[]).push(socket);
        socket.on('free',()=>this.emit('free',socket,options));
        socket.on('timeout',()=>{if(this.freeSockets[name]?.includes(socket))socket.destroy();});
        socket.on('error',()=>{});
        socket.once('agentRemove',()=>this.removeSocket(socket,options));
        socket.once('close',()=>this.removeSocket(socket,options));
        callback(null,socket);
      };
      const socket=this.createConnection(options,done);if(socket)done(null,socket);
    }
    removeSocket(socket,options){
      const name=this.getName(options);remove(this.sockets,name,socket);remove(this.freeSockets,name,socket);
      const next=(this.sockets[name]?.length??0)<this.maxSockets&&shift(this.requests,name);
      if(next)this.createSocket(next,options,(error,socket)=>next.onSocket(socket,error));
    }
    keepSocketAlive(socket){socket.setKeepAlive(true,this.keepAliveMsecs);socket.unref();socket.setTimeout(this.options.timeout||0);return true;}
    reuseSocket(socket,req){req.reusedSocket=true;socket.ref();}
    destroy(){for(const lists of [this.freeSockets,this.sockets])for(const name in lists)for(const socket of [...lists[name]])socket.destroy();}
  }
  const parseError=(code,reason)=>fail(Error,code,'Parse Error: '+reason);
  class ClientRequest extends OutgoingMessage {
    constructor(input,options,callback){
      super({autoDestroy:false});
      if(typeof options==='function'){callback=options;options={};}
      if(typeof input==='string'||input instanceof URL){const url=new URL(input);options={protocol:url.protocol,hostname:url.hostname.replace(/^\[|\]$/g,''),port:url.port,path:url.pathname+url.search,...(url.username||url.password?{auth:`${decodeURIComponent(url.username)}:${decodeURIComponent(url.password)}`}:{}),...options};}else options={...input,...options};
      const defaultAgent=options._defaultAgent??api.globalAgent;
      let agent=options.agent;
      if(agent===false)agent=new defaultAgent.constructor();else if(agent==null&&typeof options.createConnection!=='function')agent=defaultAgent;
      const protocol=options.protocol||defaultAgent.protocol,expected=agent?.protocol??defaultAgent.protocol;
      if(protocol!==expected)throw fail(TypeError,'ERR_INVALID_PROTOCOL',`Protocol "${protocol}" not supported. Expected "${expected}"`);
      const defaultPort=options.defaultPort||agent?.defaultPort,port=options.port=options.port||defaultPort||80,host=options.host=options.hostname||options.host||'localhost',path=options.path||'/';
      if(/[^\u0021-\u00ff]/.test(path))throw fail(TypeError,'ERR_UNESCAPED_CHARACTERS','Request path contains unescaped characters');
      Object.assign(this,{agent,method:(options.method??'GET').toUpperCase(),path,host,protocol,timeout:options.timeout,reusedSocket:false,maxHeadersCount:null,aborted:false,res:null,chunkedEncoding:false,shouldKeepAlive:!!agent&&(agent.keepAlive||Number.isFinite(agent.maxSockets)),_header:'',_state:'status',_size:0,_buffer:null,_waiting:null});
      validateHeaderName(this.method,'Method');
      const headers=options.headers;
      if(Array.isArray(headers))for(let i=0;i+1<headers.length;i+=2)this.appendHeader(headers[i],headers[i+1]);else if(headers)for(const name of Object.keys(headers))this.setHeader(name,headers[name]);
      if(!Array.isArray(headers)&&!this.hasHeader('host')&&options.setHost!==false){const name=options.socketPath?'localhost':host.includes(':')&&host[0]!=='['?`[${host}]`:host;this.setHeader('Host',+port!==+defaultPort?`${name}:${port}`:name);}
      if(options.auth&&!this.hasHeader('authorization'))this.setHeader('Authorization','Basic '+Buffer.from(options.auth).toString('base64'));
      if(this.hasHeader('expect'))this._head();
      if(callback)this.once('response',callback);
      if(options.signal){const abort=()=>this.destroy(Object.assign(new Error('The operation was aborted',{cause:options.signal.reason}),{name:'AbortError',code:'ABORT_ERR'}));if(options.signal.aborted)queueMicrotask(abort);else{options.signal.addEventListener('abort',abort,{once:true});this.once('close',()=>options.signal.removeEventListener('abort',abort));}}
      const connect={__proto__:null,...options};delete connect.signal;
      if(agent)agent.addRequest(this,connect);
      else{let created=false;const done=(error,socket)=>{if(!created){created=true;this.onSocket(socket,error);}};const socket=options.createConnection(connect,done);if(socket)done(null,socket);}
    }
    onSocket(socket,error){queueMicrotask(()=>{
      if(error)return this.destroy(error);
      if(this.destroyed){if(this.agent)socket.emit('free');else socket.destroy();return;}
      if(socket.destroyed)return this.destroy(socket.errored??fail(Error,'ECONNRESET','socket hang up'));
      this.socket=socket;socket._httpMessage=this;
      this._listeners={data:data=>this._parse(data),close:()=>this._closed(),error:error=>this.destroy(error),timeout:()=>this.emit('timeout')};
      for(const name in this._listeners)socket.on(name,this._listeners[name]);
      if(this.timeout!==undefined)socket.setTimeout(this.timeout);
      socket.resume();this.emit('socket',socket);
      if(this._header)this._send();
      const waiting=this._waiting;this._waiting=null;waiting?.();
    });}
    _detach(){const socket=this.socket;for(const name in this._listeners)socket.removeListener(name,this._listeners[name]);this._released=true;}
    _parse(data){
      if(this._buffer){data=Buffer.concat([this._buffer,data]);this._buffer=null;}
      let at=0;
      while(at<data.length&&this._state!=='done'){
        const state=this._state;
        if(state==='body'||state==='data'){const size=Math.min(this._left,data.length-at);this._left-=size;if(!this.res.push(data.subarray(at,at+size)))this.socket.pause();at+=size;if(!this._left){if(state==='body')this._complete();else this._state='crlf';}continue;}
        const end=data.indexOf(10,at),limited=state==='status'||state==='header'||state==='trailers';
        if(limited&&(this._size+=(end<0?data.length:end+1)-at)>maxHeaderSize)return this.destroy(parseError('HPE_HEADER_OVERFLOW','Header overflow'));
        if(end<0){if(state==='status'&&!'HTTP/'.startsWith(data.toString('latin1',at,at+5)))return this.destroy(parseError('HPE_INVALID_CONSTANT','Expected HTTP/, RTSP/ or ICE/'));if(limited)this._size-=data.length-at;else if(data.length-at>1024)return this.destroy(parseError('HPE_INVALID_CHUNK_SIZE','Invalid character in chunk size'));this._buffer=data.subarray(at);return;}
        if(end===at||data[end-1]!==13)return this.destroy(parseError('HPE_CR_EXPECTED',state==='status'?'Missing expected CR after response line':'Missing expected CR after header value'));
        const line=data.toString('latin1',at,end-1);at=end+1;
        if(state==='status'){
          const match=/^HTTP\/1\.([01]) (\d{3})(?: (.*))?$/.exec(line);
          if(!match)return this.destroy(!line.startsWith('HTTP/')?parseError('HPE_INVALID_CONSTANT','Expected HTTP/, RTSP/ or ICE/'):/^HTTP\/1\.[01] /.test(line)?parseError('HPE_INVALID_STATUS','Invalid status code'):parseError('HPE_INVALID_VERSION',/^HTTP\/\d\./.test(line)?'Invalid HTTP version':'Expected dot'));
          this._message={minor:+match[1],status:+match[2],message:match[3]??'',raw:[]};this._state='header';
        }
        else if(state==='header'||state==='trailers'){
          if(!line){if(state==='trailers'){this.res.trailers=headersOf(this.res.rawTrailers);this._complete();}else if(this._response(data.subarray(at)))return;continue;}
          if(line[0]===' '||line[0]==='\t')return this.destroy(parseError('HPE_INVALID_HEADER_TOKEN','Unexpected whitespace after header value'));
          const colon=line.indexOf(':'),name=line.slice(0,colon),value=line.slice(colon+1).replace(/^[ \t]+|[ \t]+$/g,'');
          if(colon<1||!token.test(name))return this.destroy(parseError('HPE_INVALID_HEADER_TOKEN','Invalid header token'));
          if(/[\0-\x08\n-\x1f\x7f]/.test(value))return this.destroy(parseError('HPE_INVALID_HEADER_TOKEN','Invalid header value char'));
          (state==='trailers'?this.res.rawTrailers:this._message.raw).push(name,value);
        }
        else if(state==='size'){if(!/^[\da-f]{1,15}(?:;.*)?$/i.test(line))return this.destroy(parseError('HPE_INVALID_CHUNK_SIZE','Invalid character in chunk size'));const size=parseInt(line,16);if(size){this._left=size;this._state='data';}else{this._state='trailers';this._size=0;}}
        else{if(line)return this.destroy(parseError('HPE_STRICT','Expected LF after chunk data'));this._state='size';}
      }
      if(at<data.length)this._keep=false;
    }
    _response(rest){
      const{minor,status,message,raw}=this._message,socket=this.socket,res=new IncomingMessage(socket);
      Object.assign(res,{httpVersionMinor:minor,httpVersion:'1.'+minor,statusCode:status,statusMessage:message,headers:headersOf(raw),rawHeaders:raw,req:this});
      this._state='status';this._size=0;
      if(status>=100&&status<200&&status!==101){if(status===100)this.emit('continue');this.emit('information',{statusCode:status,statusMessage:message,httpVersion:res.httpVersion,httpVersionMajor:1,httpVersionMinor:minor,headers:res.headers,rawHeaders:raw});return false;}
      this.res=res;
      if(status===101||this.method==='CONNECT'&&status<300){
        this._state='done';this._detach();socket.emit('agentRemove');socket._httpMessage=null;res.upgrade=status===101;
        const event=res.upgrade?'upgrade':'connect';
        if(this.listenerCount(event))this.emit(event,res,socket,rest);else socket.destroy();
        this.destroy();return true;
      }
      const{connection='','transfer-encoding':te,'content-length':length}=res.headers,chunked=te?.split(',').pop().trim().toLowerCase()==='chunked';
      let lengths=0;for(let i=0;i<raw.length;i+=2)if(raw[i].length===14&&raw[i].toLowerCase()==='content-length')lengths++;
      const error=lengths>1?parseError('HPE_UNEXPECTED_CONTENT_LENGTH','Duplicate Content-Length'):te!==undefined&&lengths?chunked?parseError('HPE_INVALID_TRANSFER_ENCODING',"Transfer-Encoding can't be present with Content-Length"):parseError('HPE_INVALID_CONTENT_LENGTH',"Content-Length can't be present with Transfer-Encoding"):length!==undefined&&!/^\d+$/.test(length)?parseError('HPE_INVALID_CONTENT_LENGTH','Invalid character in Content-Length'):+length>Number.MAX_SAFE_INTEGER?parseError('HPE_INVALID_CONTENT_LENGTH','Content-Length overflow'):null;
      if(error){this.res=null;this.destroy(error);return true;}
      this._keep=this.shouldKeepAlive&&!/close/i.test(connection)&&(minor===1||/keep-alive/i.test(connection));
      if(this.method==='HEAD'||status===204||status===304)this._left=0;
      else if(chunked)this._state='size';
      else if(length!==undefined&&te===undefined)this._left=+length;
      else{this._left=Infinity;this._keep=false;}
      if(this._state==='status')this._state='body';
      res._resume=()=>socket.resume();res._abort=()=>{if(!res.complete)socket.destroy();};
      res.once('end',()=>queueMicrotask(()=>{this._detach();if(this._keep&&this.writableFinished&&!socket.destroyed&&!socket.readableLength){socket.emit('free');if(socket._httpMessage===this)socket._httpMessage=null;}else socket.destroy();this.destroy();}));
      if(!this.emit('response',res))res.resume();
      if(this._state==='body'&&!this._left)this._complete();
      return false;
    }
    // Bytes after the response stay in the paused socket, so it is not reused.
    _complete(){this._state='done';this.socket.removeListener('data',this._listeners.data);this.socket.pause();this.res.complete=true;this.res.push(null);}
    _closed(){
      const res=this.res;
      if(this._state==='done')return;
      if(res&&this._left===Infinity)return this._complete();
      if(res){res.aborted=true;res.emit('aborted');res.destroy(res.listenerCount('error')?fail(Error,'ECONNRESET','aborted'):undefined);}
      this.destroy();
    }
    _head(){
      if(this._header)return this._header;
      let head=`${this.method} ${this.path} HTTP/1.1\r\n`;
      for(const key in this[kHeaders]){const[name,value]=this[kHeaders][key];for(const part of Array.isArray(value)?value:[value])head+=`${name}: ${part}\r\n`;}
      const connection=this.getHeader('connection'),te=this.getHeader('transfer-encoding');
      if(connection===undefined)head+=`Connection: ${this.shouldKeepAlive?'keep-alive':'close'}\r\n`;else if(/close/i.test(connection))this.shouldKeepAlive=false;
      if(te!==undefined)this.chunkedEncoding=/chunked/i.test(te);
      else if(this.getHeader('content-length')===undefined&&!noBody.has(this.method)){if(this._length!==undefined)head+=`Content-Length: ${this._length}\r\n`;else{head+='Transfer-Encoding: chunked\r\n';this.chunkedEncoding=true;}}
      this.headersSent=true;return this._header=head+'\r\n';
    }
    write(chunk,encoding,callback){this._wrote=true;return super.write(chunk,encoding,callback);}
    end(chunk,encoding,callback){
      if(typeof chunk==='function'){callback=chunk;chunk=null;}else if(typeof encoding==='function'){callback=encoding;encoding=null;}
      if(!this._wrote&&!this._header)this._length=chunk==null?0:typeof chunk==='string'?Buffer.byteLength(chunk,encoding||'utf8'):chunk.byteLength;
      super.end(chunk,encoding,callback);return this;
    }
    _send(){if(!this._header)this._head();if(this._sent)return true;this._sent=true;return this.socket.write(this._header,'latin1');}
    _write(chunk,encoding,done){
      const socket=this.socket;
      if(!socket){this._waiting=()=>this._write(chunk,encoding,done);return;}
      socket.cork();
      let ready=this._send();
      if(chunk.length){if(this.chunkedEncoding)socket.write(chunk.length.toString(16)+'\r\n','latin1');ready=socket.write(chunk);if(this.chunkedEncoding)ready=socket.write('\r\n','latin1');}
      socket.uncork();
      if(ready)done();else socket.once('drain',done);
    }
    _final(done){
      if(!this.socket){this._waiting=()=>this._final(done);return;}
      const tail=this.chunkedEncoding?'0\r\n\r\n':'',sent=error=>{if(!error)done();};
      if(!this._sent){this._sent=true;this.socket.write(this._head()+tail,'latin1',sent);}else if(tail)this.socket.write(tail,'latin1',sent);else done();
    }
    _destroy(error,done){if(!error&&!this.res&&(!this.aborted||this.socket))error=fail(Error,'ECONNRESET','socket hang up');done(error);if(!this._released)this.socket?.destroy();}
    abort(){if(this.aborted)return;this.aborted=true;if(this.socket){queueMicrotask(()=>this.emit('abort'));this.destroy();}else{this.destroy();this.once('close',()=>this.emit('abort'));}}
    setTimeout(ms,callback){this.timeout=ms;if(callback)this.once('timeout',callback);if(!this._released)this.socket?.setTimeout(ms);return this;}
    setNoDelay(value){if(this.socket)this.socket.setNoDelay(value);else this.once('socket',socket=>socket.setNoDelay(value));}
    setSocketKeepAlive(value,delay){if(this.socket)this.socket.setKeepAlive(value,delay);else this.once('socket',socket=>socket.setKeepAlive(value,delay));}
    flushHeaders(){if(!this._header)this._head();if(this.socket)this._send();}
  }
  // Electron's net.request: fetch follows redirects and decodes the body, like Chromium.
  class FetchRequest extends OutgoingMessage {
    constructor(url,{method='GET',headers,redirect}){super({autoDestroy:false});Object.assign(this,{method:method.toUpperCase(),aborted:false,res:null,_url:url,_redirect:redirect,_chunks:[],_abort:new AbortController()});if(headers)for(const name of Object.keys(headers))this.setHeader(name,headers[name]);}
    _write(chunk,_encoding,done){this._chunks.push(Buffer.from(chunk));done();}
    _final(done){
      this.headersSent=true;
      const body=this._chunks.length&&this.method!=='GET'&&this.method!=='HEAD'?Buffer.concat(this._chunks):undefined;
      fetch(this._url,{method:this.method,headers:this._webHeaders(),body,signal:this._abort.signal,redirect:this._redirect}).then(response=>{
        if(this.destroyed)return response.body?.cancel();
        const raw=[...response.headers].flat(),res=Object.assign(new IncomingMessage(null),{headers:headersOf(raw),rawHeaders:raw,statusCode:response.status,statusMessage:response.statusText||STATUS_CODES[response.status]||'',req:this,_body:response.body});
        this.res=res;res.once('end',()=>queueMicrotask(()=>this.destroy()));res.once('error',error=>this.destroy(error));
        if(!this.emit('response',res))res.resume();
      },error=>{
        if(this.destroyed)return;
        const cause=error?.cause,url=new URL(this._url);
        this.destroy(cause?.code?net.failure({...cause,address:url.hostname.replace(/^\[|\]$/g,''),hostname:url.hostname,port:+url.port||(url.protocol==='https:'?443:80)}):error);
      });
      done();
    }
    _destroy(error,done){this._abort.abort();done(error);}
    abort(){if(this.aborted)return;this.aborted=true;queueMicrotask(()=>this.emit('abort'));this.destroy();}
  }
  const request=(input,options,callback)=>new ClientRequest(input,options,callback);
  const get=(...args)=>{const req=request(...args);req.end();return req;};
  class WebSocket extends EventEmitter {
    constructor(url,protocols,options){
      super();
      if(protocols&&typeof protocols==='object'&&!Array.isArray(protocols)){options=protocols;protocols=undefined;}
      const list=[].concat(protocols??[]);
      // A runtime WebSocket without the options form reads this object as its protocol list.
      this._socket=url instanceof globalThis.WebSocket?url:new globalThis.WebSocket(url,options?.headers?{protocols:list,headers:options.headers,[Symbol.iterator]:()=>list[Symbol.iterator]()}:list);this._socket.binaryType='arraybuffer';for(const type of ['open','error','close','message'])this._socket.addEventListener(type,event=>{if(type==='message')this.emit(type,Buffer.from(event.data),typeof event.data!=='string');else if(type==='close')this.emit(type,event.code,Buffer.from(event.reason));else this.emit(type,event);});}
    get readyState(){return this._socket.readyState;}get bufferedAmount(){return this._socket.bufferedAmount;}get protocol(){return this._socket.protocol;}
    send(data,options,callback){if(typeof options==='function')callback=options;try{this._socket.send(data);callback?.();}catch(error){if(callback)callback(error);else throw error;}}
    close(code,reason){this._socket.close(code,reason);}terminate(){this._socket.close();}
    addEventListener(...args){return this._socket.addEventListener(...args);}removeEventListener(...args){return this._socket.removeEventListener(...args);}
  }
  Object.assign(WebSocket,{CONNECTING:0,OPEN:1,CLOSING:2,CLOSED:3});Object.assign(WebSocket.prototype,{CONNECTING:0,OPEN:1,CLOSING:2,CLOSED:3});
  class WebSocketServer extends EventEmitter {
    constructor(options={},callback){super();this.clients=new Set();if(options.server)options.server.on('upgrade',(req,socket,head)=>this.handleUpgrade(req,socket,head,ws=>this.emit('connection',ws,req)));if(callback)this.on('connection',callback);}
    handleUpgrade(request,socket,_head,callback){if(!socket._upgrade)throw new Error('WebSocket upgrade requires an apps HTTP server');const protocols=new Set((request.headers['sec-websocket-protocol']??'').split(',').map(v=>v.trim()).filter(Boolean));const ws=new WebSocket(socket._upgrade({protocol:protocols.values().next().value??''}));this.clients.add(ws);ws.once('close',()=>this.clients.delete(ws));callback(ws,request);}
    close(callback){for(const ws of this.clients)ws.close();queueMicrotask(()=>{this.emit('close');callback?.();});}
  }
  const secureRequest=(input,options,callback)=>{if(typeof options==='function'){callback=options;options=undefined;}return typeof input==='string'||input instanceof URL?request(input,{_defaultAgent:secure.globalAgent,...options},callback):request({_defaultAgent:secure.globalAgent,...input},options,callback);};
  const tls=()=>{throw fail(Error,'ERR_NOT_SUPPORTED','HTTPS servers are not supported. Serve HTTP and put TLS in front of it');};
  class SecureServer extends Server { constructor(){tls();super();} }
  class SecureAgent extends Agent {
    constructor(options){super(options);Object.assign(this,{defaultPort:443,protocol:'https:'});}
    createConnection(options,callback){return net.tls.connect(options,callback);}
    getName(options={}){let name=super.getName(options);for(const key of ['ca','cert','key','rejectUnauthorized','servername'])name+=':'+(options[key]??'');return name;}
  }
  const api={Agent,globalAgent:new Agent({keepAlive:true,scheduling:'lifo',timeout:5000}),ClientRequest,IncomingMessage,OutgoingMessage,Server,ServerResponse,createServer:(...args)=>new Server(...args),request,get,validateHeaderName,validateHeaderValue,maxHeaderSize,STATUS_CODES,METHODS};
  const secure={Agent:SecureAgent,globalAgent:new SecureAgent({keepAlive:true,scheduling:'lifo',timeout:5000}),Server:SecureServer,createServer:tls,request:secureRequest,get:(...args)=>{const req=secureRequest(...args);req.end();return req;}};
  return {https:secure,http:api,FetchRequest,ws:Object.assign(WebSocket,{WebSocket,WebSocketServer,Server:WebSocketServer})};
};
