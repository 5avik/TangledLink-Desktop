// Only fixed messages cross the UI boundary. Xray output may contain profile data.
pub fn classify(output: &[u8]) -> Option<&'static str> {
    let line = String::from_utf8_lossy(output).to_lowercase();
    let contains = |patterns: &[&str]| patterns.iter().any(|pattern| line.contains(pattern));
    if contains(&[
        "access is denied",
        "permission denied",
        "отказано в доступе",
        "requires elevation",
    ]) {
        Some(
            "Windows отказала Xray в доступе. Проверь права администратора и журнал защиты Windows.",
        )
    } else if contains(&[
        "address already in use",
        "only one usage of each socket address",
    ]) {
        Some("Сетевой адрес или порт уже занят. Проверь другие VPN и прокси.")
    } else if contains(&[
        "failed to load config",
        "failed to build config",
        "failed to parse config",
    ]) {
        Some("Xray отклонил конфигурацию. Проверь настройки маршрутизации и геофайлы.")
    } else if contains(&["wintun", "failed to create tun", "failed to open tun"]) {
        Some("Ошибка запуска Wintun. Проверь установку драйвера и активные VPN.")
    } else {
        None
    }
}

#[test]
fn classifies_only_known_errors_without_echoing_profiles() {
    assert_eq!(
        classify(b"Failed to load config files: secret"),
        Some("Xray отклонил конфигурацию. Проверь настройки маршрутизации и геофайлы.")
    );
    assert_eq!(
        classify(b"Wintun: Access is denied"),
        Some(
            "Windows отказала Xray в доступе. Проверь права администратора и журнал защиты Windows."
        )
    );
    assert_eq!(
        classify(b"failed to create tun"),
        Some("Ошибка запуска Wintun. Проверь установку драйвера и активные VPN.")
    );
    assert_eq!(
        classify(b"address already in use"),
        Some("Сетевой адрес или порт уже занят. Проверь другие VPN и прокси.")
    );
    assert_eq!(classify(b"unknown secret"), None);
}
