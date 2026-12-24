//! Wake-on-LAN (WoL) magic packets and optional TCP reachability checks before
//! launching an app that depends on a sleeping machine on the LAN (such as a
//! Jellyfin or Moonlight host PC).

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use tokio::net::{TcpStream, UdpSocket};
use tokio::time::{sleep, Instant};
use tracing::{debug, info, warn};

/// Default time to wait for `wake_url` to become reachable after sending WoL.
pub const DEFAULT_TIMEOUT_SECS: u64 = 45;
const PROBE_TIMEOUT: Duration = Duration::from_millis(1500);
const POLL_INTERVAL: Duration = Duration::from_secs(1);
const RESEND_INTERVAL: Duration = Duration::from_secs(5);

/// Parses a MAC address such as `04:7C:16:7C:AE:7C` or `04-7c-16-7c-ae-7c`.
pub fn parse_mac(text: &str) -> Result<[u8; 6]> {
    let trimmed = text.trim();
    let sep = if trimmed.contains(':') {
        ':'
    } else if trimmed.contains('-') {
        '-'
    } else {
        bail!("MAC address {text:?} must look like 04:7C:16:7C:AE:7C");
    };
    let parts: Vec<&str> = trimmed.split(sep).collect();
    if parts.len() != 6 || parts.iter().any(|p| p.len() != 2) {
        bail!("MAC address {text:?} must have six two-digit hex pairs");
    }
    let mut mac = [0u8; 6];
    for (slot, part) in mac.iter_mut().zip(parts) {
        *slot = u8::from_str_radix(part, 16)
            .with_context(|| format!("invalid hex byte {part:?} in MAC address {text:?}"))?;
    }
    Ok(mac)
}

/// Builds a 102-byte Wake-on-LAN magic packet: 6x `0xFF` followed by 16 copies of the MAC.
pub fn magic_packet(mac: [u8; 6]) -> [u8; 102] {
    let mut pkt = [0xFFu8; 102];
    for chunk in pkt[6..].chunks_exact_mut(6) {
        chunk.copy_from_slice(&mac);
    }
    pkt
}

/// Extracts `(host, port)` from `http://host[:port][/...]`, `https://host[:port][/...]`,
/// or `host:port`.
pub fn parse_target(url: &str) -> Result<(String, u16)> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        bail!("wake_url must not be empty");
    }
    let (default_port, rest) = if let Some(rest) = trimmed.strip_prefix("http://") {
        (Some(80u16), rest)
    } else if let Some(rest) = trimmed.strip_prefix("https://") {
        (Some(443u16), rest)
    } else {
        (None, trimmed)
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    if host_port.is_empty() {
        bail!("wake_url {url:?} has no host");
    }

    let (host, port) = if let Some(bracketed) = host_port.strip_prefix('[') {
        let (h, after) = bracketed.split_once(']').with_context(|| format!("unclosed IPv6 host in {url:?}"))?;
        let p = match after.strip_prefix(':') {
            Some(p) => p.parse::<u16>().with_context(|| format!("invalid port in {url:?}"))?,
            None => default_port.with_context(|| format!("wake_url {url:?} needs a port"))?,
        };
        (h.to_string(), p)
    } else if let Some((h, p)) = host_port.rsplit_once(':') {
        let port = p.parse::<u16>().with_context(|| format!("invalid port in {url:?}"))?;
        (h.to_string(), port)
    } else {
        let port = default_port.with_context(|| format!("wake_url {url:?} needs a port (e.g. host:8096)"))?;
        (host_port.to_string(), port)
    };

    if host.is_empty() || port == 0 {
        bail!("wake_url {url:?} must have a valid host and port");
    }
    Ok((host, port))
}

/// Broadcasts a Wake-on-LAN magic packet over UDP port 9 on the local network.
pub async fn send_wol(mac: [u8; 6]) -> Result<()> {
    let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))
        .await
        .context("binding UDP socket for Wake-on-LAN")?;
    socket.set_broadcast(true).context("enabling UDP broadcast for Wake-on-LAN")?;
    let packet = magic_packet(mac);
    let target = SocketAddrV4::new(Ipv4Addr::BROADCAST, 9);
    socket.send_to(&packet, target).await.context("sending Wake-on-LAN packet")?;
    Ok(())
}

