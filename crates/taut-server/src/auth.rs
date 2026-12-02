use std::collections::HashMap;
use std::sync::RwLock;

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use taut_protocol::{AuthProviderInfo, OidcStartResponse};

use crate::error::{ServerError, ServerResult};

const OIDC_STATE_TTL_MINUTES: i64 = 10;

#[derive(Debug, Clone)]
pub struct OidcProviderConfig {
    pub id: String,
    pub label: String,
    pub client_id: String,
    pub client_secret: String,
    pub authorize_url: String,
    pub token_url: String,
    pub userinfo_url: String,
    pub scope: String,
    pub configured: bool,
}

#[derive(Debug, Clone)]
pub struct AuthConfig {
    pub public_url: String,
    pub dev_auth: bool,
    pub oidc_providers: Vec<OidcProviderConfig>,
}

impl AuthConfig {
    pub fn from_env(public_url: String, dev_memory: bool) -> Self {
        let dev_auth = dev_memory
            || matches!(
                std::env::var("TAUT_DEV_AUTH").ok().as_deref(),
                Some("1" | "true" | "TRUE" | "yes")
            );

        let google_id = std::env::var("GOOGLE_CLIENT_ID").unwrap_or_default();
        let google_secret = std::env::var("GOOGLE_CLIENT_SECRET").unwrap_or_default();
        let google = OidcProviderConfig {
            id: "google".to_string(),
            label: "Google".to_string(),
            configured: !google_id.is_empty() && !google_secret.is_empty(),
            client_id: google_id,
            client_secret: google_secret,
            authorize_url: "https://accounts.google.com/o/oauth2/v2/auth".to_string(),
            token_url: "https://oauth2.googleapis.com/token".to_string(),
            userinfo_url: "https://openidconnect.googleapis.com/v1/userinfo".to_string(),
            scope: "openid email profile".to_string(),
        };

        let ms_id = std::env::var("MICROSOFT_CLIENT_ID").unwrap_or_default();
        let ms_secret = std::env::var("MICROSOFT_CLIENT_SECRET").unwrap_or_default();
        let ms_tenant = std::env::var("MICROSOFT_TENANT_ID")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "common".to_string());
        let microsoft = OidcProviderConfig {
            id: "microsoft".to_string(),
            label: "Microsoft".to_string(),
            configured: !ms_id.is_empty() && !ms_secret.is_empty(),
            client_id: ms_id,
            client_secret: ms_secret,
            authorize_url: format!(
                "https://login.microsoftonline.com/{ms_tenant}/oauth2/v2.0/authorize"
            ),
            token_url: format!("https://login.microsoftonline.com/{ms_tenant}/oauth2/v2.0/token"),
            userinfo_url: "https://graph.microsoft.com/oidc/userinfo".to_string(),
            scope: "openid email profile".to_string(),
        };

        let workos_id = std::env::var("WORKOS_CLIENT_ID").unwrap_or_default();
        let workos_key = std::env::var("WORKOS_API_KEY").unwrap_or_default();
        let workos = OidcProviderConfig {
            id: "workos".to_string(),
            label: "WorkOS".to_string(),
            configured: !workos_id.is_empty() && !workos_key.is_empty(),
            client_id: workos_id,
            client_secret: workos_key,
            authorize_url: std::env::var("WORKOS_AUTHORIZE_URL")
                .unwrap_or_else(|_| "https://api.workos.com/user_management/authorize".to_string()),
            token_url: std::env::var("WORKOS_TOKEN_URL").unwrap_or_else(|_| {
                "https://api.workos.com/user_management/authenticate".to_string()
            }),
            userinfo_url: std::env::var("WORKOS_USERINFO_URL")
                .unwrap_or_else(|_| "https://api.workos.com/user_management/users/me".to_string()),
            scope: "openid email profile".to_string(),
        };

        let oidc_issuer = std::env::var("OIDC_ISSUER_URL").unwrap_or_default();
        let oidc_id = std::env::var("OIDC_CLIENT_ID").unwrap_or_default();
        let oidc_secret = std::env::var("OIDC_CLIENT_SECRET").unwrap_or_default();
        let issuer_trimmed = oidc_issuer.trim_end_matches('/');
        let oidc = OidcProviderConfig {
            id: "oidc".to_string(),
            label: "OIDC".to_string(),
            configured: !issuer_trimmed.is_empty() && !oidc_id.is_empty() && !oidc_secret.is_empty(),
            client_id: oidc_id,
            client_secret: oidc_secret,
            authorize_url: std::env::var("OIDC_AUTHORIZE_URL")
                .unwrap_or_else(|_| format!("{issuer_trimmed}/authorize")),
            token_url: std::env::var("OIDC_TOKEN_URL")
                .unwrap_or_else(|_| format!("{issuer_trimmed}/token")),
            userinfo_url: std::env::var("OIDC_USERINFO_URL")
                .unwrap_or_else(|_| format!("{issuer_trimmed}/userinfo")),
            scope: std::env::var("OIDC_SCOPE")
                .unwrap_or_else(|_| "openid email profile".to_string()),
        };

