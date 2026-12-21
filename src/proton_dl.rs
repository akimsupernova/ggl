use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::model;

const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/nanomatters/proton-salkim/releases/latest";
const TEMP_DOWNLOAD_DIR: &str = "/tmp/ggl/downloads";
const V3_FLAGS: [&str; 8] = ["avx", "avx2", "bmi1", "bmi2", "f16c", "fma", "movbe", "xsave"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub checksum_url: Option<String>,
    pub folder_name: String,
}

#[derive(Debug, Clone)]
pub enum Progress {
    Checking,
    Downloading { name: String, percent: f64 },
    Verifying,
    Extracting,
}

pub fn temp_dir() -> PathBuf {
    PathBuf::from(TEMP_DOWNLOAD_DIR)
}

pub fn supports_x86_64_v3() -> bool {
    if !cfg!(target_arch = "x86_64") {
        return false;
    }
    let Ok(cpuinfo) = fs::read_to_string("/proc/cpuinfo") else {
        return false;
    };
    flags_support_v3(&cpuinfo)
}

fn flags_support_v3(cpuinfo: &str) -> bool {
    let Some(flags_line) = cpuinfo
        .lines()
        .find(|line| line.starts_with("flags"))
        .and_then(|line| line.split_once(':'))
        .map(|(_, rest)| rest)
    else {
        return false;
    };
    let flags: Vec<&str> = flags_line.split_whitespace().collect();
    let has_base = V3_FLAGS.iter().all(|req| flags.contains(req));
    let has_lzcnt = flags.contains(&"abm") || flags.contains(&"lzcnt");
    has_base && has_lzcnt
}

fn fetch_latest_release_json() -> Result<String, String> {
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "--proto",
            "=https",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: glassveil-games-launcher",
            LATEST_RELEASE_URL,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Could not run curl: {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let msg = err.trim();
        return Err(if msg.is_empty() {
            "Could not reach GitHub Releases.".to_owned()
        } else {
            format!("GitHub request failed: {msg}")
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn pick_release_asset(body: &str, want_v3: bool) -> Result<ReleaseAsset, String> {
    let value: Value = serde_json::from_str(body)
        .map_err(|_| "Unexpected response from GitHub Releases.".to_owned())?;
    let assets = value
        .get("assets")
        .and_then(Value::as_array)
        .ok_or_else(|| "No release assets found for Proton Wineland.".to_owned())?;

    let is_match = |name: &str| {
        if want_v3 {
            name.ends_with("x86_64_v3.tar.xz")
        } else {
            name.ends_with("x86_64.tar.xz")
                && !name.ends_with("x86_64_v3.tar.xz")
                && !name.ends_with("x86_64_wow64.tar.xz")
        }
    };

    let chosen = assets
        .iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?;
            let url = item.get("browser_download_url")?.as_str()?;
            is_match(name).then(|| (name, url))
        })
        .next()
        .ok_or_else(|| {
            if want_v3 {
                "No x86_64_v3 Proton Wineland build found in the latest release.".to_owned()
            } else {
                "No x86_64 Proton Wineland build found in the latest release.".to_owned()
            }
        })?;

    let folder_name = chosen
        .0
        .strip_suffix(".tar.xz")
        .unwrap_or(chosen.0)
        .to_owned();
    let checksum_name = format!("{folder_name}.sha512sum");
    let checksum_url = assets.iter().find_map(|item| {
        let name = item.get("name")?.as_str()?;
        let url = item.get("browser_download_url")?.as_str()?;
        (name == checksum_name || name == format!("{}.sha512sum", chosen.0))
            .then(|| url.to_owned())
    });

    Ok(ReleaseAsset {
        name: chosen.0.to_owned(),
        url: chosen.1.to_owned(),
        checksum_url,
        folder_name,
    })
}

fn parse_curl_percent(line: &str) -> Option<f64> {
    let pct_pos = line.rfind('%')?;
    let before = line[..pct_pos].trim_end();
    let token = before.split_whitespace().last()?;
    let value: f64 = token.parse().ok()?;
    (0.0..=100.0).contains(&value).then_some(value)
}

fn parse_expected_sha512(text: &str) -> Option<String> {
    let digest = text.split_whitespace().next()?.trim().to_ascii_lowercase();
    (digest.len() == 128 && digest.chars().all(|c| c.is_ascii_hexdigit())).then_some(digest)
}

fn read_record(reader: &mut impl BufRead, buf: &mut Vec<u8>) -> std::io::Result<usize> {
    let mut total = 0;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(total);
        }
        let found = available.iter().position(|&b| b == b'\n' || b == b'\r');
        let take = found.map_or(available.len(), |i| i + 1);
        buf.extend_from_slice(&available[..take]);
        reader.consume(take);
        total += take;
        if found.is_some() {
            return Ok(total);
        }
    }
}

