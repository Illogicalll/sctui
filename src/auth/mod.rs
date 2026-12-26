mod oauth;
mod refresh;
mod token;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

pub use oauth::authenticate;
pub use refresh::{start_auto_refresh, startup_token, try_refresh_token};
pub use token::{Token, config_dir, take_save_warning};
use token::load_token;

/// How the latest login is going, until the UI shows it: `Err` for a failure.
static LOGIN_NOTICE: Mutex<Option<Result<String, String>>> = Mutex::new(None);

pub fn set_login_notice(notice: Result<String, String>) {
    *LOGIN_NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = Some(notice);
}

pub fn take_login_notice() -> Option<Result<String, String>> {
    LOGIN_NOTICE.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// A login succeeded and the UI has not refreshed the library since. It may be another
/// account, so everything shown is fetched again.
static SIGNED_IN: AtomicBool = AtomicBool::new(false);

pub fn set_signed_in() {
    SIGNED_IN.store(true, Ordering::Relaxed);
}

pub fn take_signed_in() -> bool {
    SIGNED_IN.swap(false, Ordering::Relaxed)
}

/// What asked for a browser login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginReason {
    /// The palette's `sign_in_again`.
    Manual,
    /// The refresher: SoundCloud turned the refresh token down.
    Rejected,
}

/// Whether a login request opens the browser. Once a login the refresher asked for
/// fails (nobody finished it in time, say), its later requests are turned away until
/// a login succeeds, so an unattended app does not open a browser tab every hour. The
/// palette's `sign_in_again` always goes through.
#[derive(Debug, Default)]
pub struct LoginGate {
    auto_gave_up: bool,
}

impl LoginGate {
    pub fn admits(&self, reason: LoginReason) -> bool {
        reason == LoginReason::Manual || !self.auto_gave_up
    }

    pub fn finished(&mut self, reason: LoginReason, succeeded: bool) {
        if succeeded {
            self.auto_gave_up = false;
        } else if reason == LoginReason::Rejected {
            self.auto_gave_up = true;
        }
    }
}

/// Cloudflare Worker that holds the SoundCloud client secret (source in `worker/`). It adds the
/// secret to the two token requests and forwards them to SoundCloud; nothing else goes through it.
/// Override at build time with `SCTUI_AUTH_RELAY` to test against a local `wrangler dev`.
const AUTH_RELAY: &str = match option_env!("SCTUI_AUTH_RELAY") {
    Some(url) => url,
    None => "https://sctui.w-murphy.com",
};

/// POST form `params` to the relay and persist the returned token (which is returned
/// whether or not it could be written, see `Token::save`). Sends an explicit User-Agent
/// because the zone's Cloudflare WAF rejects some generic client signatures (error 1010).
fn relay_post(path: &str, params: &[(&str, &str)]) -> anyhow::Result<Token> {
    let token = crate::http::blocking_builder()
        .user_agent(concat!("sctui/", env!("CARGO_PKG_VERSION")))
        .build()?
        .post(format!("{AUTH_RELAY}{path}"))
        .form(params)
        .send()?
        .error_for_status()?
        .json::<Token>()?;
    Ok(token.save())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unfinished_automatic_login_is_not_reopened_until_one_succeeds() {
        let mut gate = LoginGate::default();
        assert!(gate.admits(LoginReason::Rejected));
        gate.finished(LoginReason::Rejected, false);
        assert!(!gate.admits(LoginReason::Rejected), "the refresher must not reopen the browser");
        assert!(gate.admits(LoginReason::Manual), "the palette always can");
        gate.finished(LoginReason::Manual, false);
        assert!(!gate.admits(LoginReason::Rejected));
        gate.finished(LoginReason::Manual, true);
        assert!(gate.admits(LoginReason::Rejected));
    }
}
