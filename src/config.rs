use std::fs;

use serde::Deserialize;
use toml::from_str;

#[derive(Deserialize)]
pub struct MaestroConfig {
    server: Server,
    routes: Vec<Route>,
}

#[derive(Deserialize)]
struct Server {
    host: String,
    port: u16,
}

#[derive(Deserialize)]
pub struct Route {
    pub path: String,
    pub target: String,
}

impl MaestroConfig {
    pub fn from_file(path: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let content = fs::read_to_string(path)?;
        let maestro_config: MaestroConfig = from_str(&content)?;
        Ok(maestro_config)
    }

    pub fn server_addr(&self) -> (&str, u16) {
        (self.server.host.as_str(), self.server.port)
    }

    pub fn routes(&self) -> &Vec<Route> {
        &self.routes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_file_errors_on_missing_file() {
        assert!(MaestroConfig::from_file("does-not-exist.toml").is_err());
    }

    #[test]
    fn from_file_errors_on_malformed_toml() {
        let path = std::env::temp_dir().join("maestro-test-malformed.toml");
        fs::write(&path, "this is not valid toml [[[").unwrap();

        let result = MaestroConfig::from_file(path.to_str().unwrap());

        let _ = fs::remove_file(&path);
        assert!(result.is_err());
    }
}
