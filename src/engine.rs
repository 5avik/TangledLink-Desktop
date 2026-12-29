use crate::{vpn::Options, windows_config};
use serde_json::Value;
use std::{
    io::{self, Read, Write},
    net::{IpAddr, ToSocketAddrs},
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    System::Console::{
        AllocConsole, CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent, GetConsoleProcessList,
        GetConsoleWindow,
    },
    UI::WindowsAndMessaging::{SW_HIDE, ShowWindow},
};

const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

pub struct Tunnel {
    child: Child,
}

impl Tunnel {
    pub fn start(executable: &Path, outbound: Value) -> Result<Self, &'static str> {
        Self::start_configured(
            executable,
            outbound,
            1500,
            (true, false),
            &Options {
                ipv6: true,
                ..Default::default()
            },
            &[],
            None,
        )
    }

    pub fn start_configured(
        executable: &Path,
        mut outbound: Value,
        mtu: u16,
        (local, mux): (bool, bool),
        options: &Options,
        programs: &[String],
        assets: Option<&Path>,
    ) -> Result<Self, &'static str> {
        resolve_endpoint(&mut outbound)?;
        if options.proxy_only && std::net::TcpListener::bind(("127.0.0.1", 10808)).is_err() {
            return Err("Локальный порт SOCKS5 10808 уже занят.");
        }
        let mut console_process = 0;
        // An isolated console lets us signal the Xray group without killing the app.
        unsafe {
            if GetConsoleProcessList(&mut console_process, 1) == 0 {
                if AllocConsole() == 0 {
                    return Err("Cannot allocate a control console");
                }
                let window = GetConsoleWindow();
                if !window.is_null() {
                    ShowWindow(window, SW_HIDE);
                }
            }
        }
        let executable = executable
            .canonicalize()
            .map_err(|_| "Xray executable is missing")?;
        if !options.proxy_only && !executable.with_file_name("wintun.dll").is_file() {
            return Err(
                "Не найден wintun.dll рядом с xray.exe. Переустанови TangledLink или распакуй ZIP целиком.",
            );
        }
        let mut command = Command::new(&executable);
        if let Some(assets) = assets {
            command.env("XRAY_LOCATION_ASSET", assets);
        }
        let mut child = command
            .current_dir(executable.parent().ok_or("Invalid Xray path")?)
            .args(["run", "-c", "stdin:", "-format", "json"])
            .creation_flags(CREATE_NEW_PROCESS_GROUP)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| match error.kind() {
                io::ErrorKind::PermissionDenied => "Windows отказала Xray в доступе. Проверь права администратора и журнал защиты Windows.",
                _ => "Не удалось запустить xray.exe. Проверь установку TangledLink и журнал защиты Windows.",
            })?;
        let stdout = startup_output(child.stdout.take().unwrap());
        let stderr = startup_output(child.stderr.take().unwrap());
        let diagnostic = |fallback: &'static str| {
            let out = stdout.join().ok().flatten();
            let err = stderr.join().ok().flatten();
            err.or(out).unwrap_or(fallback)
        };
        let payload = windows_config(outbound, mtu, local, mux, options, programs).to_string();
        let written = child
            .stdin
            .take()
            .is_some_and(|mut stdin| stdin.write_all(payload.as_bytes()).is_ok());
        let mut tunnel = Self { child };
        if !written {
            let _ = tunnel.stop();
            return Err(diagnostic("Cannot send config to Xray"));
        }
        let timeout = Duration::from_secs(if options.proxy_only { 4 } else { 15 });
        let deadline = Instant::now() + timeout;
        loop {
            if !tunnel.running()? {
                return Err(diagnostic(if options.proxy_only {
                    "Xray не запустил SOCKS5"
                } else {
                    "Xray завершился до готовности адаптера Windows. Проверь права администратора и Wintun."
                }));
            }
            let ready = if options.proxy_only {
                std::net::TcpStream::connect_timeout(
                    &([127, 0, 0, 1], 10808).into(),
                    Duration::from_millis(75),
                )
                .is_ok()
            } else {
                tunnel_adapter_ready()
            };
            if ready {
                return Ok(tunnel);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                let _ = tunnel.stop();
                return Err(diagnostic(if options.proxy_only {
                    "SOCKS5 не ответил"
                } else {
                    "За 15 секунд не удалось открыть UDP-сокет на адресе адаптера 172.30.254.1. Проверь Wintun и другие VPN."
                }));
            }
            thread::sleep(remaining.min(Duration::from_millis(200)));
        }
    }

    pub fn running(&mut self) -> Result<bool, &'static str> {
        self.child
            .try_wait()
            .map(|state| state.is_none())
            .map_err(|_| "Cannot inspect Xray process")
    }

    pub fn stop(&mut self) -> Result<(), &'static str> {
        if !self.running()? {
            return Ok(());
        }
        let sent = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, self.child.id()) };
        if sent != 0 {
            let deadline = Instant::now() + Duration::from_secs(6);
            while Instant::now() < deadline {
                if !self.running()? {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
        self.child.kill().map_err(|_| "Cannot stop Xray")?;
        self.child.wait().map_err(|_| "Cannot reap Xray")?;
        Err("Xray required a forced stop. Verify Windows network settings.")
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn startup_output(
    mut stream: impl Read + Send + 'static,
) -> thread::JoinHandle<Option<&'static str>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stream.by_ref().take(32768).read_to_end(&mut bytes);
        let reason = crate::startup_diagnostics::classify(&bytes);
        drop(bytes);
        let _ = io::copy(&mut stream, &mut io::sink());
        reason
    })
}

fn tunnel_adapter_ready() -> bool {
    // Xray reports readiness through the OS adapter after assigning the configured address.
    std::net::UdpSocket::bind(("172.30.254.1", 0)).is_ok()
}

fn resolve_endpoint(outbound: &mut Value) -> Result<(), &'static str> {
    let server = &mut outbound["settings"];
    let host = server["address"]
        .as_str()
        .ok_or("Missing VPN server address")?;
    if host.parse::<IpAddr>().is_ok() {
        return Ok(());
    }
    let port = server["port"]
        .as_u64()
        .and_then(|port| u16::try_from(port).ok())
        .ok_or("Missing VPN server port")?;
    let addresses: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|_| "Cannot resolve VPN server before opening the tunnel")?
        .collect();
    let endpoint = addresses
        .iter()
        .find(|addr| addr.is_ipv4())
        .or_else(|| addresses.first())
        .ok_or("VPN server has no network address")?;
    server["address"] = serde_json::json!(endpoint.ip().to_string());
    Ok(())
}
