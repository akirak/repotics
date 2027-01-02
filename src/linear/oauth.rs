//! Linear OAuth 2.0 authorization-code + PKCE sign-in, token refresh and revocation.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};

use base64::Engine as _;
use rand::{RngCore, rngs::OsRng};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{
    LinearError,
    api::{fetch_viewer_identity, http_agent},
    credentials::LinearCredentials,
};

const AUTHORIZE_URL: &str = "https://linear.app/oauth/authorize";
const TOKEN_URL: &str = "https://api.linear.app/oauth/token";
const REVOKE_URL: &str = "https://api.linear.app/oauth/revoke";
const REDIRECT_PORT: u16 = 45911;
const REDIRECT_PATH: &str = "/oauth/callback";
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
const BASE64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenPair {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: u64,
}

/// The Repotics public Linear OAuth application's client id.
///
/// The release build injects the registered application's public client id with
/// `REPOTICS_LINEAR_CLIENT_ID`. It is configuration, never a secret.
fn client_id() -> Result<String, LinearError> {
    let value = option_env!("REPOTICS_LINEAR_CLIENT_ID")
        .unwrap_or("")
        .trim();
    if value.is_empty() {
        return Err(LinearError::Other(
            "Linear sign-in is not configured. Build Repotics with REPOTICS_LINEAR_CLIENT_ID set to the registered Repotics Linear OAuth application's public client id.".to_string(),
        ));
    }
    Ok(value.to_string())
}

pub fn redirect_uri() -> String {
    format!("http://127.0.0.1:{REDIRECT_PORT}{REDIRECT_PATH}")
}

#[derive(Debug, PartialEq, Eq)]
pub struct PkcePair {
    pub verifier: String,
    pub challenge: String,
}

pub fn pkce_pair() -> PkcePair {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let verifier = BASE64.encode(bytes);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = BASE64.encode(digest);
    PkcePair {
        verifier,
        challenge,
    }
}

fn random_state() -> String {
    let mut bytes = [0u8; 24];
    OsRng.fill_bytes(&mut bytes);
    BASE64.encode(bytes)
}

pub fn authorize_url(client_id: &str, redirect_uri: &str, state: &str, challenge: &str) -> String {
    format!(
        "{AUTHORIZE_URL}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256&actor=user",
        percent_encode(client_id),
        percent_encode(redirect_uri),
        percent_encode("read,issues:create"),
        percent_encode(state),
        percent_encode(challenge),
    )
}

fn percent_encode(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for byte in value.bytes() {
        let character = byte as char;
        if character.is_ascii_alphanumeric() || matches!(character, '-' | '.' | '_' | '~') {
            output.push(character);
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

fn percent_decode(value: &str) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                output.push(b' ');
                index += 1;
            }
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err("Truncated percent escape".to_string());
                }
                let high = hex_value(bytes[index + 1])?;
                let low = hex_value(bytes[index + 2])?;
                output.push((high << 4) | low);
                index += 3;
            }
            byte => {
                output.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(output).map_err(|error| format!("Invalid UTF-8 in query: {error}"))
}

fn hex_value(byte: u8) -> Result<u8, String> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(format!("Invalid percent escape byte {byte}")),
    }
}

fn form_encode(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{}={}", percent_encode(key), percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

#[derive(Debug, PartialEq, Eq)]
enum CallbackParams {
    Code {
        code: String,
        state: Option<String>,
    },
    Denied {
        message: String,
        state: Option<String>,
    },
    NotFound,
    Invalid(String),
}

fn parse_callback(target: &str) -> CallbackParams {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != REDIRECT_PATH {
        return CallbackParams::NotFound;
    }
    let mut params = std::collections::BTreeMap::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = match percent_decode(key) {
            Ok(key) => key,
            Err(error) => return CallbackParams::Invalid(error),
        };
        let value = match percent_decode(value) {
            Ok(value) => value,
            Err(error) => return CallbackParams::Invalid(error),
        };
        params.insert(key, value);
    }
    let state = params.get("state").cloned();
    if let Some(error) = params.get("error") {
        let description = params
            .get("error_description")
            .map(String::as_str)
            .unwrap_or("");
        let message = if description.trim().is_empty() {
            format!("Linear authorization was not granted: {error}")
        } else {
            format!("Linear authorization was not granted: {error} ({description})")
        };
        return CallbackParams::Denied { message, state };
    }
    match params.get("code").filter(|code| !code.is_empty()).cloned() {
        Some(code) => CallbackParams::Code { code, state },
        None => CallbackParams::Denied {
            message: "Linear did not return an authorization code.".to_string(),
            state,
        },
    }
}

