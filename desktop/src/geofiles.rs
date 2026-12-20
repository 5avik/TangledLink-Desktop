use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, UNIX_EPOCH},
};
#[cfg(windows)]
use tangledlink_desktop::geo;
#[cfg(target_os = "linux")]
use tangledlink_desktop::linux::geo;

fn core_path() -> Result<PathBuf, String> {
    #[cfg(target_os = "linux")]
    return Ok(tangledlink_desktop::linux::client_core());
    #[cfg(windows)]
    return super::windows_core_path().map_err(str::to_owned);
}

fn packaged_path() -> Result<PathBuf, String> {
    core_path()?
        .parent()
        .map(Path::to_owned)
        .ok_or_else(|| READ_ERROR.into())
}

#[cfg(windows)]
pub fn unpack(path: &Path) -> Result<Option<geo::Assets>, &'static str> {
    match File::open(path) {
        Ok(file) => geo::Assets::from_bundle(file, &std::env::temp_dir())
            .map(Some)
            .map_err(|_| READ_ERROR),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(READ_ERROR),
    }
}
use tauri::{AppHandle, Manager};

const SOURCES: [&str; 3] = [
    "Loyalsoldier/v2ray-rules-dat",
    "runetfreedom/russia-v2ray-rules-dat",
    "Chocolate4U/Iran-v2ray-rules",
];
const READ_ERROR: &str = "Не удалось открыть обновлённые геофайлы";
const WRITE_ERROR: &str = "Не удалось сохранить геофайлы";
const DOWNLOAD_ERROR: &str = "Не удалось загрузить геофайлы";
const INVALID_FILES: &str = "Xray не смог прочитать скачанные геофайлы";

pub fn bundle_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Папка настроек недоступна")?
        .join("geofiles.bundle"))
}

fn metadata(path: &Path) -> Option<(u64, Option<u64>)> {
    let file = fs::metadata(path).ok()?;
    Some((
        file.len(),
        file.modified()
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|d| d.as_secs()),
    ))
}

pub fn status(path: &Path) -> Result<Value, String> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let packaged = packaged_path()?;
            return Ok(json!({"custom": false, "files": geo::NAMES.map(|name| {
                let info = metadata(&packaged.join(name));
                json!({"size": info.map(|(size, _)| size), "modified": info.and_then(|(_, time)| time)})
            })}));
        }
        Err(_) => return Err(READ_ERROR.into()),
    };
    let sizes = geo::sizes(&mut file).map_err(|_| READ_ERROR)?;
    let metadata = file.metadata().map_err(|_| READ_ERROR)?;
    if metadata.len() != (8 + sizes.iter().sum::<usize>()) as u64 {
        return Err(READ_ERROR.into());
    }
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    Ok(
        json!({"custom": true, "files": sizes.map(|size| json!({"size": size, "modified": modified}))}),
    )
}

pub fn update(path: &Path, source: usize) -> Result<Value, String> {
    let source = SOURCES
        .get(source)
        .ok_or("Неизвестный источник геофайлов")?;
    let core = core_path()?;
    if !core.is_file() {
        return Err("Установи пакет TangledLink с ядром Xray".into());
    }
    let directory = path.parent().ok_or(WRITE_ERROR)?;
    fs::create_dir_all(directory).map_err(|_| WRITE_ERROR)?;
    let mut candidate = tempfile::NamedTempFile::new_in(directory).map_err(|_| WRITE_ERROR)?;
    candidate.write_all(&[0; 8]).map_err(|_| WRITE_ERROR)?;

    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(60)))
            .build(),
    );
    let mut sizes = [0u32; 2];
    for (name, size) in geo::NAMES.into_iter().zip(&mut sizes) {
        let url = format!("https://github.com/{source}/releases/latest/download/{name}");
        let mut response = agent.get(url).call().map_err(|_| DOWNLOAD_ERROR)?;
        let mut body = response
            .body_mut()
            .as_reader()
            .take((geo::MAX_FILE_SIZE + 1) as u64);
        let bytes = io::copy(&mut body, &mut candidate).map_err(|_| DOWNLOAD_ERROR)?;
        if bytes == 0 || bytes > geo::MAX_FILE_SIZE as u64 {
            return Err(INVALID_FILES.into());
        }
        *size = bytes as u32;
    }

    candidate.rewind().map_err(|_| WRITE_ERROR)?;
    for size in sizes {
        candidate
            .write_all(&size.to_le_bytes())
            .map_err(|_| WRITE_ERROR)?;
    }
    candidate.rewind().map_err(|_| WRITE_ERROR)?;
    let assets = geo::Assets::from_bundle(&mut candidate, directory).map_err(|_| WRITE_ERROR)?;
    validate(&core, assets.path())?;
    candidate.as_file().sync_all().map_err(|_| WRITE_ERROR)?;
    candidate.persist(path).map_err(|_| WRITE_ERROR)?;
    status(path)
}

