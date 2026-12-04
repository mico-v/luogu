use anyhow::{bail, Context, Result};
use reqwest::Url;
#[derive(Debug, PartialEq, Eq)]
pub enum FetchTarget {
    Problem(String),
    Training(i64),
    Contest(i64),
}
fn parse_training_id(raw: &str) -> Result<i64> {
    let id = raw
        .trim()
        .parse::<i64>()
        .with_context(|| format!("invalid training ID: {raw}"))?;
    if id <= 0 {
        bail!("training ID must be a positive integer");
    }
    Ok(id)
}

fn parse_luogu_url(raw: &str) -> Result<FetchTarget> {
    let url = if raw.starts_with("http://") || raw.starts_with("https://") {
        Url::parse(raw)
    } else {
        Url::parse(&format!("https://{raw}"))
    }
    .with_context(|| format!("invalid Luogu URL: {raw}"))?;

    if !matches!(url.host_str(), Some("www.luogu.com.cn" | "luogu.com.cn")) {
        bail!(
            "unsupported URL host: {}",
            url.host_str().unwrap_or("unknown")
        );
    }

    let segments: Vec<&str> = url
        .path_segments()
        .into_iter()
        .flatten()
        .filter(|segment| !segment.is_empty())
        .collect();
    match segments.as_slice() {
        ["problem", pid] => Ok(FetchTarget::Problem(pid.to_ascii_uppercase())),
        ["contest", id] => parse_training_id(id).map(FetchTarget::Contest),
        ["training", id] => parse_training_id(id).map(FetchTarget::Training),
        _ => bail!(
            "unsupported Luogu URL path: {} (expected /problem/<pid> or /training/<id>)",
            url.path()
        ),
    }
}

pub fn parse_fetch_target(raw: &str) -> Result<FetchTarget> {
    let raw = raw.trim();
    if raw.is_empty() {
        bail!("fetch target cannot be empty");
    }
    if raw.starts_with("http://") || raw.starts_with("https://") || raw.contains("luogu.com.cn") {
        return parse_luogu_url(raw);
    }

    if raw.contains(['\\', '\0']) || raw.contains("..") {
        bail!("invalid target");
    }
    let path = raw.trim_matches('/');
    if let Some(id) = path.strip_prefix("contest/") {
        return parse_training_id(id).map(FetchTarget::Contest);
    }
    if let Some(id) = path.strip_prefix("training/") {
        return parse_training_id(id).map(FetchTarget::Training);
    }
    if let Some(pid) = path.strip_prefix("problem/") {
        return Ok(FetchTarget::Problem(pid.to_ascii_uppercase()));
    }
    if path.chars().all(|ch| ch.is_ascii_digit()) {
        return parse_training_id(path).map(FetchTarget::Training);
    }

    Ok(FetchTarget::Problem(path.to_ascii_uppercase()))
}

pub fn problem_id(raw: &str) -> Result<String> {
    match parse_fetch_target(raw)? {
        FetchTarget::Problem(pid) => {
            crate::storage::validate_problem_id(&pid)?;
            Ok(pid)
        }
        _ => bail!("expected a problem ID or /problem/<id> URL"),
    }
}
pub fn resolve_problem(
    raw: Option<&str>,
    base: &std::path::Path,
) -> Result<(String, std::path::PathBuf)> {
    if let Some(raw) = raw {
        let pid = problem_id(raw)?;
        let path = crate::storage::problem_dir(base, &pid)?;
        return Ok((pid, path));
    }
    let cwd = std::env::current_dir()?.canonicalize()?;
    for path in cwd.ancestors() {
        let marker = path.join(crate::problem::MANIFEST);
        if marker.is_file() {
            let m = crate::problem::read_manifest(path)?;
            return Ok((problem_id(&m.record.pid)?, path.to_path_buf()));
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if crate::storage::validate_problem_id(name).is_ok()
                && base.join(name).canonicalize().ok().as_deref() == Some(path)
            {
                return Ok((name.to_ascii_uppercase(), path.to_path_buf()));
            }
        }
    }
    bail!("cannot infer a unique problem from the current directory; pass a problem ID")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_problem_targets() {
        assert_eq!(
            parse_fetch_target("P1000").unwrap(),
            FetchTarget::Problem("P1000".to_string())
        );
        assert_eq!(
            parse_fetch_target("https://www.luogu.com.cn/problem/P1000?foo=bar").unwrap(),
            FetchTarget::Problem("P1000".to_string())
        );
    }

    #[test]
    fn parses_training_targets() {
        for target in [
            "100",
            "training/100",
            "https://www.luogu.com.cn/training/100",
            "https://www.luogu.com.cn/training/100/",
        ] {
            assert_eq!(
                parse_fetch_target(target).unwrap(),
                FetchTarget::Training(100),
                "target: {target}"
            );
        }
    }

    #[test]
    fn rejects_unsupported_urls() {
        assert_eq!(
            parse_fetch_target("https://www.luogu.com.cn/contest/100").unwrap(),
            FetchTarget::Contest(100)
        );
        assert!(parse_fetch_target("https://example.com/training/100").is_err());
    }
}