fn callback_page(title: &str, message: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title></head><body><h1>{title}</h1><p>{message}</p></body></html>"
    )
}

fn write_http_response(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn wait_for_callback(listener: &TcpListener, expected_state: &str) -> Result<String, LinearError> {
    let deadline = Instant::now() + SIGN_IN_TIMEOUT;
    loop {
        if Instant::now() >= deadline {
            return Err(LinearError::Other(
                "Linear sign-in timed out after five minutes. Try again.".to_string(),
            ));
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 1024];
                for _ in 0..16 {
                    match stream.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(read) => {
                            buffer.extend_from_slice(&chunk[..read]);
                            if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let request = String::from_utf8_lossy(&buffer);
                let target = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("");
                match parse_callback(target) {
                    CallbackParams::NotFound => {
                        write_http_response(&mut stream, "404 Not Found", "Not found");
                    }
                    CallbackParams::Code { code, state } => {
                        if state.as_deref() != Some(expected_state) {
                            let body = callback_page(
                                "Linear sign-in failed",
                                "This response does not belong to the current sign-in attempt. Return to Repotics and try again.",
                            );
                            write_http_response(&mut stream, "400 Bad Request", &body);
                            continue;
                        }
                        let body = callback_page(
                            "Signed in to Linear",
                            "You can close this tab and return to Repotics.",
                        );
                        write_http_response(&mut stream, "200 OK", &body);
                        return Ok(code);
                    }
                    CallbackParams::Denied { message, state } => {
                        if state.as_deref() != Some(expected_state) {
                            let body = callback_page(
                                "Linear sign-in failed",
                                "This response does not belong to the current sign-in attempt. Return to Repotics and try again.",
                            );
                            write_http_response(&mut stream, "400 Bad Request", &body);
                            continue;
                        }
                        let body = callback_page(
                            "Linear sign-in was not completed",
                            "You can close this tab and return to Repotics.",
                        );
                        write_http_response(&mut stream, "400 Bad Request", &body);
                        return Err(LinearError::Other(message));
                    }
                    CallbackParams::Invalid(_error) => {
                        let body = callback_page(
                            "Linear sign-in failed",
                            "The sign-in response was malformed. Return to Repotics and try again.",
                        );
                        write_http_response(&mut stream, "400 Bad Request", &body);
                        continue;
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => {
                return Err(LinearError::Other(format!(
                    "Could not receive the Linear callback: {error}"
                )));
            }
        }
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<f64>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

fn parse_token_response(
    status: Result<ureq::Response, ureq::Error>,
    signing_in: bool,
) -> Result<TokenPair, LinearError> {
    let response = match status {
        Ok(response) => response,
        Err(ureq::Error::Status(_, response)) => response,
        Err(ureq::Error::Transport(error)) => {
            return Err(LinearError::Other(format!(
                "Could not reach Linear: {error}"
            )));
        }
    };
    let status_code = response.status();
    let text = response.into_string().unwrap_or_default();
    let parsed: Result<TokenResponse, _> = serde_json::from_str(&text);
    if status_code >= 400 {
        let (code, description) = parsed
            .ok()
            .map(|token| {
                (
                    token.error.unwrap_or_default(),
                    token.error_description.unwrap_or_default(),
                )
            })
            .unwrap_or_else(|| (String::new(), text.trim().to_string()));
        let code = code.trim();
        let description = description.trim();
        let message = if code.is_empty() {
            if status_code == 400 || status_code == 401 {
                "Linear rejected the authorization.".to_string()
            } else {
                format!("Linear returned HTTP {status_code} while authorizing: {description}")
            }
        } else if matches!(code, "invalid_grant" | "invalid_token" | "expired_token") {
            "Linear authorization expired or was revoked. Sign in again.".to_string()
        } else if description.is_empty() {
            format!("Linear authorization failed ({code}).")
        } else {
            format!("Linear authorization failed ({code}): {description}")
        };
        if !signing_in && matches!(code, "invalid_grant" | "invalid_token" | "expired_token") {
            return Err(LinearError::SessionExpired(message));
        }
        if !signing_in && status_code == 400 && code.is_empty() {
            return Err(LinearError::SessionExpired(
                "Linear authorization expired or was revoked. Sign in again.".to_string(),
            ));
        }
        return Err(LinearError::Other(message));
    }
    let Ok(token) = parsed else {
        return Err(LinearError::Other(
            "Linear returned an unreadable token response.".to_string(),
        ));
    };
    let access_token = token.access_token.filter(|value| !value.trim().is_empty());
    let refresh_token = token.refresh_token.filter(|value| !value.trim().is_empty());
    let expires_in = token
        .expires_in
        .map(|seconds| seconds.max(0.0).round() as u64)
        .unwrap_or(3600);
    match (access_token, refresh_token) {
        (Some(access_token), Some(refresh_token)) => Ok(TokenPair {
            access_token,
            refresh_token,
            expires_in,
        }),
        _ => Err(LinearError::Other(
            "Linear returned incomplete credentials. Try signing in again.".to_string(),
        )),
    }
}

fn post_form(
    agent: &ureq::Agent,
    url: &str,
    pairs: &[(&str, &str)],
) -> Result<ureq::Response, ureq::Error> {
    agent
        .post(url)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .set("Accept", "application/json")
        .send_string(&form_encode(pairs))
}

fn exchange_code(
    agent: &ureq::Agent,
    client_id: &str,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
) -> Result<TokenPair, LinearError> {
    let response = post_form(
        agent,
        TOKEN_URL,
        &[
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", client_id),
            ("grant_type", "authorization_code"),
            ("code_verifier", verifier),
        ],
    );
    parse_token_response(response, true)
}

pub fn refresh_tokens(agent: &ureq::Agent, refresh_token: &str) -> Result<TokenPair, LinearError> {
    let client_id = client_id()?;
    let response = post_form(
        agent,
        TOKEN_URL,
        &[
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
            ("client_id", &client_id),
        ],
    );
    parse_token_response(response, false)
}

/// Revokes the Linear authorization; callers treat failures as best-effort.
pub fn revoke_token(
    agent: &ureq::Agent,
    token: &str,
    token_type_hint: &str,
) -> Result<(), LinearError> {
    let response = post_form(
        agent,
        REVOKE_URL,
        &[("token", token), ("token_type_hint", token_type_hint)],
    );
    match response {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(status, response))
            if status == 200 || status == 400 || status == 401 =>
        {
            let text = response.into_string().unwrap_or_default();
            log::warn!("Linear token revocation returned HTTP {status}: {text}");
            Ok(())
        }
        Err(ureq::Error::Status(status, _)) => Err(LinearError::Other(format!(
            "Linear token revocation returned HTTP {status}."
        ))),
        Err(ureq::Error::Transport(error)) => Err(LinearError::Other(format!(
            "Could not reach Linear to revoke the token: {error}"
        ))),
    }
}

/// Runs the browser authorization-code + PKCE flow and returns the complete connection.
pub fn sign_in() -> Result<LinearCredentials, LinearError> {
    let client_id = client_id()?;
    let redirect_uri = redirect_uri();
    let listener = TcpListener::bind(("127.0.0.1", REDIRECT_PORT)).map_err(|error| {
        LinearError::Other(format!(
            "Could not start Linear sign-in: could not listen on 127.0.0.1:{REDIRECT_PORT}: {error}. Close the application using that port and try again."
        ))
    })?;
    listener.set_nonblocking(true).map_err(|error| {
        LinearError::Other(format!(
            "Could not configure the Linear sign-in listener: {error}"
        ))
    })?;
    let pkce = pkce_pair();
    let state = random_state();
    let url = authorize_url(&client_id, &redirect_uri, &state, &pkce.challenge);
    open::that_detached(&url).map_err(|error| {
        LinearError::Other(format!(
            "Could not open the browser for Linear sign-in: {error}"
        ))
    })?;
    let code = wait_for_callback(&listener, &state)?;
    let agent = http_agent();
    let tokens = exchange_code(&agent, &client_id, &redirect_uri, &code, &pkce.verifier)?;
    let identity = fetch_viewer_identity(&agent, &tokens.access_token)?;
    Ok(LinearCredentials::new(
        identity.workspace_id,
        identity.workspace_name,
        identity.viewer_id,
        identity.viewer_name,
        tokens.access_token,
        tokens.refresh_token,
        tokens.expires_in,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_is_sha256_of_verifier() {
        let pair = pkce_pair();
        assert!(pair.verifier.len() >= 43);
        let digest = Sha256::digest(pair.verifier.as_bytes());
        assert_eq!(pair.challenge, BASE64.encode(digest));
    }

    #[test]
    fn authorize_url_encodes_parameters_and_never_includes_a_secret() {
        let url = authorize_url(
            "client 1",
            "http://127.0.0.1:45911/oauth/callback",
            "state+/",
            "challenge",
        );
        assert!(url.starts_with("https://linear.app/oauth/authorize?"));
        assert!(url.contains("client_id=client%201"));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A45911%2Foauth%2Fcallback"));
        assert!(url.contains("scope=read%2Cissues%3Acreate"));
        assert!(url.contains("state=state%2B%2F"));
        assert!(url.contains("code_challenge=challenge"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("actor=user"));
        assert!(!url.contains("client_secret"));
    }

    #[test]
    fn callback_parses_code_and_state_and_rejects_denial_or_wrong_path() {
        assert_eq!(
            parse_callback("/oauth/callback?code=abc&state=xyz"),
            CallbackParams::Code {
                code: "abc".to_string(),
                state: Some("xyz".to_string()),
            }
        );
        assert_eq!(
            parse_callback("/oauth/callback?code=a%2Bb&state=s%20t"),
            CallbackParams::Code {
                code: "a+b".to_string(),
                state: Some("s t".to_string()),
            }
        );
        assert!(matches!(
            parse_callback("/oauth/callback?error=access_denied&error_description=no"),
            CallbackParams::Denied { .. }
        ));
        assert_eq!(parse_callback("/favicon.ico"), CallbackParams::NotFound);
        assert!(matches!(
            parse_callback("/oauth/callback?state=xyz"),
            CallbackParams::Denied { .. }
        ));
    }

    #[test]
    fn forged_callbacks_do_not_end_sign_in_before_the_real_callback() {
        use std::io::{Read as _, Write as _};

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let client = std::thread::spawn(move || {
            let forged = [
                "/oauth/callback?error=access_denied&error_description=spoofed",
                "/oauth/callback?error=access_denied&state=wrong",
                "/oauth/callback?code=bad&state=wrong",
                "/oauth/callback?code=%zz&state=expected",
            ];
            for target in forged {
                let mut stream = TcpStream::connect(address).unwrap();
                let request = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
                stream.write_all(request.as_bytes()).unwrap();
                let _ = stream.shutdown(std::net::Shutdown::Write);
                let mut response = String::new();
                let _ = stream.read_to_string(&mut response);
                assert!(response.starts_with("HTTP/1.1 400"), "{response}");
            }
            let mut stream = TcpStream::connect(address).unwrap();
            let request =
                "GET /oauth/callback?code=good&state=expected HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
            stream.write_all(request.as_bytes()).unwrap();
            let _ = stream.shutdown(std::net::Shutdown::Write);
            let mut response = String::new();
            let _ = stream.read_to_string(&mut response);
            assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        });
        assert_eq!(wait_for_callback(&listener, "expected").unwrap(), "good");
        client.join().unwrap();
    }

    #[test]
    fn denial_with_the_expected_state_ends_sign_in() {
        use std::io::{Read as _, Write as _};

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let client = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(address).unwrap();
            let request = "GET /oauth/callback?error=access_denied&state=expected HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
            stream.write_all(request.as_bytes()).unwrap();
            let _ = stream.shutdown(std::net::Shutdown::Write);
            let mut response = String::new();
            let _ = stream.read_to_string(&mut response);
            assert!(response.starts_with("HTTP/1.1 400"), "{response}");
        });
        let error = wait_for_callback(&listener, "expected").unwrap_err();
        assert!(error.message().contains("access_denied"));
        client.join().unwrap();
    }

    #[test]
    fn form_encoding_matches_urlencoded_form_rules() {
        assert_eq!(
            form_encode(&[("code", "a+b c"), ("redirect_uri", "http://x/y")]),
            "code=a%2Bb%20c&redirect_uri=http%3A%2F%2Fx%2Fy"
        );
    }
}