fn download_with_progress(
    url: &str,
    dest: &Path,
    mut on_percent: impl FnMut(f64),
) -> Result<(), String> {
    let mut child = Command::new("curl")
        .args([
            "-fSL",
            "--connect-timeout",
            "10",
            "--proto",
            "=https",
            "-#",
            "-o",
        ])
        .arg(dest)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not run curl: {e}"))?;

    if let Some(stderr) = child.stderr.take() {
        let mut reader = BufReader::new(stderr);
        let mut raw = Vec::new();
        let mut last = -1.0f64;
        loop {
            raw.clear();
            match read_record(&mut reader, &mut raw) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let text = String::from_utf8_lossy(&raw);
            if let Some(percent) = parse_curl_percent(&text) {
                if (percent - last).abs() >= 0.5 || percent >= 100.0 {
                    last = percent;
                    on_percent(percent);
                }
            }
        }
    }

    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for curl: {e}"))?;
    if !status.success() {
        return Err("Failed to download Proton Wineland.".to_owned());
    }
    Ok(())
}

fn download_small_file(url: &str, dest: &Path) -> Result<String, String> {
    let status = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "--proto",
            "=https",
            "-o",
        ])
        .arg(dest)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Could not run curl: {e}"))?;
    if !status.success() {
        return Err("Could not download checksum file.".to_owned());
    }
    fs::read_to_string(dest).map_err(|e| format!("Could not read checksum file: {e}"))
}

fn verify_sha512(archive: &Path, expected: &str) -> Result<(), String> {
    let output = Command::new("sha512sum")
        .arg(archive)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("Could not run sha512sum: {e}"))?;
    if !output.status.success() {
        return Err("Could not compute SHA-512 checksum.".to_owned());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let actual = text
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if actual != expected {
        return Err("Downloaded Proton archive failed checksum verification.".to_owned());
    }
    Ok(())
}