fn validate(core: &Path, assets: &Path) -> Result<(), String> {
    // Loading both groups makes Xray decode both databases before they replace the current pair.
    let config = json!({
        "outbounds": [{"tag": "direct", "protocol": "freedom"}],
        "routing": {"rules": [
            {"ip": ["geoip:private"], "outboundTag": "direct"},
            {"domain": ["geosite:cn"], "outboundTag": "direct"}
        ]}
    });
    let mut command = Command::new(core);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .args(["run", "-test", "-c", "stdin:", "-format", "json"])
        .env("XRAY_LOCATION_ASSET", assets)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| INVALID_FILES)?;
    let written = child
        .stdin
        .take()
        .ok_or(INVALID_FILES)?
        .write_all(config.to_string().as_bytes());
    let result = child.wait().map_err(|_| INVALID_FILES)?;
    if written.is_err() || !result.success() {
        return Err(INVALID_FILES.into());
    }
    Ok(())
}

pub fn reset(path: &Path) -> Result<Value, String> {
    match fs::remove_file(path) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(_) => return Err(WRITE_ERROR.into()),
    }
    status(path)
}

pub fn groups(path: &Path, kind: &str) -> Result<Vec<String>, String> {
    let index = match kind {
        "geoip" => 0,
        "geosite" => 1,
        _ => return Err(READ_ERROR.into()),
    };
    let mut bytes = Vec::new();
    match File::open(path) {
        Ok(mut file) => {
            let sizes = geo::sizes(&mut file).map_err(|_| READ_ERROR)?;
            if file.metadata().map_err(|_| READ_ERROR)?.len()
                != (8 + sizes.iter().sum::<usize>()) as u64
            {
                return Err(READ_ERROR.into());
            }
            file.seek(io::SeekFrom::Current(
                sizes[..index].iter().sum::<usize>() as i64
            ))
            .map_err(|_| READ_ERROR)?;
            file.take(sizes[index] as u64)
                .read_to_end(&mut bytes)
                .map_err(|_| READ_ERROR)?;
            if bytes.len() != sizes[index] {
                return Err(READ_ERROR.into());
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            File::open(packaged_path()?.join(geo::NAMES[index]))
                .and_then(|file| {
                    file.take((geo::MAX_FILE_SIZE + 1) as u64)
                        .read_to_end(&mut bytes)
                })
                .map_err(|_| READ_ERROR)?;
            if bytes.len() > geo::MAX_FILE_SIZE {
                return Err(READ_ERROR.into());
            }
        }
        Err(_) => return Err(READ_ERROR.into()),
    }
    let mut codes = parse_groups(&bytes).ok_or(INVALID_FILES)?;
    if index == 0 {
        codes.retain(|code| {
            code.len() <= 24
                && code
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        });
    }
    Ok(codes)
}

// Both Xray databases use protobuf repeated field 1 for records and field 1 for each code.
fn parse_groups(mut bytes: &[u8]) -> Option<Vec<String>> {
    fn varint(bytes: &mut &[u8]) -> Option<u64> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = bytes.split_first()?;
            *bytes = rest;
            if shift == 63 && byte > 1 {
                return None;
            }
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(value);
            }
        }
        None
    }

    fn field<'a>(bytes: &mut &'a [u8]) -> Option<(u64, &'a [u8])> {
        let tag = varint(bytes)?;
        let size = match tag & 7 {
            0 => {
                varint(bytes)?;
                0
            }
            1 => 8,
            2 => usize::try_from(varint(bytes)?).ok()?,
            5 => 4,
            _ => return None,
        };
        let (value, rest) = bytes.split_at_checked(size)?;
        *bytes = rest;
        Some((tag, value))
    }

    let mut codes = std::collections::BTreeSet::new();
    while !bytes.is_empty() {
        let (tag, mut record) = field(&mut bytes)?;
        if tag != 10 {
            continue;
        }
        while !record.is_empty() {
            let (tag, value) = field(&mut record)?;
            if tag == 10 {
                if let Ok(code) = std::str::from_utf8(value)
                    && !code.is_empty()
                    && code.len() <= 253
                    && code
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
                {
                    codes.insert(code.to_ascii_lowercase());
                }
                break;
            }
        }
    }
    Some(codes.into_iter().collect())
}

#[cfg(test)]
mod group_tests {
    use super::parse_groups;

    #[test]
    fn finds_unique_codes_and_skips_record_payloads() {
        let data = b"\x0a\x09\x12\x03foo\x0a\x02RU\x0a\x04\x0a\x02CN\x0a\x04\x0a\x02RU";
        assert_eq!(parse_groups(data).unwrap(), ["cn", "ru"]);
        assert!(parse_groups(&data[..data.len() - 1]).is_none());
    }
}
