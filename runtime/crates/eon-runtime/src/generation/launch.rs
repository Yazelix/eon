//! Namespace arbitration; lifecycle ownership remains with the selected lifetime.
use super::{
    Identity, MAX_GENERATIONS, Namespace, cleanup_metadata, discovery::probe_verified_generation,
    generation_candidates, generation_inventory, preferred_generation, valid_generation,
};
use crate::{
    cli::Inputs,
    control::EndpointFailureKind,
    supervisor::{
        LifecycleLock, lock_supervisor_lifecycle, prepare_runtime, request_id,
        supervisor_lock_path, try_lock_supervisor_lifecycle, validate_private_directory,
    },
};
use std::{
    collections::hash_map::RandomState, fs::DirBuilder, hash::BuildHasher,
    os::unix::fs::DirBuilderExt, path::PathBuf,
};

pub(crate) struct NamespaceLock<'a> {
    namespace: Namespace<'a>,
    file: LifecycleLock,
}

impl<'a> NamespaceLock<'a> {
    pub(crate) fn acquire(namespace: Namespace<'a>) -> Result<Self, String> {
        namespace.parent()?;
        validate_private_directory(namespace.root)?;
        Ok(Self {
            namespace,
            file: lock_supervisor_lifecycle(&namespace.root.join("launch.lock"))?,
        })
    }

    pub(crate) fn try_acquire(namespace: Namespace<'a>) -> Result<Option<Self>, String> {
        namespace.parent()?;
        validate_private_directory(namespace.root)?;
        Ok(
            try_lock_supervisor_lifecycle(&namespace.root.join("launch.lock"))?
                .map(|file| Self::inherited(namespace, file)),
        )
    }

    pub(crate) fn inherited(namespace: Namespace<'a>, file: LifecycleLock) -> Self {
        Self { namespace, file }
    }

    pub(crate) fn lock(&self) -> &LifecycleLock {
        &self.file
    }

    pub(crate) fn inventory(&self) -> Result<Vec<(std::ffi::OsString, PathBuf)>, String> {
        let inventory = generation_inventory(self.namespace)?;
        if inventory.count <= MAX_GENERATIONS {
            return inventory.bounded();
        }
        for (id, runtime) in inventory.entries {
            let Some(id) = id.to_str().filter(|id| valid_generation(id)) else {
                continue;
            };
            if validate_private_directory(&runtime).is_err() {
                continue;
            }
            if let Ok(Some(_lifecycle)) =
                try_lock_supervisor_lifecycle(&supervisor_lock_path(self.namespace.root, id))
            {
                // Existing cleanup retains every host, unknown object and unsafe record.
                let _ = cleanup_metadata(&runtime);
            }
        }
        generation_candidates(self.namespace)
    }

    /// Metadata matches, excluding an existing owner's own lifetime when checking publication.
    pub(crate) fn matching(
        &self,
        build: &str,
        exclude: Option<&str>,
    ) -> Result<Vec<String>, String> {
        let mut matches = Vec::new();
        for (id, runtime) in self.inventory()? {
            let id = id
                .to_str()
                .filter(|id| valid_generation(id))
                .ok_or_else(|| format!("invalid lifetime directory {}", runtime.display()))?;
            validate_private_directory(&runtime)?;
            // A lifetime without its committed record has no active build.
            let active = Identity::read(&runtime)?.map(|record| record.active_build);
            if Some(id) != exclude && active.as_deref() == Some(build) {
                matches.push(id.into());
            }
        }
        Ok(matches)
    }

    pub(crate) fn require_available(&self, build: &str, generation: &str) -> Result<(), String> {
        if self.matching(build, Some(generation))?.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "active build {build} already occupies another lifetime in this namespace"
            ))
        }
    }

    /// S2b's preparatory owner; public Update will consume it after adoption is implemented.
    #[cfg_attr(not(test), allow(dead_code, reason = "prepared for Update adoption"))]
    pub(crate) fn publish_active(
        &self,
        expected: &Identity,
        next: &Identity,
        _lifecycle: &LifecycleLock,
    ) -> Result<(), String> {
        if next.generation != expected.generation || next.created_build != expected.created_build {
            return Err("active publication cannot change lifetime or creation build".into());
        }
        let runtime = self.namespace.lifetime(&expected.generation)?;
        if Identity::read(&runtime)?.as_ref() != Some(expected) {
            return Err("active publication does not match the committed identity".into());
        }
        self.require_available(&next.active_build, &expected.generation)?;
        next.publish(&runtime)
    }

    pub(crate) fn select(&self, build: &str) -> Result<Option<String>, String> {
        let matches = self.matching(build, None)?;
        if matches.len() <= 1 {
            // The normal launch probe validates the sole owner, including teardown races.
            return Ok(matches.into_iter().next());
        }
        let mut live = Vec::new();
        let parent = self.namespace.parent()?;
        for id in &matches {
            match probe_verified_generation(&parent.join(id), id, None) {
                Ok(info) if info.active_build == build => live.push(id.clone()),
                Ok(_) => {
                    return Err(format!(
                        "supervisor and identity disagree for lifetime {id}"
                    ));
                }
                Err(error) if error.kind == EndpointFailureKind::Dead => {}
                Err(error)
                    if matches!(
                        error.kind,
                        EndpointFailureKind::Unreachable | EndpointFailureKind::Starting
                    ) =>
                {
                    live.push(id.clone())
                }
                Err(error) => return Err(format!("cannot select lifetime {id}: {}", error.detail)),
            }
        }
        let matches = if live.is_empty() { matches } else { live };
        let candidates = matches
            .iter()
            .map(|id| (id.as_str(), build))
            .collect::<Vec<_>>();
        preferred_generation(build, &candidates)
            .map(|id| Some(id.into()))
            .ok_or_else(|| {
                format!(
                    "ambiguous lifetimes for active build {build}: {}",
                    matches.join(", ")
                )
            })
    }

    pub(crate) fn allocate(&self, inputs: &Inputs) -> Result<String, String> {
        let build = super::current_generation(inputs)?;
        let parent = self.namespace.parent()?;
        prepare_runtime(&parent)?;
        loop {
            let random = RandomState::new();
            let seed = request_id();
            let id = format!(
                "g1-{:016x}{:016x}",
                random.hash_one((&seed, 0)),
                random.hash_one((&seed, 1))
            );
            if id == build {
                continue;
            }
            match DirBuilder::new().mode(0o700).create(parent.join(&id)) {
                Ok(()) => return Ok(id),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("cannot allocate lifetime {id}: {error}")),
            }
        }
    }
}