fn extract_archive(archive: &Path, tools_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(tools_dir)
        .map_err(|e| format!("Could not create {}: {e}", tools_dir.display()))?;
    let status = Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(tools_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .status()
        .map_err(|e| format!("Could not run tar: {e}"))?;
    if !status.success() {
        return Err("Failed to extract Proton Wineland archive.".to_owned());
    }
    Ok(())
}

fn cleanup_temp(archive: &Path, checksum: Option<&Path>) {
    let _ = fs::remove_file(archive);
    if let Some(path) = checksum {
        let _ = fs::remove_file(path);
    }
}

pub fn install_latest_wineland(mut on_progress: impl FnMut(Progress)) -> Result<String, String> {
    on_progress(Progress::Checking);
    let want_v3 = supports_x86_64_v3();
    let release_json = fetch_latest_release_json()?;
    let asset = pick_release_asset(&release_json, want_v3)?;

    let tools_dir = model::tools_root();
    let expected_dir = tools_dir.join(&asset.folder_name);
    if expected_dir.join("proton").is_file() {
        return Ok(asset.folder_name);
    }

    let dl_dir = temp_dir();
    fs::create_dir_all(&dl_dir)
        .map_err(|e| format!("Could not create {}: {e}", dl_dir.display()))?;
    let archive_path = dl_dir.join(&asset.name);
    let checksum_path = asset
        .checksum_url
        .as_ref()
        .map(|_| dl_dir.join(format!("{}.sha512sum", asset.folder_name)));

    let result = (|| {
        let dl_name = asset.name.clone();
        download_with_progress(&asset.url, &archive_path, |percent| {
            on_progress(Progress::Downloading {
                name: dl_name.clone(),
                percent,
            });
        })?;

        if let (Some(url), Some(path)) = (&asset.checksum_url, &checksum_path) {
            on_progress(Progress::Verifying);
            let text = download_small_file(url, path)?;
            if let Some(expected) = parse_expected_sha512(&text) {
                verify_sha512(&archive_path, &expected)?;
            }
        }

        on_progress(Progress::Extracting);
        extract_archive(&archive_path, &tools_dir)?;
        Ok(asset.folder_name.clone())
    })();

    cleanup_temp(&archive_path, checksum_path.as_deref());
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_x86_64_v3_flags() {
        let v3 = "processor\t: 0\nflags\t\t: fpu sse4_2 avx avx2 bmi1 bmi2 f16c fma movbe xsave abm\n";
        let old = "processor\t: 0\nflags\t\t: fpu sse4_2 avx\n";
        assert!(flags_support_v3(v3));
        assert!(!flags_support_v3(old));
        assert!(!flags_support_v3("no flags line"));
    }

    #[test]
    fn picks_matching_wineland_release_asset() {
        let json = r#"{
            "assets": [
                {
                    "name": "proton-wineland-11.0-20261217-x86_64.tar.xz",
                    "browser_download_url": "https://example.com/std.tar.xz"
                },
                {
                    "name": "proton-wineland-11.0-20261217-x86_64.sha512sum",
                    "browser_download_url": "https://example.com/std.sha512sum"
                },
                {
                    "name": "proton-wineland-11.0-20261217-x86_64_v3.tar.xz",
                    "browser_download_url": "https://example.com/v3.tar.xz"
                },
                {
                    "name": "proton-wineland-11.0-20261217-x86_64_v3.sha512sum",
                    "browser_download_url": "https://example.com/v3.sha512sum"
                },
                {
                    "name": "proton-wineland-11.0-20261217-x86_64_wow64.tar.xz",
                    "browser_download_url": "https://example.com/wow64.tar.xz"
                }
            ]
        }"#;
        let v3 = pick_release_asset(json, true).expect("v3 asset");
        assert_eq!(v3.name, "proton-wineland-11.0-20261217-x86_64_v3.tar.xz");
        assert_eq!(v3.checksum_url.as_deref(), Some("https://example.com/v3.sha512sum"));
        assert_eq!(v3.folder_name, "proton-wineland-11.0-20261217-x86_64_v3");

        let std = pick_release_asset(json, false).expect("std asset");
        assert_eq!(std.name, "proton-wineland-11.0-20261217-x86_64.tar.xz");
        assert_eq!(std.checksum_url.as_deref(), Some("https://example.com/std.sha512sum"));
        assert_eq!(std.folder_name, "proton-wineland-11.0-20261217-x86_64");
    }

    #[test]
    fn parses_curl_progress_percent() {
        assert_eq!(parse_curl_percent("####                       12.3%"), Some(12.3));
        assert_eq!(parse_curl_percent("100.0%"), Some(100.0));
        assert_eq!(parse_curl_percent("curl: (22) error"), None);
    }

    #[test]
    fn parses_sha512_digest() {
        let valid = format!("{}  proton-wineland.tar.xz\n", "a".repeat(128));
        assert_eq!(parse_expected_sha512(&valid), Some("a".repeat(128)));
        assert_eq!(parse_expected_sha512("bad"), None);
    }
}
