//! Portable Bluefin player. Serve the immutable public files in the adjacent
//! player archive to the default browser. No profile, API or file server.
#![forbid(unsafe_code)]
use std::{
    collections::HashMap,
    env, fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    sync::Arc,
    thread,
    time::Duration,
};

const HOST: &str = "localhost:48327";
const HOME: &str = "http://localhost:48327/";
type Files = HashMap<String, Vec<u8>>;

fn archive(mut input: &[u8]) -> Option<Files> {
    let mut files = HashMap::new();
    while !input.is_empty() {
        let (header, rest) = input.split_at_checked(6)?;
        let n = u16::from_le_bytes(header[..2].try_into().ok()?) as usize;
        let size = u32::from_le_bytes(header[2..].try_into().ok()?) as usize;
        let (path, rest) = rest.split_at_checked(n)?;
        let (body, rest) = rest.split_at_checked(size)?;
        let path = std::str::from_utf8(path).ok()?;
        if !path.starts_with('/') || files.insert(path.to_owned(), body.to_vec()).is_some() {
            return None;
        }
        input = rest;
    }
    files.contains_key("/index.html").then_some(files)
}

fn serve(stream: &mut TcpStream, files: &Files) -> io::Result<()> {
    let limit = Some(Duration::from_secs(5));
    stream.set_read_timeout(limit)?;
    stream.set_write_timeout(limit)?;
    let mut reader = BufReader::new(stream.take(16384));
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_ascii_whitespace();
    let (method, path) = (parts.next(), parts.next().unwrap_or(""));
    let mut host = false;
    let mut denied = !matches!(method, Some("GET" | "HEAD"));
    loop {
        let mut field = String::new();
        if reader.read_line(&mut field)? == 0 {
            return Ok(());
        }
        if field == "\r\n" {
            break;
        }
        let Some((name, value)) = field.split_once(':') else {
            return Ok(());
        };
        if name.eq_ignore_ascii_case("host") {
            denied |= host || value.trim() != HOST;
            host = true;
        }
        if name.eq_ignore_ascii_case("sec-fetch-site") {
            denied |= !matches!(value.trim(), "none" | "same-origin");
        }
        if name.eq_ignore_ascii_case("origin") {
            denied |= value.trim() != HOME.trim_end_matches('/');
        }
    }
    let path = if path == "/" { "/index.html" } else { path };
    let Some(file) = files.get(path).filter(|_| host && !denied) else {
        return stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    };
    let (headers, body) = file.split_at(
        file.windows(4)
            .position(|v| v == b"\r\n\r\n")
            .ok_or(io::ErrorKind::InvalidData)?
            + 4,
    );
    stream.write_all(headers)?;
    if method == Some("GET") {
        stream.write_all(body)?;
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let data = env::current_exe()?.with_file_name("Bluefin.player");
    let files = Arc::new(archive(&fs::read(data)?).ok_or(io::ErrorKind::InvalidData)?);
    let listener = TcpListener::bind(("127.0.0.1", 48327)).inspect_err(|_| {
        eprintln!("Bluefin could not open its local port. Close any previous copy and try again.");
    })?;
    println!(
        "Bluefin desktop player\n{HOME}\nKeep this window open while using Bluefin. Press Ctrl+C to stop."
    );
    // A fixed worker count bounds idle preconnections. There is no endpoint
    // for opening a path, writing files or reading the user's library.
    let listener = Arc::new(listener);
    for _ in 0..6 {
        let (socket, files) = (listener.clone(), files.clone());
        thread::spawn(move || {
            for mut conn in socket.incoming().flatten() {
                let _ = serve(&mut conn, &files);
            }
        });
    }
    if env::args_os().nth(1).is_none() {
        #[cfg(target_os = "windows")]
        let _ = Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", HOME])
            .spawn();
        #[cfg(target_os = "macos")]
        let _ = Command::new("/usr/bin/open").arg(HOME).spawn();
        #[cfg(target_os = "linux")]
        let _ = Command::new("xdg-open").arg(HOME).spawn();
    }
    loop {
        thread::park();
    }
}
