use crate::runtime::security::{Capability, CapabilitySet, PermissionDenied};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};

#[derive(Debug)]
pub enum NetworkError {
    Permission(PermissionDenied),
    Io(std::io::Error),
    Address(String),
}

impl From<PermissionDenied> for NetworkError {
    fn from(error: PermissionDenied) -> Self {
        Self::Permission(error)
    }
}

impl From<std::io::Error> for NetworkError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

pub struct TcpEndpoint {
    stream: TcpStream,
}

impl TcpEndpoint {
    pub fn read_until(
        &mut self,
        terminator: &[u8],
        maximum: usize,
    ) -> Result<Vec<u8>, NetworkError> {
        let mut data = Vec::new();
        let mut buffer = [0u8; 1024];
        while data.len() < maximum {
            let read = self.stream.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            let remaining = maximum.saturating_sub(data.len());
            data.extend_from_slice(&buffer[..read.min(remaining)]);
            if data
                .windows(terminator.len())
                .any(|window| window == terminator)
            {
                break;
            }
        }
        if data.len() >= maximum {
            return Err(NetworkError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "network read exceeded maximum size",
            )));
        }
        Ok(data)
    }
    pub fn connect(capabilities: &CapabilitySet, address: &str) -> Result<Self, NetworkError> {
        crate::runtime::security::require(capabilities, Capability::Network)?;
        let stream = TcpStream::connect(address)?;
        Ok(Self { stream })
    }

    pub fn send(&mut self, bytes: &[u8]) -> Result<(), NetworkError> {
        self.stream.write_all(bytes)?;
        self.stream.flush()?;
        Ok(())
    }

    pub fn receive(&mut self, buffer: &mut [u8]) -> Result<usize, NetworkError> {
        Ok(self.stream.read(buffer)?)
    }

    pub fn set_read_timeout(
        &mut self,
        timeout: Option<std::time::Duration>,
    ) -> Result<(), NetworkError> {
        self.stream.set_read_timeout(timeout)?;
        Ok(())
    }
}

pub struct TcpServer {
    listener: TcpListener,
}

impl TcpServer {
    pub fn bind(capabilities: &CapabilitySet, address: &str) -> Result<Self, NetworkError> {
        crate::runtime::security::require(capabilities, Capability::Network)?;
        let addresses: Vec<_> = address
            .to_socket_addrs()
            .map_err(|error| NetworkError::Address(error.to_string()))?
            .collect();
        let listener = if let Some(address) = addresses.first() {
            TcpListener::bind(address)?
        } else {
            return Err(NetworkError::Address(
                "address resolved to no endpoints".to_string(),
            ));
        };
        Ok(Self { listener })
    }

    pub fn accept(&mut self) -> Result<TcpEndpoint, NetworkError> {
        let (stream, _) = self.listener.accept()?;
        Ok(TcpEndpoint { stream })
    }

    pub fn local_address(&self) -> Result<std::net::SocketAddr, NetworkError> {
        Ok(self.listener.local_addr()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network_capabilities() -> CapabilitySet {
        CapabilitySet::none().grant(Capability::Network)
    }

    #[test]
    fn tcp_loopback_sends_and_receives() {
        let capabilities = network_capabilities();
        let mut server = TcpServer::bind(&capabilities, "127.0.0.1:0").unwrap();
        let address = server.local_address().unwrap();
        let task = std::thread::spawn(move || {
            let mut endpoint = server.accept().unwrap();
            let mut buffer = [0u8; 16];
            let read = endpoint.receive(&mut buffer).unwrap();
            endpoint.send(&buffer[..read]).unwrap();
        });
        let mut client = TcpEndpoint::connect(&capabilities, &address.to_string()).unwrap();
        client.send(b"hello").unwrap();
        let mut buffer = [0u8; 16];
        assert_eq!(client.receive(&mut buffer).unwrap(), 5);
        assert_eq!(&buffer[..5], b"hello");
        task.join().unwrap();
    }

    #[test]
    fn tcp_requires_network_capability() {
        let denied = TcpServer::bind(&CapabilitySet::none(), "127.0.0.1:0");
        assert!(matches!(denied, Err(NetworkError::Permission(_))));
    }
}
