//! The Zima Link connection: version handshake, pairing (SPAKE2 on a 6-digit code), then a Noise session.
//!
//! Every connection starts in the clear with
//!   initiator -> `ZLNK` | lowest version (u16) | highest version (u16) | mode (u8: 0 known, 1 pairing)
//!   responder -> `ZLNK` | chosen version (u16, 0 = none in common)
//! In pairing mode both sides then run SPAKE2 on the code; its shared key goes into the Noise prologue, so a wrong
//! code makes the Noise handshake fail (one guess per connection, nothing an eavesdropper can test offline).
//! Then `Noise_XX_25519_ChaChaPoly_BLAKE2s` authenticates both devices by their lifelong static keys: no
//! certificates, so nothing can expire. Frames are a u32 big-endian length and the bytes.
//!
//! Inside the session each message is one Noise frame: tag 1 = JSON, tag 2 = a file chunk.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::Value;
use snow::{Builder, TransportState};
use spake2::{Ed25519Group, Identity as SpakeId, Password, Spake2};

pub const MAGIC: &[u8; 4] = b"ZLNK";
/// The protocol version this build speaks best. Every older version stays supported (see docs/ZIMA-LINK.md).
pub const VERSION: u16 = 1;
/// The oldest version this build still speaks. Never raised.
pub const MIN_VERSION: u16 = 1;
pub const NOISE_PARAMS: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
/// Largest Noise message is 65535 bytes, 16 of them the tag.
pub const MAX_PLAIN: usize = 65535 - 16;
/// Room for the tag byte in a file chunk.
pub const CHUNK: usize = MAX_PLAIN - 1;
const MAX_CLEAR_FRAME: usize = 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Known = 0,
    Pairing = 1,
}

pub enum Msg {
    Json(Value),
    Chunk(Vec<u8>),
}

fn err(msg: impl Into<String>) -> io::Error {
    io::Error::other(msg.into())
}

fn write_frame(s: &mut TcpStream, data: &[u8]) -> io::Result<()> {
    s.write_all(&(data.len() as u32).to_be_bytes())?;
    s.write_all(data)
}

fn read_frame(s: &mut TcpStream, max: usize) -> io::Result<Vec<u8>> {
    let mut len = [0u8; 4];
    s.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > max {
        return Err(err("frame too large"));
    }
    let mut buf = vec![0u8; len];
    s.read_exact(&mut buf)?;
    Ok(buf)
}

/// The version both sides speak, or None.
pub fn choose_version(their_min: u16, their_max: u16) -> Option<u16> {
    let v = their_max.min(VERSION);
    (v >= their_min && v >= MIN_VERSION).then_some(v)
}

fn prologue(version: u16, mode: Mode, pairing_key: Option<&[u8]>) -> Vec<u8> {
    let mut p = b"zima-link".to_vec();
    p.extend_from_slice(&version.to_be_bytes());
    p.push(mode as u8);
    if let Some(k) = pairing_key {
        p.extend_from_slice(k);
    }
    p
}

const SPAKE_A: &[u8] = b"zima-link initiator";
const SPAKE_B: &[u8] = b"zima-link responder";

/// An authenticated, encrypted connection to another device.
pub struct Session {
    stream: TcpStream,
    noise: TransportState,
    pub version: u16,
    pub mode: Mode,
    /// The other device's static public key, as proven by the handshake.
    pub remote_key: [u8; 32],
    pub peer: Option<SocketAddr>,
}

impl Session {
    /// How long a read or a write may wait before the connection counts as lost.
    pub fn set_timeout(&self, t: Duration) -> io::Result<()> {
        self.stream.set_read_timeout(Some(t))?;
        self.stream.set_write_timeout(Some(t))
    }

    fn send_raw(&mut self, plain: &[u8]) -> io::Result<()> {
        if plain.len() > MAX_PLAIN {
            return Err(err("message too large"));
        }
        let mut buf = vec![0u8; plain.len() + 16];
        let n = self.noise.write_message(plain, &mut buf).map_err(|e| err(e.to_string()))?;
        write_frame(&mut self.stream, &buf[..n])
    }

