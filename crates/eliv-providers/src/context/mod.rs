//! Resolve project intent into per-launch additions for an official CLI.
//! Called on blocking workers (path comparisons may touch the filesystem).
pub mod discovery;
pub mod sources;
#[cfg(test)]
mod tests;

use eliv_core::{
    ContextDelivery, ContextFeature, ContextReadiness, ContextReport, ContextSource, FolderAccess,
    ProjectFolder,
};
use std::{collections::BTreeMap, path::Path};

pub const ENV_KEY: &str = "ELIV_PROJECT_CONTEXT";

pub struct Request<'a> {
    pub folders: &'a [ProjectFolder],
    pub args: &'a [String],
    /// Project, then profile, in order of precedence.
    pub env: &'a [&'a BTreeMap<String, String>],
    pub legacy: &'a [ContextSource],
    pub exe: Option<&'a Path>,
}

#[derive(Default)]
pub struct Plan {
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub reports: Vec<ContextReport>,
}

fn source(f: &ProjectFolder) -> Option<ContextSource> {
    (f.instructions.is_some() || f.skills.is_some()).then(|| ContextSource {
        root: f.root.clone(),
        guide: f.instructions.clone(),
        skills: f.skills.clone(),
    })
}

impl Request<'_> {
    pub(crate) fn env_value(&self, name: &str) -> Option<String> {
        self.env
            .iter()
            .find_map(|layer| {
                layer
                    .iter()
                    .find(|(key, _)| {
                        *key == name || (cfg!(windows) && key.eq_ignore_ascii_case(name))
                    })
                    .map(|(_, value)| value.clone())
            })
            .or_else(|| std::env::var(name).ok())
    }

    pub(crate) fn sources(&self) -> Vec<ContextSource> {
        self.folders.iter().filter_map(source).collect()
    }

    pub(crate) fn has_path(&self, flag: &str, value: &str, variadic: bool) -> bool {
        let key = discovery::path_key(value);
        let mut reading = false;
        for arg in self.args.iter().take_while(|a| *a != "--") {
            if arg == flag {
                reading = true;
                continue;
            }
            let path = if let Some(path) = arg.strip_prefix(flag).and_then(|s| s.strip_prefix('='))
            {
                reading = false;
                path
            } else if reading && !arg.starts_with('-') {
                reading = variadic;
                arg.as_str()
            } else {
                reading = false;
                continue;
            };
            if Path::new(path).is_absolute() && discovery::path_key(path) == key {
                return true;
            }
        }
        false
    }

    pub(crate) fn access(&self, plan: &mut Plan, variadic: bool, detail: &str) -> Vec<String> {
        let mut paths = Vec::new();
        for f in self.folders {
            if self.has_path("--add-dir", &f.root, variadic) {
                plan.report(
                    f, ContextFeature::Access, ContextReadiness::Ready, ContextDelivery::Native,
                    "Already supplied by --add-dir. Remove that launch flag separately to stop requesting access.",
                );
            } else if f.access == FolderAccess::Workspace {
                paths.push(f.root.clone());
                plan.report(
                    f,
                    ContextFeature::Access,
                    ContextReadiness::Ready,
                    ContextDelivery::Native,
                    detail,
                );
            }
        }
        paths
    }
}

impl Plan {
    pub(crate) fn report(
        &mut self,
        f: &ProjectFolder,
        feature: ContextFeature,
        readiness: ContextReadiness,
        delivery: ContextDelivery,
        detail: &str,
    ) {
        self.reports.push(ContextReport {
            root: f.root.clone(),
            feature,
            readiness,
            delivery,
            detail: detail.to_string(),
        });
    }

    pub(crate) fn add_dirs(&mut self, paths: Vec<String>) {
        for path in paths {
            self.args.extend(["--add-dir".into(), path]);
        }
    }

    pub(crate) fn hook_reports(
        &mut self,
        r: &Request<'_>,
        readiness: ContextReadiness,
        detail: &str,
    ) {
        for f in r.folders {
            if f.instructions.is_some() {
                self.report(
                    f,
                    ContextFeature::Instructions,
                    readiness,
                    ContextDelivery::ProviderSupplied,
                    detail,
                );
            }
            if f.skills.is_some() {
                self.report(
                    f,
                    ContextFeature::Skills,
                    readiness,
                    ContextDelivery::IndexOnly,
                    detail,
                );
            }
        }
    }

    pub(crate) fn hook(&mut self, sources: &[ContextSource]) -> Result<(), String> {
        if !sources.is_empty() {
            sources::validate(sources)?;
            self.env.insert(
                ENV_KEY.into(),
                serde_json::to_string(sources).map_err(|e| e.to_string())?,
            );
        }
        Ok(())
    }
}
