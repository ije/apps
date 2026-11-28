use apps_runtime::{host::context::JsContext, jsc::JavaScriptCore, jsc::Role};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use std::{
  io::{Read, Write},
  rc::Rc,
  sync::Arc,
  time::{Duration, Instant},
};

const CERT: &str = "-----BEGIN CERTIFICATE-----
MIIBSzCB86ADAgECAgkAt3LHU8pBrg8wCgYIKoZIzj0EAwIwFDESMBAGA1UEAwwJ
bG9jYWxob3N0MCAXDTI2MTExMjAxNTMwMVoYDzIxMjYxMDE5MDE1MzAxWjAUMRIw
EAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAARHjFq9
L2MZn4xtgTaB+160UtIH4gKp8idS7RN5N+EP8LznfQF0GTNfAsOyhKBTLyXyYiDW
f+zC8/P966mJZyhzoywwKjAaBgNVHREEEzARgglsb2NhbGhvc3SHBH8AAAEwDAYD
VR0TAQH/BAIwADAKBggqhkjOPQQDAgNHADBEAiAI8BawuUPY/rEEK9zX3oSQSAiQ
QlpIVn/oGHEvmwa3hQIgLXeAX9Pt1fOuGZoK57u8FdcVm3yAos05HmZjkGJl850=
-----END CERTIFICATE-----
";
const KEY: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgYk6xRZ2i3aoL4c52
LHs+pMZ09Md+jxkRs1P9lOrFSJyhRANCAARHjFq9L2MZn4xtgTaB+160UtIH4gKp
8idS7RN5N+EP8LznfQF0GTNfAsOyhKBTLyXyYiDWf+zC8/P966mJZyhz
-----END PRIVATE KEY-----
";
// A second self-signed certificate, trusted through NODE_EXTRA_CA_CERTS.
const EXTRA_CERT: &str = "-----BEGIN CERTIFICATE-----
MIIBRDCB66ADAgECAgkA5j4DMucB+SkwCgYIKoZIzj0EAwIwEDEOMAwGA1UEAwwF
ZXh0cmEwIBcNMjYxMTI4MDQyODA0WhgPMjEyNjExMDQwNDI4MDRaMBAxDjAMBgNV
BAMMBWV4dHJhMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEikdXD1jMO12Twztj
fBmofqZnROtoYncgcPoSW4gVLRaTDLVcSWnReZ5Db71cPWOSxyH6U7EEAJa2U/Vx
FuCeBqMsMCowGgYDVR0RBBMwEYIJbG9jYWxob3N0hwR/AAABMAwGA1UdEwEB/wQC
MAAwCgYIKoZIzj0EAwIDSAAwRQIgbInA0AJLRw+xyJcbHwCNxwY99Oy4vNyH3ukw
op//1LcCIQCHAOIPbb3cC0PE4m2hlfey1ZMoRNrzX5J0E6CpgKdtOw==
-----END CERTIFICATE-----
";
const EXTRA_KEY: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgbhnI3wgp0oXMxNAg
SDhGYT/1RxQH+1BUAiNfLxrZ/SChRANCAASKR1cPWMw7XZPDO2N8Gah+pmdE62hi
dyBw+hJbiBUtFpMMtVxJadF5nkNvvVw9Y5LHIfpTsQQAlrZT9XEW4J4G
-----END PRIVATE KEY-----
";

fn run(source: &str) {
  static EXTRA: std::sync::Once = std::sync::Once::new();
  EXTRA.call_once(|| {
    let path = std::env::temp_dir().join(format!("apps-http-test-{}.pem", std::process::id()));
    std::fs::write(&path, EXTRA_CERT).unwrap();
    unsafe { std::env::set_var("NODE_EXTRA_CA_CERTS", path) };
  });
  let engine = JsContext::new(JavaScriptCore::load().unwrap(), Rc::default(), Role::Main).unwrap();
  engine.eval(&format!("globalThis.result='pending';(async()=>{{{source}}})().then(()=>result='ok',e=>result=String(e)+'\\n'+e.stack);"), "http").unwrap();
  let deadline = Instant::now() + Duration::from_secs(60);
  loop {
    engine.tick().unwrap();
    let result = engine.eval("result", "test").unwrap();
    if result != "pending" {
      assert_eq!(result, "ok");
      break;
    }
    assert!(Instant::now() < deadline, "Test timed out");
    std::thread::sleep(Duration::from_millis(1));
  }
}

