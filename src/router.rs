use std::error::Error;
use std::fmt;

use hyper::Uri;

use crate::config::Route;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedRoute {
    pub path: String,
    pub scheme: String,
    pub authority: String,
}

#[derive(Debug)]
pub struct RouteParseError {
    path: String,
    target: String,
    reason: String,
}

impl fmt::Display for RouteParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid target \"{}\" for route \"{}\": {}",
            self.target, self.path, self.reason
        )
    }
}

impl Error for RouteParseError {}

/// Parses each route's `target` into scheme + authority once at startup,
/// so a bad target fails fast instead of surfacing per-request later.
pub fn parse_routes(routes: &[Route]) -> Result<Vec<ParsedRoute>, Box<dyn Error>> {
    routes
        .iter()
        .map(|route| {
            let err = |reason: &str| -> Box<dyn Error> {
                Box::new(RouteParseError {
                    path: route.path.clone(),
                    target: route.target.clone(),
                    reason: reason.to_string(),
                })
            };

            let uri: Uri = route
                .target
                .parse()
                .map_err(|e: hyper::http::uri::InvalidUri| err(&e.to_string()))?;

            let scheme = uri.scheme_str().ok_or_else(|| err("missing scheme"))?;
            let authority = uri.authority().ok_or_else(|| err("missing authority"))?;

            Ok(ParsedRoute {
                path: route.path.clone(),
                scheme: scheme.to_string(),
                authority: authority.to_string(),
            })
        })
        .collect()
}

/// Longest-prefix, segment-aware route match. `/` acts as a catch-all
/// (priority 0) so it never outranks a more specific route regardless of
/// declaration order. On an exact priority tie (e.g. a duplicated path),
/// the first-declared route wins.
pub fn find_route<'a>(routes: &'a [ParsedRoute], path: &str) -> Option<&'a ParsedRoute> {
    let mut best: Option<(&ParsedRoute, usize)> = None;

    for route in routes {
        let priority = if route.path == "/" {
            Some(0)
        } else {
            let trimmed = route.path.trim_end_matches('/');
            if path == trimmed || path.starts_with(&format!("{trimmed}/")) {
                Some(trimmed.len())
            } else {
                None
            }
        };

        let Some(priority) = priority else { continue };

        match best {
            Some((_, best_priority)) if priority <= best_priority => {}
            _ => best = Some((route, priority)),
        }
    }

    best.map(|(route, _)| route)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(path: &str, authority: &str) -> ParsedRoute {
        ParsedRoute {
            path: path.to_string(),
            scheme: "http".to_string(),
            authority: authority.to_string(),
        }
    }

    #[test]
    fn exact_match() {
        let routes = vec![route("/api", "a")];
        assert_eq!(find_route(&routes, "/api").unwrap().authority, "a");
    }

    #[test]
    fn nested_path_match() {
        let routes = vec![route("/api", "a")];
        assert_eq!(find_route(&routes, "/api/users").unwrap().authority, "a");
    }

    #[test]
    fn segment_boundary_is_respected() {
        let routes = vec![route("/api", "a")];
        assert!(find_route(&routes, "/apikey").is_none());
    }

    #[test]
    fn catch_all_is_fallback() {
        let routes = vec![route("/api", "a"), route("/", "root")];
        assert_eq!(find_route(&routes, "/other").unwrap().authority, "root");
        assert_eq!(find_route(&routes, "/api").unwrap().authority, "a");
    }

    #[test]
    fn declaration_order_does_not_matter() {
        let routes = vec![route("/", "root"), route("/api", "a")];
        assert_eq!(find_route(&routes, "/api/x").unwrap().authority, "a");
    }

    #[test]
    fn no_catch_all_means_no_match_is_possible() {
        let routes = vec![route("/api", "a")];
        assert!(find_route(&routes, "/nope").is_none());
    }

    #[test]
    fn duplicate_paths_first_declared_wins() {
        let routes = vec![route("/api", "first"), route("/api", "second")];
        assert_eq!(find_route(&routes, "/api").unwrap().authority, "first");
    }

    #[test]
    fn parse_routes_extracts_scheme_and_authority() {
        let routes = vec![Route {
            path: "/api".to_string(),
            target: "http://localhost:3000".to_string(),
        }];
        let parsed = parse_routes(&routes).unwrap();
        assert_eq!(parsed[0].scheme, "http");
        assert_eq!(parsed[0].authority, "localhost:3000");
    }

    #[test]
    fn parse_routes_rejects_target_without_authority() {
        let routes = vec![Route {
            path: "/api".to_string(),
            target: "not-a-url".to_string(),
        }];
        assert!(parse_routes(&routes).is_err());
    }
}
