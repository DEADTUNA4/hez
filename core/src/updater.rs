use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use sha2::{Digest, Sha256};

const RELEASES_URL: &str = "https://api.github.com/repos/DEADTUNA4/hez/releases/latest";
const MAX_RELEASE_JSON: u64 = 2 * 1024 * 1024;
const MAX_INSTALLER_SIZE: u64 = 256 * 1024 * 1024;
const MSI_SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    download_url: String,
    sha256: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

fn agent(timeout: Duration) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .build();
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .tls_config(tls)
            .build(),
    )
}

pub fn check_latest(current_version: &str) -> Result<Option<UpdateInfo>, String> {
    let mut response = agent(Duration::from_secs(30))
        .get(RELEASES_URL)
        .header("User-Agent", "Hez updater")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| {
            eprintln!("hez-updater: release check failed: {error}");
            "Could not check for updates. Check your internet connection and try again.".to_string()
        })?;

    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_RELEASE_JSON)
        .read_to_string()
        .map_err(|error| format!("Could not read the GitHub release response: {error}"))?;
    let release: Release = serde_json::from_str(&body)
        .map_err(|error| format!("GitHub returned invalid release data: {error}"))?;
    update_from_release(current_version, release)
}

fn update_from_release(
    current_version: &str,
    release: Release,
) -> Result<Option<UpdateInfo>, String> {
    if release.draft || release.prerelease {
        return Ok(None);
    }

    let version = release
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&release.tag_name)
        .to_string();
    if parse_version(&version)? <= parse_version(current_version)? {
        return Ok(None);
    }

    let asset_name = format!("Hez-Setup-{version}.msi");
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == asset_name)
        .ok_or_else(|| format!("Release {version} does not include {asset_name}."))?;
    let download_url =
        format!("https://github.com/DEADTUNA4/hez/releases/download/v{version}/{asset_name}");
    if asset.browser_download_url != download_url {
        return Err("The release installer URL did not match the expected GitHub asset.".into());
    }
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|digest| is_sha256(digest))
        .ok_or_else(|| format!("Release {version} is missing a valid installer SHA-256 digest."))?
        .to_ascii_lowercase();

    Ok(Some(UpdateInfo {
        version,
        download_url,
        sha256,
    }))
}

fn parse_version(version: &str) -> Result<(u64, u64, u64), String> {
    let mut parts = version.split('.');
    let parsed = (
        parts.next().and_then(|part| part.parse().ok()),
        parts.next().and_then(|part| part.parse().ok()),
        parts.next().and_then(|part| part.parse().ok()),
    );
    if parts.next().is_some() {
        return Err(format!("Unsupported version format: {version}"));
    }
    match parsed {
        (Some(major), Some(minor), Some(patch)) => Ok((major, minor, patch)),
        _ => Err(format!("Unsupported version format: {version}")),
    }
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn download_installer(update: &UpdateInfo) -> Result<PathBuf, String> {
    let expected_url = format!(
        "https://github.com/DEADTUNA4/hez/releases/download/v{}/Hez-Setup-{}.msi",
        update.version, update.version
    );
    if update.download_url != expected_url || !is_sha256(&update.sha256) {
        return Err("The selected update did not pass validation.".into());
    }

    let mut response = agent(Duration::from_secs(300))
        .get(&update.download_url)
        .header("User-Agent", "Hez updater")
        .call()
        .map_err(|error| {
            eprintln!("hez-updater: installer download failed: {error}");
            "Could not download the update. Check your internet connection and try again."
                .to_string()
        })?;
    if response
        .body()
        .content_length()
        .is_some_and(|length| length > MAX_INSTALLER_SIZE)
    {
        return Err("The update installer exceeds the 256 MB size limit.".into());
    }

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("Could not create an installer filename: {error}"))?
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "hez-update-{}-{}-{timestamp}.msi",
        update.version,
        std::process::id()
    ));
    let mut created = false;
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| format!("Could not create the update installer: {error}"))?;
        created = true;

        let mut reader = response
            .body_mut()
            .with_config()
            .limit(MAX_INSTALLER_SIZE)
            .reader();
        let mut hasher = Sha256::new();
        let mut signature = Vec::with_capacity(MSI_SIGNATURE.len());
        let mut buffer = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let count = reader
                .read(&mut buffer)
                .map_err(|error| format!("Could not read the update installer: {error}"))?;
            if count == 0 {
                break;
            }
            total += count as u64;
            if total > MAX_INSTALLER_SIZE {
                return Err("The update installer exceeds the 256 MB size limit.".into());
            }
            if signature.len() < MSI_SIGNATURE.len() {
                let needed = MSI_SIGNATURE.len() - signature.len();
                signature.extend_from_slice(&buffer[..count.min(needed)]);
            }
            hasher.update(&buffer[..count]);
            file.write_all(&buffer[..count])
                .map_err(|error| format!("Could not save the update installer: {error}"))?;
        }
        file.flush()
            .map_err(|error| format!("Could not finish saving the update installer: {error}"))?;

        if signature.as_slice() != MSI_SIGNATURE {
            return Err("The downloaded file is not a valid Windows installer.".into());
        }
        let actual_sha256 = format!("{:x}", hasher.finalize());
        if actual_sha256 != update.sha256 {
            return Err("The installer SHA-256 does not match the GitHub release.".into());
        }
        Ok(path.clone())
    })();

    if result.is_err() && created {
        let _ = fs::remove_file(&path);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{parse_version, update_from_release, Release, ReleaseAsset};

    #[test]
    fn compares_three_part_versions() {
        assert!(parse_version("0.0.2").unwrap() > parse_version("0.0.1").unwrap());
        assert_eq!(parse_version("1.2.3").unwrap(), (1, 2, 3));
        assert!(parse_version("1.2").is_err());
    }

    #[test]
    fn requires_the_exact_github_msi_asset_and_digest() {
        let release = Release {
            tag_name: "v0.0.2".into(),
            draft: false,
            prerelease: false,
            assets: vec![ReleaseAsset {
                name: "Hez-Setup-0.0.2.msi".into(),
                browser_download_url:
                    "https://github.com/DEADTUNA4/hez/releases/download/v0.0.2/Hez-Setup-0.0.2.msi"
                        .into(),
                digest: Some(format!("sha256:{}", "a".repeat(64))),
            }],
        };
        let update = update_from_release("0.0.1", release)
            .unwrap()
            .expect("new release should be available");
        assert_eq!(update.version, "0.0.2");
    }
}
