pub mod import;
pub mod export;
pub mod rescan;
pub mod video;
pub mod transcode;
pub mod locations;
pub mod trash;
pub mod dates;
pub mod similar;

/// True only when the file is certainly not there. `!exists()` also covers files that cannot be
/// checked (unreadable folder, disk error): those must never be treated as deleted.
pub(crate) fn is_gone(path: &std::path::Path) -> bool {
    matches!(path.try_exists(), Ok(false))
}

pub use import::*;
pub use export::*;
pub use rescan::*;
pub use video::*;
pub use transcode::*;
pub use locations::*;
pub use trash::*;
pub use dates::*;
pub use similar::*;
