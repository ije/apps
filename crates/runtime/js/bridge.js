'use strict';
globalThis.__appsBridge = (call,role,EventEmitter,hooks={}) => {
  const internal = globalThis.__appsInternal;
  const pending=new Map(),functions=new Map(),functionIds=new WeakMap(),handlers=new Map(),queue=[],refs=new Map(),refIds=new WeakMap(),facades=new Map(),emitter=EventEmitter?new EventEmitter():null;
  const random=crypto.randomUUID.bind(crypto),{encode:wire,decode:unwire,files}=hooks.codec,stringify=JSON.stringify.bind(JSON),parse=JSON.parse.bind(JSON);
  // A target is 'main', 'preload:<window>' or 'renderer:<window>'.
  const native=hooks.native,send=(target,kind,id=0,extra=null,[text,buffers]=[])=>native('bridge.dispatch',target,kind,id,extra==null?null:String(extra),text,buffers);
  const uncloneable=()=>{throw new Error('An object could not be cloned.');};
  const capability=(action,target,once)=>{const id=random();functions.set(id,{action,recipient:target,persistent:!once,once,count:1});return id;};
  // [the JSON text of a value, its buffers]. Only contextBridge values (`strict` false) can hold functions and promises.
  const encode=(value,target,strict=true,persistent=false)=>{
    const buffers=[],extend=value=>{
      // A terminal session crosses between a preload script and its page as an ID. The other side has its own object for it.
      const session=hooks.session?.(value);
      if(session!==undefined){if(target==='main')uncloneable();return['terminal',session];}
      if(strict)return;
      if(typeof value==='function'){let ids=functionIds.get(value);if(!ids){ids=new Map();functionIds.set(value,ids);}let id=ids.get(target),entry=functions.get(id);if(!entry){id=random();functions.set(id,entry={action:value,recipient:target,persistent,count:0});ids.set(target,id);}else if(persistent)entry.persistent=true;entry.count++;return['function',id];}
      if(value instanceof Promise)return['promise',capability(settle=>{value.then(v=>settle(true,v),e=>settle(false,e));},target,!persistent)];
    };
    let text;
    try{text=stringify(wire(value,buffers,undefined,extend));}catch(error){if(error?.name==='DataCloneError')uncloneable();throw error;}
    for(const buffer of buffers)if(!(buffer instanceof ArrayBuffer))uncloneable();
    return[text,buffers];
  };
  // Each encode of a function counts one proxy on the other side. The proxy sends a release when it is collected,
  // and the owner drops the function when no proxy is left.
  const releases=new Map(),flushReleases=()=>{for(const[target,ids]of releases)try{send(target,'release',0,null,encode(ids,target));}catch{}releases.clear();};
  const proxies=new FinalizationRegistry(([target,id])=>{if(!releases.size)queueMicrotask(flushReleases);if(releases.has(target))releases.get(target).push(id);else releases.set(target,[id]);});
  const decode=(text,buffers,target)=>text==null?undefined:unwire(parse(text),()=>buffers,node=>{
    if(node[0]==='function'){const proxy=(...args)=>rpc(target,'call',node[1],encode(args,target,false));proxies.register(proxy,[target,node[1]]);return proxy;}
    if(node[0]==='promise')return new Promise((resolve,reject)=>rpc(target,'call',node[1],[stringify({value:{r:0},nodes:[['array',[{r:1}]],['function',capability((ok,v)=>ok?resolve(v):reject(v),target,true)]]})]));
    if(node[0]==='terminal')return hooks.adopt?.(node[1])??null;
    throw new DOMException('Invalid clone data','DataCloneError');
  });
  // A direct answer is ['value' or 'thrown', text, buffers], or ['pending'] for a later reply.
  const answer=(response,target)=>{if(!Array.isArray(response))return response;const[mode,text,buffers]=response,value=decode(text,buffers,target);if(mode==='thrown')throw value;return value;};
  // A reloaded context counts from 1 again, so the prefix keeps a late reply for the old context unmatched.
  let lastCall=0;const callPrefix=random()+':';
  const rpc=(target,kind,extra,value)=>{
    const id=callPrefix+ ++lastCall;let resolve,reject;
    const promise=new Promise((a,b)=>{resolve=a;reject=b;});
    pending.set(id,{resolve,reject,recipient:target});
    let response;
    try{response=send(target,kind,id,extra,value);}catch(error){pending.delete(id);throw error;}
    if(response?.[0]==='pending')return promise;
    pending.delete(id);
    return answer(response,target);
  };
  const event=source=>{
    if(role!=='main')return{sender:emitter,senderId:0,ports:[]};
    const id=+source.slice(source.indexOf(':')+1),sender=hooks.contents?.(id)??null,processId=globalThis.process?.pid??0;
    return{sender,senderFrame:{url:sender?.getURL?.()??'',processId,routingId:1,send:(channel,...args)=>sender?.send(channel,...args)},processId,frameId:1,ports:[],reply:(channel,...args)=>send(source,'event',0,channel,encode(args,source)),returnValue:undefined};
  };
  // As in Electron, a message goes to the `ipc` of its web contents first, then to `ipcMain`.
  const emit=(channel,event,...args)=>{for(const target of[event.sender?._ipc,emitter])if(target?.listenerCount(channel)>0)target.emit(channel,event,...args);};
  const report=error=>(hooks.report??console.error)(error);
  // Events, invoke handlers and replies of one peer keep their send order, as they do over one Electron IPC channel.
  const drain=()=>{for(const task of queue.splice(0)){try{task();}catch(error){report(error);}}};
  const enqueue=task=>{queue.push(task);};
  const settle=(sender,id,failed,value)=>{const request=pending.get(id);if(!request||request.recipient!==sender)return;pending.delete(id);try{if(failed)request.reject(value());else request.resolve(value());}catch(error){request.reject(error);}};
  const reply=(sender,id,[mode,...value])=>{try{send(sender,'reply',id,mode==='thrown'?'error':null,value);}catch{}};
  const invoke=(sender,id,channel,args)=>{
    const fail=(error,log=true)=>{if(log)console.error(`Error occurred in handler for '${channel}':`,error);return['thrown',...encode(new Error(`Error invoking remote method '${channel}': ${error}`),sender)];};
    const eventObject=event(sender),action=eventObject.sender?._ipc?._handlers.get(channel)??handlers.get(channel);
    if(!action)return fail(new Error(`No handler registered for '${channel}'`),false);
    let value;
    try{value=action(eventObject,...args());if(!value||typeof value.then!=='function')return['value',...encode(value,sender)];}catch(error){return fail(error);}
    Promise.resolve(value).then(value=>{let encoded;try{encoded=['value',...encode(value,sender)];}catch(error){return reply(sender,id,fail(error));}reply(sender,id,encoded);},error=>reply(sender,id,fail(error)));
    return['pending'];
  };
  let lastRef=0;
  const out=value=>{
    if(typeof value==='function')return{$method:1};
    if(Array.isArray(value))return value.map(out);
    if(value===null||typeof value!=='object'||Object.getPrototypeOf(value)===Object.prototype||hooks.session?.(value)!==undefined)return value;
    let ref=refIds.get(value);
    if(ref===undefined){ref=++lastRef;refs.set(ref,value);refIds.set(value,ref);}
    return{$ref:ref};
  };
  internal.__appsBridgeReceive=(sender,kind,id,extra,text,buffers)=>{
    const value=()=>decode(text,buffers,sender);
    if(kind==='reply'){const done=()=>settle(sender,id,extra==='error',value);if(queue.length)enqueue(done);else done();return null;}
    if(kind==='event'){if(emitter)enqueue(()=>emit(extra,event(sender),...value()));return null;}
    if(kind==='sync'){drain();const eventObject=event(sender);try{emit(extra,eventObject,...value());}catch(error){report(error);}return['value',...encode(eventObject.returnValue,sender)];}
    if(kind==='expose'){if(extra!=null)return extra in globalThis;internal.__appsSyncBridge();return null;}
    if(kind==='release'){for(const id of value()){const entry=functions.get(id);if(entry?.recipient===sender&&!entry.persistent&&--entry.count<=0)functions.delete(id);}return null;}
    if(kind==='dom'){
      if(typeof role!=='object'||!('renderer'in role)||sender!=='preload:'+role.renderer)throw new Error('DOM access is only available to the preload');
      try{const[op,ref,key,data]=value(),object=ref?refs.get(ref):globalThis.document;if(op==='release'){for(const id of data){refIds.delete(refs.get(id));refs.delete(id);}return['value',...encode(undefined,sender)];}if(!object)throw new Error('Unknown DOM object');return['value',...encode(op==='set'?void(object[key]=data):out(op==='call'?object[key](...data):object[key]),sender)];}
      catch(error){return['thrown',...encode(error,sender)];}
    }
    if(kind==='call'){
      const capability=functions.get(extra);
      if(!capability||capability.recipient!==sender)throw new Error('Bridge callback is unavailable to this context');
      if(capability.once)functions.delete(extra);
      try{return['value',...encode(capability.action(...value()),sender,false)];}catch(error){return['thrown',...encode(error,sender,false)];}
    }
    if(kind!=='invoke'||role!=='main')throw new Error('Unknown bridge message');
    enqueue(()=>{const result=invoke(sender,id,extra,value);if(result[0]!=='pending')reply(sender,id,result);});
    return['pending'];
  };
  internal.__appsBridgeClosed=source=>{for(const[id,request]of pending)if(request.recipient===source){pending.delete(id);request.reject(new Error('Bridge target closed'));}for(const[id,capability]of functions)if(capability.recipient===source&&!capability.persistent)functions.delete(id);};
  let preloadExports,preloadReady;
  internal.__appsImportPreload=()=>preloadExports??(preloadExports=new Promise(resolve=>{preloadReady=resolve;}));
  internal.__appsSyncBridge=()=>{
    if(typeof role!=='object'||!('renderer'in role))return;
    const source='preload:'+role.renderer;
    for(const[name,[text,buffers]]of Object.entries(call('bridge.exposures'))){
      if(name==='__appsPreload'){if(!preloadExports||preloadReady){preloadExports=decode(text,buffers,source);preloadReady?.(preloadExports);preloadReady=undefined;}continue;}
      if(!Object.hasOwn(globalThis,name))Object.defineProperty(globalThis,name,{value:decode(text,buffers,source),configurable:true});
    }
  };
  const preload=typeof role==='object'&&'preload'in role,page='renderer:'+role?.preload;
  if(preload)globalThis.__appsPublishPreload=value=>{native('bridge.preload',...encode(value,page,false,true));try{send(page,'expose');}catch{}};
  const contextBridge={exposeInMainWorld(name,value){
    if(!preload)throw new Error('contextBridge requires a preload context');
    name=String(name);let taken=false;
    try{taken=send(page,'expose',0,name);}catch{}
    if(taken)throw new Error('Cannot bind an API on top of an existing property on the window object');
    native('bridge.expose',name,...encode(value,page,false,true));try{send(page,'expose');}catch{}
  }};
  const ipcMain=emitter;
  const ipc=(target,handlers)=>Object.assign(target,{_handlers:handlers,handle(channel,fn){if(handlers.has(channel))throw new Error(`Attempted to register a second handler for '${channel}'`);handlers.set(channel,fn);},handleOnce(channel,fn){this.handle(channel,(...args)=>{handlers.delete(channel);return fn(...args);});},removeHandler:channel=>handlers.delete(channel)});
  if(role==='main'){ipc(ipcMain,handlers);hooks.ipc=()=>ipc(new EventEmitter(),new Map());}
  const ipcRenderer=emitter;
  if(preload){
    Object.assign(ipcRenderer,{invoke:(channel,...args)=>{const result=new Promise(resolve=>resolve(rpc('main','invoke',channel,encode(args,'main'))));return queue.length?new Promise(resolve=>enqueue(()=>resolve(result))):result;},send:(channel,...args)=>send('main','event',0,channel,encode(args,'main')),sendSync:(channel,...args)=>answer(send('main','sync',0,channel,encode(args,'main')),'main')});
    // Page objects never enter the preload realm: the preload `document` is a proxy, and the page answers with clones and object handles.
    const remote=(...args)=>answer(send(page,'dom',0,null,encode(args,page)),page);
    const read=value=>Array.isArray(value)?value.map(read):value&&typeof value==='object'&&'$ref'in value?facade(value.$ref):value;
    const released=new Set(),flush=()=>{if(!released.size)return;const ids=[...released];released.clear();try{remote('release',0,null,ids);}catch{}};
    const handles=new FinalizationRegistry(ref=>{if(facades.get(ref)?.deref())return;facades.delete(ref);if(released.add(ref).size===1)queueMicrotask(flush);});
    const facade=ref=>{let proxy=facades.get(ref)?.deref();if(!proxy){proxy=new Proxy({},{get:(_,key)=>{if(typeof key!=='string'||key==='then')return undefined;const value=remote('get',ref,key);return value?.$method?(...args)=>read(remote('call',ref,key,args)):read(value);},set:(_,key,value)=>{if(typeof key!=='string')return false;remote('set',ref,key,value);return true;}});facades.set(ref,new WeakRef(proxy));handles.register(proxy,ref);released.delete(ref);}return proxy;};
    globalThis.window??=globalThis;
    Object.defineProperty(globalThis,'document',{get:()=>facade(0),configurable:true});
  }
  const webUtils=Object.freeze({getPathForFile(file){if(!(file instanceof File))throw new TypeError('Expected a File');const index=files.get(file);return index===undefined?'':call('bridge.file',index);}});
  const poll=internal.__appsBridgeDrain=()=>{if(queue.length)drain();};poll.pending=()=>pending.size>0||queue.length>0;poll.queued=()=>queue.length>0;
  return{contextBridge,ipcMain,ipcRenderer,webUtils,rpc,send:(id,channel,...args)=>send('preload:'+id,'event',0,channel,encode(args,'preload:'+id)),poll};
};
