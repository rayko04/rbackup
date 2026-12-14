use crate::{
    entry::{Entry, EntryKind},
    manifest::{
        ManifestEntry, ManifestKind, Snapshot, collect_referenced_objects, validate_object_id,
    },
    scanner::create_obj,
};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};

//struct for counting object verifications inside a snapshot
pub struct VerificationReport {
    pub valid: usize,
    pub corrupted: usize,
    pub missing: usize,
    pub inaccessible: usize,
}

// it represents objects safe to remove
#[derive(Debug)]
pub struct ObjectCandidate {
    pub id: String,
    pub size: u64,
}

// struct to summarize garbage collection plan
#[derive(Debug)]
pub struct GarbageCollectionPlan {
    pub retained: usize,
    pub orphaned: Vec<ObjectCandidate>,
    pub bytes_to_reclaim: u64,
}

//struct representing the garbage collection report
#[derive(Debug)]
pub struct GarbageCollectionReport {
    pub retained: usize,
    pub deleted: usize,
    pub disappeared: usize,
    pub bytes_reclaimed: u128,
    pub errors: Vec<String>,
}

pub fn create_manifest(
    entries: &[Entry],
    repo_path: &Path,
    source_root: &Path,
) -> Result<Vec<ManifestEntry>, std::io::Error> {
    //output vector
    let mut output: Vec<ManifestEntry> = Vec::new();

    for entry in entries {
        let kind = match &entry.kind {
            EntryKind::File => {
                let src_file_path = source_root.join(&entry.path);
                let object_id = create_obj(repo_path, &src_file_path)?;
                ManifestKind::File { object_id }
            }
            EntryKind::Directory => ManifestKind::Directory,
            EntryKind::Symlink { target } => ManifestKind::Symlink {
                target: target.clone(),
            },
            EntryKind::Other => ManifestKind::Other,
        };

        output.push(ManifestEntry {
            path: entry.path.clone(),
            kind,
            size: entry.size,
            modified: entry.modified,
        });
    }

    Ok(output)
}

//verify object by checking its hash values
pub fn verify_object(object_path: &Path, expected_hash: &str) -> Result<bool, std::io::Error> {
    let mut file = File::open(object_path)?;
    let mut buffer = [0u8; 1500];
    let mut hasher = Sha256::new();

    loop {
        let bytes_read = file.read(&mut buffer)?;

        if bytes_read == 0 {
            break;
        }

        hasher.update(&buffer[..bytes_read]);
    }

    let actual_hash = hex::encode(hasher.finalize());

    Ok(actual_hash == expected_hash)
}

//verify snapshot by verifying each object
pub fn verify_snapshot(
    repo_path: &Path,
    snapshot: &Snapshot,
) -> Result<VerificationReport, std::io::Error> {
    let mut report = VerificationReport {
        valid: 0,
        corrupted: 0,
        missing: 0,
        inaccessible: 0,
    };

    for entry in &snapshot.entries {
        if let ManifestKind::File { object_id } = &entry.kind {
            if let Err(e) = validate_object_id(object_id) {
                eprintln!("[INVALID] {}: {e}", entry.path.display());
                report.inaccessible += 1;
                continue;
            }
            
            let object_path = repo_path.join("objects").join(object_id);

            match verify_object(&object_path, object_id) {
                Ok(true) => {
                    report.valid += 1;
                    println!("[OK] {}", entry.path.display());
                }
                Ok(false) => {
                    report.corrupted += 1;
                    println!("[CORRUPTED] {}", entry.path.display());
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    report.missing += 1;
                    println!("[MISSING] {}", entry.path.display());
                }
                Err(e) => {
                    report.inaccessible += 1;
                    println!("[INACCESSIBLE] {}: {e}", entry.path.display());
                }
            }
        }
    }

    println!("\nVerification summary:");
    println!("Valid:        {}", report.valid);
    println!("Corrupted:    {}", report.corrupted);
    println!("Missing:      {}", report.missing);
    println!("Inaccessible: {}", report.inaccessible);

    if report.corrupted + report.missing + report.inaccessible > 0 {
        return Err(std::io::Error::other(
            "Snapshot verification failed. See the report above.",
        ));
    }

    Ok(report)
}