// An HTTPS server that answers each request with `ok` and closes. With `client`, it asks for a client certificate signed by it.
fn tls_server(cert: &str, key: &str, client: Option<&str>) -> u16 {
  let builder = rustls::ServerConfig::builder();
  let builder = match client {
    Some(root) => {
      let mut roots = rustls::RootCertStore::empty();
      roots
        .add(CertificateDer::from_pem_slice(root.as_bytes()).unwrap())
        .unwrap();
      builder.with_client_cert_verifier(
        rustls::server::WebPkiClientVerifier::builder(Arc::new(roots))
          .build()
          .unwrap(),
      )
    }
    None => builder.with_no_client_auth(),
  };
  let config = Arc::new(
    builder
      .with_single_cert(
        vec![CertificateDer::from_pem_slice(cert.as_bytes()).unwrap()],
        PrivateKeyDer::from_pem_slice(key.as_bytes()).unwrap(),
      )
      .unwrap(),
  );
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  let port = listener.local_addr().unwrap().port();
  std::thread::spawn(move || {
    for stream in listener.incoming().flatten() {
      let config = config.clone();
      std::thread::spawn(move || {
        let mut tls =
          rustls::StreamOwned::new(rustls::ServerConnection::new(config).unwrap(), stream);
        let (mut head, mut buffer) = (Vec::new(), [0; 4096]);
        while !head.ends_with(b"\r\n\r\n") {
          match tls.read(&mut buffer) {
            Ok(size @ 1..) => head.extend_from_slice(&buffer[..size]),
            _ => return,
          }
        }
        let _ =
          tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        tls.conn.send_close_notify();
        let _ = tls.flush();
      });
    }
  });
  port
}

