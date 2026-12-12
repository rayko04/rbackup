use crate::{
    backup::{create_manifest, verify_snapshot, garbage_collect}, manifest::{convert_to_snapshot, create_snaps, Snapshot, read_snapshots, ManifestKind, read_snapshot, validate_snapshot_paths, delete_snapshot}, repository::{
        check_repo_exists, create_repo, validate_path, validate_repo, lock_repo_exclusive, lock_repo_shared
    }, scanner::scan_path, restore::{restore_directories, restore_files}
};

use std::{env, eprintln, fs, path::{self, PathBuf}, println};

//Extract path. 
//Path is borrowed immutable, so using PathBuf
//Path is to PathBuf like str is to String
fn extract_repo(arg: &str) -> PathBuf {
    PathBuf::from(arg)
}

//display all snapshots
fn display_snapshots(snapshots: &[Snapshot]) {
    if snapshots.is_empty() {
        println!("No snapshots found.");
        return;
    }

    println!(
        "{:<35} {:<35} {:>10}","ID", "SOURCE", "ENTRIES");

    println!("{}", "-".repeat(85));

    for snapshot in snapshots {
        println!("{:<35} {:<35} {:>10}", snapshot.id, snapshot.source_root.display(), snapshot.entries.len());
    }
}

//display individual snapshot in detail (inspect)
fn display_snapshot(snapshot: &Snapshot) {
    println!("Snapshot ID: {}", snapshot.id);
    println!("Source:      {}", snapshot.source_root.display());
    println!("Created at:  {}", snapshot.created_at);
    println!("Total entries: {}", snapshot.entries.len());

    println!("\n{:<12} {:<45} {:>12}", "TYPE", "PATH", "SIZE");
    println!("{}", "-".repeat(72));

    for entry in &snapshot.entries {
        let (entry_type, path) = match &entry.kind {
            ManifestKind::File { .. } => ("FILE", entry.path.display().to_string()),
            ManifestKind::Directory => ("DIRECTORY", entry.path.display().to_string()),
            ManifestKind::Symlink { target } => (
                "SYMLINK",
                format!("{} -> {}", entry.path.display(), target.display()),
            ),
            ManifestKind::Other => ("OTHER", entry.path.display().to_string()),
        };

        let size = entry.size
            .map(|s| format!("{s} B"))
            .unwrap_or_else(|| "-".to_string());

        println!("{:<12} {:<45} {:>12}", entry_type, path, size);
    }
}

//run init cmd
fn run_init(args: &[String]) -> Result<(), std::io::Error>  {
    //first index stores the path of executable
    if args.len() != 3 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid Arguments\nUsage: rbackup init <path>"));
    }

    //convert to absolute path
    let repo_path = path::absolute(extract_repo(&args[2]))?; 

    //check for validity of path
    validate_path(&repo_path)?;

    //record existing repo structure beforehand
    let existed_path = check_repo_exists(&repo_path)?;

    //initialize repo
    create_repo(&repo_path, &existed_path)?;
    Ok(())
}

//run backup cmd
fn run_backup(args: &[String]) -> Result<(), std::io::Error> {
    //first index stores the path of executable
    if args.len() != 5 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid Arguments\nUsage: rbackup backup <src-root> --repo <dest-root>"));
    }

    //convert to absolute path
    let source_root = path::absolute(extract_repo(&args[2]))?;

    //validate source (allow using symlinks to a dir in src)
    if !fs::metadata(&source_root)?.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Source Path is not a directory"));
    }

    //check for repo flag
    let repo_path = if args[3] == "--repo" && args[4] != "" {
        //convert to absolute path
        path::absolute(extract_repo(&args[4]))?
    } else {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid Arguments\nUsage: rbackup backup <src-root> --repo <dest-root>"));
    };

    //validate repo
    if repo_path.starts_with(&source_root) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid repo path: Repo cannot exist within source path"));
    }
    
    validate_repo(&repo_path)?; 

    //exclusive lock
    let _repo_lock = lock_repo_exclusive(&repo_path)?;
    
    validate_repo(&repo_path)?; 

    //get entries
    let entries =scan_path(&source_root, &source_root)?; 
    let manifests = create_manifest(&entries, &repo_path, &source_root)?;
    let snapshot = convert_to_snapshot(&source_root, manifests)?;
    create_snaps(&snapshot, &repo_path)?;
    Ok(())
}

//run snapshot cmd
fn run_snapshots(args: &[String]) -> Result<(), std::io::Error> {
    
    if args.len() != 4 || args[2] != "--repo" {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid Arguments\nUsage: rbackup snapshots --repo <repository>"));
    }
    let repo_path = path::absolute(extract_repo(&args[3]))?;

    validate_repo(&repo_path)?;
    //shared lock
    let _repo_lock = lock_repo_shared(&repo_path)?;

    validate_repo(&repo_path)?;

    let snapshots = read_snapshots(&repo_path)?;
    display_snapshots(&snapshots);

    Ok(())
}