    pub fn send_json(&mut self, value: &Value) -> io::Result<()> {
        let mut plain = vec![1u8];
        plain.extend(serde_json::to_vec(value).map_err(|e| err(e.to_string()))?);
        self.send_raw(&plain)
    }

    pub fn send_chunk(&mut self, data: &[u8]) -> io::Result<()> {
        let mut plain = Vec::with_capacity(data.len() + 1);
        plain.push(2u8);
        plain.extend_from_slice(data);
        self.send_raw(&plain)
    }

    pub fn recv(&mut self) -> io::Result<Msg> {
        let frame = read_frame(&mut self.stream, 65535)?;
        let mut plain = vec![0u8; frame.len()];
        let n = self.noise.read_message(&frame, &mut plain).map_err(|e| err(e.to_string()))?;
        plain.truncate(n);
        match plain.first() {
            Some(1) => serde_json::from_slice(&plain[1..]).map(Msg::Json).map_err(|e| err(e.to_string())),
            Some(2) => {
                plain.remove(0);
                Ok(Msg::Chunk(plain))
            }
            _ => Err(err("unknown message")),
        }
    }

    /// The next JSON message (a chunk here is a protocol error).
    pub fn recv_json(&mut self) -> io::Result<Value> {
        match self.recv()? {
            Msg::Json(v) => Ok(v),
            Msg::Chunk(_) => Err(err("unexpected file data")),
        }
    }
}

fn noise_finish(stream: TcpStream, hs: snow::HandshakeState, version: u16, mode: Mode) -> io::Result<Session> {
    let remote = hs.get_remote_static().ok_or_else(|| err("no remote key"))?;
    let remote_key: [u8; 32] = remote.try_into().map_err(|_| err("bad remote key"))?;
    let noise = hs.into_transport_mode().map_err(|e| err(e.to_string()))?;
    let peer = stream.peer_addr().ok();
    Ok(Session { stream, noise, version, mode, remote_key, peer })
}

/// Connect to a device. `code` is required in pairing mode.
pub fn connect(addr: SocketAddr, private_key: &[u8; 32], mode: Mode, code: Option<&str>) -> io::Result<Session> {
    connect_within(Duration::from_secs(5), addr, private_key, mode, code)
}

pub fn connect_within(patience: Duration, addr: SocketAddr, private_key: &[u8; 32], mode: Mode, code: Option<&str>) -> io::Result<Session> {
    // People read this: no "os error 111".
    let mut s = TcpStream::connect_timeout(&addr, patience)
        .map_err(|_| err("No answer. Check that Zima is open on the other device and that both are on the same Wi-Fi, or the computer on the phone's hotspot."))?;
    s.set_read_timeout(Some(TIMEOUT))?;
    s.set_nodelay(true)?;
    let mut hello = MAGIC.to_vec();
    hello.extend_from_slice(&MIN_VERSION.to_be_bytes());
    hello.extend_from_slice(&VERSION.to_be_bytes());
    hello.push(mode as u8);
    write_frame(&mut s, &hello)?;
    let reply = read_frame(&mut s, MAX_CLEAR_FRAME)?;
    if reply.len() != 6 || &reply[..4] != MAGIC {
        return Err(err("not a Zima Link device"));
    }
    let version = u16::from_be_bytes([reply[4], reply[5]]);
    if version == 0 {
        return Err(err("no protocol version in common"));
    }
    let key = if mode == Mode::Pairing {
        let code = code.ok_or_else(|| err("a pairing code is needed"))?;
        let (spake, msg) = Spake2::<Ed25519Group>::start_a(&Password::new(code.as_bytes()), &SpakeId::new(SPAKE_A), &SpakeId::new(SPAKE_B));
        write_frame(&mut s, &msg)?;
        let theirs = read_frame(&mut s, MAX_CLEAR_FRAME)?;
        Some(spake.finish(&theirs).map_err(|e| err(format!("pairing failed: {e:?}")))?)
    } else {
        None
    };
    let pro = prologue(version, mode, key.as_deref());
    let mut hs = Builder::new(NOISE_PARAMS.parse().unwrap())
        .local_private_key(private_key)
        .and_then(|b| b.prologue(&pro))
        .and_then(|b| b.build_initiator())
        .map_err(|e| err(e.to_string()))?;
    let mut buf = vec![0u8; 65535];
    let n = hs.write_message(&[], &mut buf).map_err(|e| err(e.to_string()))?;
    write_frame(&mut s, &buf[..n])?;
    let m2 = read_frame(&mut s, 65535)?;
    hs.read_message(&m2, &mut buf).map_err(|_| err(if mode == Mode::Pairing { "wrong pairing code" } else { "handshake failed" }))?;
    let n = hs.write_message(&[], &mut buf).map_err(|e| err(e.to_string()))?;
    write_frame(&mut s, &buf[..n])?;
    noise_finish(s, hs, version, mode)
}