#[test]
fn requests_send_and_read_raw_messages() {
  run(
    r#"
        const {assert,http,zlib}=__apps,net=__apps.module.createRequire()('net');
        const requests=[];let connections=0;
        const reply=(head,socket)=>socket.write(head.startsWith('CONNECT ')?'HTTP/1.1 200 Connection Established\r\n\r\ntunnel':head.includes(' /upgrade ')?'HTTP/1.1 101 Switching Protocols\r\nUpgrade: x\r\nConnection: Upgrade\r\n\r\nhello':head.includes(' /chunked ')?'HTTP/1.1 103 Early Hints\r\nLink: </a>\r\n\r\nHTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nTrailer: X-Sum\r\n\r\n3\r\nabc\r\n2;x=1\r\nde\r\n0\r\nX-Sum: 5\r\n\r\n':'HTTP/1.1 200 OK\r\nContent-Length: 2\r\nX-Case: Yes\r\n\r\nok');
        const raw=net.createServer(socket=>{connections++;let data='';socket.setEncoding('latin1');socket.on('data',chunk=>{data+=chunk;for(;;){
            const end=data.indexOf('\r\n\r\n');if(end<0)return;
            const head=data.slice(0,end+4),length=/content-length: (\d+)/i.exec(head)?.[1],stop=length!==undefined?end+4+ +length:/chunked/i.test(head)?data.indexOf('0\r\n\r\n',end)+5:end+4;
            if(stop<end+4||stop>data.length)return;requests.push(data.slice(0,stop));data=data.slice(stop);reply(head,socket);
        }});});
        await new Promise(resolve=>raw.listen(0,'127.0.0.1',resolve));
        const port=raw.address().port;
        const send=(options,write=req=>req.end())=>new Promise((resolve,reject)=>{const req=http.request({host:'127.0.0.1',port,...options},res=>{const chunks=[];res.on('data',chunk=>chunks.push(chunk));res.on('end',()=>resolve({req,res,body:Buffer.concat(chunks).toString()}));});req.on('error',reject);write(req);});
        let {req,res,body}=await send({path:'/a',headers:{'X-Custom-Case':'1',Host:'example.test'}});
        assert.strictEqual(requests[0],'GET /a HTTP/1.1\r\nX-Custom-Case: 1\r\nHost: example.test\r\nConnection: keep-alive\r\n\r\n');
        assert.deepStrictEqual([res.statusCode,res.rawHeaders,res.headers,body,req.reusedSocket],[200,['Content-Length','2','X-Case','Yes'],{'content-length':'2','x-case':'Yes'},'ok',false]);
        await new Promise(resolve=>setTimeout(resolve,5));
        const information=[];
        ({req,res,body}=await send({method:'POST',path:'/chunked'},req=>{req.on('information',info=>information.push(info.statusCode,info.headers.link));req.end('hi');}));
        assert.strictEqual(requests[1],`POST /chunked HTTP/1.1\r\nHost: 127.0.0.1:${port}\r\nConnection: keep-alive\r\nContent-Length: 2\r\n\r\nhi`);
        assert.deepStrictEqual([body,res.trailers,res.rawTrailers,information,req.reusedSocket,connections],['abcde',{'x-sum':'5'},['X-Sum','5'],[103,'</a>'],true,1]);
        await new Promise(resolve=>setTimeout(resolve,5));
        await send({method:'PUT',path:'/p'},req=>{req.write('a');req.write('bc');req.end();});
        assert.strictEqual(requests[2],`PUT /p HTTP/1.1\r\nHost: 127.0.0.1:${port}\r\nConnection: keep-alive\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na\r\n2\r\nbc\r\n0\r\n\r\n`);
        await send({path:'/close',agent:false});
        assert.strictEqual(requests[3],`GET /close HTTP/1.1\r\nHost: 127.0.0.1:${port}\r\nConnection: close\r\n\r\n`);assert.strictEqual(connections,2);
        const switched=event=>new Promise((resolve,reject)=>{const req=http.request({host:'127.0.0.1',port,agent:false,...(event==='connect'?{method:'CONNECT',path:'a.test:443'}:{path:'/upgrade',headers:{Connection:'Upgrade',Upgrade:'x'}})});req.on(event,(res,socket,head)=>{socket.destroy();resolve([res.statusCode,String(head)]);});req.on('error',reject);req.end();});
        assert.deepStrictEqual([await switched('upgrade'),await switched('connect')],[[101,'hello'],[200,'tunnel']]);
        raw.close();for(const socket of Object.values(http.globalAgent.freeSockets).flat())socket.destroy();
        const server=http.createServer((req,res)=>{
            if(req.url==='/moved'){res.writeHead(302,{Location:'/a'});return res.end();}
            if(req.url==='/gzip'){res.setHeader('Content-Encoding','gzip');return res.end(zlib.gzipSync('hello'));}
            res.writeHead(200,{'Content-Type':'text/event-stream'});let n=0;const timer=setInterval(()=>{res.write(`data: ${n}\n\n`);if(++n===5){clearInterval(timer);res.end();}},30);
        });
        await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
        const base={host:'127.0.0.1',port:server.address().port};
        ({res,body}=await send({...base,path:'/moved'}));assert.deepStrictEqual([res.statusCode,res.headers.location,body],[302,'/a','']);
        const gzip=await new Promise(resolve=>http.get({...base,path:'/gzip'},res=>{const chunks=[];res.on('data',chunk=>chunks.push(chunk));res.on('end',()=>resolve([res.headers['content-encoding'],zlib.gunzipSync(Buffer.concat(chunks)).toString()]));}));
        assert.deepStrictEqual(gzip,['gzip','hello']);
        const events=await new Promise(resolve=>http.get({...base,path:'/events'},res=>{const events=[];res.setEncoding('utf8');res.on('data',chunk=>events.push(chunk));res.on('end',()=>resolve(events));}));
        assert.ok(events.length>=3,'events arrive while the server writes');assert.strictEqual(events.join(''),'data: 0\n\ndata: 1\n\ndata: 2\n\ndata: 3\n\ndata: 4\n\n');
        assert.throws(()=>http.request('https://127.0.0.1/'),{code:'ERR_INVALID_PROTOCOL',message:'Protocol "https:" not supported. Expected "http:"'});
        server.close();
    "#,
  );
}

