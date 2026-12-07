use std::{path::Path, fs::File, io::Read};
use sha2::{Digest, Sha256};

use crate::{entry::{Entry, EntryKind}, scanner::create_obj, manifest::{ManifestEntry, ManifestKind, Snapshot}};

//struct for counting object verifications inside a snapshot
pub struct VerificationReport {
    pub valid: usize,
    pub corrupted: usize,
    pub missing: usize,
    pub inaccessible: usize,
}

pub fn create_manifest(entries: &[Entry], repo_path: &Path, source_root: &Path) -> Result<Vec<ManifestEntry>, std::io::Error> {

    //output vector
    let mut output: Vec<ManifestEntry> = Vec::new();

    for entry in entries {

       let kind =  match &entry.kind {
            EntryKind::File => {
                let src_file_path = source_root.join(&entry.path);
                let object_id = create_obj(repo_path, &src_file_path)?;
                ManifestKind::File { object_id }
            },
            EntryKind::Directory => ManifestKind::Directory,
            EntryKind::Symlink { target } => ManifestKind::Symlink { target: target.clone() },
            EntryKind::Other => ManifestKind::Other,
        };
        

        output.push(ManifestEntry { path: entry.path.clone(), kind, size: entry.size, modified: entry.modified});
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
pub fn verify_snapshot(repo_path: &Path, snapshot: &Snapshot) -> VerificationReport {
    let mut report = VerificationReport {
        valid: 0,
        corrupted: 0,
        missing: 0,
        inaccessible: 0,
    };

    for entry in &snapshot.entries {
        if let ManifestKind::File { object_id } = &entry.kind {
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

    report
}
