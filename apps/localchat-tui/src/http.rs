//! The minimal HTTP/1.1 client for file upload and download.
//!
//! The server's transfer routes take one `POST` with a bearer token and a raw
//! body, so this client does only that: one request per TCP connection, a
//! sized request body, and a chunked or sized response body. It follows no
//! redirects and sends no `Origin`. Nothing here logs.

use crate::endpoint::Endpoint;
use sha2::{Digest, Sha256};
use skeleton_core::protocol::transfer::{RelativeUrlPath, Sha256Digest};
use std::future::Future;
use std::io;
use std::time::Duration;
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

/// How long one network step may make no progress.
const IO_TIMEOUT: Duration = Duration::from_secs(30);
const CHUNK_BYTES: usize = 64 * 1024;
const MAX_LINE_BYTES: u64 = 8 * 1024;
const MAX_HEADER_LINES: usize = 64;

/// Why an upload or download failed.
#[derive(Debug, Error)]
pub enum HttpError {
    /// The host could not be reached or the connection dropped.
    #[error("the connection to the host failed")]
    Connection(#[source] io::Error),
    /// The local file could not be read or written.
    #[error("the file could not be read or written")]
    File(#[source] io::Error),
    /// The host stopped responding.
    #[error("the host stopped responding")]
    TimedOut,
    /// The host answered with a failure status.
    #[error("the host refused the request (HTTP {0})")]
    Refused(u16),
    /// The response was not valid.
    #[error("the host sent an unexpected response")]
    Malformed,
    /// The byte count differs from the declared size.
    #[error("the file size did not match")]
    SizeMismatch,
}

struct Head {
    status: u16,
    chunked: bool,
    length: Option<u64>,
}

/// Sends exactly `size` bytes of `file` to `path`, reporting bytes sent.
pub async fn upload(
    endpoint: &Endpoint,
    path: &RelativeUrlPath,
    token: &str,
    file: &mut (impl AsyncRead + Unpin),
    size: u64,
    mut progress: impl FnMut(u64),
) -> Result<(), HttpError> {
    let mut stream = post(endpoint, path, token, size).await?;
    let mut chunk = vec![0_u8; CHUNK_BYTES];
    let mut sent = 0_u64;
    let mut written = Ok(());
    while sent < size && written.is_ok() {
        let limit = usize::try_from(size - sent).map_or(CHUNK_BYTES, |left| left.min(CHUNK_BYTES));
        let read = file
            .read(&mut chunk[..limit])
            .await
            .map_err(HttpError::File)?;
        if read == 0 {
            return Err(HttpError::SizeMismatch);
        }
        written = within(stream.write_all(&chunk[..read])).await;
        sent += read as u64;
        progress(sent);
    }
    // The server may refuse before reading the whole body, so read its answer
    // even after a failed write.
    match (read_head(&mut stream).await, written) {
        (Ok(head), _) if head.status == 202 => Ok(()),
        (Ok(head), _) => Err(HttpError::Refused(head.status)),
        (Err(_), Err(error)) | (Err(error), Ok(())) => Err(error),
    }
}

/// Downloads exactly `size` bytes from `path` into `sink` and returns their
/// SHA-256 digest. A response that ends early is an error.
pub async fn download(
    endpoint: &Endpoint,
    path: &RelativeUrlPath,
    credential: &str,
    size: u64,
    sink: &mut (impl AsyncWrite + Unpin),
    mut progress: impl FnMut(u64),
) -> Result<Sha256Digest, HttpError> {
    let mut stream = post(endpoint, path, credential, 0).await?;
    let head = read_head(&mut stream).await?;
    if head.status != 200 {
        return Err(HttpError::Refused(head.status));
    }
    let mut hasher = Sha256::new();
    let mut chunk = vec![0_u8; CHUNK_BYTES];
    let mut received = 0_u64;
    loop {
        let mut left = if head.chunked {
            let line = read_line(&mut stream).await?;
            let length = line.split(';').next().unwrap_or_default().trim();
            u64::from_str_radix(length, 16).map_err(|_| HttpError::Malformed)?
        } else {
            head.length.ok_or(HttpError::Malformed)?
        };
        if head.chunked && left == 0 {
            break;
        }
        if left > size - received {
            return Err(HttpError::SizeMismatch);
        }
        while left > 0 {
            let limit = usize::try_from(left).map_or(CHUNK_BYTES, |left| left.min(CHUNK_BYTES));
            let read = within(stream.read(&mut chunk[..limit])).await?;
            if read == 0 {
                return Err(HttpError::Connection(io::ErrorKind::UnexpectedEof.into()));
            }
            hasher.update(&chunk[..read]);
            sink.write_all(&chunk[..read])
                .await
                .map_err(HttpError::File)?;
            left -= read as u64;
            received += read as u64;
            progress(received);
        }
        if !head.chunked {
            break;
        }
        if !read_line(&mut stream).await?.is_empty() {
            return Err(HttpError::Malformed);
        }
    }
    if received != size {
        return Err(HttpError::SizeMismatch);
    }
    sink.flush().await.map_err(HttpError::File)?;
    Ok(Sha256Digest::from_bytes(hasher.finalize().into()))
}

/// Connects and sends the request head.
async fn post(
    endpoint: &Endpoint,
    path: &RelativeUrlPath,
    bearer: &str,
    length: u64,
) -> Result<BufReader<TcpStream>, HttpError> {
    // Spaces or line breaks in the value could add headers.
    if !bearer.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(HttpError::Malformed);
    }
    let mut stream = within(TcpStream::connect(endpoint.to_string())).await?;
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {endpoint}\r\nAuthorization: Bearer {bearer}\r\n\
         Content-Type: application/octet-stream\r\nContent-Length: {length}\r\n\
         Connection: close\r\n\r\n"
    );
    within(stream.write_all(head.as_bytes())).await?;
    Ok(BufReader::new(stream))
}

async fn read_head(stream: &mut BufReader<TcpStream>) -> Result<Head, HttpError> {
    let status_line = read_line(stream).await?;
    let status = status_line
        .strip_prefix("HTTP/1.1 ")
        .and_then(|rest| rest.get(..3))
        .and_then(|code| code.parse().ok())
        .ok_or(HttpError::Malformed)?;
    let mut head = Head {
        status,
        chunked: false,
        length: None,
    };
    for _ in 0..MAX_HEADER_LINES {
        let line = read_line(stream).await?;
        if line.is_empty() {
            return Ok(head);
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(HttpError::Malformed);
        };
        if name.eq_ignore_ascii_case("transfer-encoding") {
            head.chunked = value.trim().eq_ignore_ascii_case("chunked");
        } else if name.eq_ignore_ascii_case("content-length") {
            head.length = value.trim().parse().ok();
        }
    }
    Err(HttpError::Malformed)
}

/// Reads one bounded line without its line ending.
async fn read_line(stream: &mut BufReader<TcpStream>) -> Result<String, HttpError> {
    let mut bytes = Vec::new();
    within(
        (&mut *stream)
            .take(MAX_LINE_BYTES)
            .read_until(b'\n', &mut bytes),
    )
    .await?;
    if bytes.pop() != Some(b'\n') {
        return Err(HttpError::Connection(io::ErrorKind::UnexpectedEof.into()));
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    String::from_utf8(bytes).map_err(|_| HttpError::Malformed)
}

async fn within<T>(step: impl Future<Output = io::Result<T>>) -> Result<T, HttpError> {
    tokio::time::timeout(IO_TIMEOUT, step)
        .await
        .map_err(|_| HttpError::TimedOut)?
        .map_err(HttpError::Connection)
}
