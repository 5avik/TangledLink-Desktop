use std::{
    net::{TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_millis(2200);

pub fn measure(address: &str, port: u16) -> Option<u64> {
    let addresses = (address, port).to_socket_addrs().ok()?;
    let deadline = Instant::now() + TIMEOUT;
    for endpoint in addresses {
        let start = Instant::now();
        let remaining = deadline.checked_duration_since(start)?;
        if TcpStream::connect_timeout(&endpoint, remaining).is_ok() {
            return Some((start.elapsed().as_millis() as u64).max(1));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn measures_a_tcp_handshake() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        assert!(measure("127.0.0.1", listener.local_addr().unwrap().port()).is_some());
    }
}

#[cfg(any(windows, target_os = "linux"))]
pub fn measure_through_profiles(
    core: &std::path::Path,
    profiles: &[serde_json::Value],
) -> Result<Vec<Option<u64>>, &'static str> {
    use serde_json::json;
    use std::{
        io::Write,
        net::TcpListener,
        process::{Command, Stdio},
    };

    let mut results = Vec::with_capacity(profiles.len());
    for batch in profiles.chunks(6) {
        let listeners: Vec<_> = batch
            .iter()
            .map(|_| TcpListener::bind(("127.0.0.1", 0)))
            .collect::<Result<_, _>>()
            .map_err(|_| "Не удалось открыть локальные порты для замера")?;
        let addresses: Vec<_> = listeners
            .iter()
            .map(TcpListener::local_addr)
            .collect::<Result<_, _>>()
            .map_err(|_| "Не удалось открыть локальные порты для замера")?;
        let mut inbounds = Vec::new();
        let mut outbounds = Vec::new();
        let mut rules = Vec::new();
        for (index, (address, profile)) in addresses.iter().zip(batch).enumerate() {
            let input = format!("probe-in-{index}");
            let output = format!("probe-out-{index}");
            inbounds.push(
                json!({"tag":input,"listen":"127.0.0.1","port":address.port(),
                "protocol":"socks","settings":{"auth":"noauth","udp":false}}),
            );
            let mut profile = profile.clone();
            profile["tag"] = json!(output);
            outbounds.push(profile);
            rules.push(json!({"inboundTag":[input],"outboundTag":output}));
        }
        let config = json!({"log":{"loglevel":"none"},"inbounds":inbounds,"outbounds":outbounds,"routing":{"rules":rules}});
        let mut command = Command::new(core);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        drop(listeners);
        let mut child = ProbeProcess(
            command
                .args(["run", "-c", "stdin:", "-format", "json"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| "Не удалось запустить Xray для замера")?,
        );
        child
            .0
            .stdin
            .take()
            .ok_or("Не удалось передать настройки Xray")?
            .write_all(config.to_string().as_bytes())
            .map_err(|_| "Не удалось передать настройки Xray")?;
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if child
                .0
                .try_wait()
                .map_err(|_| "Не удалось проверить запуск Xray")?
                .is_some()
                || Instant::now() >= deadline
            {
                return Err("Не удалось запустить Xray для замера");
            }
            if addresses.iter().all(|address| {
                TcpStream::connect_timeout(address, Duration::from_millis(50)).is_ok()
            }) {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        std::thread::scope(|scope| {
            let probes: Vec<_> = addresses
                .into_iter()
                .map(|address| scope.spawn(move || measure_https(address)))
                .collect();
            results.extend(probes.into_iter().map(|probe| probe.join().unwrap_or(None)));
        });
    }
    Ok(results)
}

#[cfg(any(windows, target_os = "linux"))]
struct ProbeProcess(std::process::Child);

#[cfg(any(windows, target_os = "linux"))]
impl Drop for ProbeProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn measure_https(address: std::net::SocketAddr) -> Option<u64> {
    let proxy = ureq::Proxy::new(&format!("socks5h://{address}")).ok()?;
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .proxy(Some(proxy))
            .https_only(true)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(5)))
            .build(),
    );
    let start = Instant::now();
    let response = agent
        .get("https://www.gstatic.com/generate_204")
        .call()
        .ok()?;
    (response.status().as_u16() == 204).then(|| (start.elapsed().as_millis() as u64).max(1))
}
