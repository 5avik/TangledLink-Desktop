$ErrorActionPreference = "Stop"
$version = "v26.12.22"
$digest = "911102b2e68f91e38c44a54081657c25c586a1f4119a809b68e24c2e382a369d"
$temp = Join-Path ([System.IO.Path]::GetTempPath()) ("tangledlink-xray-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $temp | Out-Null
try {
    $archive = Join-Path $temp "xray.zip"
    Invoke-WebRequest -UseBasicParsing "https://github.com/XTLS/Xray-core/releases/download/$version/Xray-windows-64.zip" -OutFile $archive
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $digest) {
        throw "Xray archive checksum mismatch"
    }
    $files = Join-Path $temp "files"
    Expand-Archive -LiteralPath $archive -DestinationPath $files
    $target = Join-Path $PSScriptRoot "xray"
    New-Item -ItemType Directory -Path $target -Force | Out-Null
    foreach ($file in "xray.exe", "wintun.dll", "geoip.dat", "geosite.dat", "LICENSE", "LICENSE-Wintun") {
        Copy-Item -LiteralPath (Join-Path $files $file) -Destination $target -Force
    }
} finally {
    Remove-Item -LiteralPath $temp -Recurse -Force
}