        Self {
            public_url,
            dev_auth,
            oidc_providers: vec![google, microsoft, workos, oidc],
        }
    }

    pub fn with_google(mut self, client_id: impl Into<String>, client_secret: impl Into<String>) -> Self {
        if let Some(p) = self.oidc_providers.iter_mut().find(|p| p.id == "google") {
            p.client_id = client_id.into();
            p.client_secret = client_secret.into();
            p.configured = !p.client_id.is_empty() && !p.client_secret.is_empty();
        }
        self
    }

    pub fn with_microsoft(
        mut self,
        client_id: impl Into<String>,
        client_secret: impl Into<String>,
        tenant_id: Option<&str>,
    ) -> Self {
        if let Some(p) = self.oidc_providers.iter_mut().find(|p| p.id == "microsoft") {
            let tenant = tenant_id.unwrap_or("common");
            p.client_id = client_id.into();
            p.client_secret = client_secret.into();
            p.authorize_url =
                format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/authorize");
            p.token_url = format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token");
            p.configured = !p.client_id.is_empty() && !p.client_secret.is_empty();
        }
        self
    }

    pub fn with_custom_oidc(mut self, provider: OidcProviderConfig) -> Self {
        if let Some(existing) = self.oidc_providers.iter_mut().find(|p| p.id == provider.id) {
            *existing = provider;
        } else {
            self.oidc_providers.push(provider);
        }
        self
    }
}

#[derive(Debug, Clone)]
struct PendingOidcState {
    provider: String,
    code_verifier: String,
    redirect_uri: String,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct OidcUserInfo {
    pub provider: String,
    pub subject: String,
    pub email: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TokenEndpointResponse {
    access_token: String,
}

#[derive(Debug, Deserialize)]
struct UserInfoEndpointResponse {
    sub: String,
    email: Option<String>,
    name: Option<String>,
    preferred_username: Option<String>,
    picture: Option<String>,
}

pub struct AuthService {
    config: AuthConfig,
    http: reqwest::Client,
    pending_oidc: RwLock<HashMap<String, PendingOidcState>>,
}

impl AuthService {
    pub fn new(config: AuthConfig) -> Self {
        Self {
            config,
            http: reqwest::Client::new(),
            pending_oidc: RwLock::new(HashMap::new()),
        }
    }

    pub fn dev_auth_enabled(&self) -> bool {
        self.config.dev_auth
    }

    pub fn public_url(&self) -> &str {
        &self.config.public_url
    }

    pub fn list_providers(&self) -> Vec<AuthProviderInfo> {
        let mut out = vec![
            AuthProviderInfo {
                id: "email_password".to_string(),
                label: "Email & Password".to_string(),
                kind: "password".to_string(),
                configured: true,
                start_url: None,
            },
            AuthProviderInfo {
                id: "magic_link".to_string(),
                label: "Magic Link".to_string(),
                kind: "magic_link".to_string(),
                configured: true,
                start_url: None,
            },
        ];

        for p in &self.config.oidc_providers {
            out.push(AuthProviderInfo {
                id: p.id.clone(),
                label: p.label.clone(),
                kind: "oidc".to_string(),
                configured: p.configured,
                start_url: Some(format!("/api/v1/auth/oidc/{}/start", p.id)),
            });
        }
        out
    }

    pub fn start_oidc(&self, provider_id: &str) -> ServerResult<OidcStartResponse> {
        let provider = self
            .config
            .oidc_providers
            .iter()
            .find(|p| p.id == provider_id)
            .ok_or_else(|| ServerError::NotFound(format!("unknown OIDC provider '{provider_id}'")))?;

        if !provider.configured {
            return Err(ServerError::BadRequest(format!(
                "OIDC provider '{}' is not configured",
                provider.id
            )));
        }

        let state = random_base64url(24);
        let code_verifier = random_base64url(32);
        let code_challenge = pkce_s256_challenge(&code_verifier);
        let redirect_uri = format!(
            "{}/api/v1/auth/oidc/{}/callback",
            self.config.public_url.trim_end_matches('/'),
            provider.id
        );

        let authorize_url = format!(
            "{}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
            provider.authorize_url,
            percent_encode(&provider.client_id),
            percent_encode(&redirect_uri),
            percent_encode(&provider.scope),
            percent_encode(&state),
            percent_encode(&code_challenge),
        );

        let now = Utc::now();
        {
            let mut guard = self
                .pending_oidc
                .write()
                .map_err(|_| ServerError::Internal("oidc state lock poisoned".to_string()))?;
            guard.retain(|_, v| v.expires_at > now);
            guard.insert(
                state.clone(),
                PendingOidcState {
                    provider: provider.id.clone(),
                    code_verifier,
                    redirect_uri,
                    expires_at: now + Duration::minutes(OIDC_STATE_TTL_MINUTES),
                },
            );
        }

        Ok(OidcStartResponse {
            provider: provider.id.clone(),
            authorize_url,
            state,
        })
    }

    pub async fn exchange_oidc_callback(
        &self,
        provider_id: &str,
        code: &str,
        state: &str,
    ) -> ServerResult<OidcUserInfo> {
        let provider = self
            .config
            .oidc_providers
            .iter()
            .find(|p| p.id == provider_id)
            .ok_or_else(|| ServerError::NotFound(format!("unknown OIDC provider '{provider_id}'")))?
            .clone();

        if !provider.configured {
            return Err(ServerError::BadRequest(format!(
                "OIDC provider '{}' is not configured",
                provider.id
            )));
        }

        let pending = {
            let mut guard = self
                .pending_oidc
                .write()
                .map_err(|_| ServerError::Internal("oidc state lock poisoned".to_string()))?;
            guard.remove(state)
        }
        .ok_or_else(|| ServerError::Unauthorized("invalid or expired OIDC state".to_string()))?;

        if pending.provider != provider_id || pending.expires_at <= Utc::now() {
            return Err(ServerError::Unauthorized(
                "OIDC state mismatch or expired".to_string(),
            ));
        }

        let token_res = self
            .http
            .post(&provider.token_url)
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", pending.redirect_uri.as_str()),
                ("client_id", provider.client_id.as_str()),
                ("client_secret", provider.client_secret.as_str()),
                ("code_verifier", pending.code_verifier.as_str()),
            ])
            .send()
            .await?;

        if !token_res.status().is_success() {
            let status = token_res.status();
            let text = token_res.text().await.unwrap_or_default();
            return Err(ServerError::Unauthorized(format!(
                "OIDC token exchange failed ({status}): {text}"
            )));
        }

        let token_payload: TokenEndpointResponse = token_res.json().await?;

        let userinfo_res = self
            .http
            .get(&provider.userinfo_url)
            .bearer_auth(&token_payload.access_token)
            .send()
            .await?;

        if !userinfo_res.status().is_success() {
            let status = userinfo_res.status();
            let text = userinfo_res.text().await.unwrap_or_default();
            return Err(ServerError::Unauthorized(format!(
                "OIDC userinfo request failed ({status}): {text}"
            )));
        }

        let info: UserInfoEndpointResponse = userinfo_res.json().await?;
        let email = info
            .email
            .or(info.preferred_username)
            .ok_or_else(|| ServerError::Unauthorized("OIDC userinfo missing email".to_string()))?;
        let display_name = info
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                email
                    .split('@')
                    .next()
                    .unwrap_or("Member")
                    .to_string()
            });

        Ok(OidcUserInfo {
            provider: provider.id,
            subject: info.sub,
            email: email.to_ascii_lowercase(),
            display_name,
            avatar_url: info.picture,
        })
    }
}

