#[derive(Clone, Copy, serde::Serialize)]
pub struct Traffic {
    pub received: u64,
    pub sent: u64,
}

impl Traffic {
    pub fn since(self, baseline: Self) -> Self {
        Self {
            received: self.received.saturating_sub(baseline.received),
            sent: self.sent.saturating_sub(baseline.sent),
        }
    }
}

#[cfg(target_os = "linux")]
pub fn read() -> Option<Traffic> {
    use tangledlink_desktop::linux::INTERFACE;

    let directory = std::path::Path::new("/sys/class/net")
        .join(INTERFACE)
        .join("statistics");
    let counter = |file| {
        std::fs::read_to_string(directory.join(file))
            .ok()?
            .trim()
            .parse()
            .ok()
    };
    Some(Traffic {
        received: counter("rx_bytes")?,
        sent: counter("tx_bytes")?,
    })
}

#[cfg(windows)]
pub fn read() -> Option<Traffic> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        ConvertInterfaceAliasToLuid, GetIfEntry2, MIB_IF_ROW2,
    };

    let alias: Vec<u16> = "TangledLink".encode_utf16().chain([0]).collect();
    let mut row = MIB_IF_ROW2::default();
    // Both calls write to initialized storage; the alias is NUL-terminated.
    if unsafe { ConvertInterfaceAliasToLuid(alias.as_ptr(), &mut row.InterfaceLuid) } != 0
        || unsafe { GetIfEntry2(&mut row) } != 0
    {
        return None;
    }

    Some(Traffic {
        received: row.InOctets,
        sent: row.OutOctets,
    })
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn read() -> Option<Traffic> {
    None
}