#[test]
fn request_bodies_stream_with_backpressure() {
  run(
    r#"
        const {assert,http}=__apps,total=32<<20,chunk=Buffer.alloc(64<<10,1);let sent=0,sentBeforeRead=-1;
        const server=http.createServer((req,res)=>setTimeout(()=>{sentBeforeRead=sent;let size=0;req.on('data',chunk=>size+=chunk.length);req.on('end',()=>res.end(String(size)));},300));
        await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
        const received=await new Promise((resolve,reject)=>{
            const req=http.request({host:'127.0.0.1',port:server.address().port,method:'POST'},res=>{let body='';res.on('data',chunk=>body+=chunk);res.on('end',()=>resolve(+body));});req.on('error',reject);
            const write=()=>{while(sent<total){sent+=chunk.length;if(!req.write(chunk))return req.once('drain',write);}req.end();};write();
        });
        assert.strictEqual(received,total);assert.ok(sentBeforeRead>=0&&sentBeforeRead<total/2,`the client wrote ${sentBeforeRead} bytes before the server read`);
        server.close();
    "#,
  );
}

#[test]
fn request_timeouts_reset_on_data() {
  run(
    r#"
        const {assert,http}=__apps;
        const server=http.createServer((req,res)=>{if(req.url!=='/slow')return;let n=0;res.write('x');const timer=setInterval(()=>{res.write('x');if(++n===15){clearInterval(timer);res.end();}},30);});
        await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
        const port=server.address().port;let timeouts=0;
        const body=await new Promise((resolve,reject)=>{const req=http.get({host:'127.0.0.1',port,path:'/slow',timeout:300},res=>{let body='';res.on('data',chunk=>body+=chunk);res.on('end',()=>resolve(body));});req.on('timeout',()=>timeouts++);req.on('error',reject);});
        assert.deepStrictEqual([body.length,timeouts],[16,0]);
        const events=[],error=await new Promise(resolve=>{const req=http.get({host:'127.0.0.1',port,path:'/stall'});req.setTimeout(100,()=>{events.push('timeout');req.destroy();});req.on('error',resolve);req.on('close',()=>events.push('close'));});
        await new Promise(resolve=>setTimeout(resolve,5));
        assert.deepStrictEqual([error.code,error.message,events],['ECONNRESET','socket hang up',['timeout','close']]);
        server.close(()=>{});server.closeAllConnections();
    "#,
  );
}

