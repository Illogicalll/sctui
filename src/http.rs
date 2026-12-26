//! Every HTTP client is made here. Clients trust the bundled roots and the system's:
//! a network that inspects HTTPS signs with its own authority, which only the system
//! trusts. The system roots are read once per run. On macOS reading them takes about
//! 120 ms, and a client is made for almost every request.

use std::sync::LazyLock;

static SYSTEM_ROOTS: LazyLock<Vec<reqwest::Certificate>> = LazyLock::new(|| {
    rustls_native_certs::load_native_certs()
        .certs
        .iter()
        .filter_map(|der| reqwest::Certificate::from_der(der).ok())
        // A client fails to build on a root rustls cannot use; leave those out.
        .filter(|cert| reqwest::Client::builder().add_root_certificate(cert.clone()).build().is_ok())
        .collect()
});

pub fn builder() -> reqwest::ClientBuilder {
    SYSTEM_ROOTS.iter().cloned().fold(reqwest::Client::builder(), |b, cert| b.add_root_certificate(cert))
}

pub fn blocking_builder() -> reqwest::blocking::ClientBuilder {
    SYSTEM_ROOTS.iter().cloned().fold(reqwest::blocking::Client::builder(), |b, cert| b.add_root_certificate(cert))
}

/// Panics like `reqwest::Client::new` if the client cannot be built.
pub fn client() -> reqwest::Client {
    builder().build().expect("failed to build the HTTP client")
}

/// Panics like `reqwest::blocking::Client::new` if the client cannot be built.
pub fn blocking_client() -> reqwest::blocking::Client {
    blocking_builder().build().expect("failed to build the HTTP client")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reading the system roots is what is slow; building a client with them is not.
    #[test]
    fn a_client_is_cheap_once_the_system_roots_are_read() {
        let _ = client();
        let started = std::time::Instant::now();
        for _ in 0..10 {
            let _ = client();
            let _ = blocking_client();
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "{:?} for 20 clients", started.elapsed());
    }
}
