//! A loopback listener that never fails because a port is taken.

use std::net::{Ipv4Addr, TcpListener};

const TRIES: u16 = 10;

/// The wanted port, else the next ones, else any free port.
pub fn listen(wanted: u16) -> std::io::Result<TcpListener> {
    (wanted..=wanted.saturating_add(TRIES))
        .find_map(|port| TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok())
        .map_or_else(|| TcpListener::bind((Ipv4Addr::LOCALHOST, 0)), Ok)
}