/// Answer an incoming connection. `pairing_code` gives the code shown on this device, if one is shown now.
pub fn accept(mut s: TcpStream, private_key: &[u8; 32], pairing_code: impl Fn() -> Option<String>) -> io::Result<Session> {
    s.set_read_timeout(Some(TIMEOUT))?;
    s.set_nodelay(true)?;
    let hello = read_frame(&mut s, MAX_CLEAR_FRAME)?;
    if hello.len() != 9 || &hello[..4] != MAGIC {
        return Err(err("not a Zima Link device"));
    }
    let their_min = u16::from_be_bytes([hello[4], hello[5]]);
    let their_max = u16::from_be_bytes([hello[6], hello[7]]);
    let mode = match hello[8] {
        0 => Mode::Known,
        1 => Mode::Pairing,
        _ => return Err(err("unknown mode")),
    };
    let version = choose_version(their_min, their_max);
    let mut reply = MAGIC.to_vec();
    reply.extend_from_slice(&version.unwrap_or(0).to_be_bytes());
    write_frame(&mut s, &reply)?;
    let version = version.ok_or_else(|| err("no protocol version in common"))?;
    let key = if mode == Mode::Pairing {
        let code = pairing_code().ok_or_else(|| err("this device is not showing a pairing code"))?;
        let theirs = read_frame(&mut s, MAX_CLEAR_FRAME)?;
        let (spake, msg) = Spake2::<Ed25519Group>::start_b(&Password::new(code.as_bytes()), &SpakeId::new(SPAKE_A), &SpakeId::new(SPAKE_B));
        write_frame(&mut s, &msg)?;
        Some(spake.finish(&theirs).map_err(|e| err(format!("pairing failed: {e:?}")))?)
    } else {
        None
    };
    let pro = prologue(version, mode, key.as_deref());
    let mut hs = Builder::new(NOISE_PARAMS.parse().unwrap())
        .local_private_key(private_key)
        .and_then(|b| b.prologue(&pro))
        .and_then(|b| b.build_responder())
        .map_err(|e| err(e.to_string()))?;
    let mut buf = vec![0u8; 65535];
    let m1 = read_frame(&mut s, 65535)?;
    hs.read_message(&m1, &mut buf).map_err(|e| err(e.to_string()))?;
    let n = hs.write_message(&[], &mut buf).map_err(|e| err(e.to_string()))?;
    write_frame(&mut s, &buf[..n])?;
    let m3 = read_frame(&mut s, 65535)?;
    hs.read_message(&m3, &mut buf).map_err(|_| err(if mode == Mode::Pairing { "wrong pairing code" } else { "handshake failed" }))?;
    noise_finish(s, hs, version, mode)
}

/// A new lifelong static key pair: (private, public).
pub fn generate_keypair() -> ([u8; 32], [u8; 32]) {
    let kp = Builder::new(NOISE_PARAMS.parse().unwrap()).generate_keypair().expect("key generation");
    (kp.private.try_into().expect("32-byte key"), kp.public.try_into().expect("32-byte key"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_negotiated_and_old_ones_kept() {
        assert_eq!(choose_version(1, 1), Some(1));
        // A newer device that also speaks 1 gets 1.
        assert_eq!(choose_version(1, 7), Some(1));
        // A device whose oldest version is newer than ours: nothing in common.
        assert_eq!(choose_version(2, 7), None);
    }
}