// plan garbage collection
pub fn plan_garbage_collection(repo_path: &Path) -> Result<GarbageCollectionPlan, std::io::Error> {
    let referenced = collect_referenced_objects(repo_path)?;
    let mut found_objects = HashSet::new();

    let objects_dir = repo_path.join("objects");
    let mut retained = 0usize;
    let mut orphaned = Vec::new();
    let mut bytes_to_reclaim = 0u64;

    for entry in fs::read_dir(&objects_dir)? {
        let entry = entry?;
        let object_path = entry.path();

        let file_type = entry.file_type()?;

        // Reject symlinks, directories and other unexpected entries.
        if !file_type.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "Unexpected entry in objects directory: {}",
                    object_path.display()
                ),
            ));
        }

        let object_id = entry.file_name().into_string().map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Non-UTF-8 object filename: {}", object_path.display()),
            )
        })?;

        validate_object_id(&object_id)?;
        found_objects.insert(object_id.clone());

        let size = entry.metadata()?.len();

        if referenced.contains(&object_id) {
            retained += 1;
        } else {
            bytes_to_reclaim = bytes_to_reclaim.checked_add(size).ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Garbage collection size calculation overflow",
                )
            })?;

            orphaned.push(ObjectCandidate {
                id: object_id,
                size,
            });
        }
    }

    for object_id in &referenced {
        if !found_objects.contains(object_id) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Snapshot references missing object: {object_id}"),
            ));
        }
    }

    Ok(GarbageCollectionPlan {
        retained,
        orphaned,
        bytes_to_reclaim,
    })
}

//execute gc
pub fn execute_garbage_collection(
    repo_path: &Path,
    plan: &GarbageCollectionPlan,
) -> GarbageCollectionReport {
    let mut report = GarbageCollectionReport {
        retained: plan.retained,
        deleted: 0,
        disappeared: 0,
        bytes_reclaimed: 0,
        errors: Vec::new(),
    };

    let objects_dir = repo_path.join("objects");

    for candidate in &plan.orphaned {
        if let Err(e) = validate_object_id(&candidate.id) {
            report
                .errors
                .push(format!("Invalid object ID {}: {e}", candidate.id));
            continue;
        }

        let object_path = objects_dir.join(&candidate.id);

        let metadata = match fs::symlink_metadata(&object_path) {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                report.disappeared += 1;
                continue;
            }
            Err(e) => {
                report
                    .errors
                    .push(format!("Cannot inspect {}: {e}", candidate.id));
                continue;
            }
        };

        if !metadata.file_type().is_file() {
            report.errors.push(format!(
                "Refusing to delete non-regular object: {}",
                candidate.id
            ));
            continue;
        }

        let size = metadata.len();

        match fs::remove_file(&object_path) {
            Ok(()) => {
                report.deleted += 1;
                report.bytes_reclaimed += u128::from(size);

                println!("[DELETED] {}", candidate.id);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                report.disappeared += 1;
            }
            Err(e) => {
                report
                    .errors
                    .push(format!("Failed to delete {}: {e}", candidate.id));
            }
        }
    }

    report
}

//Grabage Collection
pub fn garbage_collect(repo_path: &Path, dry_run: bool) -> Result<(), std::io::Error> {
    let plan = plan_garbage_collection(repo_path)?;

    println!("Garbage collection plan:");
    println!("Objects retained: {}", plan.retained);
    println!("Objects to remove: {}", plan.orphaned.len());
    println!(
        "Potential space reclamation: {} bytes",
        plan.bytes_to_reclaim
    );

    for candidate in &plan.orphaned {
        println!(
            "[{}] {} ({} bytes)",
            if dry_run { "WOULD DELETE" } else { "CANDIDATE" },
            candidate.id,
            candidate.size
        );
    }

    if dry_run {
        println!("\nDry run complete. No objects were deleted.");
        return Ok(());
    }

    let report = execute_garbage_collection(repo_path, &plan);

    println!("\nGarbage collection results:");
    println!("Objects retained: {}", report.retained);
    println!("Objects deleted: {}", report.deleted);
    println!("Objects disappeared: {}", report.disappeared);
    println!("Bytes reclaimed: {}", report.bytes_reclaimed);

    if !report.errors.is_empty() {
        println!("Errors: {}", report.errors.len());

        for error in &report.errors {
            eprintln!("[ERROR] {error}");
        }
    }

    Ok(())
}
