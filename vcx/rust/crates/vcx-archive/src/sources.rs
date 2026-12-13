//! The provider threads a record owns, and where each of their files belongs: an artifact is stored as the name of a
//! root and a path under it, so it can be put back wherever that root is.

#[cfg(test)]
mod tests;

use crate::error::{Error, Result, refuse};
use crate::files::{digest, hex};
use crate::paths::{self, is_symlink, resolve, rooted_path, validate_ancestors};
use crate::providers;
use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;
use vcx_config::{Json, Provider};

const ROOT_DIGITS: usize = 16;
const UUID_DIGITS: usize = 32;

/// What tells one provider thread from another, whatever else its source says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Identity {
    pub provider: Provider,
    pub home: String,
    pub thread: String,
}

pub(crate) fn required<'a>(value: &'a Json, key: &str) -> Result<&'a Json> {
    value.get(key).ok_or_else(|| Error::new(format!("The archive needs {key}")))
}

pub(crate) fn text<'a>(value: &'a Json, key: &str) -> Result<&'a str> {
    required(value, key)?.as_str().ok_or_else(|| Error::new(format!("{key} is not a text")))
}

/// The items under `key`, none when it is missing.
pub(crate) fn list<'a>(value: &'a Json, key: &str) -> Result<&'a [Json]> {
    value.get(key).map_or(Ok(&[]), |items| items.as_array().ok_or_else(|| Error::new(format!("{key} is not a list"))))
}

/// An id however it is dashed, in capitals or not.
pub(crate) fn identifier(text: &str) -> Result<Uuid> {
    let digits = text.replace("urn:", "").replace("uuid:", "").trim_matches(['{', '}']).replace('-', "");
    let value = u128::from_str_radix(&digits, 16).ok().filter(|_| digits.len() == UUID_DIGITS && !digits.starts_with('+'));
    value.map(Uuid::from_u128).ok_or_else(|| Error::new("badly formed hexadecimal UUID string"))
}

/// A thread without the name of its provider before it.
pub(crate) fn unprefixed(thread: &str) -> &str {
    thread.split_once(':').map_or(thread, |(_, raw)| raw)
}

pub(crate) fn provider(source: &Json) -> Result<Provider> {
    Provider::named(text(source, "provider")?).ok_or_else(|| Error::new("Unsupported native history provider"))
}

pub(crate) fn identity(source: &Json) -> Result<Identity> {
    let provider = provider(source)?;
    let thread = identifier(unprefixed(text(source, "threadId")?))?.to_string();
    let home = paths::text(&validate_ancestors(&resolve(Path::new(text(source, "home")?))?)?)?;
    Ok(Identity { provider, home, thread })
}

impl Identity {
    /// The name the artifacts of this source carry.
    pub fn key(&self) -> String {
        hex(&digest(format!("{}\0{}\0{}", self.provider.name(), self.home, self.thread).as_bytes()))
    }

    /// The name of its home among the record's roots: the provider's, unless the home is another profile's.
    pub fn root_name(&self, homes: &Json) -> String {
        let current = homes.get(self.provider.name()).and_then(Json::as_str).filter(|home| !home.is_empty());
        if current.is_some_and(|home| resolve(Path::new(home)).is_ok_and(|home| home == Path::new(&self.home))) {
            return self.provider.name().to_owned();
        }
        format!("{}-{}", self.provider.name(), &hex(&digest(self.home.as_bytes()))[..ROOT_DIGITS])
    }
}

/// A record's sources, one per thread, each home resolved; a record from before sources were kept has its own thread.
pub(crate) fn sources(record: &Json, homes: &Json) -> Result<Vec<Json>> {
    let own;
    let values = match record.get("nativeSources").filter(|sources| sources.truthy()) {
        Some(sources) => sources.as_array().ok_or_else(|| Error::new("nativeSources is not a list"))?,
        None => {
            let provider = text(record, "provider")?;
            let home = homes.get(provider).cloned().unwrap_or_else(|| Json::from(""));
            let hint = record.get("nativeHistoryPath").cloned().unwrap_or(Json::Null);
            own = [Json::from([("provider", Json::from(provider)), ("home", home), ("threadId", required(record, "threadId")?.clone()), ("nativeHistoryPath", hint)])];
            &own[..]
        }
    };
    let mut found: Vec<(Identity, Json)> = Vec::new();
    for source in values {
        let identity = identity(source)?;
        if !Path::new(text(source, "home")?).is_absolute() {
            return refuse("Unsafe native history root");
        }
        let mut resolved = source.clone();
        resolved.set("home", Json::from(identity.home.as_str()));
        match found.iter_mut().find(|(known, _)| *known == identity) {
            Some((_, slot)) => *slot = resolved,
            None => found.push((identity, resolved)),
        }
    }
    Ok(found.into_iter().map(|(_, source)| source).collect())
}

pub(crate) fn identities(sources: &[Json]) -> Result<Vec<Identity>> {
    sources.iter().map(identity).collect()
}

/// Every file of a source, in order. A source without its transcript is refused unless `allow_missing`, or unless its
/// thread was never written to.
pub(crate) fn native_files(source: &Json, allow_missing: bool) -> Result<Vec<PathBuf>> {
    let identity = identity(source)?;
    let home = Path::new(&identity.home);
    let hint = match source.get("nativeHistoryPath").filter(|hint| hint.truthy()) {
        Some(hint) => Some(Path::new(hint.as_str().ok_or_else(|| Error::new("nativeHistoryPath is not a text"))?)),
        None => None,
    };
    let Some(found) = providers::of(identity.provider).files(home, &identity.thread, hint)? else { return Ok(Vec::new()) };
    if found.transcripts.is_empty() && !allow_missing && !source.get("pendingCreation").is_some_and(Json::truthy) {
        return refuse("Native history is missing; source files kept");
    }
    let files: BTreeSet<PathBuf> = found.transcripts.into_iter().chain(found.others).collect();
    for file in &files {
        if !resolve(&validate_ancestors(file)?)?.starts_with(home) {
            return refuse("Unsafe native history source");
        }
    }
    Ok(files.into_iter().collect())
}

/// The root an artifact is stored under, the longest one that holds it, and its path there.
pub(crate) fn locator(path: &Path, roots: &Json) -> Result<(String, String)> {
    let mut roots: Vec<(&str, &str)> = roots.entries().map(|(name, _)| Ok((name, text(roots, name)?))).collect::<Result<_>>()?;
    roots.sort_by_key(|(_, base)| Reverse(base.chars().count()));
    for (name, base) in roots {
        if let Ok(absolute) = rooted_path(path, Path::new(base)) {
            return Ok((name.to_owned(), paths::text(absolute.strip_prefix(resolve(Path::new(base))?)?)?));
        }
    }
    refuse("Artifact is outside the native history roots")
}

/// Where a stored artifact belongs on the disk: under its root, through no link.
pub(crate) fn artifact_path(roots: &Json, root: &str, relative: &str) -> Result<PathBuf> {
    let base = validate_ancestors(&resolve(Path::new(text(roots, root)?))?)?;
    let path = validate_ancestors(&base.join(relative))?;
    let climbs = Path::new(relative).components().any(|part| matches!(part, Component::ParentDir | Component::RootDir));
    if climbs || is_symlink(&path)? || !resolve(&path)?.starts_with(&base) {
        return refuse("Unsafe archive artifact path");
    }
    Ok(path)
}
