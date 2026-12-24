use std::io;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::Stream;

const ED25519: &[u8] = b"client_ed25519";
const UNKNOWN_PLUGIN: &[u8] = b"adminer-instrument";
const MAX_PACKET: usize = 64 * 1024;
const PROTOCOL: u8 = 10;
const UTF8MB4: u8 = 45;
const SWITCH_PLUGIN: u8 = 0xfe;
const LONG_PASSWORD: u32 = 1;
const PROTOCOL_41: u32 = 0x200;
const SECURE_CONNECTION: u32 = 0x8000;
const PLUGIN_AUTH: u32 = 0x0008_0000;

pub async fn uses_ed25519(mut stream: Stream, username: &str) -> io::Result<bool> {
    let greeting = read_packet(&mut stream).await?;
    if !is_mariadb(&greeting) {
        return Ok(false);
    }
    let response = ask_for_plugin(username);
    let mut packet = u32::try_from(response.len())
        .map_err(io::Error::other)?
        .to_le_bytes();
    packet[3] = 1;
    stream.write_all(&packet).await?;
    stream.write_all(&response).await?;
    stream.flush().await?;
    Ok(asked_plugin(&read_packet(&mut stream).await?) == Some(ED25519))
}

async fn read_packet(stream: &mut Stream) -> io::Result<Vec<u8>> {
    let [a, b, c, _] = stream.read_u32().await?.to_be_bytes();
    let length = u32::from_le_bytes([a, b, c, 0]) as usize;
    if length > MAX_PACKET {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut packet = vec![0; length];
    stream.read_exact(&mut packet).await?;
    Ok(packet)
}

fn is_mariadb(greeting: &[u8]) -> bool {
    let [PROTOCOL, rest @ ..] = greeting else {
        return false;
    };
    let version = rest.split(|byte| *byte == 0).next().unwrap_or_default();
    version.windows(7).any(|word| word == b"MariaDB")
}

fn ask_for_plugin(username: &str) -> Vec<u8> {
    let flags = LONG_PASSWORD | PROTOCOL_41 | SECURE_CONNECTION | PLUGIN_AUTH;
    let mut response = flags.to_le_bytes().to_vec();
    response.extend_from_slice(&(MAX_PACKET as u32).to_le_bytes());
    response.push(UTF8MB4);
    response.extend_from_slice(&[0; 23]);
    response.extend_from_slice(username.as_bytes());
    response.extend_from_slice(&[0, 0]);
    response.extend_from_slice(UNKNOWN_PLUGIN);
    response.push(0);
    response
}

fn asked_plugin(packet: &[u8]) -> Option<&[u8]> {
    let [SWITCH_PLUGIN, rest @ ..] = packet else {
        return None;
    };
    rest.split(|byte| *byte == 0).next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_plugin_the_server_asks_for() {
        assert_eq!(asked_plugin(b"\xfeclient_ed25519\0abc"), Some(ED25519));
        assert_eq!(asked_plugin(b"\xff\x15\x04denied"), None);
        assert_eq!(asked_plugin(b""), None);
        assert!(is_mariadb(b"\x0a5.5.5-11.8.10-MariaDB\0rest"));
        assert!(!is_mariadb(b"\x0a8.4.0\0MariaDB"));
        assert!(!is_mariadb(b"\xffMariaDB"));
    }
}
