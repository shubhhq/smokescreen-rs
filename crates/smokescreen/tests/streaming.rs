use egress_proxy_core::{Limits, Policy, Proxy};
use std::{io, net::IpAddr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    time::timeout,
};

struct LocalOnly(u16);
impl Policy for LocalOnly {
    fn allows_destination(&self, host: &str, port: u16) -> bool {
        host == "127.0.0.1" && port == self.0
    }
    fn allows_ip(&self, ip: IpAddr) -> bool {
        ip == IpAddr::from([127, 0, 0, 1])
    }
}
async fn headers(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        bytes.push(stream.read_u8().await.unwrap());
        assert!(bytes.len() < 32 * 1024);
    }
    String::from_utf8(bytes).unwrap()
}
async fn chunk(stream: &mut TcpStream, expected: u8) -> io::Result<usize> {
    let mut line = Vec::new();
    while !line.ends_with(b"\r\n") {
        line.push(stream.read_u8().await?);
        assert!(line.len() < 128);
    }
    let size = usize::from_str_radix(
        std::str::from_utf8(&line[..line.len() - 2])
            .unwrap()
            .split(';')
            .next()
            .unwrap(),
        16,
    )
    .unwrap();
    let mut remaining = size;
    let mut buffer = [0; 4096];
    while remaining > 0 {
        let length = buffer.len().min(remaining);
        stream.read_exact(&mut buffer[..length]).await?;
        assert!(buffer[..length].iter().all(|byte| *byte == expected));
        remaining -= length;
    }
    let mut crlf = [0; 2];
    stream.read_exact(&mut crlf).await?;
    assert_eq!(&crlf, b"\r\n");
    Ok(size)
}

#[tokio::test]
async fn chunked_upload_and_large_response_stream_before_origin_finishes() {
    timeout(Duration::from_secs(10), async {
        const CHUNK_BYTES: usize = 8192;
        const UPLOAD_CHUNKS: usize = 128;
        const RESPONSE_CHUNKS: usize = 512;
        let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin_address = origin.local_addr().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_address = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel();
        let proxy = tokio::spawn(async move {
            Proxy::new(LocalOnly(origin_address.port()), Limits { shutdown_grace: Duration::ZERO, ..Limits::default() }).serve(listener, async { let _ = stopped.await; }).await.unwrap();
        });
        let (release_tail, tail_ready) = oneshot::channel();
        let (first_uploaded, first_received) = oneshot::channel();
        let upstream = tokio::spawn(async move {
            let (mut stream, _) = origin.accept().await.unwrap();
            let header = headers(&mut stream).await.to_lowercase();
            assert!(header.starts_with("post /upload http/1.1\r\n"));
            assert!(header.contains("transfer-encoding: chunked\r\n"));
            let mut uploaded = chunk(&mut stream, b'u').await.unwrap();
            assert!(uploaded > 0);
            first_uploaded.send(()).unwrap();
            loop { let size = chunk(&mut stream, b'u').await.unwrap(); if size == 0 { break; } uploaded += size; }
            assert_eq!(uploaded, CHUNK_BYTES * UPLOAD_CHUNKS);
            stream.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n").await.unwrap();
            let payload = [b'd'; CHUNK_BYTES];
            stream.write_all(b"2000\r\n").await.unwrap(); stream.write_all(&payload).await.unwrap(); stream.write_all(b"\r\n").await.unwrap();
            // An implementation that buffers the whole response deadlocks here.
            tail_ready.await.unwrap();
            for _ in 1..RESPONSE_CHUNKS {
                stream.write_all(b"2000\r\n").await.unwrap(); stream.write_all(&payload).await.unwrap(); stream.write_all(b"\r\n").await.unwrap();
            }
            stream.write_all(b"0\r\n\r\n").await.unwrap();
        });
        let mut client = TcpStream::connect(proxy_address).await.unwrap();
        client.write_all(format!("POST http://{origin_address}/upload HTTP/1.1\r\nHost: {origin_address}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        let upload = [b'u'; CHUNK_BYTES];
        client.write_all(b"2000\r\n").await.unwrap(); client.write_all(&upload).await.unwrap(); client.write_all(b"\r\n").await.unwrap();
        // A whole-upload buffer cannot forward this chunk until the tail arrives.
        first_received.await.unwrap();
        for _ in 1..UPLOAD_CHUNKS {
            client.write_all(b"2000\r\n").await.unwrap(); client.write_all(&upload).await.unwrap(); client.write_all(b"\r\n").await.unwrap();
        }
        client.write_all(b"0\r\n\r\n").await.unwrap();
        let header = headers(&mut client).await.to_lowercase();
        assert!(header.starts_with("http/1.1 200")); assert!(header.contains("transfer-encoding: chunked"));
        let mut downloaded = chunk(&mut client, b'd').await.unwrap(); assert!(downloaded > 0);
        release_tail.send(()).unwrap();
        loop { let size = chunk(&mut client, b'd').await.unwrap(); if size == 0 { break; } downloaded += size; }
        assert_eq!(downloaded, CHUNK_BYTES * RESPONSE_CHUNKS);
        upstream.await.unwrap(); drop(client); stop.send(()).unwrap(); proxy.await.unwrap();
    }).await.expect("streaming proxy stalled or buffered an upload/response body");
}
