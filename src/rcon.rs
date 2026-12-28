use crate::Result;
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

struct Connection {
    stream: TcpStream,
    deadline: Instant,
}

impl Connection {
    fn connect(address: SocketAddr, password: &str, timeout: Duration) -> Result<Self> {
        let stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        let mut connection = Self {
            stream,
            deadline: Instant::now() + timeout,
        };
        connection.send(1, 3, password)?;
        for _ in 0..4 {
            let (id, kind, _) = connection.receive()?;
            if id == -1 {
                return Err("RCON authentication rejected".into());
            }
            if id == 1 && kind == 2 {
                return Ok(connection);
            }
        }
        Err("RCON authentication response missing".into())
    }

    fn send(&mut self, id: i32, kind: i32, body: &str) -> Result<()> {
        if body.len() > 4096 || body.contains('\0') {
            return Err("invalid RCON request".into());
        }
        let mut bytes = Vec::with_capacity(body.len() + 14);
        bytes.extend_from_slice(&(body.len() as i32 + 10).to_le_bytes());
        bytes.extend_from_slice(&id.to_le_bytes());
        bytes.extend_from_slice(&kind.to_le_bytes());
        bytes.extend_from_slice(body.as_bytes());
        bytes.extend_from_slice(&[0, 0]);
        self.stream.write_all(&bytes)?;
        Ok(())
    }

    fn read_exact(&mut self, mut bytes: &mut [u8]) -> Result<()> {
        while !bytes.is_empty() {
            let remaining = self
                .deadline
                .checked_duration_since(Instant::now())
                .ok_or("RCON response timed out")?;
            self.stream.set_read_timeout(Some(remaining))?;
            let count = self.stream.read(bytes)?;
            if count == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            bytes = &mut bytes[count..];
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<(i32, i32, String)> {
        let mut size = [0; 4];
        self.read_exact(&mut size)?;
        let size = i32::from_le_bytes(size);
        if !(10..=1024 * 1024).contains(&size) {
            return Err("invalid RCON packet size".into());
        }
        let mut bytes = vec![0; size as usize];
        self.read_exact(&mut bytes)?;
        if bytes[bytes.len() - 2..] != [0, 0] {
            return Err("invalid RCON terminators".into());
        }
        let id = i32::from_le_bytes(bytes[..4].try_into()?);
        let kind = i32::from_le_bytes(bytes[4..8].try_into()?);
        Ok((
            id,
            kind,
            String::from_utf8(bytes[8..bytes.len() - 2].to_vec())?,
        ))
    }

    fn command(&mut self, command: &str) -> Result<String> {
        self.send(2, 2, command)?;
        let (id, kind, body) = self.receive()?;
        if id != 2 || kind != 0 {
            return Err("unexpected RCON response".into());
        }
        // ASA ignores empty commands and can discard back-to-back requests.
        // Wait for the first reply, then use a harmless player query as the
        // ordered end marker. Retain any remaining packets from the first reply.
        self.send(3, 2, "ListPlayers")?;
        let mut result = body;
        for _ in 0..64 {
            let (id, kind, body) = self.receive()?;
            if id == 3 {
                return Ok(result);
            }
            if id != 2 || kind != 0 {
                return Err("unexpected RCON response".into());
            }
            if result.len() + body.len() > 1024 * 1024 {
                return Err("RCON response too large".into());
            }
            result.push_str(&body);
        }
        Err("too many RCON response packets".into())
    }
}

fn address(port: u16) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, port).into()
}

pub fn command(port: u16, password: &str, command: &str) -> Result<String> {
    let timeout = if command == "SaveWorld" { 60 } else { 4 };
    Connection::connect(address(port), password, Duration::from_secs(timeout))?.command(command)
}

pub fn exit(port: u16, password: &str) -> Result<()> {
    // The server may close the socket instead of acknowledging DoExit.
    Connection::connect(address(port), password, Duration::from_secs(4))?.send(2, 2, "DoExit")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};

    #[test]
    fn authenticates_and_collects_fragmented_responses() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut server = Connection {
                stream,
                deadline: Instant::now() + Duration::from_secs(4),
            };
            assert_eq!(server.receive().unwrap(), (1, 3, "example".into()));
            server.send(1, 0, "").unwrap();
            server.send(1, 2, "").unwrap();
            assert_eq!(server.receive().unwrap(), (2, 2, "ListPlayers".into()));
            server.send(2, 0, "0. Alice, id1\n").unwrap();
            assert_eq!(server.receive().unwrap(), (3, 2, "ListPlayers".into()));
            server.send(2, 0, "1. Bob, id2\n").unwrap();
            server.send(3, 0, "").unwrap();
        });
        let reply = Connection::connect(address, "example", Duration::from_secs(4))
            .unwrap()
            .command("ListPlayers")
            .unwrap();
        assert_eq!(reply, "0. Alice, id1\n1. Bob, id2\n");
        server.join().unwrap();
    }

    #[test]
    fn rejects_authentication_failure() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut server = Connection {
                stream,
                deadline: Instant::now() + Duration::from_secs(4),
            };
            server.receive().unwrap();
            server.send(-1, 2, "").unwrap();
        });
        assert!(Connection::connect(address, "example", Duration::from_secs(4)).is_err());
        server.join().unwrap();
    }

    #[test]
    fn rejects_oversize_packet_before_allocating_body() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(&i32::MAX.to_le_bytes()).unwrap();
        });
        assert!(Connection::connect(address, "example", Duration::from_secs(4)).is_err());
        server.join().unwrap();
    }
}