//run inspect cmd
fn run_inspect(args: &[String]) -> Result<(), std::io::Error> {

    if args.len() != 5 || args[3] != "--repo" {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid Arguments\nUsage: rbackup inspect <snapshot-id> --repo <repository>"));
    }
    let snapshot_id = &args[2];
    let repo_path = path::absolute(extract_repo(&args[4]))?;

    validate_repo(&repo_path)?;
    //shared lock
    let _repo_lock = lock_repo_shared(&repo_path)?;

    validate_repo(&repo_path)?;

    let snapshot = read_snapshot(&repo_path, snapshot_id)?;

    display_snapshot(&snapshot);
    Ok(())
}

//run restore cmd
fn run_restore(args: &[String]) -> Result<(), std::io::Error> {
    if args.len() != 7 || args[3] != "--repo" || args[5] != "--target" {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Invalid Arguments\nUsage: rbackup restore <snapshot-id> --repo <repository> --target <destination>",
        ));
    }

    let snapshot_id = &args[2];
    let repo_path = path::absolute(extract_repo(&args[4]))?;
    let target = path::absolute(extract_repo(&args[6]))?;

    validate_repo(&repo_path)?;
    //shared lock
    let _repo_lock = lock_repo_shared(&repo_path)?;

    validate_repo(&repo_path)?;

    let snapshot = read_snapshot(&repo_path, snapshot_id)?;

    validate_snapshot_paths(&snapshot)?;
    std::fs::create_dir_all(&target)?;

    restore_directories(&snapshot, &target)?;
    restore_files(&repo_path, &snapshot, &target)?;

    println!("Restoration completed.");

    Ok(())
}

//run verify cmd
fn run_verify(args: &[String]) -> Result<(), std::io::Error> {
    if args.len() != 5 || args[3] != "--repo" {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Invalid Arguments\nUsage: rbackup verify <snapshot-id> --repo <repository>",
        ));
    }

    let snapshot_id = &args[2];
    let repo_path = path::absolute(extract_repo(&args[4]))?;

    //shared lock
    let _repo_lock = lock_repo_shared(&repo_path)?;

    validate_repo(&repo_path)?;
    let snapshot = read_snapshot(&repo_path, snapshot_id)?;
    verify_snapshot(&repo_path, &snapshot);

    Ok(())
}

//run delete
fn run_delete(args: &[String]) -> Result<(), std::io::Error> {
    if args.len() != 5 || args[3] != "--repo" {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Invalid Arguments\nUsage: rbackup delete <snapshot-id> --repo <repository>",
        ));
    }

    let snapshot_id = &args[2];
    let repo_path = path::absolute(extract_repo(&args[4]))?;

    validate_repo(&repo_path)?;

    let _repo_lock = lock_repo_exclusive(&repo_path)?;

    validate_repo(&repo_path)?;

    delete_snapshot(&repo_path, snapshot_id)?;

    println!("Snapshot {snapshot_id} deleted.");

    Ok(())
}

//run gc
fn run_gc(args: &[String]) -> Result<(), std::io::Error> {
    if (args.len() != 4 && args.len() != 5)
        || args[2] != "--repo"
        || (args.len() == 5 && args[4] != "--dry-run")
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Invalid Arguments\nUsage: rbackup gc --repo <repository> [--dry-run]",
        ));
    }

    let repo_path = path::absolute(extract_repo(&args[3]))?;
    let dry_run = args.len() == 5;

    validate_repo(&repo_path)?;

    let _repo_lock = lock_repo_exclusive(&repo_path)?;

    validate_repo(&repo_path)?;

    garbage_collect(&repo_path, dry_run)?;

    Ok(())
}

pub fn run() {
    //read arguments and convert into a vector of strings
    let args: Vec<String> = env::args().collect();

    //first index stores the path of executable
    if args.len() < 2 {
        println!("No Arguments Provided.");
        println!("Usage: rbackup <arg>");
        return;
    }

    //check for 'init' cmd
    if args[1] == "init" {
        if let Err(e) = run_init(&args) {
            eprintln!("{e}");
        };
    //check for 'backup' cmd
    } else if args[1] == "backup" {
        if let Err(e) = run_backup(&args)  {
            eprintln!("{e}");
        };
    //check for 'snapshot' cmd
    } else if args[1] == "snapshots" {
        if let Err(e) = run_snapshots(&args) {
            eprintln!("Failed to list snapshots: {e}");
        }
    //check for 'inspect' cmd
    } else if args[1] == "inspect" {
        if let Err(e) = run_inspect(&args) {
            eprintln!("Failed to inspect snapshot: {e}");
        }
    //check for 'restore' cmd
    } else if args[1] == "restore" {
        if let Err(e) = run_restore(&args) {
            eprintln!("Restoration failed: {e}");
        }
    //check for 'verify' cmd
    } else if args[1] == "verify" {
        if let Err(e) = run_verify(&args) {
            eprintln!("Verification failed: {e}");
        }
    } else if args[1] == "delete" {
        if let Err(e) = run_delete(&args) {
            eprintln!("Snapshot deletion failed: {e}");
        }
    } else if args[1] == "gc" {
        if let Err(e) = run_gc(&args) {
            eprintln!("Garbage collection failed: {e}");
        }
    } else {
        println!("Invalid Arguments.");
        println!("Usage: rbackup <cmd>");
        return;
    };
}