pub fn hash_password(password: &str) -> ServerResult<String> {
    if password.len() < 6 {
        return Err(ServerError::BadRequest(
            "password must be at least 6 characters".to_string(),
        ));
    }
    let mut salt_bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut salt_bytes);
    let salt = SaltString::encode_b64(&salt_bytes)
        .map_err(|e| ServerError::Internal(format!("salt generation failed: {e}")))?;
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| ServerError::Internal(format!("password hashing failed: {e}")))?
        .to_string();
    Ok(hash)
}

pub fn verify_password(password: &str, hash: &str) -> ServerResult<bool> {
    let parsed = PasswordHash::new(hash)
        .map_err(|e| ServerError::Internal(format!("invalid password hash: {e}")))?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok())
}

pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    format!("taut_{}", hex::encode(bytes))
}

pub fn generate_magic_token() -> String {
    let mut bytes = [0u8; 24];
    rand::rng().fill_bytes(&mut bytes);
    format!("ml_{}", hex::encode(bytes))
}

pub fn pkce_s256_challenge(code_verifier: &str) -> String {
    let digest = Sha256::digest(code_verifier.as_bytes());
    base64url_encode(&digest)
}

fn random_base64url(num_bytes: usize) -> String {
    let mut bytes = vec![0u8; num_bytes];
    rand::rng().fill_bytes(&mut bytes);
    base64url_encode(&bytes)
}

fn base64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((input.len() * 4).div_ceil(3));
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i] as u32;
        let b1 = if i + 1 < input.len() {
            input[i + 1] as u32
        } else {
            0
        };
        let b2 = if i + 2 < input.len() {
            input[i + 2] as u32
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if i + 1 < input.len() {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        }
        if i + 2 < input.len() {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        }
        i += 3;
    }
    out
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{byte:02X}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_verifies_argon2id_passwords() {
        let hash = hash_password("correct-horse-battery-staple").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("correct-horse-battery-staple", &hash).unwrap());
        assert!(!verify_password("wrong-password", &hash).unwrap());
    }

    #[test]
    fn computes_rfc7636_pkce_s256_challenge() {
        // RFC 7636 Appendix B test vector
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = pkce_s256_challenge(verifier);
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
}
