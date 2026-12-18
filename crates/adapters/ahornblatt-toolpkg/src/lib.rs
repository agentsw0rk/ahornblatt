//! Tool packages from OCI registries (ADR-0107): package layout, packing, digest-keyed cache,
//! lockfile and resolution of the `tool_packages` of a spec into verified tool modules. The
//! registry client itself is ahornblatt-oci.

mod archive;
mod cache;
pub mod catalog;
mod error;
mod layout;
pub mod local;
mod lock;
mod metadata;
pub mod network;
mod pack;
mod policy;
pub mod release;
mod resolve;
pub mod scaffold;
pub mod setup;
#[cfg(feature = "test-registry")]
pub mod testing;
pub mod tree_lock;
pub mod validate;

pub use archive::source_archive;
pub use cache::PackageCache;
pub use error::PackageFetchError;
pub use layout::{
    ARTIFACT_TYPE, CONFIG_TYPE, MODULE_TYPE, Package, PackageModule, SOURCE_TYPE, TITLE_ANNOTATION,
};
pub use lock::{LOCKFILE_NAME, LockedGit, LockedPackage, LockedSkills, Lockfile, network_changes};
pub use metadata::{
    ABI_ANNOTATION, AHORNBLATT_VERSION, AUTHORS_ANNOTATION, BUILT_WITH_ANNOTATION, BuildInfo,
    CREATED_ANNOTATION, DESCRIPTION_ANNOTATION, LICENSES_ANNOTATION, NETWORK_ANNOTATION,
    REVISION_ANNOTATION, RUSTC_ANNOTATION, SOURCE_ANNOTATION, VERSION_ANNOTATION,
    package_annotations, rfc3339,
};
pub use pack::{ModuleBuilder, PackedPackage, SHARED_FILE, ToolDiagnostic, pack_sources};
pub use policy::{Policy, pem_blocks};
pub use resolve::{
    GitInspection, GitSignatureStatus, PackageResolver, ResolvedSkills, SignatureStatus,
    lock_change,
};

// The registry client moved to ahornblatt-oci (ADR-0108); re-exported so that the facade and the
// CLI keep their paths.
pub use ahornblatt_git::AllowedSigners;
pub use ahornblatt_oci::cosign;
pub use ahornblatt_oci::{
    DockerConfig, REGISTRY_AUTH_ENV, RegistryAuth, RegistryClient, default_config_path,
    sha256_digest,
};
