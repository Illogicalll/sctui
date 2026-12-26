use anyhow::{Result, anyhow};
use std::time::{Duration, Instant};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::{Rng, distributions::Alphanumeric};
use sha2::{Digest, Sha256};
use tiny_http::{Response, Server};
use reqwest::Url;

use super::relay_post;
use super::token::Token;

/// Public OAuth client identifier. It names the app, not any account, and is useless without the
/// client secret, which only the auth relay holds. It is visible in every user's browser URL bar.
const CLIENT_ID: &str = "XTV3fHQiqa6P4CVB5JH9Y452wVTGFyvu";
/// Must match `REDIRECT_URI` in `worker/src/index.js` and the one registered for the SoundCloud
/// app, which takes exactly one. The port is deliberately obscure: 8080 was often taken by
/// something else. It sits below every OS's ephemeral range and clear of browsers' blocked ports.
const REDIRECT_URI: &str = "http://127.0.0.1:28513/callback";
/// Where the callback server listens: the host and port of `REDIRECT_URI`.
const CALLBACK_ADDR: &str = "127.0.0.1:28513";
/// How long the browser has to come back before the port is given up.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

fn random_alnum(n: usize) -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(n)
        .map(char::from)
        .collect()
}

fn generate_code_challenge(verifier: &str) -> String {
    let hash = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(hash)
}

pub fn authenticate() -> Result<Token> {
    let code_verifier = random_alnum(64);
    let code_challenge = generate_code_challenge(&code_verifier);
    let state = random_alnum(56);
    let auth_url = format!(
        "https://secure.soundcloud.com/authorize?client_id={CLIENT_ID}&redirect_uri={REDIRECT_URI}&response_type=code&code_challenge={code_challenge}&code_challenge_method=S256&state={state}"
    );
    // Listen before opening the browser: an app already authorised can be redirected at once.
    let server = Server::http(CALLBACK_ADDR)
        .map_err(|e| anyhow!("Failed to start the login callback server, is {CALLBACK_ADDR} in use? {e}"))?;
    webbrowser::open(&auth_url)?;

    let code = wait_for_code(&server, &state, LOGIN_TIMEOUT)?;
    // The relay adds client_id, client_secret, grant_type and redirect_uri.
    relay_post("/token", &[("code", &code), ("code_verifier", &code_verifier)])
}

fn wait_for_code(server: &Server, state: &str, timeout: Duration) -> Result<String> {
    let deadline = Instant::now() + timeout;
    loop {
        let Some(request) = server.recv_timeout(deadline.saturating_duration_since(Instant::now()))? else {
            return Err(anyhow!("Timed out waiting for the browser login"));
        };
        let url_str = format!("http://{CALLBACK_ADDR}{}", request.url());
        let parsed = Url::parse(&url_str)?;
        if parsed.path() == "/callback" {
            let query_pairs = parsed.query_pairs();
            let code_opt = query_pairs
                .clone()
                .find(|(k, _)| k == "code")
                .map(|(_, v)| v.into_owned());
            let state_opt = query_pairs
                .clone()
                .find(|(k, _)| k == "state")
                .map(|(_, v)| v.into_owned());
            if let (Some(code), Some(returned_state)) = (code_opt, state_opt) {
                if returned_state != state {
                    let response =
                        Response::from_string("Invalid state parameter").with_status_code(400);
                    request.respond(response)?;
                    return Err(anyhow!("CSRF state mismatch"));
                }
                let response =
                    Response::from_string("Authentication successful! You can close this window.");
                request.respond(response)?;
                return Ok(code);
            } else {
                let response = Response::from_string("Missing code or state").with_status_code(400);
                request.respond(response)?;
                return Err(anyhow!("Missing code or state in callback"));
            }
        } else {
            let response = Response::from_string("Not found").with_status_code(404);
            request.respond(response)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_nobody_finishes_times_out() {
        let server = Server::http("127.0.0.1:0").unwrap();
        let waited = wait_for_code(&server, "state", Duration::from_millis(20));
        assert!(waited.is_err_and(|e| e.to_string().contains("Timed out")));
    }

    #[test]
    fn the_relay_and_the_callback_server_use_the_redirect_uri() {
        assert_eq!(REDIRECT_URI, format!("http://{CALLBACK_ADDR}/callback"));
        let relay = include_str!("../../worker/src/index.js");
        assert!(relay.contains(&format!("const REDIRECT_URI = \"{REDIRECT_URI}\";")), "worker/src/index.js has another redirect URI");
    }
}