#[test]
fn https_requests_check_certificates() {
  let plain = tls_server(CERT, KEY, None);
  let extra = tls_server(EXTRA_CERT, EXTRA_KEY, None);
  let mutual = tls_server(CERT, KEY, Some(CERT));
  run(
    &(format!("const plain={plain},extra={extra},mutual={mutual},ca=`{CERT}`,key=`{KEY}`;")
      + r#"
        const {assert,https}=__apps;
        const get=(port,options={})=>new Promise((resolve,reject)=>https.get({host:'127.0.0.1',port,...options},res=>{let body='';res.on('data',chunk=>body+=chunk);res.on('end',()=>resolve(body));}).on('error',reject));
        assert.strictEqual(await get(plain,{ca}),'ok');
        await assert.rejects(get(plain),{code:'DEPTH_ZERO_SELF_SIGNED_CERT',message:'self-signed certificate'});
        assert.strictEqual(await get(plain,{rejectUnauthorized:false}),'ok');
        assert.strictEqual(await get(plain,{agent:new https.Agent({ca})}),'ok');
        assert.strictEqual(await get(extra),'ok','NODE_EXTRA_CA_CERTS adds a root');
        await assert.rejects(get(extra,{ca}),{code:'DEPTH_ZERO_SELF_SIGNED_CERT'});
        assert.strictEqual(await get(mutual,{ca,cert:ca,key}),'ok');
        await assert.rejects(get(mutual,{ca}));
        assert.throws(()=>https.request('http://127.0.0.1/'),{code:'ERR_INVALID_PROTOCOL',message:'Protocol "http:" not supported. Expected "https:"'});
    "#),
  );
}

#[test]
fn unreferenced_servers_and_idle_sockets_do_not_keep_scripts_alive() {
  run(
    r#"
        const {assert,http}=__apps,server=http.createServer((req,res)=>res.end('ok'));
        await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
        await new Promise(resolve=>http.get(`http://127.0.0.1:${server.address().port}/`,res=>{res.resume();res.on('end',resolve);}));
        await new Promise(resolve=>setTimeout(resolve,5));
        assert.strictEqual(Object.values(http.globalAgent.freeSockets).flat().length,1);
        server.unref();const idle=__appsAlive();server.ref();const busy=__appsAlive();
        assert.deepStrictEqual([idle,busy],[false,true]);
        server.close();
    "#,
  );
}

#[test]
fn gunzip_takes_a_numeric_flush_option() {
  run(
    r#"
        const {assert,zlib}=__apps,gunzip=zlib.createGunzip({flush:zlib.constants.Z_SYNC_FLUSH,finishFlush:zlib.constants.Z_SYNC_FLUSH});let text='';
        gunzip.on('data',chunk=>text+=chunk);await new Promise((resolve,reject)=>{gunzip.on('end',resolve);gunzip.on('error',reject);gunzip.end(zlib.gzipSync('hello'));});
        assert.strictEqual(text,'hello');
    "#,
  );
}

#[test]
fn process_has_the_node_to_string_tag() {
  run("__apps.assert.strictEqual(Object.prototype.toString.call(process),'[object process]');");
}

#[test]
fn url_search_params_subclasses_can_override_keys_and_entries() {
  run(
    r#"
        const {assert}=__apps;
        class Params extends URLSearchParams{keys(){return [...new Set(super.keys())].values();}*entries(){for(const name of this.keys())yield [name,this.get(name)];}}
        assert.deepStrictEqual([...new Params([['a','1'],['a','2'],['b','3']]).entries()],[['a','1'],['b','3']]);
    "#,
  );
}

#[test]
fn large_downloads_take_buffered_bytes_in_one_event() {
  run(
    r#"
        const {assert,http}=__apps,size=8<<20,server=http.createServer((req,res)=>res.end(Buffer.alloc(size,1)));
        await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
        const [bytes,events]=await new Promise(resolve=>http.get({host:'127.0.0.1',port:server.address().port,agent:false},res=>{let bytes=0,events=0;res.socket.on('data',chunk=>{bytes+=chunk.length;events++;});res.resume();res.on('end',()=>resolve([bytes,events]));}));
        assert.ok(bytes>size/2&&events<size/16384,`${events} events`);server.close();
    "#,
  );
}

#[test]
fn fetch_errors_have_node_codes_in_node_contexts() {
  run(
    r#"
        const {assert,net}=__apps,server=__apps.http.createServer();
        await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));const port=server.address().port;await new Promise(resolve=>server.close(resolve));
        const error=await new Promise(resolve=>{const request=net.request(`http://127.0.0.1:${port}/`);request.on('error',resolve);request.end();});
        assert.deepStrictEqual([error.code,error.syscall,error.message],['ECONNREFUSED','connect',`connect ECONNREFUSED 127.0.0.1:${port}`]);
        const failed=await fetch(`http://127.0.0.1:${port}/`).catch(error=>error);
        assert.ok(failed instanceof TypeError);assert.deepStrictEqual([failed.cause.code,failed.cause.syscall],['ECONNREFUSED','connect']);
    "#,
  );
}

#[test]
fn tls_calls_check_server_identity_and_net_honors_lookup() {
  let port = tls_server(CERT, KEY, None);
  run(
    &(format!("const port={port},ca=`{CERT}`;")
      + r#"
        const {assert,https,crypto}=__apps,net=__apps.module.createRequire()('net');
        const get=options=>new Promise((resolve,reject)=>https.get({host:'127.0.0.1',port,ca,agent:false,...options},res=>{res.resume();res.on('end',()=>resolve('ok'));}).on('error',reject));
        let seen;
        assert.strictEqual(await get({checkServerIdentity:(host,cert)=>{seen=[host,cert.fingerprint256===crypto.createHash('sha256').update(cert.raw).digest('hex').toUpperCase().match(/../g).join(':')];}}),'ok');
        assert.deepStrictEqual(seen,['127.0.0.1',true]);
        await assert.rejects(get({checkServerIdentity:()=>Object.assign(new Error('pinned'),{code:'ERR_PIN'})}),{code:'ERR_PIN'});
        const looked=[],socket=net.connect({host:'example.test',port,lookup:(host,options,callback)=>{looked.push(host);callback(null,'127.0.0.1',4);}});
        await new Promise((resolve,reject)=>{socket.on('connect',resolve);socket.on('error',reject);});
        assert.deepStrictEqual([looked,socket.remoteAddress],[['example.test'],'127.0.0.1']);socket.destroy();
    "#),
  );
}
