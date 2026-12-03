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
  run_as(Role::Main, source);
}

fn run_as(role: Role, source: &str) {
  static EXTRA: std::sync::Once = std::sync::Once::new();
  EXTRA.call_once(|| {
    let path = std::env::temp_dir().join(format!("apps-http-test-{}.pem", std::process::id()));
    std::fs::write(&path, EXTRA_CERT).unwrap();
    unsafe { std::env::set_var("NODE_EXTRA_CA_CERTS", path) };
  });
  let engine = JsContext::new(JavaScriptCore::load().unwrap(), Rc::default(), role).unwrap();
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
        let head = String::from_utf8_lossy(&head);
        if let Some((_, key)) = head
          .lines()
          .filter_map(|line| line.split_once(':'))
          .find(|(name, _)| name.eq_ignore_ascii_case("Sec-WebSocket-Key"))
        {
          let accept =
            tokio_tungstenite::tungstenite::handshake::derive_accept_key(key.trim().as_bytes());
          let _ = write!(
            tls,
            "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
          );
        } else {
          let _ =
            tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        }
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
fn expect_continue_and_flushed_heads_go_out_when_the_socket_connects() {
  run(
    r#"
        const {assert,http}=__apps,net=__apps.module.createRequire()('net'),heads=[];
        const server=net.createServer(socket=>{let data='';socket.on('data',chunk=>{data+=chunk.toString('latin1');
            if(data.includes('\r\n\r\n')&&!socket.head){socket.head=true;heads.push(data.slice(0,data.indexOf('\r\n\r\n')));if(/expect: 100-continue/i.test(data))socket.write('HTTP/1.1 100 Continue\r\n\r\n');}
            if(data.endsWith('0\r\n\r\n'))socket.end('HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok');});});
        await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
        const port=server.address().port,events=[];
        const body=await new Promise((resolve,reject)=>{const req=http.request({host:'127.0.0.1',port,method:'POST',agent:false,headers:{Expect:'100-continue'}},res=>{let body='';res.on('data',chunk=>body+=chunk);res.on('end',()=>resolve(body));});
            req.on('continue',()=>{events.push('continue');req.end('data');});req.on('error',reject);});
        assert.deepStrictEqual([body,events,heads[0].includes('Expect: 100-continue')],['ok',['continue'],true]);
        const req=http.request({host:'127.0.0.1',port,method:'PUT',agent:false});req.on('error',()=>{});req.flushHeaders();
        assert.throws(()=>req.setHeader('X-Late','1'),{code:'ERR_HTTP_HEADERS_SENT'});
        while(heads.length<2)await new Promise(resolve=>setTimeout(resolve,5));
        assert.ok(heads[1].startsWith('PUT / HTTP/1.1\r\n'));req.destroy();server.close();
    "#,
  );
}

#[test]
fn agents_emit_free_and_remove_sockets_like_node() {
  run(
    r#"
        const {assert,http}=__apps,server=http.createServer((req,res)=>res.end('ok'));
        await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
        const agent=new http.Agent({keepAlive:true}),seen=[];
        agent.on('free',(socket,options)=>seen.push(['free',options.host,socket._httpMessage!==null]));
        await new Promise(resolve=>http.get({host:'127.0.0.1',port:server.address().port,agent},res=>{res.socket.once('free',()=>seen.push(['socket',res.socket._httpMessage!==null]));res.resume();res.on('end',resolve);}));
        while(!Object.keys(agent.freeSockets).length)await new Promise(resolve=>setTimeout(resolve,5));
        assert.deepStrictEqual(seen,[['free','127.0.0.1',true],['socket',true]]);
        const [name]=Object.keys(agent.freeSockets),socket=agent.freeSockets[name][0];
        agent.removeSocket(socket,{host:'127.0.0.1',port:server.address().port});
        assert.deepStrictEqual(Object.keys(agent.freeSockets),[]);socket.destroy();server.close();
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
fn responses_parse_like_llhttp_at_every_split() {
  run(
    r#"
        const {assert,http,events:{EventEmitter}}=__apps;
        class Fake extends EventEmitter{constructor(){super();this.writable=true;this.destroyed=false;this.readableLength=0;}write(){return true;}cork(){}uncork(){}setTimeout(){return this;}resume(){}pause(){}ref(){}unref(){}setNoDelay(){}setKeepAlive(){}destroy(){if(!this.destroyed){this.destroyed=true;queueMicrotask(()=>this.emit('close'));}return this;}end(){return this.destroy();}}
        const parse=chunks=>new Promise(done=>{
            const socket=new Fake(),req=http.request({host:'x',createConnection:()=>socket},res=>{let body='';res.on('error',()=>{});res.on('data',chunk=>body+=chunk.toString('latin1'));res.on('end',()=>done(JSON.stringify([res.statusCode,res.headers,body,res.trailers])));});
            req.on('error',error=>done(error.code));req.end();
            setTimeout(()=>{for(const chunk of chunks)socket.emit('data',Buffer.from(chunk,'latin1'));},0);
        });
        const ok='HTTP/1.1 200 OK\r\n',cases=[
            [ok+'X-A: a\r\n b\r\nContent-Length: 2\r\n\r\nok','HPE_INVALID_HEADER_TOKEN'],
            [ok+'X-A : v\r\nContent-Length: 2\r\n\r\nok','HPE_INVALID_HEADER_TOKEN'],
            [ok+'X A: v\r\nContent-Length: 2\r\n\r\nok','HPE_INVALID_HEADER_TOKEN'],
            [ok+': v\r\nContent-Length: 2\r\n\r\nok','HPE_INVALID_HEADER_TOKEN'],
            [ok+'X-C: a\x00b\r\nContent-Length: 2\r\n\r\nok','HPE_INVALID_HEADER_TOKEN'],
            ['HTTP/1.1 200 OK\nContent-Length: 2\n\nok','HPE_CR_EXPECTED'],
            [ok+'Content-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n','HPE_INVALID_TRANSFER_ENCODING'],
            [ok+'Transfer-Encoding: notchunked\r\nContent-Length: 2\r\n\r\nok','HPE_INVALID_CONTENT_LENGTH'],
            [ok+'Content-Length: 2\r\nContent-Length: 2\r\n\r\nok','HPE_UNEXPECTED_CONTENT_LENGTH'],
            [ok+'Content-Length: +2\r\n\r\nok','HPE_INVALID_CONTENT_LENGTH'],
            [ok+'Content-Length: 99999999999999999999\r\n\r\nok','HPE_INVALID_CONTENT_LENGTH'],
            ['ok no status','HPE_INVALID_CONSTANT'],
            ['HTTP/2 200\r\n\r\n','HPE_INVALID_VERSION'],
            [ok+'Transfer-Encoding: chunked\r\n\r\n2x\r\nok\r\n0\r\n\r\n','HPE_INVALID_CHUNK_SIZE'],
            [ok+'Transfer-Encoding: chunked\r\n\r\n1 ; a=b\r\n!\r\n0\r\n\r\n','HPE_INVALID_CHUNK_SIZE'],
            [ok+'Transfer-Encoding: chunked\r\n\r\n2\r\nokXX0\r\n\r\n','HPE_STRICT'],
            [ok+'X-Big: '+'a'.repeat(20000)+'\r\nContent-Length: 2\r\n\r\nok','HPE_HEADER_OVERFLOW'],
            [ok+'Transfer-Encoding: chunked\r\n\r\n0\r\n'+'X-T: '.padEnd(40,'v')+'\r\n'+Array(2500).fill('X-T: v\r\n').join('')+'\r\n','HPE_HEADER_OVERFLOW'],
            ['HTTP/1.1 099 Weird\r\nContent-Length: 2\r\n\r\nok','[99,{"content-length":"2"},"ok",{}]'],
            [ok+'Transfer-Encoding: gzip, chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n','[200,{"transfer-encoding":"gzip, chunked"},"ok",{}]'],
            [ok+'X-NB: a\xa0 \r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\nContent-Type: text/plain\r\nContent-Type: text/html\r\nLocation: /a\r\nLocation: /b\r\nX-Y: 1\r\nX-Y: 2\r\nCookie: c=1\r\nCookie: d=2\r\nContent-Length: 2\r\n\r\nok',
             '[200,{"x-nb":"a ","set-cookie":["a=1","b=2"],"content-type":"text/plain","location":"/a","x-y":"1, 2","cookie":"c=1; d=2","content-length":"2"},"ok",{}]'],
            ['HTTP/1.1 103 Early Hints\r\nLink: </a>\r\n\r\n'+ok+'Transfer-Encoding: chunked\r\n\r\n3;e=1\r\nabc\r\n0a\r\n0123456789\r\n0\r\nX-T: t\r\n\r\n','[200,{"transfer-encoding":"chunked"},"abc0123456789",{"x-t":"t"}]'],
        ];
        for(const [text,expected] of cases){
            assert.strictEqual(await parse([text]),expected,JSON.stringify(text.slice(0,60)));
            const step=text.length>400?997:1;
            for(let cut=1;cut<text.length;cut+=step){const got=await parse([text.slice(0,cut),text.slice(cut)]);if(got!==expected)assert.fail(`${JSON.stringify(text.slice(0,60))} cut at ${cut}: ${got}`);}
        }
    "#,
  );
}

#[test]
fn sockets_with_bytes_after_the_response_are_not_reused() {
  run(
    r#"
        const {assert,http}=__apps,net=__apps.module.createRequire()('net');let connections=0;
        const server=net.createServer(socket=>{connections++;let n=0;socket.on('data',chunk=>{if(!String(chunk).includes('\r\n\r\n'))return;socket.write(n++?'HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ngood':'HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nokEXTRA');});});
        await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
        const agent=new http.Agent({keepAlive:true}),get=()=>new Promise(resolve=>http.get({host:'127.0.0.1',port:server.address().port,agent},res=>{let body='';res.on('data',chunk=>body+=chunk);res.on('end',()=>resolve(body));}));
        assert.strictEqual(await get(),'ok');await new Promise(resolve=>setTimeout(resolve,20));
        assert.deepStrictEqual([await get(),connections],['ok',2]);agent.destroy();server.close();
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

// A TLS server that counts the application bytes it gets and never answers.
fn recording_tls_server() -> (u16, Arc<std::sync::atomic::AtomicUsize>) {
  let config = Arc::new(
    rustls::ServerConfig::builder()
      .with_no_client_auth()
      .with_single_cert(
        vec![CertificateDer::from_pem_slice(CERT.as_bytes()).unwrap()],
        PrivateKeyDer::from_pem_slice(KEY.as_bytes()).unwrap(),
      )
      .unwrap(),
  );
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  let port = listener.local_addr().unwrap().port();
  let received = Arc::new(std::sync::atomic::AtomicUsize::new(0));
  let counter = received.clone();
  std::thread::spawn(move || {
    for stream in listener.incoming().flatten() {
      let (config, counter) = (config.clone(), counter.clone());
      std::thread::spawn(move || {
        let mut tls =
          rustls::StreamOwned::new(rustls::ServerConnection::new(config).unwrap(), stream);
        let mut buffer = [0; 4096];
        while let Ok(size @ 1..) = tls.read(&mut buffer) {
          counter.fetch_add(size, std::sync::atomic::Ordering::Relaxed);
        }
      });
    }
  });
  (port, received)
}

#[test]
fn tls_sockets_send_nothing_before_check_server_identity_passes() {
  let (pinned, received) = recording_tls_server();
  run(
    &(format!("const pinned={pinned},ca=`{CERT}`;")
      + r#"
        const {assert,https}=__apps,tls=__apps.module.createRequire()('tls'),pin=()=>Object.assign(new Error('pin'),{code:'ERR_PIN'});
        const error=await new Promise(resolve=>{const req=https.request({host:'127.0.0.1',port:pinned,ca,agent:false,method:'POST',headers:{Authorization:'Bearer secret'},checkServerIdentity:pin});req.on('error',resolve);req.end('body');});
        const socket=tls.connect({host:'127.0.0.1',port:pinned,ca,checkServerIdentity:pin});socket.write('secret');
        const failed=await new Promise(resolve=>socket.on('error',resolve));
        assert.deepStrictEqual([error.code,failed.code],['ERR_PIN','ERR_PIN']);
        await new Promise(resolve=>setTimeout(resolve,100));
    "#),
  );
  assert_eq!(received.load(std::sync::atomic::Ordering::Relaxed), 0);
}

#[test]
fn a_custom_check_server_identity_replaces_the_host_name_check() {
  let plain = tls_server(CERT, KEY, None);
  run(
    &(format!("const plain={plain},ca=`{CERT}`;")
      + r#"
        const {assert,https}=__apps;
        const get=options=>new Promise((resolve,reject)=>https.get({host:'127.0.0.1',port:plain,ca,agent:false,servername:'other.test',...options},res=>{res.resume();res.on('end',()=>resolve('ok'));}).on('error',reject));
        await assert.rejects(get({}),{code:'ERR_TLS_CERT_ALTNAME_INVALID'});
        assert.strictEqual(await get({checkServerIdentity:()=>undefined}),'ok');
    "#),
  );
}

#[test]
fn brotli_bodies_decode() {
  run(
    r#"
        const {assert,http,zlib}=__apps,text=JSON.stringify({a:'x'.repeat(1000)}),br=Buffer.from('G+8D+I3UYs0Z7tQiYXh7S6evJKktEDj0hRE=','base64');
        assert.strictEqual(zlib.brotliDecompressSync(br).toString(),text);
        assert.strictEqual(typeof zlib.createBrotliCompress,'undefined');
        const server=http.createServer((req,res)=>{res.setHeader('Content-Encoding','br');res.end(br);});
        await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
        const body=await new Promise((resolve,reject)=>http.get({host:'127.0.0.1',port:server.address().port},res=>{let body='';res.pipe(zlib.createBrotliDecompress()).on('data',chunk=>body+=chunk).on('end',()=>resolve(body)).on('error',reject);}));
        assert.strictEqual(body,text);
        await assert.rejects(new Promise((resolve,reject)=>zlib.brotliDecompress(Buffer.from('nope'),(error,data)=>error?reject(error):resolve(data))),{code:'Z_DATA_ERROR'});
        server.close();
    "#,
  );
}

#[test]
fn synchronous_lookup_errors_reach_the_request() {
  run(
    r#"
        const {assert,http}=__apps;
        for(const agent of [false,undefined]){
            const events=[];
            await new Promise(resolve=>{const req=http.get({host:'my.test',port:80,agent,lookup:(host,options,callback)=>callback(Object.assign(new Error('getaddrinfo ENOTFOUND my.test'),{code:'ENOTFOUND'}))});req.on('error',error=>events.push(error.code));req.on('close',()=>{events.push('close');resolve();});});
            assert.deepStrictEqual(events,['ENOTFOUND','close']);
        }
    "#,
  );
}

#[test]
fn paused_responses_stop_reading() {
  run(
    r#"
        const {assert,http}=__apps,net=__apps.module.createRequire()('net'),chunk=Buffer.alloc(1<<20,1);
        const server=net.createServer(socket=>socket.once('data',()=>{socket.write('HTTP/1.1 200 OK\r\nContent-Length: '+(64<<20)+'\r\n\r\n');let n=0;const write=()=>{while(n++<64)if(!socket.write(chunk))return socket.once('drain',write);};write();socket.on('error',()=>{});}));
        await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
        const res=await new Promise(resolve=>http.get({host:'127.0.0.1',port:server.address().port,agent:false},res=>{res.pause();resolve(res);}));
        await new Promise(resolve=>setTimeout(resolve,500));
        assert.ok(res.socket.bytesRead<1<<20,`read ${res.socket.bytesRead} bytes ahead`);
        res.destroy();server.close();
    "#,
  );
}

#[test]
fn proxy_agents_can_rebuild_the_head() {
  run(
    r#"
        const {assert,http}=__apps,req=http.request({host:'127.0.0.1',port:1,agent:false});req.on('error',()=>{});
        req._header=null;req.path='http://example.test/a';req._implicitHeader();
        assert.ok(req._header.startsWith('GET http://example.test/a HTTP/1.1\r\n'));req.destroy();
    "#,
  );
}

#[test]
fn web_tls_roots_follow_the_context_role() {
  let extra = tls_server(EXTRA_CERT, EXTRA_KEY, None);
  let setup = format!("const extra={extra};")
    + r#"
    const connected=()=>new Promise(resolve=>{const ws=new WebSocket('wss://127.0.0.1:'+extra);ws.onopen=()=>{resolve(true);ws.close()};ws.onerror=()=>resolve(false)});
  "#;
  let source = setup.clone()
    + r#"
        const {assert,https}=__apps;
        assert.strictEqual(await new Promise((resolve,reject)=>https.get({host:'127.0.0.1',port:extra,agent:false},res=>{res.resume();res.on('end',()=>resolve('ok'));}).on('error',reject)),'ok');
        const failed=await fetch(`https://127.0.0.1:${extra}/`).then(()=>'trusted',error=>error.message);
        assert.match(failed,/UnknownIssuer/);
        assert.strictEqual(await connected(),false);
    "#;
  run_as(Role::Preload(1), &source);
  run(
    &(setup
      + r#"
        const {assert}=__apps;assert.strictEqual(await connected(),true);assert.strictEqual((await fetch(`https://127.0.0.1:${extra}/`)).status,200);
    "#),
  );
}

#[test]
fn brotli_streams_give_output_in_chunk_size_pieces() {
  run(
    r#"
        const {assert,zlib}=__apps,br=Buffer.from('W5JfgV9gB2ysXbhKk8+CgEdXARh7AQ==','base64'),sizes=[];
        const stream=zlib.createBrotliDecompress({chunkSize:1024});let text='';
        stream.on('data',chunk=>{sizes.push(chunk.length);text+=chunk;});
        await new Promise((resolve,reject)=>{stream.on('end',resolve);stream.on('error',reject);stream.end(br);});
        assert.strictEqual(text,'abc'.repeat(30000)+'end');
        assert.ok(sizes.slice(0,-1).every(size=>size===1024)&&sizes.at(-1)<=1024,String(sizes.slice(0,3)));
    "#,
  );
}

#[test]
fn stream_options_that_are_not_functions_keep_the_defaults() {
  run(
    r#"
        const {assert,stream}=__apps;
        for(const [Type,name] of [[stream.Readable,'read'],[stream.Readable,'destroy'],[stream.Writable,'write'],[stream.Writable,'writev'],[stream.Writable,'final'],[stream.Transform,'transform'],[stream.Transform,'flush']])
            assert.strictEqual(new Type({[name]:2})['_'+name],Type.prototype['_'+name],name);
    "#,
  );
}

#[test]
fn ws_clients_send_their_headers() {
  run(
    r#"
        const {assert,http,ws}=__apps,server=http.createServer(),wss=new ws.WebSocketServer({server});let seen;
        wss.on('connection',(socket,req)=>{seen=req.headers['x-token'];socket.on('message',data=>socket.send(data));});
        await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
        const client=new ws.WebSocket(`ws://127.0.0.1:${server.address().port}/`,{headers:{'X-Token':'secret'}});
        await new Promise((resolve,reject)=>{client.on('open',()=>client.send('hi'));client.on('message',resolve);client.on('error',reject);});
        assert.strictEqual(seen,'secret');client.close();wss.close();server.close();
    "#,
  );
}

#[test]
fn https_requests_run_in_node_https_frames() {
  let plain = tls_server(CERT, KEY, None);
  run(
    &(format!("const plain={plain},ca=`{CERT}`;")
      + r#"
        const {assert,http,https}=__apps;
        // agent-base reads its protocol from the stack, like this agent.
        const secure=()=>new Error().stack.split('\n').some(line=>line.includes('node:https:'));
        class Sniffing extends https.Agent{get protocol(){return secure()?'https:':'http:';}set protocol(_){} get defaultPort(){return secure()?443:80;}set defaultPort(_){}}
        assert.strictEqual(await new Promise((resolve,reject)=>https.get({host:'127.0.0.1',port:plain,ca,agent:new Sniffing()},res=>{res.resume();res.on('end',()=>resolve(res.statusCode));}).on('error',reject)),200);
        let seen;class Probe extends http.Agent{addRequest(req){seen=secure();req.on('error',()=>{});req.destroy();}}
        http.get({host:'127.0.0.1',port:plain,agent:new Probe()});assert.strictEqual(seen,false);
    "#),
  );
}
