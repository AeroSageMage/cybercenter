//! Private storage and resolution for provider credentials.
//!
//! Secrets deliberately do not implement `Debug`; callers should avoid formatting
//! their fields or persisting `Credentials` in ordinary application state.

use serde::{Deserialize, Serialize};
use std::{env, fs, path::PathBuf};

const FINNHUB_ENV: &str = "CYBERCENTER_FINNHUB_TOKEN";
const OPENSKY_ID_ENV: &str = "CYBERCENTER_OPENSKY_CLIENT_ID";
const OPENSKY_SECRET_ENV: &str = "CYBERCENTER_OPENSKY_CLIENT_SECRET";

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SavedCredentials {
    pub finnhub_token: Option<String>,
    pub opensky_client_id: Option<String>,
    pub opensky_client_secret: Option<String>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Credentials {
    pub finnhub_token: Option<String>,
    pub opensky_client_id: Option<String>,
    pub opensky_client_secret: Option<String>,
}

impl Credentials {
    /// Resolve private saved overrides first, then the matching environment value.
    pub fn load() -> Result<Self, String> {
        let saved = SavedCredentials::load()?;
        Ok(Self::resolve_with(&saved, |name| env::var(name).ok()))
    }

    /// Resolve without reading process environment, useful for isolated callers/tests.
    pub fn resolve_with(
        saved: &SavedCredentials,
        mut environment: impl FnMut(&str) -> Option<String>,
    ) -> Self {
        fn choose(
            saved: &Option<String>,
            name: &str,
            environment: &mut impl FnMut(&str) -> Option<String>,
        ) -> Option<String> {
            saved.clone().or_else(|| environment(name))
        }
        Self {
            finnhub_token: choose(&saved.finnhub_token, FINNHUB_ENV, &mut environment),
            opensky_client_id: choose(&saved.opensky_client_id, OPENSKY_ID_ENV, &mut environment),
            opensky_client_secret: choose(
                &saved.opensky_client_secret,
                OPENSKY_SECRET_ENV,
                &mut environment,
            ),
        }
    }

    /// Return a display-safe marker without exposing any credential contents.
    pub fn masked(value: Option<&str>) -> &'static str {
        if value.is_some_and(|text| !text.is_empty()) {
            "••••••••"
        } else {
            "Not set"
        }
    }
}

impl SavedCredentials {
    pub fn load() -> Result<Self, String> {
        let path = credentials_path();
        match fs::read_to_string(path) {
            Ok(contents) => toml::from_str(&contents)
                .map_err(|_| "could not read provider credentials".to_owned()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err("could not read provider credentials".to_owned()),
        }
    }

    /// Persist overrides with private directory/file permissions and atomic replacement.
    /// Set a field to `None` to remove that saved override and use the environment value.
    pub fn save(&self) -> Result<(), String> {
        let contents = toml::to_string(self).map_err(|_| "could not save provider credentials")?;
        crate::config::atomic_write(&credentials_path(), contents.as_bytes(), true)
            .map_err(|_| "could not save provider credentials".to_owned())
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

pub fn credentials_path() -> PathBuf {
    crate::config::config_root().join("cybercenter/credentials.toml")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn saved_values_override_environment_and_can_be_masked() {
        let saved = SavedCredentials {
            finnhub_token: Some("private-token".into()),
            opensky_client_id: None,
            opensky_client_secret: None,
        };
        let resolved = Credentials::resolve_with(&saved, |key| match key {
            FINNHUB_ENV => Some("environment-token".into()),
            OPENSKY_ID_ENV => Some("environment-id".into()),
            OPENSKY_SECRET_ENV => Some("environment-secret".into()),
            _ => None,
        });
        assert_eq!(resolved.finnhub_token.as_deref(), Some("private-token"));
        assert_eq!(
            resolved.opensky_client_id.as_deref(),
            Some("environment-id")
        );
        assert_eq!(
            Credentials::masked(resolved.finnhub_token.as_deref()),
            "••••••••"
        );
        assert_eq!(Credentials::masked(None), "Not set");
    }

    #[test]
    fn save_overwrites_and_on_unix_uses_private_permissions() {
        let root =
            std::env::temp_dir().join(format!("cybercenter-credentials-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let file = root.join("cybercenter/credentials.toml");
        let saved = SavedCredentials {
            finnhub_token: Some("token-value".into()),
            ..SavedCredentials::default()
        };
        crate::config::atomic_write(&file, toml::to_string(&saved).unwrap().as_bytes(), true)
            .unwrap();
        let replacement = SavedCredentials {
            finnhub_token: Some("replacement-token".into()),
            opensky_client_id: Some("client-id".into()),
            ..SavedCredentials::default()
        };
        crate::config::atomic_write(
            &file,
            toml::to_string(&replacement).unwrap().as_bytes(),
            true,
        )
        .unwrap();
        let contents = fs::read_to_string(&file).unwrap();
        assert!(contents.contains("replacement-token"));
        assert!(contents.contains("client-id"));
        assert!(!contents.contains("token-value"));
        #[cfg(unix)]
        {
            assert_eq!(
                fs::metadata(file.parent().unwrap())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn failed_save_does_not_include_secret_in_error() {
        let path = std::env::temp_dir().join(format!("cybercenter-file-{}", std::process::id()));
        fs::write(&path, "occupied").unwrap();
        let result = crate::config::atomic_write(&path.join("credentials.toml"), b"secret", true);
        assert!(result.is_err());
        assert!(!result.unwrap_err().contains("secret"));
        let _ = fs::remove_file(path);
    }
}