async fn is_reachable(host: &str, port: u16) -> bool {
    tokio::time::timeout(PROBE_TIMEOUT, TcpStream::connect((host, port))).await.is_ok_and(|res| res.is_ok())
}

/// Wakes `mac_str` and, if `url` is configured, waits until its TCP endpoint answers.
/// If `url` is already reachable, returns immediately without sending a packet.
pub async fn ensure_awake(app_id: &str, mac_str: &str, url: Option<&str>, timeout_secs: u64) -> Result<()> {
    let mac = parse_mac(mac_str)?;
    let target = match url {
        Some(u) => Some(parse_target(u)?),
        None => None,
    };

    if let Some((ref host, port)) = target {
        if is_reachable(host, port).await {
            debug!(app = %app_id, host = %host, port, "wake target already reachable");
            return Ok(());
        }
    }

    info!(app = %app_id, mac = %mac_str, "sending Wake-on-LAN packet");
    send_wol(mac).await?;

    let Some((host, port)) = target else {
        return Ok(());
    };

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut last_send = Instant::now();
    loop {
        if is_reachable(&host, port).await {
            info!(app = %app_id, host = %host, port, "wake target is ready");
            return Ok(());
        }
        if Instant::now() >= deadline {
            bail!("timed out waiting for {host}:{port} after {timeout_secs}s");
        }
        if last_send.elapsed() >= RESEND_INTERVAL {
            if let Err(err) = send_wol(mac).await {
                warn!(app = %app_id, "re-sending Wake-on-LAN packet: {err:#}");
            }
            last_send = Instant::now();
        }
        sleep(POLL_INTERVAL).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn parses_valid_and_rejects_invalid_macs() {
        assert_eq!(parse_mac("04:7C:16:7C:AE:7C").unwrap(), [0x04, 0x7C, 0x16, 0x7C, 0xAE, 0x7C]);
        assert_eq!(parse_mac("04-7c-16-7c-ae-7c").unwrap(), [0x04, 0x7C, 0x16, 0x7C, 0xAE, 0x7C]);
        assert!(parse_mac("04:7C:16:7C:AE").is_err());
        assert!(parse_mac("04:7C:16:7C:AE:ZZ").is_err());
        assert!(parse_mac("not-a-mac").is_err());
    }

    #[test]
    fn magic_packet_has_header_and_sixteen_copies() {
        let mac = [0x04, 0x7C, 0x16, 0x7C, 0xAE, 0x7C];
        let pkt = magic_packet(mac);
        assert_eq!(&pkt[..6], &[0xFF; 6]);
        for i in 0..16 {
            assert_eq!(&pkt[6 + i * 6..6 + (i + 1) * 6], &mac);
        }
    }

    #[test]
    fn parses_targets() {
        assert_eq!(parse_target("http://makine.lan:8096").unwrap(), ("makine.lan".into(), 8096));
        assert_eq!(parse_target("http://makine.lan:8096/health").unwrap(), ("makine.lan".into(), 8096));
        assert_eq!(parse_target("http://makine.lan").unwrap(), ("makine.lan".into(), 80));
        assert_eq!(parse_target("https://makine.lan/api").unwrap(), ("makine.lan".into(), 443));
        assert_eq!(parse_target("192.168.1.5:47989").unwrap(), ("192.168.1.5".into(), 47989));
        assert_eq!(parse_target("[::1]:8096").unwrap(), ("::1".into(), 8096));
        assert!(parse_target("makine.lan").is_err());
        assert!(parse_target("").is_err());
    }

    #[tokio::test]
    async fn ensure_awake_fast_path_when_already_listening() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}");
        ensure_awake("jellyfin", "04:7C:16:7C:AE:7C", Some(&url), 2).await.unwrap();
    }
}
