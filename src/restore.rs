use crate::manifest::{ManifestKind, Snapshot, validate_object_id};
use std::path::Path;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

//restore directories from snapshot
pub fn restore_directories(snapshot: &Snapshot, target: &Path) -> Result<(), std::io::Error> {
    for entry in &snapshot.entries {
        if let ManifestKind::Directory = &entry.kind {
            let dir_path = target.join(&entry.path);

            std::fs::create_dir_all(dir_path)?;
        }
    }

    Ok(())
}

//restore files from snapshot
pub fn restore_files(
    repo_path: &Path,
    snapshot: &Snapshot,
    target: &Path,
) -> Result<(), std::io::Error> {
    for entry in &snapshot.entries {
        if let ManifestKind::File { object_id } = &entry.kind {
            validate_object_id(object_id)?;

            let object_path = repo_path.join("objects").join(object_id);
            let destination_path = target.join(&entry.path);

            let mut source = std::fs::File::open(&object_path)?;

            let mut destination = match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&destination_path)
            {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    eprintln!("[SKIPPED] {} (already exists)", entry.path.display());
                    continue;
                }
                Err(e) => return Err(e),
            };

            // Copy and hash simultaneously
            let result = (|| -> Result<(), std::io::Error> {
                let mut hasher = Sha256::new();
                let mut buf = [0u8; 1500];

                loop {
                    let bytes_read = source.read(&mut buf)?;

                    if bytes_read == 0 {
                        break;
                    }

                    let chunk = &buf[..bytes_read];

                    hasher.update(chunk);
                    destination.write_all(chunk)?;
                }

                destination.flush()?;

                let actual_hash = hex::encode(hasher.finalize());

                if actual_hash != *object_id {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!(
                            "Object integrity check failed for {}",
                            entry.path.display()
                        ),
                    ));
                }

                Ok(())
            })();

            drop(destination);

            // Remove partially restored or corrupted file on failure.
            if let Err(e) = result {
                if let Err(cleanup_error) = std::fs::remove_file(&destination_path) {
                    eprintln!(
                        "WARNING: Could not remove partial file: {}",
                        destination_path.display()
                    );
                    eprintln!("Cleanup error: {cleanup_error}");
                }

                return Err(std::io::Error::new(
                    e.kind(),
                    format!("Failed to restore {}: {e}", destination_path.display()),
                ));
            }

            println!("[OK] {}", entry.path.display());
        }
    }

    Ok(())
}
